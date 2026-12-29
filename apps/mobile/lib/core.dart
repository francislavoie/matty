import 'dart:async';
import 'dart:convert';
import 'dart:ui' show ImageDescriptor, ImmutableBuffer;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'accounts.dart';
import 'emoji.dart' show usualEmoji;
import 'guard.dart';
import 'pictures.dart';
import 'src/rust/api/account.dart' as rust;
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/groups.dart' show GroupRow;
import 'src/rust/api/integrations.dart' as rust;
import 'src/rust/api/you.dart' as rust;
import 'src/rust/api/rows.dart';
import 'src/rust/api/teams.dart' show JoinableTeam, TeamAbout;
import 'split.dart';

/// What the app is showing.
enum Stage {
  /// Looking for the account that was open last.
  starting,

  /// Nobody is signed in.
  signedOut,

  /// An account, or the demo workspace.
  open,
}

/// Light, dark, or as the phone is, in the keychain.
const _appearanceKey = 'appearance';

/// How often each emoji was picked, as JSON, next to it.
const _emojiUseKey = 'emoji-use';

/// The skin tone of the emoji the user picks, from 1 to 5, next to it.
const _skinToneKey = 'skin-tone';

/// The saved replies that come first in a channel, as JSON.
const _replyPinsKey = 'reply-pins';

/// Until the server says otherwise.
const _everything = TeamRights(
  browse: true,
  createPublic: true,
  createPrivate: true,
  invite: false,
  manage: false,
  joinTeams: false,
  createTeams: false,
  leave: false,
  createGroups: false,
  integrate: false,
);

/// A channel on screen, or the thread that [root] starts there.
typedef Place = ({String channel, String root});

/// The latest of everything Rust sent. It decides nothing: rows arrive ready
/// to draw, and any screen that reads this is drawn again when they change.
class MattyCore extends ChangeNotifier {
  MattyCore({Pictures? pictures}) : _images = pictures ?? Pictures() {
    places.addListener(_lookAt);
  }

  Stage stage = .starting;
  final accounts = Accounts();
  late final guard = Guard(this);

  /// The user asked to sign out, and the server has not answered yet.
  bool _leaving = false;

  /// The server ended the session, so the user has to sign in again.
  bool expired = false;

  final appearance = ValueNotifier(ThemeMode.system);

  /// Whether the server can be reached, and whether everything has come from
  /// it once.
  bool online = true;
  bool loaded = false;

  /// The server has not said yet what there is, so a list that is empty may
  /// not stay so.
  bool get loading => !loaded && online && !needsMfa;

  /// The server shows nothing until the user has multi-factor authentication.
  bool needsMfa = false;

  /// The secret of the proxy in front of the server changed.
  bool needsSecret = false;

  /// What the user has to accept before going on.
  CoreEvent_Terms? terms;

  /// The key for an authenticator app, once the server has made one.
  CoreEvent_MfaKey? mfaKey;

  /// The buttons and menus on cards that wait for the server, by message and
  /// action.
  final acting = <(String, String)>{};

  /// What the user picked from menus on cards, by message and action, with
  /// what the menu started with then.
  final picked = <(String, String), (List<String>, rust.Choice)>{};

  /// The form an integration wants filled in.
  rust.Form? form;

  /// What is wrong with the form that was sent. Empty when a change in it
  /// changed nothing else.
  final formProblems = StreamController<List<rust.FormProblem>>.broadcast();

  /// Tells whether multi-factor authentication is now on.
  final mfaChanged = StreamController<bool>.broadcast();

  /// The user's personal access tokens, or null until they are known.
  List<AccessToken>? tokens;

  /// The apps that act for the user, or null until they are known.
  List<AuthorizedApp>? apps;

  /// The integrations of the team asked about last, once they are known.
  CoreEvent_Integrations? integrations;

  /// Changes to them that were asked for, by number.
  final _changes = <int, Completer<CoreEvent_Integrations?>>{};
  int _lastChange = 0;

  /// Asks for a change to them, whose answer names the number [ask] gets.
  /// Null when [ask] did not send it, or it failed, which the app says, or took
  /// too long.
  Future<CoreEvent_Integrations?> change(bool Function(int number) ask) async {
    final number = ++_lastChange;
    final answer = _changes[number] = Completer();
    if (!ask(number)) {
      _changes.remove(number);
      return null;
    }
    return answer.future.timeout(
      const Duration(seconds: 30),
      onTimeout: () {
        _changes.remove(number);
        failures.add('The server did not answer. Try again.');
        return null;
      },
    );
  }

  /// Tells the secret of a token just made.
  final tokenCreated = StreamController<String>.broadcast();

  /// Which of the app's tabs shows.
  int tab = 0;
  static const youTab = 3;

  void showTab(int index) {
    tab = index;
    notifyListeners();
  }

  Me? me;
  List<TeamTab> teams = const [];
  String teamId = '';
  List<ChannelSection> sections = const [];

  /// Direct and group messages, newest first.
  List<ChannelRow> messages = const [];

  /// Mentions and followed threads, newest first, how many mentions are
  /// unread, and how many threads are.
  List<ActivityRow> activity = const [];
  int unreadMentions = 0;
  int unreadThreads = 0;

  /// The user follows older threads than [activity] has, and whether they could
  /// not be loaded.
  bool olderThreads = false;
  bool olderThreadsFailed = false;

  /// There are mentions from before this moment to load, and whether they could
  /// not be. Null once all are there.
  int? mentionsFrom;
  bool olderMentionsFailed = false;

  /// Until this moment [activity] has every mention and thread.
  int? allFrom;

  /// Messages begun and not sent, newest first.
  List<DraftRow> drafts = const [];

  /// What the server sends for the user later, soonest first.
  List<ScheduledRow> scheduled = const [];
  final _notScheduled = StreamController<void>.broadcast();

  /// How the message being written in a channel is marked, by channel id.
  final priorities = <String, SendPriority>{};

  /// The channels where the message being written is deleted once it is read.
  final burning = <String>{};

  void burn(String channelId, bool on) {
    on ? burning.add(channelId) : burning.remove(channelId);
    notifyListeners();
  }

  void prioritize(String channelId, SendPriority? priority) {
    priority == null ? priorities.remove(channelId) : priorities[channelId] = priority;
    notifyListeners();
  }

  /// What the last search found, and what the user saved. Null until it is
  /// known.
  CoreEvent_Found? found;
  List<ActivityRow>? saved;

  /// What the user's messages said before they were edited, by message id.
  final versions = <String, List<Version>>{};

  /// More about the open channels, by channel id.
  final about = <String, ChannelAbout>{};

  /// Pinned messages by channel id, once asked for.
  final pinned = <String, List<ActivityRow>>{};

  /// A channel's files by its id, once asked for.
  final files = <String, List<FoundFile>>{};

  /// The most characters in a message: Mattermost's own number until the server
  /// has said, and in the demo.
  int get longestMessage => switch (me?.longestMessage) {
    null || 0 => 16383,
    final longest => longest,
  };

  /// What the user may do in the open team.
  TeamRights rights = _everything;

  /// The team's public channels and the private ones the user is in, once
  /// asked for.
  List<OpenChannel>? directory;

  /// Where the user is signed in, once asked for.
  List<Device>? devices;

  /// The teams the user can join, once asked for.
  List<JoinableTeam>? joinable;

  /// The settings of the teams the user manages, by id, once asked for.
  final teamAbout = <String, TeamAbout>{};

  /// Who can be invited to a team, and how, by team id.
  final invitable = <String, CoreEvent_Invitable>{};

  /// Tells the team just joined, and what became of invites.
  final teamJoined = StreamController<String>.broadcast();
  final invited = StreamController<CoreEvent_Invited>.broadcast();

  /// The server's user groups, or null when it has none.
  List<GroupRow>? groups;

  /// Who is in a channel, a team or a user group, and who can be added to a
  /// channel, by id.
  final members = <String, List<PersonRow>>{};
  final addable = <String, List<PersonRow>>{};

  /// Who is typing: their names by their ids, by the channel and the thread.
  final _typing = <(String, String), Map<String, (String, Timer)>>{};

  /// Open channels whose messages stop short of the newest.
  final away = <String>{};

  /// Long messages the user asked for all of.
  final unfolded = <String>{};

  void unfold(String postId) {
    unfolded.add(postId);
    notifyListeners();
  }

  /// The channels opened last, newest first, for the search to start with.
  final recent = <String>[];

  /// Open channels whose first message is among those here.
  final begun = <String>{};

  /// Open channels whose messages could not be loaded.
  final notLoaded = <String>{};

  /// The threads of replies that a channel was asked to show, by reply.
  final inThread = <String, String>{};

  /// The user's password was changed.
  final passwordChanged = StreamController<void>.broadcast();

  /// What the server says about slash commands.
  final commands = StreamController<CoreEvent>.broadcast();

  /// What it adds to the suggestions for a word.
  final suggestions = StreamController<CoreEvent_Suggestions>.broadcast();

  /// GIFs to pick from.
  final gifs = StreamController<CoreEvent_Gifs>.broadcast();

  /// Where links into Matty lead.
  final linked = StreamController<CoreEvent_Linked>.broadcast();
  final datesFound = StreamController<CoreEvent_DateFound>.broadcast();
  final publicLinks = StreamController<CoreEvent_PublicLink>.broadcast();
  final commonTeams = StreamController<CoreEvent_CommonTeams>.broadcast();
  final details = StreamController<CoreEvent_Details>.broadcast();
  final ownDetails = StreamController<CoreEvent_OwnDetails>.broadcast();
  final messagesMoved = StreamController<CoreEvent>.broadcast();

  /// The next of [events] once [ask] ran, or null when it failed, which the
  /// app says, or took too long.
  Future<T?> answer<T>(Stream<T> events, void Function() ask) async {
    final first = Completer<T?>();
    void take(T? answer) => first.isCompleted ? null : first.complete(answer);
    final answers = events.listen(take);
    final failed = failures.stream.listen((_) => take(null));
    ask();
    try {
      return await first.future.timeout(
        const Duration(seconds: 30),
        onTimeout: () {
          failures.add('The server did not answer. Try again.');
          return null;
        },
      );
    } finally {
      unawaited(answers.cancel());
      unawaited(failed.cancel());
    }
  }

  /// A screen is about to open, so nothing else does.
  bool opening = false;

  /// The sign-in screens still cover the account they opened.
  bool entering = false;

  /// Where conversations open on a tablet, beside the lists.
  Pane? pane;

  /// How many screens show each channel or thread, by its id.
  final screens = <String, int>{};

  /// The same in the order they were opened. The last one is on top.
  final places = ValueNotifier(const <Place>[]);

  /// Whether the app is on screen.
  bool _visible = true;

  set visible(bool now) {
    _visible = now;
    _lookAt();
  }

  /// Tells Rust which conversation the user looks at.
  void _lookAt() {
    final place = _visible ? places.value.lastOrNull : null;
    rust.lookAt(channelId: place?.channel ?? '', rootId: place?.root ?? '');
  }

  /// Channels that could not show the message asked for.
  final notShown = StreamController<String>.broadcast();

  /// Everyone to write to, once `loadPeople` has them.
  List<PersonRow>? people;

  /// Conversations ready to open, and what to say about what went wrong.
  final opened = StreamController<ChannelRow>.broadcast();

  /// The same, with who each was asked for by.
  final grouped = StreamController<CoreEvent_Opened>.broadcast();
  final failures = StreamController<String>.broadcast();

  /// Messages of the open channels, by channel id.
  final channels = <String, List<PostRow>>{};

  /// Messages of the open threads, by the first message's id.
  final threads = <String, List<PostRow>>{};

  /// The open threads with older replies to load, and whether that failed.
  final olderReplies = <String, bool>{};

  /// Pictures, as encoded images: by user id, by emoji name, by file id.
  final avatars = <String, Uint8List>{};

  /// The teams' icons, by team id, for those that have one.
  final teamIcons = <String, Uint8List>{};
  final customEmoji = <String, Uint8List>{};
  final Pictures _images;
  final _imagesAsked = <String>{};

  /// The files and addresses that gave no picture.
  final noImage = <String>{};

  StreamSubscription<CoreEvent>? _events;

  /// What is unread on the accounts that are not open, by their keys, once it
  /// is known.
  final elsewhere = <String, rust.Elsewhere>{};
  final _watched = <String, StreamSubscription<rust.Elsewhere>>{};

  /// What the user chose on this phone, for every account.
  Future<void> _loadChoices() async {
    try {
      final [chosen, used, tone, pins] = await Future.wait([
        for (final key in [_appearanceKey, _emojiUseKey, _skinToneKey, _replyPinsKey])
          keychain.read(key: key),
      ]);
      appearance.value = .values.asNameMap()[chosen] ?? .system;
      if (used != null) _emojiUse = (jsonDecode(used) as Map<String, dynamic>).cast();
      _skinTone = int.tryParse(tone ?? '') ?? 0;
      if (pins != null) {
        _replyPins = {
          for (final MapEntry(:key, :value) in (jsonDecode(pins) as Map<String, dynamic>).entries)
            key: (value as List).cast(),
        };
      }
    } on PlatformException {
      // As the phone is, then.
    }
  }

  /// Opens what was open last.
  Future<void> start() async {
    // At the same time: each answer comes over the thread that draws.
    await (accounts.load(), _loadChoices()).wait;
    unawaited(endSessions());
    if (accounts.open == Accounts.demo && await openDemo(latest: false) == null) return;
    await _openNext();
  }

  /// Shows the app in light or dark from now on.
  void setAppearance(ThemeMode mode) {
    appearance.value = mode;
    unawaited(keychain.write(key: _appearanceKey, value: mode.name));
  }

  /// The emoji picked most first. Of those picked as often, the latest is first.
  Map<String, int> _emojiUse = {};

  /// Their names, and after them what is offered before any was picked.
  List<String> get oftenEmoji => [
    ...{..._emojiUse.keys, ...usualEmoji},
  ];

  void countEmoji(String name) {
    final count = (_emojiUse.remove(name) ?? 0) + 1;
    final used = _emojiUse.entries.toList();
    final at = used.indexWhere((other) => other.value <= count);
    used.insert(at < 0 ? used.length : at, MapEntry(name, count));
    _emojiUse = .fromEntries(used.take(100));
    unawaited(keychain.write(key: _emojiUseKey, value: jsonEncode(_emojiUse)));
  }

  /// From 1 to 5, lightest first, or 0 for the usual yellow.
  int get skinTone => _skinTone;
  int _skinTone = 0;
  set skinTone(int tone) {
    _skinTone = tone;
    unawaited(keychain.write(key: _skinToneKey, value: '$tone'));
    notifyListeners();
  }

  /// [choice] in the user's skin tone, when it comes in one.
  EmojiChoice toned(EmojiChoice choice) => _skinTone == 0 || choice.tones.isEmpty
      ? choice
      : EmojiChoice(
          name: choice.tones[_skinTone - 1].name,
          emoji: choice.tones[_skinTone - 1].emoji,
          words: choice.words,
          group: choice.group,
          tones: choice.tones,
        );

  /// By channel, the slots of the saved replies pinned there, in that order.
  Map<String, List<int>> _replyPins = {};
  List<int> replyPins(String channelId) => _replyPins[channelId] ?? const [];

  void pinReply(String channelId, int slot, {required bool pin}) {
    _replyPins[channelId] = [
      for (final other in replyPins(channelId))
        if (other != slot) other,
      if (pin) slot,
    ];
    unawaited(keychain.write(key: _replyPinsKey, value: jsonEncode(_replyPins)));
    look();
  }

  /// Opens the made-up demo workspace, which is not in the app but on the
  /// internet. Answers what went wrong, or null. Unless it has to be the
  /// [latest], the one from last time will do.
  Future<String?> openDemo({bool latest = true}) async {
    final (_, cache) = await appFolders();
    final problem = await rust.fetchDemo(cache: cache.path, latest: latest);
    if (problem != null || _disposed) return problem;
    leaving.add(null);
    accounts.open = Accounts.demo;
    unawaited(accounts.save());
    _listen(rust.openDemo(opening: rust.nextOpening(), cache: cache.path));
    return null;
  }

  /// Opens an account someone just signed in to. Done once there is something
  /// to show.
  Future<void> openAccount(String account) async {
    await until(() => !_leaving, const Duration(minutes: 1));
    await _open(await accounts.add(account));
    if (!await accounts.save()) {
      failures.add(
        'Your phone did not save the session. You will have to sign in again next time.',
      );
    }
    await until(() => sections.isNotEmpty || loaded || needsMfa, const Duration(seconds: 15));
    unawaited(endSessions());
  }

  /// Shows another account. Done once there is something to show. Not while the
  /// open one is signing out, which opens the next one itself.
  Future<void> show(SavedAccount account) async {
    if (_leaving) return;
    await _open(account);
    unawaited(accounts.save());
    await until(() => sections.isNotEmpty || loaded || needsMfa, const Duration(seconds: 2));
  }

  /// Has the accounts on the server at [address] use another secret for its
  /// proxy, and connects them again.
  Future<void> changeSecret(String address, String secret) async {
    accounts.changeSecret(address, secret).forEach(_unwatch);
    await accounts.save();
    if (accounts.current case final open?) await show(open);
    await endSessions();
  }

  /// Done once Rust has the workspace asked for last. It opens each on a thread
  /// of its own, so of two at once either could end up the open one.
  Future<void>? _opening;

  Future<void> _open(SavedAccount account) async {
    final (files, cache) = await appFolders();
    // Another may be next in line by the time this one is.
    for (Future<void>? before; before != _opening;) {
      await (before = _opening);
    }
    if (_disposed) return;
    leaving.add(null);
    accounts.open = account.key;
    _unwatch(account);
    _listen(
      rust.openAccount(
        opening: rust.nextOpening(),
        account: account.account,
        teamId: account.team,
        files: files.path,
        cache: cache.path,
        channelWords: account.words,
      ),
    );
    // Not before Rust has closed the ones to watch.
    await _opening;
    if (_disposed) return;
    for (final other in accounts.all) {
      if (other.key == accounts.open || other.expired || _watched.containsKey(other.key)) continue;
      _watched[other.key] = rust
          .watchAccount(account: other.account, files: files.path, cache: cache.path)
          .listen((now) {
            if (now.notice case final notice?) return notices.add((other, notice));
            elsewhere[other.key] = now;
            if (now.ended) {
              _unwatch(other);
              other.expired = true;
              if (other.key == _deactivating) {
                _deactivating = null;
                unawaited(leave(other));
              } else {
                unawaited(accounts.save());
              }
            }
            notifyListeners();
          });
    }
  }

  /// How many messages wait for the user on every account, for the app's icon.
  int get waiting => [
    for (final team in teams) team.mentions,
    for (final row in messages) row.mentions,
    for (final other in elsewhere.values) other.mentions,
  ].fold(0, (sum, mentions) => sum + mentions);

  /// How many messages mention the user on an account that is not open.
  int mentionsOn(SavedAccount account) => elsewhere[account.key]?.mentions ?? 0;

  /// Whether anything is unread there.
  bool isUnread(SavedAccount account) => elsewhere[account.key]?.unread ?? false;

  /// What to notify the user about, and whose account it came to.
  final notices = StreamController<(SavedAccount, Notice)>.broadcast();

  /// By account key, whether its server can notify this phone while the app is
  /// closed, once it has said.
  final canNotify = <String, bool>{};

  /// Whether Apple or Google deliver to this build of the app at all.
  bool isReachable = true;

  void knowCanNotify(SavedAccount account, bool can) {
    if (canNotify[account.key] == can) return;
    canNotify[account.key] = can;
    notifyListeners();
  }

  void _unwatch(SavedAccount account) {
    elsewhere.remove(account.key);
    final watching = _watched.remove(account.key);
    if (watching == null) return;
    unawaited(watching.cancel());
    rust.unwatchAccount(key: account.key);
  }

  /// Opens the account that was open, or else the first that can be. Without
  /// one, someone has to sign in.
  Future<void> _openNext() async {
    final next =
        accounts.current ??
        accounts.all.where((account) => !account.expired).firstOrNull ??
        accounts.all.firstOrNull;
    if (next != null && !next.expired) {
      _show(.starting);
      return show(next);
    }
    accounts.open = next?.key;
    expired = next != null;
    _show(.signedOut);
  }

  /// Shows another team, also the next time the app opens.
  void showTeam(String id) {
    rust.showTeam(teamId: id);
    accounts.current?.team = id;
    unawaited(accounts.save());
  }

  /// Has the user call a server [name] on this phone, or what everyone does
  /// when that is empty.
  void nameServer(SavedAccount account, String name) {
    account.label = name;
    unawaited(accounts.save());
    notifyListeners();
  }

  /// Keeps what the user searched for, to offer it again. A pinned search has
  /// its place already.
  void rememberSearch(String terms) {
    final account = accounts.current;
    if (account == null || account.pinned.any((other) => _same(other, terms))) return;
    account.searches = [
      terms,
      ...account.searches.where((other) => !_same(other, terms)),
    ].take(10).toList();
    unawaited(accounts.save());
  }

  static bool _same(String search, String other) => search.toLowerCase() == other.toLowerCase();

  /// How many searches can be pinned.
  static const mostPinned = 20;

  /// Keeps a search above the recent ones, or puts it back among them.
  void pinSearch(String terms, {required bool pin}) {
    final account = accounts.current;
    if (account == null || pin && account.pinned.length >= mostPinned) return;
    account
      ..pinned = [...account.pinned.where((other) => !_same(other, terms)), if (pin) terms]
      ..searches = [...account.searches.where((other) => !_same(other, terms))];
    if (!pin) rememberSearch(terms);
    unawaited(accounts.save());
    notifyListeners();
  }

  /// Forgets everything the user searched for.
  void clearSearches() {
    accounts.current?.searches = const [];
    unawaited(accounts.save());
    notifyListeners();
  }

  /// Marks [words] in a channel's messages from now on.
  void setChannelWords(String channelId, List<String> words) {
    final kept = rust.setChannelWords(channelId: channelId, words: words);
    final account = accounts.current;
    if (account == null) return;
    account.words = {...account.words, channelId: kept}..removeWhere((_, words) => words.isEmpty);
    unawaited(accounts.save());
  }

  void _listen(Stream<CoreEvent> events) {
    _events?.cancel();
    _forget();
    _attachedOn = account;
    final opened = Completer<void>();
    _opening = opened.future;
    void open() {
      if (!opened.isCompleted) opened.complete();
    }

    _events = events.listen((event) {
      open();
      _take(event);
    }, onDone: open);
    _show(.open);
  }

  void _show(Stage next) {
    stage = next;
    notifyListeners();
  }

  /// The key of the account the user asked to deactivate, which ends its
  /// session.
  String? _deactivating;

  /// Deactivates the account with the key [account]. The phone then deletes
  /// what it has of it, as after signing out.
  void deactivate(String account) {
    if (rust.deactivateAccount(account: account)) _deactivating = account;
  }

  /// Ends the session, deletes what the phone has of the account and opens the
  /// next one.
  Future<void> signOut() async {
    _leaving = true;
    _late.remove(account);
    _notUp.remove(account);
    if (accounts.current case final account?) {
      await accounts.remove(account);
      // The server ended the session meanwhile, so another one is open.
      if (!_leaving) return leave(account);
    }
    rust.signOut();
    await until(() => !_leaving, const Duration(minutes: 1));
    _leaving = false;
    // The engine did this already, unless the server was out of reach.
    await endSessions();
  }

  /// Tries again to end the sessions that go on without this phone.
  Future<void> endSessions() async {
    if (await accounts.endSessions() && !_disposed) notifyListeners();
  }

  /// The same for an account that is not the one shown.
  Future<void> leave(SavedAccount account) async {
    await accounts.remove(account);
    _late.remove(account.key);
    _notUp.remove(account.key);
    // Its connection is closed below, before what it wrote is deleted.
    elsewhere.remove(account.key);
    unawaited(_watched.remove(account.key)?.cancel());
    notifyListeners();
    final (files, cache) = await appFolders();
    await rust.leaveAccount(key: account.key, files: files.path, cache: cache.path);
    await endSessions();
  }

  /// Told right before another workspace opens, while the one that is open can
  /// still keep what is being written.
  final leaving = StreamController<void>.broadcast(sync: true);

  /// Counts the workspaces opened so far. A screen of one that is closed must
  /// not send anything to the next.
  int workspace = 0;

  /// The key of the open account, which what goes to its server has to name.
  String get account => accounts.open ?? '';

  /// Says that what the user did was for a server that is not open anymore, and
  /// what to do about it.
  void moved(String next) => failures.add('Another server was opened. $next');

  /// Whether [account] is still the open one. If not, says so and what is
  /// [next].
  bool goesTo(String account, String next) {
    if (account == this.account) return true;
    moved(next);
    return false;
  }

  /// What was written on a screen after another account opened, until its own
  /// opens again: by that account, and the channel and the thread.
  final _late = <String, Map<(String, String), String>>{};

  /// Keeps what is written on a screen of an [account] that is not open.
  void keepFor(String account, String channelId, String rootId, String text) =>
      (_late[account] ??= {})[(channelId, rootId)] = text;

  /// The files that were not on the server when another account opened, until
  /// their own opens again: by that account, and the channel and the thread.
  final _notUp = <String, Map<(String, String), List<Attachment>>>{};

  /// Keeps the files that are not on the server yet. Those that are stay with
  /// the draft.
  void _keepFiles() {
    if (accounts.all.every((account) => account.key != _attachedOn)) return;
    for (final MapEntry(key: place, value: files) in _attached.entries) {
      final left = files.where((file) => file.path.isNotEmpty && file.state is! Transfer_Done);
      if (left.isEmpty) continue;
      ((_notUp[_attachedOn] ??= {})[place] ??= []).addAll(left);
    }
  }

  void _saveLate() {
    // Channels first, or the drafts there are would not be known.
    if (sections.isEmpty) return;
    for (final MapEntry(key: (channelId, rootId), value: files)
        in (_notUp.remove(account) ?? const {}).entries) {
      final kept = attached(channelId, rootId);
      for (final file in files) {
        // One picked again meanwhile is there already.
        if (kept.any((other) => other.path == file.path)) continue;
        attach(channelId, rootId, path: file.path, name: file.name);
      }
    }
    final late = _late.remove(account);
    if (late == null) return;
    for (final MapEntry(key: (channelId, rootId), value: text) in late.entries) {
      // The draft's files stay with it only once they were asked for.
      attached(channelId, rootId);
      saveDraft(channelId, rootId, text);
    }
  }

  /// Drops everything about the workspace that was open.
  void _forget() {
    workspace++;
    expired = false;
    online = true;
    loaded = false;
    needsMfa = false;
    needsSecret = false;
    terms = null;
    mfaKey = null;
    tokens = null;
    apps = null;
    integrations = null;
    acting.clear();
    picked.clear();
    form = null;
    tab = 0;
    me = null;
    teams = const [];
    teamId = '';
    sections = const [];
    messages = const [];
    activity = const [];
    unreadMentions = 0;
    unreadThreads = 0;
    olderThreads = false;
    olderThreadsFailed = false;
    mentionsFrom = null;
    olderMentionsFailed = false;
    allFrom = null;
    drafts = const [];
    scheduled = const [];
    priorities.clear();
    burning.clear();
    people = null;
    found = null;
    saved = null;
    rights = _everything;
    directory = null;
    joinable = null;
    teamAbout.clear();
    groups = null;
    invitable.clear();
    devices = null;
    away.clear();
    begun.clear();
    recent.clear();
    unfolded.clear();
    _stopTimers();
    members.clear();
    about.clear();
    versions.clear();
    notLoaded.clear();
    pinned.clear();
    files.clear();
    inThread.clear();
    addable.clear();
    for (final kept in [channels, threads, avatars, teamIcons, customEmoji]) {
      kept.clear();
    }
    _images.clear();
    olderReplies.clear();
    _imagesAsked.clear();
    _avatarsAsked.clear();
    noImage.clear();
    _keepFiles();
    _attached.clear();
    downloads.clear();
    _held.clear();
  }

  /// What arrived while a screen was sliding, for when it has stopped.
  final _held = <CoreEvent>[];
  int _holds = 0;

  /// Keeps every screen as it is until [release], so nothing moves or is drawn
  /// again while one slides over another.
  void hold() => _holds++;

  void release() {
    if (--_holds > 0 || _held.isEmpty) return;
    final held = [..._held];
    _held.clear();
    held.forEach(_apply);
    notifyListeners();
  }

  void _take(CoreEvent event) {
    // Signing out does not wait: the screens it closes have nothing to show.
    if (_holds > 0 && event is! CoreEvent_SignedOut) {
      _held.add(event);
      return;
    }
    if (_waitsForNames(event)) return;
    if (event case CoreEvent_Typing(:final channelId, :final rootId)) {
      return _sayTyping(channelId, rootId, () => _apply(event));
    }
    _apply(event);
    event is CoreEvent_Home || event is CoreEvent_Activity
        ? super.notifyListeners()
        : notifyListeners();
  }

  /// Counts the changes to anything but the lists of channels and activity.
  /// Those change with every message in any channel, and most screens show
  /// nothing of them.
  int changes = 0;

  @override
  void notifyListeners() {
    changes++;
    super.notifyListeners();
  }

  /// Lists that came before the names of those who wrote in them. They wait a
  /// moment, so that no name comes in after its message.
  final _nameless = <Type, Timer>{};

  bool _waitsForNames(CoreEvent event) {
    final authors = switch (event) {
      CoreEvent_Found(:final rows, :final files) =>
        rows.map((row) => row.author).followedBy(files.map((file) => file.author)),
      CoreEvent_Saved(:final rows) ||
      CoreEvent_Pinned(:final rows) => rows.map((row) => row.author),
      CoreEvent_Files(:final rows) => rows.map((file) => file.author),
      _ => null,
    };
    if (authors == null) return false;
    final list = event.runtimeType;
    _nameless.remove(list)?.cancel();
    if (authors.every((author) => author.isNotEmpty)) return false;
    _nameless[list] = Timer(const Duration(milliseconds: 400), () {
      _nameless.remove(list);
      // Not into a screen that slides: `openList` waits as long as this does.
      if (_holds > 0) return _held.add(event);
      _apply(event);
      notifyListeners();
    });
    return true;
  }

  void _apply(CoreEvent event) {
    switch (event) {
      case CoreEvent_Notice(:final notice):
        if (accounts.current case final account?) notices.add((account, notice));
      case CoreEvent_SignedOut():
        if (event.expired) leaving.add(null);
        _forget();
        _leaving = false;
        if (event.expired) accounts.current?.expired = true;
        // The server ended the session before it said that it is done.
        if (accounts.current case final gone? when event.expired && gone.key == _deactivating) {
          _deactivating = null;
          unawaited(leave(gone));
        }
        unawaited(_openNext());
        unawaited(accounts.save());
      case CoreEvent_Connection():
        if (event.online && !online) {
          // What failed while it was gone may load now.
          _imagesAsked.removeAll(noImage);
          noImage.clear();
        }
        online = event.online;
        loaded = event.loaded;
        needsMfa = event.needsMfa;
        needsSecret = event.needsSecret;
      case CoreEvent_Me():
        me = event.me;
        rights = event.rights;
        if (accounts.current case final open?
            when event.me.site.isNotEmpty && open.site != event.me.site) {
          open.site = event.me.site;
          unawaited(accounts.save());
        }
        // Kept for the next start, when the server may be out of reach.
        if ((accounts.current, event.me.rules) case (final open?, final rules?)
            when open.rules != rules) {
          open.rules = rules;
          unawaited(accounts.save());
        }
      case CoreEvent_Home():
        teams = event.teams;
        // Some servers only let people of one team write to each other.
        if (teamId != event.teamId) people = null;
        teamId = event.teamId;
        final before = {
          for (final row in messages.followedBy(sections.expand((section) => section.channels)))
            row.id: row,
        };
        for (final section in event.sections) {
          section.channels.setAll(0, _keptRows(section.channels, before));
        }
        sections = event.sections;
        messages = _keptRows(event.messages, before);
      case CoreEvent_Channel():
        if (!_change(channels, event.id, event.posts)) return;
        event.atEnd ? away.remove(event.id) : away.add(event.id);
        event.atStart ? begun.add(event.id) : begun.remove(event.id);
        notLoaded.remove(event.id);
      case CoreEvent_NotLoaded():
        notLoaded.add(event.channelId);
      case CoreEvent_NotShown():
        notShown.add(event.channelId);
      case CoreEvent_Found():
        found = event;
      case CoreEvent_Saved():
        saved = event.rows;
      case CoreEvent_About():
        about[event.channelId] = event.about;
      case CoreEvent_Versions():
        versions[event.postId] = event.rows;
      case CoreEvent_Pinned():
        pinned[event.channelId] = event.rows;
      case CoreEvent_Devices():
        devices = event.rows;
      case CoreEvent_PasswordChanged():
        passwordChanged.add(null);
      case CoreEvent_Deactivated():
        _deactivating = null;
        unawaited(signOut());
      case CoreEvent_MfaKey():
        mfaKey = event;
      case CoreEvent_MfaChanged():
        mfaChanged.add(event.on_);
      case CoreEvent_Tokens():
        tokens = event.rows;
        if (event.created case final created?) tokenCreated.add(created);
      case CoreEvent_Apps():
        apps = event.rows;
      case CoreEvent_Integrations():
        integrations = event;
        _changes.remove(event.number)?.complete(event);
      case CoreEvent_IntegrationNotChanged():
        _changes.remove(event.number)?.complete(null);
      case CoreEvent_ActionDone():
        acting.remove((event.postId, event.actionId));
      case CoreEvent_Form():
        form = event.form;
      case CoreEvent_FormAnswered():
        if (event.number != form?.number) return;
        event.done ? form = null : formProblems.add(event.problems);
      case CoreEvent_FormChoices():
        _choices.add(event);
      case CoreEvent_Commands() || CoreEvent_CommandRan():
        commands.add(event);
      case CoreEvent_Suggestions():
        suggestions.add(event);
      case CoreEvent_Gifs():
        gifs.add(event);
      case CoreEvent_Linked():
        linked.add(event);
      case CoreEvent_InThread():
        inThread[event.postId] = event.rootId;
      case CoreEvent_Files():
        files[event.channelId] = event.rows;
      case CoreEvent_Thread():
        if (!_change(threads, event.rootId, event.posts)) return;
        if (event.older) {
          olderReplies[event.rootId] = event.olderFailed;
        } else {
          olderReplies.remove(event.rootId);
        }
      case CoreEvent_Activity():
        activity = event.rows;
        unreadMentions = event.mentions;
        unreadThreads = event.threads;
        olderThreads = event.older;
        olderThreadsFailed = event.olderFailed;
        mentionsFrom = event.mentionsFrom;
        olderMentionsFailed = event.mentionsFailed;
        allFrom = event.allFrom;
      case CoreEvent_Drafts():
        _takeDrafts(event.rows);
        _saveLate();
      case CoreEvent_Scheduled():
        scheduled = event.rows;
      case CoreEvent_NotScheduled():
        failures.add(event.message);
        _notScheduled.add(null);
      case CoreEvent_People():
        people = event.rows;
      case CoreEvent_Directory():
        directory = event.rows;
      case CoreEvent_Members():
        members[event.channelId] = event.rows;
      case CoreEvent_Groups():
        groups = event.rows;
      case CoreEvent_JoinableTeams():
        joinable = event.rows;
      case CoreEvent_TeamAbout():
        teamAbout[event.about.id] = event.about;
      case CoreEvent_TeamJoined():
        teamJoined.add(event.teamId);
      case CoreEvent_Invitable():
        invitable[event.teamId] = event;
      case CoreEvent_Invited():
        invited.add(event);
      case CoreEvent_Addable():
        addable[event.channelId] = event.rows;
      case CoreEvent_Typing():
        _takeTyping(event);
      case CoreEvent_Opened():
        opened.add(event.channel);
        grouped.add(event);
      case CoreEvent_NotDeactivated():
        _deactivating = null;
      case CoreEvent_Failed():
        failures.add(event.message);
      case CoreEvent_Avatar():
        if (event.bytes.isEmpty) {
          avatars.remove(event.userId);
        } else {
          avatars[event.userId] = event.bytes;
        }
      case CoreEvent_TeamIcon(:final teamId, :final bytes):
        if (bytes.isEmpty) {
          teamIcons.remove(teamId);
        } else {
          teamIcons[teamId] = bytes;
        }
      case CoreEvent_DateFound():
        datesFound.add(event);
      case CoreEvent_PublicLink():
        publicLinks.add(event);
      case CoreEvent_CommonTeams():
        commonTeams.add(event);
      case CoreEvent_Details():
        details.add(event);
      case CoreEvent_OwnDetails():
        ownDetails.add(event);
      case CoreEvent_Moved():
        messagesMoved.add(event);
      case CoreEvent_Terms():
        terms = event.id.isEmpty ? null : event;
      case CoreEvent_Chosen():
        // Who shows them asks again.
        break;
      case CoreEvent_OwnEmoji(:final names):
        final there = names.toSet();
        customEmoji.removeWhere((name, _) => !there.contains(name));
      case CoreEvent_CustomEmoji():
        customEmoji[event.name] = event.bytes;
      case CoreEvent_Image(:final fileId, bytes: null):
        noImage.add(fileId);
      case CoreEvent_Image(:final fileId, :final bytes?) when fileId.contains('://'):
        unawaited(_takeFromWeb(fileId, bytes));
      case CoreEvent_Image(:final fileId, :final bytes?):
        _keepImage(fileId, bytes);
      case CoreEvent_Upload():
        for (final file in _attached.values.expand((files) => files)) {
          if (file.id == event.id) file.state = event.state;
        }
        if (event.state is Transfer_Done) _keepUploaded(event.id);
      case CoreEvent_Download():
        downloads[event.fileId] = event.state;
    }
  }

  /// [rows] with the channels that are as they were still the same objects, so
  /// they need not be drawn again.
  List<ChannelRow> _keptRows(List<ChannelRow> rows, Map<String, ChannelRow> before) => [
    for (final row in rows)
      if (before[row.id] case final kept? when kept == row) kept else row,
  ];

  /// The number of the last list that came of each channel's and each thread's
  /// messages.
  final _lists = <String, int>{};

  /// Brings the messages of a channel or a thread up to date. A message that did
  /// not change stays the same object, so its row need not be drawn again.
  /// False when it is about a list that is not here: the conversation was closed
  /// meanwhile, and Rust sends all of them when it opens again.
  bool _change(Map<String, List<PostRow>> lists, String id, PostChanges changes) {
    final before = lists[id] ?? const [];
    if (changes.base != 0 && (!lists.containsKey(id) || _lists[id] != changes.base)) return false;
    var next = 0;
    lists[id] = [for (final at in changes.from) at < 0 ? changes.rows[next++] : before[at]];
    _lists[id] = changes.number;
    return true;
  }

  /// Those that go to make room are loaded again when they are looked at.
  void _keepImage(String id, Uint8List bytes) => _imagesAsked.removeAll(_images.add(id, bytes));

  /// Keeps a picture from the web, unless opening it would take too much of the
  /// phone's memory. The server checks the pictures people upload.
  Future<void> _takeFromWeb(String url, Uint8List bytes) async {
    final fits = await fitsInMemory(bytes);
    if (_disposed) return;
    if (fits) {
      _keepImage(url, bytes);
    } else {
      noImage.add(url);
    }
    notifyListeners();
  }

  /// Whether a picture has at most 24 million pixels, the desktop app's limit.
  /// Reads only its header: a small file can say it is of any size.
  static Future<bool> fitsInMemory(Uint8List bytes) async {
    if (!sizeInHeader(bytes)) return false;
    try {
      final picture = await ImageDescriptor.encoded(await ImmutableBuffer.fromUint8List(bytes));
      final pixels = picture.width * picture.height;
      picture.dispose();
      return pixels <= 24_000_000;
    } on Exception {
      return false;
    }
  }

  /// Presses a button on a message's card, or picks [value] from a menu there.
  void runAction(String postId, String actionId, [String? value]) {
    acting.add((postId, actionId));
    notifyListeners();
    rust.runAction(postId: postId, actionId: actionId, value: value);
  }

  final _choices = StreamController<CoreEvent_FormChoices>.broadcast();

  /// What an integration offers for what was typed in a field of a form.
  Future<List<rust.Choice>> lookUp(
    int number,
    String name,
    String typed,
    List<rust.Filled> filled,
  ) {
    bool answers(CoreEvent_FormChoices found) =>
        (found.number, found.name, found.typed) == (number, name, typed);
    final found = _choices.stream
        .firstWhere(answers)
        .then((found) => found.choices)
        .timeout(const Duration(seconds: 20), onTimeout: () => const []);
    rust.lookUp(number: number, name: name, typed: typed, filled: filled);
    return found;
  }

  /// The user closed the form. Its integration may want to know.
  void closeForm(int number) {
    if (form?.number != number) return;
    form = null;
    rust.closeForm(number: number);
  }

  /// Draws again after [change] only when an open conversation says something
  /// else about who types in it.
  void _sayTyping(String channelId, String rootId, VoidCallback change) {
    final before = typingIn(channelId, rootId);
    change();
    final open = places.value.contains((channel: channelId, root: rootId));
    if (open && typingIn(channelId, rootId) != before) notifyListeners();
  }

  void _takeTyping(CoreEvent_Typing event) {
    final here = _typing[(event.channelId, event.rootId)] ??= {};
    here.remove(event.userId)?.$2.cancel();
    if (!event.typing) return;
    final over = Timer(
      const Duration(seconds: 5),
      () => _sayTyping(event.channelId, event.rootId, () => here.remove(event.userId)),
    );
    here[event.userId] = (event.name, over);
  }

  void _stopTimers() {
    for (final wait in _nameless.values) {
      wait.cancel();
    }
    _nameless.clear();
    for (final (_, over) in _typing.values.expand((here) => here.values)) {
      over.cancel();
    }
    _typing.clear();
  }

  /// Who is typing in a channel, or in the thread [rootId] there, in a few
  /// words. Null when nobody is.
  String? typingIn(String channelId, String rootId) {
    final names = [...?_typing[(channelId, rootId)]?.values.map((typing) => typing.$1)];
    return switch (names) {
      [] => null,
      [final one] => '$one is typing…',
      [final one, final two] => '$one and $two are typing…',
      _ => '${names.length} people are typing…',
    };
  }

  /// Waits until [ready], but no longer than [limit].
  Future<void> until(bool Function() ready, Duration limit) async {
    final done = Completer<void>();
    void check() {
      if (!done.isCompleted && ready()) done.complete();
    }

    addListener(check);
    check();
    final timer = Timer(limit, () {
      if (!done.isCompleted) done.complete();
    });
    await done.future;
    timer.cancel();
    if (!_disposed) removeListener(check);
  }

  /// The same for what the server may refuse. Whether anything failed before it
  /// was [ready].
  Future<bool> refused(bool Function() ready, Duration limit) async {
    var failed = false;
    final hearing = failures.stream.listen((_) {
      failed = true;
      look();
    });
    await until(() => failed || ready(), limit);
    unawaited(hearing.cancel());
    return failed && !ready();
  }

  /// Waits until [done], or until the server refuses what was sent to it, and
  /// says so when it does not answer. False when it did not happen.
  Future<bool> answered(bool Function() done, Duration patience) async {
    final before = workspace;
    final failed = await refused(done, patience);
    if (done()) return true;
    if (!failed && workspace == before && !_disposed) {
      failures.add('The server did not answer. Try again.');
    }
    return false;
  }

  /// Has [until] check again.
  void look() => notifyListeners();

  bool _disposed = false;

  /// A channel as it stands now, or [row] when it is no longer listed.
  ChannelRow latest(ChannelRow row) => messages
      .followedBy(sections.expand((section) => section.channels))
      .firstWhere((other) => other.id == row.id, orElse: () => row);

  /// An attached image, or null until it has loaded. The first call asks for
  /// it.
  Uint8List? image(ImageTile image) {
    if (_imagesAsked.add(image.fileId)) {
      rust.loadImage(fileId: image.fileId, animated: image.animated);
    }
    return _images[image.fileId];
  }

  /// Someone's picture, or null until it has loaded. The first call asks for
  /// it, so that a long list of people only loads those it shows.
  Uint8List? avatar(String userId) {
    final picture = avatars[userId];
    if (picture == null && userId.isNotEmpty && _avatarsAsked.add(userId)) {
      rust.needAvatar(userId: userId);
    }
    return picture;
  }

  final _avatarsAsked = <String>{};

  /// The picture of an integration, or null without one and until it has
  /// loaded. The first call asks for it.
  Uint8List? icon(Webhook webhook) {
    final url = webhook.icon;
    if (url == null) return null;
    if (_imagesAsked.add(url)) rust.loadIcon(url: url);
    return _images[url];
  }

  /// Asks again for a picture that could not be loaded.
  void loadAgain(ImageTile image) {
    noImage.remove(image.fileId);
    _imagesAsked.remove(image.fileId);
    notifyListeners();
  }

  /// What is attached to the message being written in a channel, or to the
  /// thread [rootId] starts there.
  List<Attachment> attached(String channelId, String rootId) {
    final here = (channelId, rootId);
    if (_attached[here] case final files?) return files;
    final kept = draft(channelId, rootId)?.files ?? const [];
    if (kept.isEmpty) return const [];
    return _attached[here] = [
      for (final DraftFile(:id, :name, :image) in kept)
        Attachment(id: 'draft-$id', path: '', name: name, image: image)..state = .done(result: id),
    ];
  }

  /// What was written in a channel or a thread and not sent.
  DraftRow? draft(String channelId, String rootId) =>
      drafts.where((row) => row.channel.id == channelId && row.rootId == rootId).firstOrNull;

  /// Keeps what is written in a channel or a thread, with what is attached.
  /// Without a [text] that stays as it is.
  void saveDraft(String channelId, String rootId, String? text) {
    final files = [
      for (final file in _attached[(channelId, rootId)] ?? const <Attachment>[])
        if (file.state case Transfer_Done(:final result)) result,
    ];
    final kept = draft(channelId, rootId);
    final now = text ?? kept?.text ?? '';
    if (now == (kept?.text ?? '') && listEquals(files, _fileIds(kept))) return;
    rust.saveDraft(
      account: account,
      channelId: channelId,
      rootId: rootId,
      text: now,
      fileIds: files,
    );
  }

  List<String> _fileIds(DraftRow? draft) => [...?draft?.files.map((file) => file.id)];

  /// Takes the drafts as they are now. One changed on another device brings its
  /// files, unless it is on screen and the user has changed them there.
  void _takeDrafts(List<DraftRow> rows) {
    final before = {
      for (final (channelId, rootId) in _attached.keys)
        (channelId, rootId): _fileIds(draft(channelId, rootId)),
    };
    drafts = rows;
    _attached.removeWhere((place, files) {
      if (!files.every((file) => file.state is Transfer_Done)) return false;
      if (!places.value.contains((channel: place.$1, root: place.$2))) return true;
      final ids = [
        for (final file in files)
          if (file.state case Transfer_Done(:final result)) result,
      ];
      return listEquals(ids, before[place]) &&
          !listEquals(ids, _fileIds(draft(place.$1, place.$2)));
    });
    final names = {
      for (final row in rows)
        for (final file in row.files) file.id: file,
    };
    for (final file in _attached.values.expand((files) => files)) {
      if (names[file.id.replaceFirst('draft-', '')] case final known?) {
        file
          ..name = known.name
          ..image = known.image;
      }
    }
  }

  /// Keeps a file that got to the server after its conversation was left.
  void _keepUploaded(String id) {
    for (final MapEntry(key: (channelId, rootId), value: files) in [..._attached.entries]) {
      if (!files.any((file) => file.id == id)) continue;
      if (places.value.contains((channel: channelId, root: rootId))) continue;
      saveDraft(channelId, rootId, null);
    }
  }

  final _attached = <(String, String), List<Attachment>>{};

  /// The key of the account they are for. When another one opens, its key is the
  /// open one's before these are dropped.
  String _attachedOn = '';

  int _uploads = 0;

  /// The upload each channel had last.
  final _lastUpload = <String, Future<void>>{};

  void attach(String channelId, String rootId, {required String path, required String name}) {
    final file = Attachment(id: 'upload-${_uploads++}', path: path, name: name);
    // With the files the draft has already.
    attached(channelId, rootId);
    (_attached[(channelId, rootId)] ??= []).add(file);
    notifyListeners();
    unawaited(upload(channelId, file));
  }

  /// Sends a file to the server, also one that did not get there before. A
  /// channel's go one at a time: servers show a message's files in the order
  /// they came, which should be the order they were picked in.
  Future<void> upload(String channelId, Attachment file) {
    file.state = const .moving(progress: 0);
    notifyListeners();
    final last = _lastUpload[channelId] ?? .value();
    return _lastUpload[channelId] = last.then((_) => _upload(channelId, file));
  }

  Future<void> _upload(String channelId, Attachment file) async {
    bool wanted() => _attached.values.any((files) => files.contains(file));
    // A server shows an iPhone's own photo format as a plain file.
    final (width, height) = file.isPicture && !file.name.toLowerCase().endsWith('.heic')
        ? await _shape(file.path)
        : (0, 0);
    // Nothing can be sent before the account has loaded.
    await until(() => loaded || !wanted(), const Duration(minutes: 10));
    // Taken off meanwhile, or another account is open.
    if (!wanted()) return;
    final read = await rust.upload(
      account: account,
      id: file.id,
      channelId: channelId,
      path: file.path,
      name: file.name,
      width: width,
      height: height,
    );
    if (read) {
      return until(() => file.state is! Transfer_Moving || !wanted(), const Duration(minutes: 10));
    }
    file.state = const .failed(reason: 'Your phone could not read this file.');
    notifyListeners();
  }

  /// How wide and high a picture is, the way it is held. The message shows it
  /// in that shape before the server says so.
  static Future<(int, int)> _shape(String path) async {
    try {
      final picture = await ImageDescriptor.encoded(await ImmutableBuffer.fromFilePath(path));
      final shape = (picture.width, picture.height);
      picture.dispose();
      return shape;
    } on Exception {
      return (0, 0);
    }
  }

  /// Gives a file another name. The server names a file as it comes, so it
  /// goes there again.
  void rename(String channelId, String rootId, Attachment file, String name) {
    final files = _attached[(channelId, rootId)];
    final at = files?.indexOf(file) ?? -1;
    if (at < 0) return;
    if (file.state is Transfer_Moving) rust.cancelUpload(id: file.id);
    final renamed = Attachment(id: 'upload-${_uploads++}', path: file.path, name: name);
    files![at] = renamed;
    notifyListeners();
    unawaited(upload(channelId, renamed));
  }

  /// Takes a file off the message.
  void detach(String channelId, String rootId, Attachment file) {
    _attached[(channelId, rootId)]?.remove(file);
    if (file.state is Transfer_Moving) rust.cancelUpload(id: file.id);
    notifyListeners();
  }

  /// Takes the files off a message that is being sent, and gives their ids.
  List<String> takeAttached(String channelId, String rootId) {
    final here = (channelId, rootId);
    final files = attached(channelId, rootId);
    // Empty rather than gone: the draft still has them for a moment.
    _attached[here] = [];
    return [
      for (final file in files)
        if (file.state case Transfer_Done(:final result)) result,
    ];
  }

  /// What the server sends later in a channel, or in the thread [rootId]
  /// starts there.
  List<ScheduledRow> scheduledIn(String channelId, String rootId) => [
    for (final row in scheduled)
      if (row.channelId == channelId && row.rootId == rootId) row,
  ];

  /// Has the server send a message at each of [times], the first with what is
  /// attached: files go with one message only. False when it did not take that one: then the draft and the files
  /// stay.
  Future<bool> schedule(String channelId, String rootId, String text, List<DateTime> times) async {
    final here = workspace;
    final before = {for (final row in scheduled) row.id};
    // More can be written and attached meanwhile, and that stays.
    final draftBefore = draft(channelId, rootId)?.text ?? '';
    final files = [
      for (final file in attached(channelId, rootId))
        if (file.state case Transfer_Done(:final result)) result,
    ];
    var refused = false;
    final refusals = _notScheduled.stream.listen((_) {
      refused = true;
      look();
    });
    final ats = [for (final at in times) at.millisecondsSinceEpoch];
    for (final (index, at) in ats.indexed) {
      rust.scheduleMessage(
        account: account,
        channelId: channelId,
        rootId: rootId,
        message: text,
        fileIds: index == 0 ? files : const [],
        at: at,
        priority: rootId.isEmpty ? priorities[channelId] : null,
      );
    }
    Iterable<int> added() => scheduledIn(
      channelId,
      rootId,
    ).where((row) => !before.contains(row.id)).map((row) => row.at);
    bool taken() => added().contains(ats.first);
    await until(
      () => refused || workspace != here || added().length >= ats.length,
      const Duration(seconds: 40),
    );
    unawaited(refusals.cancel());
    if (_disposed || workspace != here || !taken()) return false;
    final rest = _attached[(channelId, rootId)] = [
      ...attached(channelId, rootId).where(
        (file) => switch (file.state) {
          Transfer_Done(:final result) => !files.contains(result),
          _ => true,
        },
      ),
    ];
    if (rootId.isEmpty) priorities.remove(channelId);
    // Also what was kept when the user left meanwhile.
    final kept = draft(channelId, rootId)?.text ?? '';
    rust.saveDraft(
      account: account,
      channelId: channelId,
      rootId: rootId,
      text: kept == draftBefore || kept.trim() == text.trim() ? '' : kept,
      fileIds: [
        for (final file in rest)
          if (file.state case Transfer_Done(:final result)) result,
      ],
    );
    notifyListeners();
    return true;
  }

  /// Whether files may leave the app, to another one or to the phone.
  bool get sharesFiles => switch (accounts.current?.rules) {
    PhoneRules(:final downloads, :final viewOnly) => downloads && !viewOnly,
    null => true,
  };

  /// Whether the server makes links to files that work for anyone.
  bool get linksFiles =>
      (me?.hasPublicLinks ?? false) && !(accounts.current?.rules?.viewOnly ?? false);

  /// Where files the user opened are, by file id.
  final downloads = <String, Transfer>{};

  /// The files are gone from the phone, so the next tap fetches them again.
  void forgetDownloads() => downloads.removeWhere((_, state) => state is Transfer_Done);

  /// Who asked for each last.
  final _downloadFor = <String, Object>{};

  /// Fetches a file unless the phone has it, and gives its place. Null when it
  /// could not be had, or was asked for again meanwhile: only the last tap
  /// opens it.
  Future<String?> download(String fileId, String name) async {
    final asked = _downloadFor[fileId] = Object();
    if (downloads[fileId] is! Transfer_Done && downloads[fileId] is! Transfer_Moving) {
      downloads[fileId] = const .moving(progress: 0);
      notifyListeners();
      await rust.download(fileId: fileId, name: name);
    }
    await until(() => downloads[fileId] is! Transfer_Moving, const Duration(hours: 1));
    if (_downloadFor[fileId] != asked) return null;
    switch (downloads[fileId]) {
      case Transfer_Done(:final result):
        return result;
      case Transfer_Failed(:final reason):
        if (!_disposed) failures.add(reason);
      case _:
        break;
    }
    return null;
  }

  @override
  void dispose() {
    _disposed = true;
    _events?.cancel();
    accounts.all.forEach(_unwatch);
    _stopTimers();
    leaving.close();
    opened.close();
    grouped.close();
    teamJoined.close();
    invited.close();
    failures.close();
    _notScheduled.close();
    passwordChanged.close();
    mfaChanged.close();
    tokenCreated.close();
    notShown.close();
    linked.close();
    datesFound.close();
    publicLinks.close();
    commonTeams.close();
    details.close();
    ownDetails.close();
    messagesMoved.close();
    gifs.close();
    commands.close();
    suggestions.close();
    // Not [places]: the conversations close after this and still leave it.
    super.dispose();
  }
}

/// Whether a picture is of a kind that says its size at the start. Phones open
/// others whole to learn it, such as HEIC and AVIF.
bool sizeInHeader(Uint8List bytes) => switch (bytes) {
  [0x89, 0x50, 0x4e, 0x47, ...] => true, // PNG
  [0xff, 0xd8, 0xff, ...] => true, // JPEG
  [0x47, 0x49, 0x46, 0x38, ...] => true, // GIF
  [0x52, 0x49, 0x46, 0x46, _, _, _, _, 0x57, 0x45, 0x42, 0x50, ...] => true, // WebP
  [0x42, 0x4d, ...] => true, // BMP
  _ => false,
};

/// A file that goes with the message being written.
class Attachment({
  required final String id,

  /// Where it is on the phone. Empty for one that came with a draft.
  required final String path,
  required var String name,

  /// What to show of one that came with a draft, when it is a picture.
  var ImageTile? image,
}) {
  /// How far its upload is.
  Transfer state = const .moving(progress: 0);

  bool get isPicture => switch (name.split('.').last.toLowerCase()) {
    'jpg' || 'jpeg' || 'png' || 'gif' || 'webp' || 'heic' => true,
    _ => false,
  };
}

/// Hands [MattyCore] to every screen below it. `Core.of(context)` draws a widget
/// again after every change, and `Core.watch` only when what it reads there is
/// another: a message or a picture, of which there are many on a screen, should
/// use that. Those that are not [shown] are drawn again once they are.
class const Core({
  super.key,
  required final MattyCore core,
  final bool shown = true,
  required super.child,
}) extends InheritedWidget {
  static MattyCore of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<Core>()!.core;

  /// What [read] finds in the core now, and draws again when it finds something
  /// else. [key] tells it from what else the widget watches.
  static T watch<T>(BuildContext context, Object key, T Function(MattyCore core) read) {
    final watched = _Watched(key, read);
    final core = context.dependOnInheritedWidgetOfExactType<Core>(aspect: watched)!.core;
    return watched.value = read(core);
  }

  /// The same, for code that runs once and need not hear of changes.
  static MattyCore read(BuildContext context) =>
      context.getInheritedWidgetOfExactType<Core>()!.core;

  @override
  bool updateShouldNotify(Core oldWidget) => core != oldWidget.core || shown && !oldWidget.shown;

  @override
  InheritedElement createElement() => _CoreElement(this);
}

/// One thing a widget watches, and what it was when it was drawn.
class _Watched<T>(final Object key, final T Function(MattyCore core) _read) {
  late T value;

  bool isOther(MattyCore core) => _read(core) != value;
}

class _CoreElement extends InheritedElement {
  _CoreElement(Core super.widget) {
    if (_core.shown) _core.core.addListener(_changed);
  }

  Core get _core => widget as Core;

  /// Something changed since the last frame.
  bool _isNew = false;

  void _changed() {
    _isNew = true;
    markNeedsBuild();
  }

  @override
  void update(Core newWidget) {
    final old = _core;
    if (old.core != newWidget.core || old.shown != newWidget.shown) {
      if (old.shown) old.core.removeListener(_changed);
      if (newWidget.shown) newWidget.core.addListener(_changed);
    }
    super.update(newWidget);
  }

  @override
  Widget build() {
    if (_isNew) notifyClients(_core);
    return super.build();
  }

  @override
  void notifyClients(Core oldWidget) {
    super.notifyClients(oldWidget);
    _isNew = false;
  }

  static const _everything = Object();

  @override
  void updateDependencies(Element dependent, Object? aspect) {
    final before = getDependencies(dependent);
    if (aspect is! _Watched) {
      setDependencies(dependent, _everything);
    } else if (before is Map<Object, _Watched<Object?>>) {
      before[aspect.key] = aspect;
    } else if (before == null) {
      setDependencies(dependent, <Object, _Watched<Object?>>{aspect.key: aspect});
    }
  }

  @override
  void notifyDependent(Core oldWidget, Element dependent) {
    final watched = getDependencies(dependent);
    if (watched is Map<Object, _Watched<Object?>> &&
        !watched.values.any((one) => one.isOther(_core.core))) {
      return;
    }
    dependent.didChangeDependencies();
  }

  @override
  void unmount() {
    if (_core.shown) _core.core.removeListener(_changed);
    super.unmount();
  }
}

/// For a screen whose text is meant for the account that is open when it opens.
/// Another can open while the screen closes.
mixin ForAccount<T extends StatefulWidget> on State<T> {
  late final MattyCore _for;

  /// That account's key.
  late final String account;

  @override
  void initState() {
    super.initState();
    _for = Core.read(context);
    account = _for.account;
  }

  /// Whether the account is still open. If not, says so and what is [next].
  bool mayGo(String next) => _for.goesTo(account, next);
}

extension ImageTileParts on ImageTile {
  /// It is not one of the server's files.
  bool get isOnWeb => fileId.contains('://');
}
