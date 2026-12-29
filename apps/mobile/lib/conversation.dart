import 'dart:async';
import 'dart:math';

import 'package:flutter/foundation.dart' show defaultTargetPlatform, listEquals;
import 'package:flutter/rendering.dart'
    show
        CustomSemanticsAction,
        RenderProxyBox,
        RenderSliver,
        RenderViewportBase,
        SliverMultiBoxAdaptorParentData;
import 'package:flutter/semantics.dart' show SemanticsService;
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'banner.dart';
import 'bookmarks.dart';
import 'burn.dart';
import 'channels.dart';
import 'commands.dart';
import 'core.dart';
import 'dates.dart';
import 'emoji.dart';
import 'files.dart';
import 'form.dart';
import 'later.dart';
import 'links.dart';
import 'message.dart';
import 'parts.dart';
import 'pasting.dart';
import 'priority.dart';
import 'replies.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/burn.dart' show burnsAfter;
import 'src/rust/api/commands.dart' show isCommand;
import 'src/rust/api/rows.dart';
import 'src/rust/api/suggestions.dart' show Correction, Question, askBeforeSending;
import 'suggestions.dart';
import 'theme.dart';
import 'transitions.dart';
import 'writing.dart';

/// Room under the newest message to say who is typing: a line of small text
/// and 4 under it, at the size the phone shows text in.
double _typingRoom(BuildContext context) {
  final style = TextTheme.of(context).bodySmall!;
  final line = MediaQuery.textScalerOf(context).scale(style.fontSize!) * style.height!;
  return line.ceilToDouble() + 4;
}

/// Opens a channel, or the thread [rootId] starts. Its messages come from the
/// phone in a few milliseconds, so it waits for them: the screen slides in
/// whole and nothing on it moves afterwards. What the phone does not have
/// shows up when it arrives.
///
/// A channel opens at its first unread message, unless all of those fit on the
/// screen. With [showing] it opens at that message, which can take the server a
/// moment. [ready] runs right before it shows, and can still keep it closed.
Future<void> openConversation(
  BuildContext context,
  ChannelRow channel, {
  String rootId = '',
  String showing = '',
  bool replace = false,
  bool replying = false,
  Future<bool> Function()? ready,
}) async {
  final core = Core.read(context);
  if (core.opening) return;
  // From the lists on a tablet it opens beside them.
  final beside = core.pane?.navigator == Navigator.of(context) ? null : core.pane;
  final place = (channel: channel.id, root: rootId);
  if (beside != null && showing.isEmpty && beside.has(place)) {
    _closeOver(context, replace);
    return beside.back();
  }
  core.opening = true;
  // Reading a channel can move the row that was tapped to another section, so
  // what goes on is up to the screen, not the row.
  final from = ModalRoute.of(context);
  if (from != null) context = Navigator.of(context).context;
  final workspace = core.workspace;
  // Another account can open meanwhile, and this channel is not there.
  bool goesOn() => context.mounted && (from?.isActive ?? true) && core.workspace == workspace;
  final isThread = rootId.isNotEmpty;
  if (!isThread) {
    core.recent
      ..remove(channel.id)
      ..insert(0, channel.id);
  }
  final id = isThread ? rootId : channel.id;
  List<PostRow>? posts() => isThread ? core.threads[id] : core.channels[id];
  final open = core.screens.update(id, (screens) => screens + 1, ifAbsent: () => 1);
  try {
    if (open == 1) {
      unawaited(isThread ? rust.openThread(rootId: id) : rust.openChannel(channelId: id));
    } else {
      // The screen that has it open keeps what it shows.
      core.look();
      await WidgetsBinding.instance.endOfFrame;
    }
    // The phone can still lack the unread ones.
    final waits = !isThread && showing.isEmpty && open == 1 && core.latest(channel).unread;
    // What says whether the user may write here: the box to write in is as
    // high as it stays.
    bool known() => isThread || core.about.containsKey(channel.id);
    bool answered() =>
        (waits
                ? posts()?.any((post) => post.firstUnread) ?? false
                : posts() != null && !(isThread && _lacksReplies(posts()))) &&
            known() ||
        core.notLoaded.contains(id);
    await core.until(answered, const Duration(milliseconds: 250));
    if (showing.isNotEmpty && !isThread) {
      bool there() => posts()?.any((post) => post.id == showing) ?? false;
      if (!there()) {
        var gaveUp = false;
        final notShown = core.notShown.stream.listen((id) {
          gaveUp |= id == channel.id;
          core.look();
        });
        rust.showMessage(channelId: channel.id, postId: showing);
        await core.until(
          () => there() || gaveUp || core.inThread.containsKey(showing),
          const Duration(seconds: 5),
        );
        unawaited(notShown.cancel());
      }
      if (!there()) {
        // Its thread is the one place that can still show it.
        _close(core, channel, '');
        core.opening = false;
        if (goesOn() && context.mounted) {
          final rootId = core.inThread[showing] ?? showing;
          await openConversation(context, channel, rootId: rootId, replace: replace);
        }
        return;
      }
    }
    // The pictures on its first screen, so none of them blinks.
    final all = posts() ?? const <PostRow>[];
    final unread = isThread || showing.isNotEmpty ? -1 : all.indexWhere((post) => post.firstUnread);
    final at = all.indexWhere((post) => post.id == showing);
    final first =
        (unread >= 0
                ? all.skip(max(0, min(unread - 2, all.length - 16)))
                : (at < 0 ? all : all.take(at + 8)).toList().reversed)
            .take(16)
            .toList();
    final files = [
      for (final post in first) ...[
        ...post.images,
        ...writtenImages(post.blocks),
        ?switch (post.preview) {
          Preview_Page(:final image) => image,
          Preview_Picture(:final image) => image,
          _ => null,
        },
      ],
    ];
    final icons = [
      for (final post in first)
        if (post.webhook case final webhook? when webhook.icon != null) webhook,
    ];
    // Asks for all of them, not only up to the first that is not here.
    icons.forEach(core.icon);
    files.forEach(core.image);
    bool loaded() =>
        first.every((post) => post.webhook != null || core.avatars.containsKey(post.userId)) &&
        icons.every(
          (webhook) => core.icon(webhook) != null || core.noImage.contains(webhook.icon),
        ) &&
        files.every((file) => core.image(file) != null || core.noImage.contains(file.fileId));
    await core.until(loaded, const Duration(milliseconds: 100));
    if (context.mounted) {
      await Future.wait([
        for (final picture in [
          for (final bytes in {for (final post in first) core.avatars[post.userId]})
            if (bytes != null) MemoryImage(bytes),
          for (final webhook in icons)
            if (core.icon(webhook) case final bytes?) inMessage(bytes),
          for (final file in files)
            if (core.image(file) case final bytes?) inMessage(bytes),
        ])
          precacheImage(picture, context, onError: (_, _) {}),
      ]).timeout(const Duration(milliseconds: 100), onTimeout: () => const []);
    }
  } finally {
    core.opening = false;
  }
  if (!goesOn() || !(await ready?.call() ?? true) || !goesOn() || !context.mounted) {
    return _close(core, channel, rootId);
  }
  Conversation builder(BuildContext _) => Conversation(
    channel: channel,
    rootId: rootId,
    showing: showing,
    replying: replying,
    beside: beside != null,
  );
  if (beside?.navigator != null) {
    _closeOver(context, replace);
    return beside!.show(place, builder);
  }
  final route = BuiltFirstRoute(builder: builder);
  unawaited(replace ? Navigator.pushReplacement(context, route) : Navigator.push(context, route));
}

/// Closes what covers the side where a conversation is about to show, and with
/// [replace] the screen it was picked on.
void _closeOver(BuildContext context, bool replace) {
  final own = Navigator.of(context);
  final root = Navigator.of(context, rootNavigator: true);
  if (replace && own != root) own.pop();
  root.popUntil((route) => route.isFirst);
}

/// Only a thread's first message is on the phone, and there is more to come.
bool _lacksReplies(List<PostRow>? posts) =>
    posts != null && posts.length == 1 && posts.first.replies > 0;

/// Forgets the messages here too, so that it opens next on what it has then.
/// With another screen below that shows the same, they stay.
void _close(MattyCore core, ChannelRow channel, String rootId) {
  final id = rootId.isEmpty ? channel.id : rootId;
  if (core.screens.remove(id) case final screens? when screens > 1) {
    core.screens[id] = screens - 1;
    if (core.away.contains(id)) rust.showNewest(channelId: id);
    return;
  }
  if (rootId.isEmpty) {
    core.channels.remove(channel.id);
    core.notLoaded.remove(channel.id);
    rust.closeChannel(channelId: channel.id);
  } else {
    core.threads.remove(rootId);
    core.notLoaded.remove(rootId);
    rust.closeThread(rootId: rootId);
  }
}

/// Writes someone's name in the conversation [context] is in, if the user can
/// write there.
VoidCallback? mentions(BuildContext context, String username) {
  final open = context.findAncestorStateOfType<_ConversationState>();
  if (open?._composer.currentState == null) return null;
  return () => open!._composer.currentState?.addWord('@$username ');
}

/// A channel's messages, or one thread's when [rootId] names its first
/// message, with the box to write another. [openConversation] opens it.
class const Conversation({
  super.key,
  required final ChannelRow channel,
  final String rootId = '',

  /// The message it opens at, when that is not the newest.
  final String showing = '',

  /// It opens ready to write in.
  final bool replying = false,

  /// It is next to the list it was opened from, with no way back to show.
  final bool beside = false,
}) extends StatefulWidget {
  @override
  State<Conversation> createState() => _ConversationState();
}

class _ConversationState extends State<Conversation> with ForAccount {
  /// The oldest message when older ones were last asked for.
  String? _askedBefore;

  bool get _isThread => widget.rootId.isNotEmpty;

  /// The messages stop short of the newest.
  bool get _away => !_isThread && _core.away.contains(widget.channel.id);

  /// The message the list keeps in its place while more come on both sides of
  /// it. Without one the list keeps to the newest.
  late String? _center = _isThread || widget.showing.isEmpty ? null : widget.showing;

  /// It has not yet gone to the first unread message.
  late bool _seeksUnread = !_isThread && widget.showing.isEmpty && _level == 1;

  /// Whether the newest messages are out of sight, and how many came meanwhile.
  late bool _up = _center != null;
  int _missed = 0;

  /// How far up the screen that message is, from 0 to 1.
  double _anchor = .5;

  /// The first messages came when the screen was already there. They are laid
  /// out for one frame before they show, so none is seen to move.
  bool _placing = false;

  /// The first message is not shown before the replies are here, which would
  /// take it off the screen again. Not for long: nobody says when they fail.
  bool _awaitsReplies = false;
  var _older = GlobalKey();
  var _newer = GlobalKey();
  final _list = GlobalKey();

  /// The message at the bottom of the screen and how far up it is, while the
  /// list is laid out with others than before.
  (String, double)? _kept;

  /// The top of [_kept] stays, not its bottom.
  bool _keepsTop = false;

  /// Keeps the first line of a message that grows in its place. One below where
  /// the list starts grows down by itself.
  bool _onUnfold(Unfolding unfolding) {
    final posts = _posts ?? const <PostRow>[];
    final center = _center == null ? -1 : posts.indexWhere((post) => post.id == _center);
    final at = posts.indexWhere((post) => post.id == unfolding.postId);
    final row = _rows().where((row) => row.id == unfolding.postId).firstOrNull;
    final pixels = _view()?.offset.pixels;
    if (row == null || pixels == null || center >= 0 && at > center) return true;
    _keepsTop = true;
    _kept = (row.id, row.inList + (row.box as _RenderTall).tall - pixels);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _kept = null;
      _keepsTop = false;
    });
    return true;
  }

  String? _askedAfter;
  late String _lit = widget.showing;

  /// The message whose text is being changed, as it was before.
  PostRow? _editing;

  /// What goes with it, less what the user has taken off.
  List<Attachment> _keeps = const [];

  /// The new text is on its way to the server.
  bool _saving = false;

  /// A message is on its way there, to be sent later.
  bool _scheduling = false;

  /// There were messages once. A thread that has none after that was deleted.
  bool _shown = false;

  /// Whether the channel's bookmarks are above its messages. They can arrive
  /// after the screen opened, and then come in only where nothing moves: over
  /// messages that hang from the bottom.
  bool? _hasBookmarks;

  /// What its admins put at its top. It comes in as those do.
  AdminNote? _banner;

  late final MattyCore _core;

  /// The workspace this is in. Another can open while this screen closes.
  late final int _workspace;
  bool get _isOpen => _core.workspace == _workspace;

  /// What was in the box when another account opened.
  String? _left;

  /// Keeps what is in the box for the account this is in. [text] is null when
  /// the user wrote nothing.
  void _keep(String? text) {
    final Conversation(:channel, :rootId) = widget;
    if (_isOpen) {
      _left = text;
      _core.saveDraft(channel.id, rootId, text);
    } else if (text != null && text != _left) {
      _core.keepFor(account, channel.id, rootId, text);
    }
  }

  late final Place _place = (channel: widget.channel.id, root: widget.rootId);
  late final StreamSubscription<String> _failures;
  final _composer = GlobalKey<_ComposerState>();
  late final Commands _commands;
  late final Suggestions _suggestions;

  /// The last page asked for did not come. Scrolling asks for it again.
  bool _pageFailed = false;
  late final StreamSubscription<String> _pageFailures;

  List<PostRow>? _posts;

  /// The newest message at the last look.
  String? _newest;

  /// Whether the line about messages sent later shows. One that is there when
  /// this opens does. One that comes while messages are read would push them
  /// up, so it waits for what moves them anyway: a new one, or the user writing.
  bool? _showsScheduled;

  bool get _hasScheduled => _core.scheduledIn(widget.channel.id, widget.rootId).isNotEmpty;

  void _placeScheduled(List<PostRow> posts) {
    final newest = posts.lastOrNull?.id;
    final still = newest != null && (newest == _newest || _center != null);
    _newest = newest;
    _showsScheduled = _hasScheduled && ((_showsScheduled ?? true) || !still);
  }

  /// How many screens showed this conversation with this one. A link can open
  /// another over it, at an older message.
  late final int _level;
  bool _covered = false;

  /// Takes what there is to show now, but not while a screen above this one
  /// has the channel elsewhere, nor until its newest messages are back.
  void _look() {
    final id = _isThread ? widget.rootId : widget.channel.id;
    final covered = (_core.screens[id] ?? _level) > _level;
    _covered = covered || _covered && _core.away.contains(id);
    // Once another workspace opens there are none, and what is here stays until
    // this closes.
    if (!_covered && _isOpen) {
      _posts = (_isThread ? _core.threads[id] : _core.channels[id]) ?? _posts;
    }
  }

  @override
  void initState() {
    super.initState();
    _core = Core.read(context);
    _workspace = _core.workspace;
    _level = _core.screens[_isThread ? widget.rootId : widget.channel.id] ?? 1;
    _core.places.value = [..._core.places.value, _place];
    _look();
    _seekUnread(_posts ?? const []);
    if (_center != null) WidgetsBinding.instance.addPostFrameCallback((_) => _settle());
    if (_isThread && _lacksReplies(_posts) && _core.online) {
      _awaitsReplies = true;
      _core
          .until(
            () => !_lacksReplies(_core.threads[widget.rootId]) || !_core.online,
            const Duration(seconds: 5),
          )
          .then((_) => mounted ? setState(() => _awaitsReplies = false) : null);
    }
    _commands = Commands(_core, widget.channel, widget.rootId, onTaken: _taken)
      ..addListener(() => setState(() {}));
    _suggestions = Suggestions(_core, widget.channel, widget.rootId);
    // Something asked of the server failed. The new text stays, to try again.
    _failures = _core.failures.stream.listen((_) {
      if (_saving) setState(() => _saving = false);
    });
    _pageFailures = _core.notShown.stream.listen((id) => _pageFailed |= id == widget.channel.id);
  }

  /// Of the channels, only a change to this one matters here.
  void _watch() =>
      Core.watch(context, #changes, (core) => (core.changes, core.latest(widget.channel)));

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _watch();
    final before = _posts;
    _look();
    if (before == null && _posts != null) {
      _seekUnread(_posts!);
      if (_center != null) {
        _placing = true;
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (!mounted) return;
          setState(() => _placing = false);
          _settle();
        });
      }
    } else if (before != null && !identical(before, _posts)) {
      _countMissed(before);
      final late = _posts!.length - _posts!.indexWhere((post) => post.firstUnread);
      // Fewer fit on the screen most likely, and the list goes to the newest.
      if (_seeksUnread && !_up && late <= _posts!.length && late > 8) {
        _seekUnread(_posts!);
        WidgetsBinding.instance.addPostFrameCallback((_) => _settle());
      }
      _keepPlace();
    }
    if (_hasBookmarks == null || _center == null) {
      final about = _isThread ? null : _core.about[widget.channel.id];
      _hasBookmarks = about?.bookmarks.rows.isNotEmpty ?? false;
      _banner = about?.banner;
    }
    final posts = _posts ?? const <PostRow>[];
    _shown |= posts.isNotEmpty;
    _tell(posts);
    _placeScheduled(posts);
    if (_editing case final old?) {
      final now = posts.where((post) => post.id == old.id).firstOrNull;
      if (now == null ||
          _saving && (now.source != old.source || !listEquals(_files(now), _files(old)))) {
        _stopEditing();
      }
    }
  }

  /// Puts the line above the first unread message near the top.
  void _seekUnread(List<PostRow> posts) {
    if (!_seeksUnread) return;
    final at = posts.indexWhere((post) => post.firstUnread);
    if (at < 0) return;
    _seeksUnread = false;
    _center = posts[max(0, at - 1)].id;
    _anchor = .85;
    _up = true;
    _older = GlobalKey();
    _newer = GlobalKey();
  }

  void _countMissed(List<PostRow> before) {
    final newest = before.lastOrNull;
    if (!_up || _away || newest == null) return;
    final at = _posts!.indexWhere((post) => post.id == newest.id);
    if (at >= 0) _missed += _posts!.skip(at + 1).where((post) => !post.mine).length;
  }

  /// When the last message a screen reader need not say was written. Those that
  /// were here when this opened are read from the list.
  int? _heard;
  String? _toSay;
  Timer? _saying;

  /// Has a screen reader say a new message by someone else. Of many at once it
  /// says the last.
  void _tell(List<PostRow> posts) {
    final onScreen = ModalRoute.isCurrentOf(context) ?? true;
    if (!_isThread && _core.away.contains(widget.channel.id)) return;
    if (_posts == null) return;
    final post = posts.where((post) => !post.mine).lastOrNull;
    final heard = _heard;
    if (heard == null) _heard = posts.lastOrNull?.createdAt ?? 0;
    if (heard == null || post == null || post.createdAt <= heard) return;
    _heard = post.createdAt;
    if (!onScreen || !MediaQuery.supportsAnnounceOf(context)) return;
    _toSay = '${post.author}: ${post.source.isEmpty ? 'New message' : post.source}';
    if (_saying?.isActive ?? false) return;
    final view = View.of(context);
    final direction = Directionality.of(context);
    _saying = Timer(
      const Duration(seconds: 1),
      () => SemanticsService.sendAnnouncement(view, _toSay!, direction),
    );
  }

  /// The ids of the files that go with [post].
  static List<String> _files(PostRow post) => [
    for (final image in post.images) image.fileId,
    for (final file in post.files) file.id,
  ];

  void _edit(PostRow post) => setState(() {
    _stopEditing();
    _editing = post;
    _keeps = [
      for (final image in post.images)
        Attachment(id: image.fileId, path: '', name: image.name, image: image)
          ..state = .done(result: image.fileId),
      for (final file in post.files)
        Attachment(id: file.id, path: '', name: file.name)..state = .done(result: file.id),
    ];
  });

  /// Another box takes the place of the one there is.
  void _stopEditing() {
    _suggestions.close();
    _editing = null;
    _saving = false;
  }

  /// The new text stays in the box until the server has it.
  bool _saveEdit(String text) {
    if (!mayGo('Edit it again.')) return false;
    final post = _editing!;
    final kept = {for (final file in _keeps) file.id};
    final removed = [..._files(post).where((id) => !kept.contains(id))];
    if (text.trim() == post.source.trim() && removed.isEmpty) {
      setState(_stopEditing);
      return false;
    }
    final sent = rust.editMessage(
      account: account,
      postId: post.id,
      message: text,
      removed: removed,
    );
    if (sent) setState(() => _saving = true);
    return false;
  }

  /// The server ran the command in the box.
  void _taken(String line, String goto) {
    if (!_isOpen) return;
    if (_composer.currentState?.clear(line) ?? false) {
      _core.saveDraft(widget.channel.id, widget.rootId, '');
    }
    unawaited(_toNewest());
    if (goto.isNotEmpty && (ModalRoute.isCurrentOf(context) ?? false)) {
      unawaited(followLink(context, goto, disguise: null));
    }
  }

  /// Sends a message, unless there is something to ask first.
  bool _post(String message) {
    final questions = _questions(message);
    if (questions.isEmpty) return _send(message);
    unawaited(_ask(questions, message));
    return false;
  }

  List<Question> _questions(String text, {bool later = false}) => askBeforeSending(
    channelId: widget.channel.id,
    rootId: widget.rootId,
    text: text,
    priority: _isThread ? null : _core.priorities[widget.channel.id],
    files: _core.attached(widget.channel.id, widget.rootId).length,
    later: later,
  );

  /// The message to send once every question is answered, which an answer can
  /// change. Null when it is not to go.
  Future<String?> _agreed(List<Question> questions, String message) async {
    var settled = message;
    for (final question in questions) {
      final answer = await showAdaptiveDialog<String>(
        context: context,
        builder: (context) => AlertDialog.adaptive(
          scrollable: true,
          title: Text(question.title),
          content: Text(question.text),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: Text(question.send == null ? 'OK' : 'Cancel'),
            ),
            if (question.send case final send?)
              TextButton(onPressed: () => Navigator.pop(context, settled), child: Text(send)),
            if (question.instead case Correction(:final action, :final text))
              TextButton(onPressed: () => Navigator.pop(context, text), child: Text(action)),
          ],
        ),
      );
      if (answer == null || !mounted) return null;
      settled = answer;
    }
    return settled;
  }

  Future<void> _ask(List<Question> questions, String message) async {
    final settled = await _agreed(questions, message);
    if (settled == null || !mayGo('Send it again.') || !mounted) return;
    if (_send(settled)) _composer.currentState?._text.clear();
  }

  bool _send(String message) {
    final burn = !_isThread && _core.burning.contains(widget.channel.id);
    // The server stopped doing it since it was chosen.
    if (burn && burnsAfter(channelId: widget.channel.id) == null) {
      _core.failures.add('This server no longer has burn-on-read. Turn it off to send this.');
      return false;
    }
    final sent = rust.sendMessage(
      account: account,
      channelId: widget.channel.id,
      rootId: widget.rootId,
      message: message,
      fileIds: _core.takeAttached(widget.channel.id, widget.rootId),
      priority: _isThread ? null : _core.priorities[widget.channel.id],
      burn: burn,
    );
    // The session ended just now.
    if (!sent) return false;
    if (!_isThread) {
      _core.prioritize(widget.channel.id, null);
      _core.burn(widget.channel.id, false);
    }
    _core.saveDraft(widget.channel.id, widget.rootId, '');
    unawaited(_toNewest());
    return true;
  }

  Future<void> _sendLater(String text) async {
    // As on the desktop, only what goes to the channel itself can repeat, and
    // then without its files.
    final times = _isThread || text.trim().isEmpty
        ? switch (await pickSendTime(context)) {
            final at? => [at],
            null => null,
          }
        : await pickSendTimes(context);
    if (times == null || !mayGo('Send it again.') || !mounted) return;
    final settled = await _agreed(_questions(text, later: true), text);
    if (settled == null || !mayGo('Send it again.') || !mounted) return;
    // What was wrong the last time.
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
    setState(() => _scheduling = true);
    final taken = await _core.schedule(widget.channel.id, widget.rootId, settled, times);
    if (!mounted) return;
    if (taken) _composer.currentState?.clear(text.trim());
    setState(() {
      _scheduling = false;
      if (taken) _showsScheduled = true;
    });
  }

  void _typed(String? text) {
    if (text != null && _showsScheduled == false && _hasScheduled) {
      setState(() => _showsScheduled = true);
    }
    _commands.typed(text);
  }

  Future<void> _delete(PostRow post) async {
    final sure = await confirm(
      context,
      title: 'Delete message?',
      text: switch (post) {
        PostRow(failed: _?) || PostRow(sending: true) => 'It was not sent.',
        PostRow(:final replies) when replies > 0 => 'Its replies are deleted too, for everyone.',
        _ => 'It is deleted for everyone.',
      },
      action: 'Delete',
    );
    if (!sure) return;
    await rust.deleteMessage(postId: post.id);
    // The whole thread goes with its first message.
    if (mounted && post.id == widget.rootId) Navigator.pop(context);
  }

  @override
  void dispose() {
    _failures.cancel();
    _pageFailures.cancel();
    _saying?.cancel();
    _commands.dispose();
    _suggestions.dispose();
    _core.places.value = [..._core.places.value]..remove(_place);
    _close(_core, widget.channel, widget.rootId);
    super.dispose();
  }

  RenderViewportBase? _view() {
    RenderViewportBase? found;
    void visit(RenderObject child) =>
        child is RenderViewportBase ? found ??= child : child.visitChildren(visit);
    _list.currentContext?.findRenderObject()?.visitChildren(visit);
    return found;
  }

  /// Keeps what the user reads where it is, now that there are other messages.
  void _keepPlace() {
    final posts = _posts ?? const [];
    if (posts.any((post) => post.id == _center)) return;
    final view = _view();
    if (view == null) return;
    final pixels = view.offset.pixels;
    if (_center == null && !_away && pixels < 1) return _slideUp(posts, view);
    final rows = _rows();
    final indexes = {for (final (at, post) in posts.indexed) post.id: posts.length - 1 - at};
    // The lowest one with its lower edge on screen, or the one that fills it.
    double bottom(RenderBox row) =>
        view.size.height - row.localToGlobal(Offset(0, row.size.height), ancestor: view).dy;
    final left = [
      for (final row in rows)
        if (indexes.containsKey(row.id)) (row, bottom(row.box)),
    ]..sort((a, b) => a.$2.compareTo(b.$2));
    final (row, up) =
        left.where((row) => row.$2 >= 0).firstOrNull ?? left.lastOrNull ?? (null, 0.0);
    if (_center == null && !_away) {
      if (row == null) return;
      // The list only knows where a row went when it had one there before.
      if (rows.any((other) => other.index == indexes[row.id])) {
        _kept = (row.id, row.inList - pixels);
        WidgetsBinding.instance.addPostFrameCallback((_) => _kept = null);
        return;
      }
    }
    _center = row?.id ?? (_away ? posts.lastOrNull?.id : null);
    _anchor = (up / view.size.height).clamp(0, 1);
    // A list of its own, as places are counted from the message in the middle.
    _older = GlobalKey();
    _newer = GlobalKey();
  }

  /// Where the list has to be for the message in [_kept] to stay.
  double? _keptPlace() {
    final (id, above) = _kept ?? ('', 0);
    if (id.isEmpty) return null;
    final row = _rows().where((row) => row.id == id).firstOrNull;
    if (row == null) return null;
    final place = row.inList + (_keepsTop ? (row.box as _RenderTall).tall : 0) - above;
    return _slides ? min(place, _view()!.size.height / 3) : place;
  }

  /// The list is at the newest message, and goes there again from where it was.
  bool _slides = false;

  /// Has the messages above make room for one or two new ones, or for a
  /// reaction to the newest, instead of being somewhere else at once.
  void _slideUp(List<PostRow> posts, RenderViewportBase view) {
    final place = view.offset;
    final at = _rows().where((row) => row.index == 0).firstOrNull;
    if (at == null || place is! ScrollPosition || MediaQuery.reduceMotionOf(context)) return;
    final before = posts.indexWhere((post) => post.id == at.id);
    if (before < posts.length - 3 || !(ModalRoute.isCurrentOf(context) ?? false)) return;
    _slides = _keepsTop = true;
    _kept = (at.id, at.inList + (at.box as _RenderTall).tall);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _kept = null;
      _slides = _keepsTop = false;
      if (mounted && place.hasPixels && place.pixels > 0) {
        place.animateTo(0, duration: Durations.short4, curve: Easing.standardDecelerate);
      }
    });
  }

  /// The rows there are now, and how far up its list each one is.
  List<({String id, int index, double inList, RenderBox box})> _rows() {
    final rows = <({String id, int index, double inList, RenderBox box})>[];
    void visit(Element element) {
      if (element.widget.key case ValueKey<String>(value: final id)) {
        final box = element.renderObject! as RenderBox;
        RenderObject? child = box;
        while (child != null && child.parentData is! SliverMultiBoxAdaptorParentData) {
          child = child.parent;
        }
        if (child?.parentData case SliverMultiBoxAdaptorParentData(
          :final index?,
          layoutOffset: final inList?,
          keptAlive: false,
        )) {
          rows.add((id: id, index: index, inList: inList, box: box));
        }
      } else {
        element.visitChildren(visit);
      }
    }

    (_list.currentContext as Element?)?.visitChildren(visit);
    return rows;
  }

  /// Moves the message in the middle up or down when there is not enough on one
  /// side of it to fill the screen. Runs before the screen slides in.
  void _settle() {
    if (!mounted) return;
    final newer = _newer.currentContext?.findRenderObject() as RenderSliver?;
    final older = _older.currentContext?.findRenderObject() as RenderSliver?;
    if (newer?.geometry == null || older?.geometry == null) return;
    final height = older!.constraints.viewportMainAxisExtent;
    final below = newer!.geometry!.scrollExtent / height;
    final above = older.geometry!.scrollExtent / height;
    setState(() {
      if (below < _anchor && !_away) {
        _center = null;
        _up = false;
      } else if (above < 1 - _anchor || _center == _posts?.firstOrNull?.id) {
        _anchor = max(0, 1 - above);
      }
    });
  }

  Future<void> _toNewest() async {
    if (_away) {
      rust.showNewest(channelId: widget.channel.id);
      await _core.until(() => !_away, const Duration(seconds: 1));
    }
    if (!mounted || _center == null && (_view()?.offset.pixels ?? 0) < 1) return;
    setState(() {
      _center = null;
      _older = GlobalKey();
      _up = false;
      _missed = 0;
    });
  }

  void _loadNewer(PostRow newest) {
    if (_covered || _askedAfter == newest.id || !_away) return;
    _askedAfter = newest.id;
    rust.loadNewer(channelId: widget.channel.id);
  }

  void _loadOlder(PostRow oldest) {
    if (_isThread || _askedBefore == oldest.id) return;
    _askedBefore = oldest.id;
    rust.loadOlder(channelId: widget.channel.id);
  }

  /// Whether there is a way back to the newest messages.
  bool _onMove(ScrollUpdateNotification move) {
    if (move.depth > 0) return false;
    final metrics = move.metrics;
    final atEnd = !_away && metrics.extentBefore < 1;
    final up = !atEnd && (_up || metrics.extentBefore > metrics.viewportDimension / 2);
    if (up != _up) {
      setState(() {
        _up = up;
        if (atEnd) _missed = 0;
      });
    }
    return false;
  }

  /// Not when the list only comes to rest, so that it never asks on its own.
  bool _onScroll(ScrollStartNotification start) {
    if (_pageFailed && start.dragDetails != null) {
      setState(() {
        _pageFailed = false;
        _askedBefore = _askedAfter = null;
      });
    }
    return false;
  }

  /// Where the thread is: the channel it was opened from, or the one around the
  /// message it starts with.
  void _toChannel() {
    final places = _core.places.value;
    final above = places.length < 2 ? null : places[places.length - 2];
    if (above == (channel: widget.channel.id, root: '')) {
      Navigator.pop(context);
    } else {
      openConversation(context, widget.channel, showing: widget.rootId);
    }
  }

  void _openDetails() => Navigator.push(
    context,
    MaterialPageRoute<void>(
      builder: (_) => ChannelDetails(Core.read(context).latest(widget.channel)),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final core = _core;
    _watch();
    final text = TextTheme.of(context);
    final channel = core.latest(widget.channel);
    final about = core.about[channel.id];
    final archived = about?.archived ?? channel.archived;
    final sub = _isThread
        ? channel.name
        : archived
        ? 'Archived channel'
        : switch (channel.kind == .direct ? 0 : channel.members) {
            // Always a line, so the name above stays put when the count comes.
            0 => presenceWord(channel.presence) ?? channelKind(channel),
            1 => '1 member',
            final members => '$members members',
          };
    final typing = core.typingIn(channel.id, widget.rootId);
    final posts = _posts ?? const <PostRow>[];
    final deleted = _isThread && _shown && posts.isEmpty;
    // Something of the server's stands in for its first message.
    final gone = _isThread && (posts.firstOrNull?.system ?? false);
    final writes =
        !archived &&
        !(about?.deactivated ?? false) &&
        (about?.canPost ?? true) &&
        !deleted &&
        !gone;
    final center = _center == null ? -1 : posts.indexWhere((post) => post.id == _center);
    return Screen(
      appBar: AppBar(
        titleSpacing: widget.beside ? null : 0,
        // The name opens the details too, as in other chat apps.
        title: GestureDetector(
          behavior: .opaque,
          excludeFromSemantics: true,
          onTap: _isThread ? _toChannel : _openDetails,
          child: SizedBox(
            width: .infinity,
            height: kToolbarHeight,
            child: Row(
              spacing: 12,
              children: [
                if (channel.userId case final userId? when !_isThread)
                  PresenceAvatar(
                    userId: userId,
                    name: channel.name,
                    presence: channel.presence,
                    size: 32,
                  ),
                Expanded(
                  child: Column(
                    mainAxisAlignment: .center,
                    crossAxisAlignment: .start,
                    children: [
                      Text(
                        _isThread ? 'Thread' : widget.channel.name,
                        overflow: .ellipsis,
                        style: text.titleMedium,
                      ),
                      Text(
                        sub,
                        overflow: .ellipsis,
                        style: text.bodySmall!.copyWith(
                          color: _isThread
                              ? ColorScheme.of(context).primary
                              : ColorScheme.of(context).onSurfaceVariant,
                        ),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
        actions: [
          if (!_isThread)
            IconButton(
              tooltip: 'Channel details',
              onPressed: _openDetails,
              icon: const Icon(LucideIcons.info, size: 24),
            )
          else if (posts.length > 1 && (core.me?.display.threads ?? true))
            TextButton(
              onPressed: () =>
                  rust.followThread(rootId: widget.rootId, follow: !posts.first.following),
              child: Text(posts.first.following ? 'Following' : 'Follow'),
            ),
        ],
        bottom: const BarLine(),
      ),
      body: Column(
        children: [
          Expanded(
            child: Stack(
              fit: .expand,
              children: [
                Column(
                  children: [
                    if (_banner case final banner?) BannerLine(banner),
                    if (_hasBookmarks!) BookmarksBar(channel.id),
                    Expanded(
                      child: Stack(
                        fit: .expand,
                        children: [
                          NotificationListener(
                            key: _list,
                            onNotification: _onScroll,
                            child: NotificationListener(
                              onNotification: _onMove,
                              child: NotificationListener(
                                onNotification: _onUnfold,
                                child: deleted
                                    ? const EmptyNote('This thread was deleted.')
                                    : _posts == null || _awaitsReplies && _lacksReplies(posts)
                                    ? core.notLoaded.contains(
                                            _isThread ? widget.rootId : channel.id,
                                          )
                                          ? EmptyNote(
                                              // It asks again by itself then.
                                              core.online
                                                  ? 'This could not be loaded. Go back and try again.'
                                                  : 'Messages show here once you reconnect.',
                                            )
                                          : const Center(
                                              child: CircularProgressIndicator.adaptive(),
                                            )
                                    : posts.isEmpty
                                    ? _nothingYet(channel)
                                    : center >= 0
                                    ? Opacity(
                                        opacity: _placing ? 0 : 1,
                                        child: _around(posts, center),
                                      )
                                    : Align(
                                        alignment: _isThread ? .topCenter : .bottomCenter,
                                        // Reversed, so it opens at the newest message and stays there.
                                        child: ListView.builder(
                                          key: ObjectKey(_older),
                                          reverse: true,
                                          shrinkWrap: true,
                                          physics: _KeepsPlace(
                                            _keptPlace,
                                            parent: const AlwaysScrollableScrollPhysics(),
                                          ),
                                          keyboardDismissBehavior: .onDrag,
                                          padding: .only(top: 8, bottom: _typingRoom(context)),
                                          itemCount: posts.length,
                                          // A row keeps its state when a newer one moves it up.
                                          findChildIndexCallback: (key) {
                                            final at = posts.indexWhere(
                                              (post) => ValueKey(post.id) == key,
                                            );
                                            return at < 0 ? null : posts.length - 1 - at;
                                          },
                                          itemBuilder: (context, index) {
                                            final at = posts.length - 1 - index;
                                            return _row(posts, at);
                                          },
                                        ),
                                      ),
                              ),
                            ),
                          ),
                          if (_up && posts.isNotEmpty)
                            Align(alignment: .bottomRight, child: _wayDown()),
                          // In the room below the newest message, so nothing moves.
                          if (typing != null)
                            Align(
                              alignment: .bottomCenter,
                              child: Container(
                                width: .infinity,
                                color: ColorScheme.of(context).surface,
                                padding: const .fromLTRB(16, 0, 16, 4),
                                child: Text(
                                  typing,
                                  maxLines: 1,
                                  overflow: .ellipsis,
                                  style: text.bodySmall!.copyWith(
                                    color: ColorScheme.of(context).onSurfaceVariant,
                                  ),
                                ),
                              ),
                            ),
                        ],
                      ),
                    ),
                    const OfflineNote(),
                    if (_showsScheduled ?? false)
                      ScheduledLine(
                        core.scheduledIn(channel.id, widget.rootId),
                        isThread: _isThread,
                      ),
                  ],
                ),
                // Over all of it, as a small screen has little room for it.
                if (writes)
                  Align(
                    alignment: .bottomCenter,
                    child: ListenableBuilder(
                      listenable: _suggestions,
                      builder: (_, _) => _suggestions.rows.isNotEmpty
                          ? SuggestionList(_suggestions.rows, onPick: _suggestions.pick)
                          : CommandList(
                              _commands.rows,
                              onPick: (line) => _composer.currentState?.write('$line '),
                            ),
                    ),
                  ),
              ],
            ),
          ),
          if (archived)
            ArchivedNote(channel)
          else if (about?.deactivated ?? false)
            const DeactivatedNote()
          else if (!(about?.canPost ?? true))
            const ReadOnlyNote()
          else if (gone)
            const _NoWriting([
              EmptyNote('You can no longer reply to this thread.', padding: .all(16)),
            ])
          else if (writes)
            if (_editing case final editing?)
              // Android's back gives up the change before it leaves.
              PopScope(
                canPop: defaultTargetPlatform == .iOS,
                onPopInvokedWithResult: (popped, _) {
                  if (!popped) setState(_stopEditing);
                },
                child: Composer(
                  key: ValueKey(editing.id),
                  draft: editing.source,
                  hint: 'Message',
                  longest: core.longestMessage,
                  onLeave: (_) {},
                  onChanged: _suggestions.typed,
                  onSend: _saveEdit,
                  onCancelEdit: () => setState(_stopEditing),
                  files: _keeps,
                  onDetach: (file) =>
                      setState(() => _keeps = [..._keeps.where((kept) => kept != file)]),
                  busy: _saving,
                ),
              )
            else
              Composer(
                key: _composer,
                autofocus: widget.replying,
                longest: core.longestMessage,
                draft: core.draft(channel.id, widget.rootId)?.text,
                onLeave: _keep,
                onTyping: () => rust.typing(channelId: channel.id, rootId: widget.rootId),
                hint: _isThread ? 'Reply' : 'Message ${widget.channel.name}',
                tag: _isThread
                    ? null
                    : Column(
                        children: [
                          if (core.priorities[channel.id] case final priority?)
                            ChosenPriority(channel.id, priority),
                          if (core.burning.contains(channel.id)) ChosenBurn(channel.id),
                        ],
                      ),
                files: core.attached(channel.id, widget.rootId),
                onAttach: (extra) {
                  if (mayGo('Attach it again.')) {
                    unawaited(
                      attachFiles(
                        context,
                        channel.id,
                        widget.rootId,
                        extra: extra,
                        onWords: _addWords,
                        replies: _pickReply,
                      ),
                    );
                  }
                },
                onPicture: (core.me?.takesFiles ?? true)
                    ? (path) => addPasted(core, channel.id, widget.rootId, path)
                    : null,
                onRetry: (file) => core.upload(channel.id, file),
                onDetach: (file) => core.detach(channel.id, widget.rootId, file),
                onRename: (file, name) => core.rename(channel.id, widget.rootId, file, name),
                onChanged: (box) {
                  _typed(box?.text);
                  _suggestions.typed(box);
                },
                busy: _commands.running || _scheduling,
                problem: _commands.problem,
                // What is sent later cannot be deleted once it is read.
                onSendLater:
                    (core.me?.canSchedule ?? false) &&
                        (_isThread || !core.burning.contains(channel.id))
                    ? _sendLater
                    : null,
                onSend: (text) => mayGo('Send it again.') && _commands.send(context, text, _post),
              ),
        ],
      ),
    );
  }

  Future<String?> _pickReply() => pickReply(
    context,
    widget.channel.id,
    widget.rootId,
    written: _composer.currentState?._text.text ?? '',
  );

  Future<void> _addWords(Future<String?> Function() pick) async {
    final words = await pick();
    if (words != null && mayGo('Add it again.')) _composer.currentState?.insert(words);
  }

  /// The messages on both sides of the one it opened at.
  Widget _around(List<PostRow> posts, int center) => NotificationListener<ScrollEndNotification>(
    onNotification: (end) {
      // At the newest, so it keeps to them again. It looks the same.
      if (end.depth == 0 && end.metrics.extentBefore < 1 && !_away) {
        setState(() => _center = null);
      }
      return false;
    },
    child: CustomScrollView(
      key: ObjectKey(_older),
      reverse: true,
      center: _older,
      anchor: _anchor,
      physics: _KeepsPlace(_keptPlace, parent: const AlwaysScrollableScrollPhysics()),
      keyboardDismissBehavior: .onDrag,
      slivers: [
        SliverPadding(
          key: _newer,
          padding: .only(bottom: _typingRoom(context)),
          sliver: SliverList.builder(
            itemCount: posts.length - 1 - center,
            itemBuilder: (context, index) => _row(posts, center + 1 + index),
          ),
        ),
        SliverPadding(
          key: _older,
          padding: const .only(top: 8),
          sliver: SliverList.builder(
            itemCount: center + 1,
            itemBuilder: (context, index) => _row(posts, center - index),
          ),
        ),
      ],
    ),
  );

  Widget _nothingYet(ChannelRow channel) => _isThread
      ? const EmptyNote('No messages yet.')
      : Align(
          alignment: .bottomCenter,
          child: SingleChildScrollView(reverse: true, child: ConversationStart(channel)),
        );

  Widget _wayDown() {
    final colors = ColorScheme.of(context);
    const arrow = Icon(LucideIcons.arrowDown, size: 20);
    return Padding(
      padding: const .all(8),
      child: _missed > 0
          ? FilledButton.icon(
              onPressed: _toNewest,
              style: FilledButton.styleFrom(shape: const StadiumBorder()),
              icon: arrow,
              label: Text('$_missed new'),
            )
          : IconButton.outlined(
              tooltip: 'Newest messages',
              onPressed: _toNewest,
              style: IconButton.styleFrom(
                backgroundColor: colors.surface,
                foregroundColor: colors.primary,
                side: BorderSide(color: colors.outlineVariant),
                fixedSize: const .square(44),
              ),
              icon: arrow,
            ),
    );
  }

  /// The row last made for a message, and all it was made from besides the
  /// message. Handing the list the same row again spares it drawing one.
  final _rowOf = Expando<(Object, Widget)>();

  /// A message under whatever line belongs above it.
  Widget _row(List<PostRow> posts, int at) {
    // Early enough that they are here before the user is at the top.
    if (at < 20) _loadOlder(posts.first);
    if (at == posts.length - 1) _loadNewer(posts.last);
    final post = posts[at];
    final moment = Moment(post.createdAt);
    final newDay = at == 0 || !moment.sameDay(Moment(posts[at - 1].createdAt));
    // Whether older replies could not be loaded, when there are any.
    final failed = _isThread && at == 1 ? _core.olderReplies[widget.rootId] : null;
    final showsAuthor = !post.continues || newDay || (_isThread && at == 1);
    final day = newDay ? moment.day(context) : null;
    final begins = at == 0 && !_isThread && _core.begun.contains(widget.channel.id);
    final replies = !_isThread || at != 1
        ? null
        : failed == null
        ? posts.length - 1
        : max(posts.length - 1, posts.first.replies);
    final colors = ColorScheme.of(context);
    final from = (
      showsAuthor,
      day,
      begins ? _core.latest(widget.channel) : null,
      replies,
      failed,
      post.id == _lit,
      colors,
    );
    if (_rowOf[post] case (final before, final row) when before == from) return row;
    void open({bool replying = false}) => openConversation(
      context,
      widget.channel,
      rootId: post.rootId.isEmpty ? post.id : post.rootId,
      replying: replying,
    );
    final message = Message(
      post,
      showsAuthor: showsAuthor,
      onOpenThread: _isThread ? null : open,
      onReply: _isThread ? null : () => open(replying: true),
      onEdit: () => _edit(post),
      onDelete: () => _delete(post),
    );
    final row = _Tall(
      key: ValueKey(post.id),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          if (begins) ConversationStart(_core.latest(widget.channel)),
          if (replies != null) ...[
            LabeledLine(replies == 1 ? '1 reply' : '$replies replies'),
            if (failed != null)
              MoreRow(
                failed: failed,
                onMore: () => rust.loadOlderReplies(rootId: widget.rootId),
              ),
          ] else if (day != null)
            LabeledLine(day),
          if (post.firstUnread) LabeledLine('New messages', color: colors.error),
          if (post.id == _lit)
            // Points out the message it opened at, for a moment.
            TweenAnimationBuilder(
              tween: Tween<double>(begin: .14, end: 0),
              duration: const Duration(seconds: 3),
              curve: const Interval(.5, 1),
              onEnd: () => setState(() => _lit = ''),
              builder: (context, alpha, child) => ColoredBox(
                color: colors.primary.withValues(alpha: alpha),
                child: child,
              ),
              child: message,
            )
          else
            message,
        ],
      ),
    );
    _rowOf[post] = (from, row);
    return row;
  }
}

/// A row that says how tall it is while the list is laid out, when its size
/// is only for the list to read.
class const _Tall({super.key, super.child}) extends SingleChildRenderObjectWidget {
  @override
  _RenderTall createRenderObject(BuildContext context) => _RenderTall();
}

class _RenderTall extends RenderProxyBox {
  double tall = 0;

  @override
  void performLayout() {
    super.performLayout();
    tall = size.height;
  }
}

/// The top of a conversation, above its first message: who or what it is with.
class const ConversationStart(final ChannelRow channel, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final ChannelRow(:kind, :name, :userId, :purpose) = channel;
    final about = Core.watch(context, #about, (core) => core.about[channel.id]);
    return Padding(
      padding: const .fromLTRB(16, 32, 16, 16),
      child: Column(
        crossAxisAlignment: .start,
        spacing: 8,
        children: [
          if (userId != null)
            PresenceAvatar(userId: userId, name: name, presence: channel.presence, size: 56)
          else
            Container(
              width: 56,
              height: 56,
              decoration: BoxDecoration(
                color: colors.surfaceContainer,
                borderRadius: .circular(10),
              ),
              child: Icon(
                switch (kind) {
                  .private => LucideIcons.lock,
                  .group => LucideIcons.users,
                  _ => LucideIcons.hash,
                },
                size: 24,
                color: colors.onSurfaceVariant,
              ),
            ),
          Text(name, style: text.titleLarge),
          Text(switch (kind) {
            .direct when channel.isMe =>
              'This is your own space. Keep notes, links and files here. Only you see them.',
            .direct =>
              'This is the start of your messages with $name. Only the two of you see them.',
            .group => 'This is the start of this group. Only the people in it see it.',
            .private =>
              'This is the start of $name, a private channel. Only people who are added see it.',
            .public => 'This is the start of $name. Anyone on the team can join and read it.',
          }, style: text.bodyLarge!.copyWith(color: colors.onSurfaceVariant)),
          if (purpose.isNotEmpty) Text(purpose, style: text.bodyLarge),
          if ((kind == .public || kind == .private) && (about?.canAdd ?? false))
            OutlinedButton.icon(
              onPressed: () => openAddPeople(context, channel),
              icon: const Icon(LucideIcons.userPlus, size: 20),
              label: const Text('Add people'),
            ),
        ],
      ),
    );
  }
}

/// Scrolls to where [_place] says when what is in the list changed, before
/// anyone sees it.
class const _KeepsPlace(final double? Function() _place, {super.parent}) extends ScrollPhysics {
  @override
  _KeepsPlace applyTo(ScrollPhysics? ancestor) =>
      _KeepsPlace(_place, parent: buildParent(ancestor));

  @override
  double adjustPositionForNewDimensions({
    required ScrollMetrics oldPosition,
    required ScrollMetrics newPosition,
    required bool isScrolling,
    required double velocity,
  }) =>
      _place()?.clamp(newPosition.minScrollExtent, newPosition.maxScrollExtent) ??
      super.adjustPositionForNewDimensions(
        oldPosition: oldPosition,
        newPosition: newPosition,
        isScrolling: isScrolling,
        velocity: velocity,
      );
}

/// In place of the box to write in, where the user may not write.
class const ReadOnlyNote({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => const _NoWriting([
    EmptyNote(
      'This channel is read-only. Only members with permission can post here.',
      padding: .all(16),
    ),
  ]);
}

/// In place of the box to write in, with someone who left the server.
class const DeactivatedNote({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => const _NoWriting([
    EmptyNote(
      "This person's account is deactivated. New messages can't be sent.",
      padding: .all(16),
    ),
  ]);
}

/// In place of the box to write in, in an archived channel.
class const ArchivedNote(final ChannelRow channel, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => _NoWriting([
    const EmptyNote("This channel is archived. New messages can't be posted.", padding: .all(16)),
    if (Core.of(context).about[channel.id]?.canUnarchive ?? false)
      Padding(
        padding: const .only(bottom: 8),
        child: TextButton(
          onPressed: () => rust.unarchiveChannel(channelId: channel.id),
          child: const Text('Unarchive'),
        ),
      ),
  ]);
}

class const _NoWriting(final List<Widget> children) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    width: double.infinity,
    decoration: BoxDecoration(border: Border(top: Divider.createBorderSide(context))),
    child: SafeArea(
      top: false,
      child: Column(mainAxisSize: .min, children: children),
    ),
  );
}

/// The box a message is written in.
class const Composer({
  super.key,
  required final String hint,

  /// The keyboard comes with it.
  final bool autofocus = false,

  /// What was written here before and not sent.
  required final String? draft,

  /// Told what is written when the screen closes or the app is left, or null
  /// when the user has not changed [draft].
  required final ValueChanged<String?> onLeave,

  /// Told with every change the user makes.
  final VoidCallback? onTyping,

  /// Told with every change of the text or the cursor, and null when the user
  /// leaves the box.
  final ValueChanged<TextEditingController?>? onChanged,

  /// Whether the box empties, as what was in it is on its way.
  required final bool Function(String text) onSend,

  /// Why the server refused what is written.
  final String? problem,

  /// Has the server send it later. It stays in the box until the server has
  /// it. Null where it cannot.
  final ValueChanged<String>? onSendLater,

  /// How it is marked, above it.
  final Widget? tag,

  /// What goes with it, and what to do with each. [onAttach] adds something, and
  /// asks what when it is told nothing.
  final List<Attachment> files = const [],
  final ValueChanged<Extra?>? onAttach,
  final ValueChanged<Attachment>? onRetry,
  final ValueChanged<Attachment>? onDetach,
  final void Function(Attachment file, String name)? onRename,

  /// Takes a picture that was pasted, by where it is on the phone.
  final ValueChanged<String>? onPicture,

  /// Set while it changes a message that was sent already.
  final VoidCallback? onCancelEdit,

  /// What was written is on its way.
  final bool busy = false,

  /// The most characters the server takes.
  required final int longest,
}) extends StatefulWidget {
  @override
  State<Composer> createState() => _ComposerState();
}

/// Sends what is written, or saves it. Holding it down sends it later.
class const _SendButton({
  required final bool saves,
  required final bool busy,
  required final VoidCallback? onSend,
  required final VoidCallback? onLater,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    return MergeSemantics(
      child: Semantics(
        customSemanticsActions: {const CustomSemanticsAction(label: 'Send later'): ?onLater},
        // Its words show when it is held, unless that does something.
        child: TooltipTheme(
          data: TooltipThemeData(triggerMode: onLater == null ? null : .manual),
          child: IconButton(
            tooltip: saves ? 'Save' : 'Send',
            padding: .zero,
            onPressed: onSend,
            onLongPress: onLater,
            icon: busy
                ? const SizedBox.square(
                    dimension: 20,
                    child: CircularProgressIndicator.adaptive(semanticsLabel: 'Sending'),
                  )
                : CircleAvatar(
                    radius: 16,
                    backgroundColor: onSend == null ? colors.surfaceContainer : colors.primary,
                    foregroundColor: onSend == null ? colors.onSurfaceVariant : colors.onPrimary,
                    child: Icon(saves ? LucideIcons.check : LucideIcons.arrowUp, size: 20),
                  ),
          ),
        ),
      ),
    );
  }
}

/// How long a message is, once it is close to all that the server takes.
class const LengthCounter({super.key, required final int length, required final int longest})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    if (length < longest * 9 ~/ 10) return const SizedBox.shrink();
    final colors = ColorScheme.of(context);
    final over = length > longest;
    return Align(
      alignment: .centerRight,
      child: Padding(
        padding: const .fromLTRB(16, 0, 16, 4),
        child: Semantics(
          liveRegion: over,
          child: Text(
            over ? '${length - longest} characters too long' : '$length of $longest characters',
            style: TextTheme.of(context).bodySmall!
                .copyWith(color: over ? colors.error : colors.onSurfaceVariant),
          ),
        ),
      ),
    );
  }
}

/// How long a message is as the server counts, for which an emoji is one.
int messageLength(String text) => text.trim().runes.length;

class _ComposerState extends State<Composer> {
  late final TextEditingController _text = TextEditingController(text: widget.draft)
    ..addListener(() {
      if (_inside) widget.onChanged?.call(_text);
    });

  final _focus = FocusNode();

  /// The user is in the box.
  bool _inside = false;

  /// The formats show in place of the other tools.
  bool _formatting = false;

  /// The user has copied a picture.
  bool _copied = false;

  /// The draft that was put in the box, and what was last to become the draft
  /// while that has not happened yet.
  late String _loaded;
  String? _left;

  /// The phone may close an app that is not on screen.
  late final AppLifecycleListener _app;
  late final StreamSubscription<void> _leaving;

  @override
  void initState() {
    super.initState();
    _loaded = widget.draft ?? '';
    _app = AppLifecycleListener(onHide: _leave, onResume: _lookForPicture);
    _leaving = Core.read(context).leaving.stream.listen((_) => _leave());
  }

  Future<void> _lookForPicture() async {
    if (!_inside || widget.onPicture == null) return;
    final copied = await hasCopiedPicture();
    if (mounted) setState(() => _copied = copied);
  }

  Future<void> _paste(Future<String?> picture) async {
    final path = await picture;
    if (path != null && mounted) widget.onPicture?.call(path);
  }

  bool get _untouched => _left == null && _text.text == _loaded;

  void _leave() {
    if (_untouched) return widget.onLeave(null);
    if (_text.text != (widget.draft ?? '')) _left = _text.text;
    widget.onLeave(_text.text);
  }

  /// Takes in a draft that was changed on another device, while the user has
  /// not written anything here.
  @override
  void didUpdateWidget(Composer old) {
    super.didUpdateWidget(old);
    final draft = widget.draft ?? '';
    if (draft == (old.draft ?? '')) return;
    if (draft == _left || draft == _text.text) {
      _left = null;
      _loaded = draft;
    } else if (_untouched) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted || !_untouched) return;
        _loaded = draft;
        write(draft);
      });
    }
  }

  @override
  void dispose() {
    _app.dispose();
    _leaving.cancel();
    _leave();
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _send() {
    if (widget.onSend(_text.text)) _text.clear();
  }

  void _sendIfReady() {
    if (!widget.busy && _ready(_text.text)) _send();
  }

  void write(String text) => _text.value = TextEditingValue(
    text: text,
    selection: .collapsed(offset: text.length),
  );

  /// Puts [text] where the cursor is, in place of what is selected.
  void insert(String text) {
    final TextEditingValue(text: before, :selection) = _text.value;
    final at = selection.isValid ? selection : TextSelection.collapsed(offset: before.length);
    _text.value = TextEditingValue(
      text: before.replaceRange(at.start, at.end, text),
      selection: .collapsed(offset: at.start + text.length),
    );
  }

  /// Puts [word] where the cursor is, apart from what is before it. A single
  /// sign brings up what it can be.
  void addWord(String word) {
    final TextEditingValue(:text, :selection) = _text.value;
    final before = selection.isValid ? selection.textBefore(text) : text;
    insert(before.isEmpty || RegExp(r'\s$').hasMatch(before) ? word : ' $word');
  }

  Future<void> _addEmoji() async {
    final choice = await pickEmoji(context);
    if (!mounted) return;
    if (choice != null) insert(choice.emoji.isEmpty ? ':${choice.name}: ' : choice.emoji);
    _focus.requestFocus();
  }

  /// Empties the box, if [line] is still all there is in it.
  bool clear(String line) {
    if (_text.text.trim() != line) return false;
    _text.clear();
    return true;
  }

  /// Something is written or attached, the server takes that much, and all that
  /// is attached is there.
  bool _ready(String text) =>
      (text.trim().isNotEmpty || widget.files.isNotEmpty) &&
      messageLength(text) <= widget.longest &&
      widget.files.every((file) => file.state is Transfer_Done);

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      border: Border(top: BorderSide(color: ColorScheme.of(context).outlineVariant)),
    ),
    child: SafeArea(
      top: false,
      child: Padding(
        // Off the scale: a button's icon is 16 from the side.
        padding: .fromLTRB(6, 8, 4, 8),
        child: Column(
          children: [
            // What is above the text comes and goes with the box growing, not at once.
            AnimatedSize(
              duration: MediaQuery.reduceMotionOf(context) ? .zero : Durations.short4,
              curve: Easing.standard,
              alignment: .bottomCenter,
              child: Column(
                children: [
                  const SizedBox(width: .infinity),
                  ?widget.tag,
                  if (widget.onCancelEdit case final cancel?)
                    Row(
                      children: [
                        const SizedBox(width: besideButton),
                        Expanded(
                          child: Text('Edit message', style: TextTheme.of(context).labelLarge),
                        ),
                        IconButton(
                          tooltip: 'Cancel',
                          onPressed: cancel,
                          icon: Icon(
                            LucideIcons.x,
                            size: 20,
                            color: ColorScheme.of(context).onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                  if (widget.files.isNotEmpty)
                    AttachedFiles(
                      widget.files,
                      onRetry: widget.onRetry,
                      onDetach: widget.onDetach!,
                      onRename: widget.onRename,
                    ),
                  ValueListenableBuilder(
                    valueListenable: _text,
                    builder: (context, value, _) =>
                        LengthCounter(length: messageLength(value.text), longest: widget.longest),
                  ),
                  if (widget.problem case final problem?)
                    Container(
                      padding: const .fromLTRB(besideButton, 0, besideButton, 8),
                      // The server can say a lot, and the box has to stay on screen.
                      constraints: const BoxConstraints(maxHeight: 96),
                      child: Align(
                        alignment: .centerLeft,
                        heightFactor: 1,
                        child: SingleChildScrollView(child: Problem(problem)),
                      ),
                    ),
                ],
              ),
            ),
            Row(
              crossAxisAlignment: .end,
              children: [
                if (widget.onAttach case final attach?)
                  IconButton(
                    tooltip: 'Add to message',
                    onPressed: () => attach(null),
                    icon: const Icon(LucideIcons.plus),
                  )
                else
                  const SizedBox(width: besideButton),
                Expanded(
                  child: Focus(
                    canRequestFocus: false,
                    skipTraversal: true,
                    onFocusChange: (inside) {
                      setState(() {
                        _inside = inside;
                        if (!inside) _formatting = false;
                      });
                      widget.onChanged?.call(inside ? _text : null);
                      unawaited(_lookForPicture());
                    },
                    child: CallbackShortcuts(
                      // With a keyboard of its own, as on the desktop.
                      bindings: {
                        const SingleActivator(.enter, meta: true): _sendIfReady,
                        const SingleActivator(.enter, control: true): _sendIfReady,
                      },
                      child: TextField(
                        controller: _text,
                        focusNode: _focus,
                        onChanged: (text) {
                          if (text.isNotEmpty) widget.onTyping?.call();
                        },
                        minLines: 1,
                        maxLines: 6,
                        autofocus: widget.autofocus || widget.onCancelEdit != null,
                        // Only while a changed message is saved: this closes the keyboard.
                        readOnly: widget.busy && widget.onCancelEdit != null,
                        textCapitalization: .sentences,
                        enableInlinePrediction: true,
                        contentInsertionConfiguration: widget.onPicture == null
                            ? null
                            : ContentInsertionConfiguration(
                                onContentInserted: (content) =>
                                    unawaited(_paste(keyboardPicture(content))),
                              ),
                        contextMenuBuilder: (context, box) => formatMenu(
                          context,
                          box,
                          onPicture: _copied && widget.onPicture != null
                              ? () => unawaited(_paste(copiedPicture()))
                              : null,
                        ),
                        decoration: InputDecoration(hintText: widget.hint, hintMaxLines: 1),
                      ),
                    ),
                  ),
                ),
                ValueListenableBuilder(
                  valueListenable: _text,
                  builder: (context, value, _) {
                    final ready = !widget.busy && _ready(value.text);
                    return _SendButton(
                      saves: widget.onCancelEdit != null,
                      busy: widget.busy,
                      onSend: ready ? _send : null,
                      onLater: ready && widget.onSendLater != null && !isCommand(text: value.text)
                          ? () => widget.onSendLater!(value.text)
                          : null,
                    );
                  },
                ),
              ],
            ),
            AnimatedSize(
              duration: MediaQuery.reduceMotionOf(context) ? .zero : Durations.short4,
              curve: Easing.standard,
              alignment: .topCenter,
              // On its side a phone has no room for them.
              child: _inside && MediaQuery.heightOf(context) > 500
                  ? _tools(context)
                  : const SizedBox(width: .infinity),
            ),
          ],
        ),
      ),
    ),
  );

  /// Right above the keyboard: what can go in the message, or how it can look.
  Widget _tools(BuildContext context) {
    final quiet = IconButton.styleFrom(foregroundColor: ColorScheme.of(context).onSurfaceVariant);
    Widget tool(String label, IconData icon, VoidCallback? onPressed) =>
        IconButton(tooltip: label, style: quiet, onPressed: onPressed, icon: Icon(icon, size: 20));
    final attach = widget.onAttach;
    final files = Core.watch(context, #files, (core) => core.me?.takesFiles ?? true);
    return Container(
      alignment: .centerLeft,
      height: 44,
      margin: const .only(top: 4),
      child: SingleChildScrollView(
        scrollDirection: .horizontal,
        child: Row(
          children: _formatting
              ? [
                  tool('Back', LucideIcons.x, () => setState(() => _formatting = false)),
                  for (final (format, label, icon) in textFormats)
                    tool(label, icon, () => _text.value = formatted(_text.value, format)),
                ]
              : [
                  tool(
                    'Formatting',
                    LucideIcons.aLargeSmall,
                    () => setState(() => _formatting = true),
                  ),
                  tool('Emoji', LucideIcons.smile, _addEmoji),
                  tool('Mention someone', LucideIcons.atSign, () => addWord('@')),
                  if (attach != null) ...[
                    ValueListenableBuilder(
                      valueListenable: _text,
                      builder: (context, value, _) => tool(
                        'Commands',
                        LucideIcons.squareSlash,
                        value.text.isEmpty ? () => addWord('/') : null,
                      ),
                    ),
                    if (files) ...[
                      tool('Photos and videos', LucideIcons.image, () => attach(.photos)),
                      tool('Take a photo', LucideIcons.camera, () => attach(.camera)),
                      tool('Take a video', LucideIcons.video, () => attach(.video)),
                    ],
                  ],
                ],
        ),
      ),
    );
  }
}
