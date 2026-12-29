import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

/// A small stand-in for a Mattermost server: one team, a few channels, and
/// `ada`, whose password is `right`. It keeps what it is sent until it stops.
///
/// Run it with `dart tool/server.dart` to sign in to it from a simulator
/// at `http://localhost:8066`. It asks `mfa` for the code 123456 as well.
Future<void> main() async {
  final server = await FakeServer.start(port: 8066, log: true);
  server.keepBookmarks();
  stdout.writeln('Sign in at ${server.address} as ada or mfa, password right');
}

class FakeServer._(final HttpServer _http, final bool _log) {
  static Future<FakeServer> start({int port = 0, bool log = false}) async {
    final server = FakeServer._(await HttpServer.bind(InternetAddress.loopbackIPv4, port), log);
    server._http.listen(server._answer);
    return server;
  }

  String get address => 'http://localhost:${_http.port}';

  final _sockets = <WebSocket>[];
  final _posts = <Map<String, Object?>>[
    for (final (index, (user, channel, text)) in const [
      ('bea', 'town', 'Welcome to the **new** workspace.'),
      ('cyd', 'town', 'Lunch is at one today.'),
      ('ada', 'town', 'See you there.'),
      ('bea', 'design', 'The new icons are ready for a look.'),
      ('cyd', 'dm', 'Do you have a minute?'),
    ].indexed)
      _post('post$index', user, channel, text, DateTime(2026, 12, 1, 9, index)),
    // Enough that they come in pages.
    for (var note = 1; note <= 200; note++)
      _post(
        'note$note',
        note.isEven ? 'bea' : 'cyd',
        'hiring',
        note == 60 ? 'The candidate we all liked can start in March.' : 'Note $note',
        DateTime(2026, 11, 1, 9).add(Duration(hours: note)),
      ),
    {
      ..._post('build', 'cyd', 'design', '', DateTime(2026, 12, 1, 10)),
      'props': {
        'attachments': [
          {
            'color': 'good',
            'pretext': 'Deploy to **staging** finished',
            'author_name': 'Build',
            'title': 'Build 1842',
            'title_link': 'https://example.com/1842',
            'text': 'All 1,284 tests passed.',
            'fields': [
              {'title': 'Branch', 'value': 'main'},
              {'title': 'Minutes', 'value': 4},
            ],
            'footer': 'Example CI',
          },
        ],
      },
    },
    {
      ..._post('plan', 'bea', 'design', 'The plan, for Monday.', DateTime(2026, 12, 1, 10, 9)),
      'file_ids': ['plan'],
      'metadata': {
        'files': [
          {
            'id': 'plan',
            'post_id': 'plan',
            'name': 'Launch plan.csv',
            'extension': 'csv',
            'size': 64,
            'mime_type': 'text/csv',
          },
        ],
      },
    },
  ];
  int _made = 0;

  static Map<String, Object?> _post(
    String id,
    String user,
    String channel,
    String text,
    DateTime at, {
    String root = '',
    Object? files,
  }) => {
    'id': id,
    'user_id': user,
    'channel_id': channel,
    'root_id': root,
    'message': text,
    'create_at': at.millisecondsSinceEpoch,
    'update_at': at.millisecondsSinceEpoch,
    'delete_at': 0,
    'type': '',
    'file_ids': ?files,
    'metadata': <String, Object?>{},
  };

  /// The people by id, which is their username too. Add more before it is asked.
  static final _users = {
    'ada': ('Ada', 'Lovelace'),
    'bea': ('Bea', 'Ortiz'),
    'cyd': ('Cyd', 'Moreau'),
    'helper': ('Helper', ''),
  };

  /// Only apps that know this get an answer, when it is set.
  String? secret;

  /// Settings of the server beyond those here, or instead of them.
  final config = <String, String>{};

  /// What it answers to a request, such as `GET bots`, that it does not know.
  final answers = <String, Object?>{};

  /// What everyone in the team may do beyond the usual.
  final granted = <String>{};

  /// Adds people to the server, its team and its open channels.
  void welcome(Map<String, (String, String)> people) {
    _users.addAll(people);
    teamPeople.addAll(people.keys);
  }

  Map<String, Object?> _user(String id) => {
    'id': id,
    'username': id,
    'first_name': _users[id]!.$1,
    'last_name': _users[id]!.$2,
    'nickname': nicknames[id] ?? '',
    'email': '$id@example.com',
    'roles': 'system_user${id == 'ada' && hasTokens ? ' system_user_access_token' : ''}',
    'mfa_active': id == 'ada' && mfaOn,
    'locale': 'en',
    'create_at': 1,
    'update_at': 1,
    'delete_at': 0,
    'is_bot': id == 'helper',
    'last_picture_update': ?_pictures[id]?.$1,
    if (id == 'ada') ...{'auth_service': directory ? 'ldap' : '', ..._profile},
  };

  /// What people like to be called.
  final nicknames = <String, String>{};

  /// How names read, as Ada chose it, or else as the server has it.
  String? nameFormat;
  String namesHere = '';

  /// Whether the server decides how names read, whether it has collapsed reply
  /// threads, and whether it has previews of links.
  bool namesLocked = false;
  String threadsHere = 'default_on';
  bool previewsHere = true;

  /// Makes ids no earlier run gave out: an app that remembers one skips it.
  final _started = DateTime.now().millisecondsSinceEpoch;

  /// Ada's other preferences: each category and name with its value.
  final preferences = <(String, String), String>{};

  /// Ada changes a preference on another device.
  void prefer(String category, String name, String value) {
    preferences[(category, name)] = value;
    _tell('preferences_changed', {
      'preferences': jsonEncode([
        {'user_id': 'ada', 'category': category, 'name': name, 'value': value},
      ]),
    }, '');
  }

  /// Someone joins a channel, which a message there says.
  void join(String user, String channel, {DateTime? at}) {
    final text = '$user joined the channel.';
    final post = _post('join${_posts.length}', user, channel, text, at ?? DateTime.now())
      ..['type'] = 'system_join_channel'
      ..['props'] = {'username': user};
    _posts.add(post);
    _tell('posted', {
      'post': jsonEncode(post),
      'channel_type': _channels[channel]!.$1,
      'channel_display_name': _channels[channel]!.$2,
      'sender_name': '@$user',
      'team_id': 'team',
    }, channel);
  }

  /// Ada signs in with the company's directory, which has everything of her
  /// profile but the nickname.
  bool directory = false;

  /// What Ada changed about herself, and what the app sent for it last.
  final _profile = <String, Object?>{};
  Map<String, Object?>? patched;

  final Map<String, Object?> _team = {
    'id': 'team',
    'name': 'example',
    'display_name': 'Example',
    'type': 'O',
    'invite_id': 'teamcode',
  };

  /// Ada's custom status as the app sent it, and whether the server refuses
  /// what she changes about herself.
  Map<String, Object?>? status;
  bool refusesProfile = false;

  /// The message Ada is to be reminded of, and when, in seconds.
  (String, int)? reminder;

  /// Whether the server sends messages later, which takes a license.
  bool schedules = false;

  /// Whether messages can be marked as important or urgent. To ask for an
  /// acknowledgement takes a license too.
  bool prioritizes = true;

  /// How the last message was marked.
  Object? priority;

  /// What it sends later, by id.
  final scheduled = <String, Map<String, Object?>>{};

  /// Ada wrote messages for later: one for tomorrow morning in Town Square, a
  /// reply for the week after, and one that could not be sent.
  void planAhead() {
    schedules = true;
    final now = DateTime.now();
    DateTime day(int days) => DateTime(now.year, now.month, now.day + days, 9);
    for (final (channel, root, text, at, problem) in [
      ('town', '', 'Good morning! The **demo** is at ten.', day(1), ''),
      ('design', 'post3', 'Any news about the icons?', day(8), ''),
      ('hiring', '', 'Notes from the interview', day(-1), 'no_channel_permission'),
    ]) {
      _schedule({
        'channel_id': channel,
        'root_id': root,
        'message': text,
        'scheduled_at': at.millisecondsSinceEpoch,
        'error_code': problem,
        if (channel == 'town')
          'metadata': {
            'priority': {'priority': 'urgent', 'requested_ack': true},
          },
      });
    }
  }

  Map<String, Object?> _schedule(Map<String, Object?> sent) {
    final id = sent['id'] as String? ?? 'later${++_made}';
    return scheduled[id] = {'user_id': 'ada', 'create_at': 1, 'update_at': 1, ...sent, 'id': id};
  }

  /// What Ada's roles do not let her do.
  final denied = <String>{};

  /// Whether people sign in with the company's directory (AD/LDAP), and
  /// whether the server has accounts of its own beside it.
  bool ldap = false, ownAccounts = true;

  /// Whether the server has multi-factor authentication, wants it of everyone,
  /// and whether Ada has it.
  bool mfa = false, mfaRequired = false, mfaOn = false;

  /// Whether Ada may make personal access tokens, and those she has: what each
  /// is for, and whether it works.
  bool hasTokens = false;
  final tokens = <String, (String, bool)>{};

  /// The apps Ada let act for her: what each is called and does. Null when the
  /// server has no such apps.
  Map<String, (String, String)>? apps;

  /// The last sign-in was to go to the directory only.
  bool? ldapOnly;

  /// Ada's password once she changed it.
  String? password;

  /// Where Ada is signed in, by each session's id.
  final devices = <String, Map<String, String>>{
    'phone': {'os': 'iOS', 'platform': 'iPhone', 'browser': 'Unknown/0.0', 'isMobile': 'true'},
    'mac': {'os': 'Mac OS', 'platform': 'Macintosh', 'browser': 'Chrome/143.0'},
  };

  /// When each person's picture changed, and the picture.
  final _pictures = <String, (int, List<int>)>{};

  /// Someone has a new picture, or with [removed], the server's own again.
  void picture(String user, List<int> bytes, {bool removed = false}) {
    final now = DateTime.now().millisecondsSinceEpoch;
    _pictures[user] = (removed ? -now : now, bytes);
    if (user == 'team') {
      _team['last_team_icon_update'] = removed ? 0 : now;
      return _tell('update_team', {'team': jsonEncode(_team)}, '');
    }
    _tell('user_updated', {'user': jsonEncode(_user(user))}, '');
  }

  /// Pictures of people do not load.
  bool noPictures = false;

  /// Matty's plugin is there, which passes notifications on.
  bool notifies = false;

  /// Whether that one can reach Apple already, and how often it was asked.
  bool canNotify = true;
  int askedToNotify = 0;

  /// Which app last asked whether it would get notifications.
  Map<String, String> askedAbout = const {};

  /// The phone it was told about last.
  Map<String, Object?>? phone;

  /// Signing out fails, as when the server is out of reach.
  bool keepsSessions = false;

  /// How often someone signed out.
  int signOuts = 0;

  /// The server ended every session.
  bool ended = false;

  /// Ada's notification settings.
  Map<String, String>? settings;

  /// The groups that can be mentioned. Ada is in the first.
  List<String> groups = const [];

  /// Whether a search finds `post`: by its words, who wrote it, its channel
  /// and its day.
  bool _matches(Map<String, Object?> post, Map<String, Object?> search) {
    final terms = (search['terms']! as String).toLowerCase();
    final message = (post['message']! as String).toLowerCase();
    if (search['is_or_search'] == true) return terms.split(' ').any(message.contains);
    final words = <String>[];
    final day = DateTime.fromMillisecondsSinceEpoch(post['create_at']! as int)
        .toIso8601String()
        .substring(0, 10);
    for (final word in terms.split(' ')) {
      final fits = switch (word.split(':')) {
        ['from', final user] => post['user_id'] == user,
        ['in', final channel] => post['channel_id'] == channel.replaceFirst('@cyd', 'dm'),
        ['on', final on] => day == on,
        ['after', final after] => day.compareTo(after) > 0,
        ['before', final before] => day.compareTo(before) < 0,
        _ => null,
      };
      if (fits == null) words.add(word);
      if (fits == false) return false;
    }
    return message.contains(words.join(' '));
  }

  /// How many searches were for every team.
  int everywhere = 0;

  /// The same groups once someone asked for them, with who is in each.
  late final userGroups = <String, (Map<String, Object?>, Set<String>)>{
    for (final name in groups)
      name: (
        {
          'id': name,
          'name': name,
          'display_name': name,
          'source': 'custom',
          'allow_reference': true,
          'delete_at': 0,
        },
        {if (name == groups.first) 'ada', 'bea'},
      ),
  };

  List<Map<String, Object?>> _groupsWith([String? user]) => [
    for (final (group, people) in userGroups.values)
      if (user == null || people.contains(user)) {...group, 'member_count': people.length},
  ];

  /// The channels Ada is in.
  final _channels = {
    'town': ('O', 'Town Square'),
    'design': ('O', 'Design'),
    'hiring': ('P', 'Hiring'),
    'dm': ('D', ''),
  };

  /// The ones she can join.
  final _others = {'lunch': ('O', 'Lunch'), 'support': ('O', 'Support')};
  final _purposes = {'lunch': 'Who is eating where', 'support': 'Questions from customers'};

  /// A channel's messages wait for this when it opens, and those pinned in it.
  Future<void>? messages;

  /// Held back until then: what is sent later.
  Future<void>? planned;

  /// The list of channels waits for this, and the list of people for the other.
  Future<void>? channels, people;

  /// Whether it refuses new members and changes to Ada's settings, and pages of
  /// a channel's messages.
  bool refuses = false, refusesPages = false;

  /// A channel whose messages and files the server cannot give.
  String broken = '';

  /// Those that were archived.
  final _archived = <String, (String, String)>{};

  final _headers = <String, String>{};
  final _updated = <String, int>{};

  /// Who is in each channel with Ada, other than everyone.
  final _members = <String, Set<String>>{};

  /// Someone is not in a channel.
  void without(String channel, String user) =>
      _members[channel] = _in(channel).difference({user, 'ada'});

  Set<String> _in(String channel) => {
    ...?_members[channel],
    if (!_members.containsKey(channel)) ...const {'bea', 'cyd'},
    if (_channels.containsKey(channel)) 'ada',
  };

  Iterable<Map<String, Object?>> _pinned(String channel) =>
      _posts.where((post) => post['channel_id'] == channel && post['is_pinned'] == true);

  Map<String, Object?> _member(String channel, String user) => {
    'channel_id': channel,
    'user_id': user,
    // Only its own people write in Support.
    'roles': channel == 'support' ? 'reader' : 'channel_user',
    'msg_count': 1 << 20,
    'msg_count_root': 1 << 20,
    'last_viewed_at': DateTime.now().millisecondsSinceEpoch,
    'notify_props': notify(channel),
    'scheme_admin': _admins[channel]?.contains(user) ?? false,
  };

  /// Who the admins of each channel are.
  final _admins = <String, Set<String>>{};

  final _favorites = <String>{};

  /// Ada's sections as she changed them: their names, settings and channels by
  /// id. Those she made are here from the start, the others once she changes
  /// them.
  final sections = <String, Map<String, Object?>>{};
  List<String> _sectionOrder = ['favorites', 'channels', 'direct_messages'];

  List<Map<String, Object?>> get _categories {
    List<String> ids(String section) => [...?sections[section]?['channel_ids'] as List?];
    final placed = {
      ..._favorites,
      for (final id in _sectionOrder)
        if (id.startsWith('made')) ...ids(id),
    };
    return [
      for (final id in _sectionOrder)
        {
          'team_id': 'team',
          'user_id': 'ada',
          'type': id.startsWith('made') ? 'custom' : id,
          'display_name': switch (id) {
            'favorites' => 'Favorites',
            'channels' => 'Channels',
            _ => 'Direct Messages',
          },
          ...?sections[id],
          'id': id,
          'channel_ids': switch (id) {
            'favorites' => [..._favorites],
            'channels' || 'direct_messages' =>
              {
                // In the order she gave them, then the rest.
                ...ids(id).where((channel) => _channels.containsKey(channel)),
                ..._channels.keys,
              }.where((channel) {
                final direct = channel == 'dm' || channel.startsWith('dm-');
                return !placed.contains(channel) && direct == (id == 'direct_messages');
              }).toList(),
            _ => ids(id),
          },
        },
    ];
  }

  void _changeSection(Map<String, Object?> section) {
    final id = section['id']! as String;
    sections[id] = section;
    if (id == 'favorites') {
      _favorites
        ..clear()
        ..addAll((section['channel_ids']! as List).cast());
    }
  }

  /// Ada's notification settings for a channel.
  Map<String, Object?> notify(String channel) => _notify[channel] ??= {'mark_unread': 'all'};
  final _notify = <String, Map<String, Object?>>{};

  /// The channels Ada has not read.
  final unseen = {'design'};

  /// The kind of license the server has, such as `enterprise`, or none.
  String license = '';

  /// What each channel keeps at its top.
  final bookmarks = <String, List<Map<String, Object?>>>{};

  /// Design keeps two links and a file. Bookmarks need a license.
  void keepBookmarks() {
    license = 'professional';
    bookmarks['design'] = [
      _bookmark('design', {'display_name': 'Style guide', 'link_url': 'https://example.com/style'}),
      _bookmark('design', {
        'display_name': 'Roadmap for the first half of the year',
        'link_url': 'https://example.com/roadmap',
        'emoji': 'rocket',
      }),
      _bookmark('design', {'display_name': 'Launch plan', 'type': 'file', 'file_id': 'plan'}),
    ];
  }

  Map<String, Object?> _bookmark(String channel, Map<String, Object?> made) => {
    'type': 'link',
    ...made,
    'id': 'bookmark${_bookmarksMade++}',
    'channel_id': channel,
    'create_at': 1,
    'delete_at': 0,
    'sort_order': bookmarks[channel]?.length ?? 0,
    if (made['file_id'] case final String file) 'file': _info(file),
  };
  int _bookmarksMade = 0;

  /// Whether messages can be reported. That needs the highest license.
  void takeReports() => license = 'advanced';

  /// The reports sent, with the message each is about.
  final reports = <(String, Object?)>[];

  /// Whether Ada is in a second team, Lab.
  bool hasLab = false;

  /// Who is in Ada's first team, and who is an admin of it.
  final teamPeople = {..._users.keys};
  final _teamAdmins = <String>{};

  /// The addresses that were sent an invite.
  final emailed = <String>[];

  Map<String, Object?> _teamMember(String team, String user) => {
    'team_id': team,
    'user_id': user,
    'roles': _teamAdmins.contains(user) ? 'team_user team_admin' : 'team_user',
    'delete_at': 0,
  };

  static const _lab = {
    'id': 'bench',
    'team_id': 'lab',
    'type': 'O',
    'name': 'bench',
    'display_name': 'Bench',
    'purpose': '',
    'last_post_at': 0,
    'total_msg_count': 0,
    'total_msg_count_root': 0,
    'create_at': 1,
    'update_at': 1,
    'delete_at': 0,
  };

  /// Someone is typing in a channel, or in the thread [root].
  void type(String user, String channel, {String root = ''}) =>
      _tell('typing', {'user_id': user, 'parent_id': root}, channel);

  /// The id of the message that came last.
  String get last => _posts.last['id']! as String;

  /// What a message says.
  String message(String id) => _posts.firstWhere((post) => post['id'] == id)['message']! as String;

  /// Someone else sends a message, perhaps with a file, or in a thread, or
  /// with what the server read from its link in [embeds] and [images], or for
  /// the people in [mentions].
  String say(
    String user,
    String channel,
    String text, {
    String root = '',
    (String, List<int>)? file,
    DateTime? at,
    List<Map<String, Object?>> embeds = const [],
    Map<String, Object?> images = const {},
    List<String> mentions = const [],
    List<Map<String, Object?>> cards = const [],
    Map<String, Object?> props = const {},
    Map<String, Object?> metadata = const {},
    String type = '',
  }) {
    final id = 'said$_started-${_posts.length}';
    final post = _post(id, user, channel, text, at ?? DateTime.now(), root: root);
    post['type'] = type;
    post['metadata'] = {'embeds': embeds, 'images': images, ...metadata};
    post['props'] = {
      ...props,
      if (cards.isNotEmpty) 'attachments': cards,
      // Those the server found, also when Ada is not in them.
      'channel_mentions': {
        for (final MapEntry(key: id, value: (_, name)) in {..._channels, ..._others}.entries)
          if (text.contains('~$id')) id: {'display_name': name},
      },
    };
    if (file != null) {
      final fileId = 'file${_files.length}';
      _files[fileId] = file;
      post['file_ids'] = [fileId];
      post['metadata'] = {
        'files': [_info(fileId, id)],
      };
    }
    _posts.add(post);
    final (kind, name) = _channels[channel] ?? ('O', 'Bench');
    _tell('posted', {
      'post': jsonEncode(post),
      'channel_type': kind,
      'channel_display_name': name,
      'sender_name': '@$user',
      'team_id': channel == 'bench' ? 'lab' : 'team',
      if (mentions.isNotEmpty) 'mentions': jsonEncode(mentions),
    }, channel);
    return id;
  }

  /// The message of the webhook called Alerts.
  String get _hooked =>
      _posts.lastWhere((post) => '${post['message']}'.contains('db-2**'))['id']! as String;

  /// Messages in Design that matter, from Bea and from Ada.
  void prioritize() {
    license = 'professional';
    Map<String, Object?> asking(String label) => {
      'priority': {'priority': label, 'requested_ack': true},
    };
    say('bea', 'design', 'The office is closed on Friday.', metadata: asking('important'));
    say('bea', 'design', 'Do not deploy before noon.', metadata: asking('urgent'));
    say('ada', 'design', 'Please read the new rules, @bea and @cyd.', metadata: asking(''));
    acknowledge('cyd', _posts[_posts.length - 2]['id']! as String);
  }

  /// [user] acknowledges a message, or takes that back with 0 for [at].
  Map<String, Object?> acknowledge(String user, String id, {int? at}) {
    final ack = {
      'user_id': user,
      'post_id': id,
      'acknowledged_at': at ?? DateTime.now().millisecondsSinceEpoch,
    };
    final post = _posts.firstWhere((post) => post['id'] == id);
    final metadata = post['metadata']! as Map<String, Object?>;
    final others = (metadata['acknowledgements'] as List? ?? const []).where(
      (other) => (other as Map)['user_id'] != user,
    );
    metadata['acknowledgements'] = [...others, if (at != 0) ack];
    _tell(at == 0 ? 'post_acknowledgement_removed' : 'post_acknowledgement_added', {
      'acknowledgement': jsonEncode(ack),
    }, post['channel_id']! as String);
    return ack;
  }

  /// A webhook that [maker] made posts as [name], with a picture at [icon].
  void hook(
    String maker,
    String channel,
    String text, {
    String? name,
    String? icon,
    String root = '',
    List<String> mentions = const [],
  }) => say(
    maker,
    channel,
    text,
    root: root,
    mentions: mentions,
    props: {'from_webhook': 'true', 'override_username': ?name, 'override_icon_url': ?icon},
  );

  /// Three webhooks, a bot and an AI agent say something in Design, and a
  /// webhook in Cyd's direct message.
  void integrate() {
    hook('ada', 'design', 'Build 1843 passed.', name: 'Builds', icon: '$address/ci.png');
    hook(
      'ada',
      'design',
      'Disk space is low on **db-2**, @ada.',
      name: 'Alerts',
      mentions: ['ada'],
    );
    hook('cyd', 'design', 'The backup is done.', icon: 'http://127.0.0.1:${_http.port}/ci.png');
    say('ada', 'design', 'I will look at the disk.');
    say('helper', 'design', 'The standup starts in ten minutes.');
    say(
      'ada',
      'design',
      'The disk of db-2 filled up with old backups.',
      props: {'ai_generated_by': 'helper', 'ai_generated_by_username': 'helper'},
    );
    say('ada', 'design', 'I deleted them.', embeds: [quote(_hooked)]);
    hook('cyd', 'dm', 'Your report is ready.', name: 'Reports');
  }

  /// Files wait for this before they are taken.
  Completer<void>? holdFiles;

  /// Whether messages can carry files.
  bool takesFiles = true;

  /// Whether the server offers emoji to choose from.
  bool offersEmoji = true;

  /// How many different emoji a message can have.
  int mostReactions = 50;

  /// How often someone asked for `/ci.png`, which is a white tick on green.
  int iconsAsked = 0;
  static final _tick = base64Decode(
    'iVBORw0KGgoAAAANSUhEUgAAADAAAAAwCAMAAABg3Am1AAAABlBMVEUupE/////er4qmAAAAUElEQVR42u2TMQIA'
    'IQjD6P8/fZMebs2Ai81qOhShKoSHkUR9lBAMCAam/YkCx7Pn/4JToCtW4SaZA9qaPdAl+gNVp2CCfdfkBuGb4VcZ'
    'whU+52kArappDuYAAAAASUVORK5CYII=',
  );

  /// An integration's message with buttons and a menu, in Design.
  void offerDeploy({DateTime? at}) => say(
    'bea',
    'design',
    '',
    at: at,
    cards: [
      {
        'title': 'Deploy 1842',
        'text': 'Ready to go to production.',
        'actions': [
          {'id': 'approve', 'name': 'Approve', 'type': 'button', 'style': 'good'},
          {'id': 'plan', 'name': 'Plan', 'type': 'button', 'style': 'primary'},
          {'id': 'reject', 'name': 'Reject', 'type': 'button', 'style': 'danger'},
          {'id': 'assign', 'name': 'Assign to', 'type': 'select', 'data_source': 'users'},
          {
            'id': 'where',
            'name': 'Where',
            'type': 'select',
            'options': [
              {'text': 'Staging', 'value': 'staging'},
              {'text': 'Production', 'value': 'production'},
            ],
          },
        ],
      },
    ],
  );

  /// What the user pressed, and what they sent with forms.
  final pressed = <String>[];
  final sent = <Map<String, Object?>>[];

  (int, Object) _press(String post, String action, Map<String, Object?> body) {
    pressed.add([action, ?body['selected_option']].join(' '));
    final channel = _posts.firstWhere((other) => other['id'] == post)['channel_id']! as String;
    if (action == 'reject') {
      return (400, {'id': 'action', 'message': 'The integration is asleep.', 'status_code': 400});
    }
    if (action == 'plan') {
      openForm('press${pressed.length}');
      return (200, {'status': 'OK', 'trigger_id': 'press${pressed.length}'});
    }
    whisper(channel, action == 'approve' ? 'You approved 1842.' : 'Done: ${pressed.last}.');
    return (200, {'status': 'OK', 'trigger_id': 'other'});
  }

  /// Answers only the user.
  void whisper(String channel, String text, {String root = ''}) => _tell('ephemeral_message', {
    'post': jsonEncode({
      ..._post('whisper${_whispers++}', 'bea', channel, text, DateTime.now(), root: root),
      'type': 'system_ephemeral',
    }),
  }, channel);
  int _whispers = 0;

  /// What it says when [text] mentions someone who is not in the channel.
  void missed(String channel, String user) => _tell('ephemeral_message', {
    'post': jsonEncode({
      ..._post('missed$user', 'bea', channel, '@$user is not in here.', DateTime.now()),
      'type': 'system_ephemeral',
      'props': {
        'add_channel_member': {
          'not_in_channel_user_ids': [user],
        },
      },
    }),
  }, channel);

  /// Whether it wants a question before a message notifies a whole channel, and
  /// how many more than the made-up people are in each.
  bool asksFirst = false;
  int crowd = 0;

  /// What the next search for people to mention waits for.
  Future<void>? looking;

  /// Ada writes a draft on another device, or sends it from there when [text]
  /// is empty.
  void draft(String channel, String text, {List<String> files = const []}) {
    final now = DateTime.now().millisecondsSinceEpoch;
    _tell(text.isEmpty ? 'draft_deleted' : 'draft_updated', {
      'draft': jsonEncode({
        'user_id': 'ada',
        'channel_id': channel,
        'root_id': '',
        'message': text,
        'file_ids': files,
        'create_at': now,
        'update_at': now,
        'delete_at': 0,
      }),
    }, channel);
  }

  /// The slash commands Ada ran, with where, and what the next one waits for.
  final commands = <Map<String, Object?>>[];
  Future<void>? running;

  /// What Ada changes about herself is not answered before this.
  Future<void>? changing;

  /// What the server knows of slash commands beside Mattermost's own, with what
  /// goes after them.
  static const _commands = {
    'deploy': ('[where] [build]', 'Deploy a build', ['production', 'staging']),
    'plan': ('', 'Plan a release', <String>[]),
    'shrug': ('[message]', 'Shrug in the server’s words', <String>[]),
    'shortcuts': ('', 'Not for phones', <String>[]),
  };

  static List<Map<String, Object?>> _suggest(String line) {
    final typed = line.substring(1);
    return [
      for (final MapEntry(key: name, value: (hint, about, places)) in _commands.entries) ...[
        if (name.startsWith(typed)) {'Complete': name, 'Hint': hint, 'Description': about},
        for (final place in places)
          if (typed.startsWith('$name ') && '$name $place'.startsWith(typed))
            {'Complete': '$name $place', 'Hint': '[build]', 'Description': 'Deploy to $place'},
      ],
    ];
  }

  (int, Object) _run(Map<String, Object?> body) {
    commands.add(body);
    final [name, ...rest] = (body['command']! as String).substring(1).split(' ');
    final channel = body['channel_id']! as String;
    final trigger = 'command${commands.length}';
    switch (name) {
      case 'deploy':
        whisper(channel, 'Deploying ${rest.join(' ')}.', root: body['root_id'] as String? ?? '');
      case 'me':
        _write({'channel_id': channel, 'message': '*${rest.join(' ')}*'});
      case 'plan':
        openForm(trigger);
      case 'join':
        return (200, {'goto_location': '/example/channels/${rest.first}'});
      case 'app':
        return (200, {'ephemeral_text': 'The app says hello.'});
      case _:
        return (
          404,
          {
            'id': 'api.command.execute_command.not_found.app_error',
            'message': "Command with a trigger of '$name' not found.",
            'status_code': 404,
          },
        );
    }
    return (200, {'trigger_id': trigger, 'goto_location': ''});
  }

  /// Sends a form to every device of the user, for the one that made [trigger].
  void openForm(String trigger) => _tell('open_dialog', {
    'dialog': jsonEncode({
      'trigger_id': trigger,
      'url': 'https://ci.example.com/plan',
      'dialog': _form(1),
    }),
  }, '');

  static Map<String, Object?> _form(int step, {bool everyone = false}) => {
    'callback_id': 'plan',
    'state': 'step $step',
    'title': step == 1 ? 'Plan the release' : 'Plan the rollout',
    'introduction_text': step == 1 ? 'Build **1842** goes out.' : '',
    'submit_label': step == 1 ? 'Next' : 'Plan it',
    'source_url': 'https://ci.example.com/form',
    'notify_on_cancel': true,
    'elements': step == 1
        ? [
            {'display_name': 'Name', 'name': 'name', 'type': 'text', 'min_length': 3},
            {
              'display_name': 'Tickets',
              'name': 'tickets',
              'type': 'text',
              'subtype': 'number',
              'optional': true,
              'help_text': 'How many it closes.',
            },
            {'display_name': 'Notes', 'name': 'notes', 'type': 'textarea', 'optional': true},
            {
              'display_name': 'Cluster',
              'name': 'cluster',
              'type': 'select',
              'data_source': 'dynamic',
              'data_source_url': 'https://ci.example.com/clusters',
              'placeholder': 'Pick a cluster',
            },
            {
              'display_name': 'Reviewers',
              'name': 'reviewers',
              'type': 'select',
              'data_source': 'users',
              'multiselect': true,
              'optional': true,
            },
            {'display_name': 'Day', 'name': 'day', 'type': 'date', 'default': '2027-01-11'},
            {
              'display_name': 'Start',
              'name': 'start',
              'type': 'datetime',
              'optional': true,
              'default': '2027-01-11T09:30:00Z',
            },
          ]
        : [
            {
              'display_name': 'Rollout',
              'name': 'rollout',
              'type': 'radio',
              'default': everyone ? 'all' : 'staged',
              'refresh': true,
              'options': [
                {'text': 'A tenth first', 'value': 'staged'},
                {'text': 'Everyone at once', 'value': 'all'},
              ],
            },
            if (everyone)
              {
                'display_name': 'I am sure',
                'name': 'sure',
                'type': 'bool',
                'placeholder': 'There is no way back.',
              },
          ],
  };

  Object _submit(Map<String, Object?> body) {
    sent.add(body);
    final values = body['submission']! as Map<String, Object?>;
    if (body['cancelled'] == true) return const <String, Object?>{};
    if (body['type'] == 'refresh') {
      return {'type': 'form', 'form': _form(2, everyone: values['rollout'] == 'all')};
    }
    if (values['name'] == 'taken') {
      return {
        'error': 'That did not work.',
        'errors': {'name': 'Another release has this name.'},
      };
    }
    return body['state'] == 'step 1' ? {'type': 'form', 'form': _form(2)} : const {};
  }

  Object _clusters(Map<String, Object?> body) {
    final query = (body['submission']! as Map<String, Object?>)['query'] as String? ?? '';
    return {
      'items': [
        for (final name in ['Amsterdam', 'Mumbai', 'Oslo'])
          if (name.toLowerCase().contains(query.toLowerCase()))
            {'text': name, 'value': name.toLowerCase()},
      ],
    };
  }

  /// A link to a message, and what the server adds to one that has it.
  String linkTo(String post) => '$address/example/pl/$post';
  Map<String, Object?> quote(String id) {
    final post = _posts.firstWhere((post) => post['id'] == id);
    final (kind, name) = _channels[post['channel_id']]!;
    return {
      'type': 'permalink',
      'url': '',
      'data': {
        'post_id': id,
        'post': post,
        'team_name': 'example',
        'channel_display_name': name,
        'channel_type': kind,
        'channel_id': post['channel_id'],
      },
    };
  }

  Map<String, Object?> _channel(String id) {
    final (kind, name) = (_channels[id] ?? _others[id] ?? _archived[id])!;
    final posts = _posts.where((post) => post['channel_id'] == id);
    return {
      'id': id,
      'team_id': kind == 'D' ? '' : 'team',
      'type': kind,
      'name': switch (id) {
        'dm' => 'ada__cyd',
        'town' => 'town-square',
        _ when kind == 'D' => 'ada__${id.substring(3)}',
        _ => id,
      },
      'display_name': name,
      'purpose': _purposes[id] ?? '',
      'header': _headers[id] ?? '',
      'last_post_at': posts.isEmpty ? 0 : posts.last['create_at'],
      'last_root_post_at': posts.isEmpty ? 0 : posts.last['create_at'],
      'total_msg_count': posts.length,
      'total_msg_count_root': posts.length,
      'create_at': DateTime(2026, 8, 3).millisecondsSinceEpoch,
      'update_at': _updated[id] ?? 1,
      'delete_at': _archived.containsKey(id) ? 2 : 0,
    };
  }

  static List<Map<String, Object?>> _byTime(Iterable<Map<String, Object?>> posts) =>
      posts.toList()..sort((a, b) => (a['create_at']! as int).compareTo(b['create_at']! as int));

  Map<String, Object?> _list(Iterable<Map<String, Object?>> posts) => {
    'order': [for (final post in _byTime(posts).reversed) post['id']],
    'posts': {
      for (final post in posts)
        post['id']: {
          ...post,
          'reply_count': _posts.where((other) => other['root_id'] == post['id']).length,
        },
    },
    'next_post_id': '',
    'prev_post_id': '',
  };

  /// Tells everyone connected, as a server does.
  void _tell(String event, Map<String, Object?> data, String channel) {
    for (final (index, socket) in _sockets.indexed) {
      socket.add(
        jsonEncode({
          'event': event,
          'data': data,
          'broadcast': {'channel_id': channel, 'team_id': '', 'user_id': ''},
          'seq': ++_seqs[index],
        }),
      );
    }
  }

  final _seqs = <int>[];

  Future<void> _answer(HttpRequest request) async {
    final path = request.uri.path.replaceFirst('/api/v4/', '');
    if (secret != null && request.headers.value('X-Mattermost-Preauth-Secret') != secret) {
      request.response
        ..statusCode = 403
        ..headers.set('x-reject-reason', 'pre-auth');
      return request.response.close().ignore();
    }
    if (path == 'websocket') {
      final socket = await WebSocketTransformer.upgrade(request);
      _sockets.add(socket);
      _seqs.add(0);
      socket
        ..add(
          jsonEncode({
            'event': 'hello',
            'data': {'connection_id': 'c$_started', 'server_version': '10.5.0'},
            'broadcast': <String, Object?>{},
            'seq': 0,
          }),
        )
        ..listen((message) {
          final asked = jsonDecode(message as String) as Map<String, Object?>;
          socket.add(jsonEncode({'status': 'OK', 'seq_reply': asked['seq']}));
        });
      return;
    }
    if (request.uri.path == '/oauth/gitlab/login') {
      // As the real page does once someone has signed in.
      final token = request.uri.queryParameters['desktop_token'];
      final link =
          'mattermost://localhost:${_http.port}/login/desktop'
          '?client_token=$token&server_token=handed';
      request.response
        ..headers.contentType = ContentType.html
        ..write('<p>Signed in.</p><script>window.location.href = "$link"</script>');
      return request.response.close().ignore();
    }
    if (path.startsWith('files') && path != 'files/search') return _file(request, path);
    if (path == '/ci.png' || path.startsWith('emoji/') && path.endsWith('/image')) {
      request.response
        ..headers.contentType = ContentType('image', 'png')
        ..add(_tick);
      iconsAsked++;
      return request.response.close().ignore();
    }
    if (path.split('/') case ['users', final user, 'image'] when request.method != 'DELETE') {
      return _image(request, user == 'me' ? 'ada' : user);
    }
    if (path == 'teams/team/image' && request.method != 'DELETE') {
      return _image(request, 'team');
    }
    final sent = await utf8.decodeStream(request);
    final body = sent.startsWith('{') || sent.startsWith('[')
        ? jsonDecode(sent)
        : int.tryParse(sent);
    if (path.endsWith('/posts/unread') || path.endsWith('/pinned')) await messages;
    if (path.endsWith('/teams/team/channels')) await channels;
    if (path == 'users') await people;
    if (path.startsWith('posts/scheduled/')) await planned;
    if (path.endsWith('commands/execute')) await running;
    if (path.endsWith('status/custom') || path.endsWith('/patch')) await changing;
    if (path.endsWith('users/autocomplete')) await looking;
    final (status, answer) = _route(request, path, body);
    if (_log) stdout.writeln('$status ${request.method} ${request.uri}');
    request.response
      ..statusCode = status
      ..headers.contentType = ContentType.json
      ..write(jsonEncode(answer));
    await request.response.close();
  }

  /// Each file's name and contents, by id.
  final _files = <String, (String, List<int>)>{
    'plan': (
      'Launch plan.csv',
      utf8.encode('Step,Owner,Day\nIcons,Bea,Monday\nPage,Cyd,Tuesday\nLaunch,Ada,Friday\n'),
    ),
  };

  /// The name and contents of the file a form sends.
  Future<(String, List<int>)> _sent(HttpRequest request) async {
    final parts = await request.fold(BytesBuilder(), (all, some) => all..add(some));
    // One character for each byte, so that text finds its way in them.
    final text = latin1.decode(parts.takeBytes());
    final name = RegExp('filename="([^"]+)"').firstMatch(text)!;
    final boundary = '\r\n--${request.headers.contentType!.parameters['boundary']}';
    final from = text.indexOf('\r\n\r\n', name.end) + 4;
    return (name[1]!, latin1.encode(text.substring(from, text.indexOf(boundary, from))));
  }

  Future<void> _image(HttpRequest request, String user) async {
    final response = request.response;
    if (request.method == 'POST') {
      picture(user, (await _sent(request)).$2);
      response
        ..headers.contentType = ContentType.json
        ..write('{"status":"OK"}');
    } else if (_pictures[user] case (_, final bytes) when !noPictures) {
      response
        ..headers.contentType = ContentType('image', 'png')
        ..add(bytes);
    } else {
      response.statusCode = 404;
    }
    if (_log) stdout.writeln('${response.statusCode} ${request.method} ${request.uri}');
    await response.close();
  }

  Future<void> _file(HttpRequest request, String path) async {
    final response = request.response;
    if (request.method == 'POST') {
      final sent = await _sent(request);
      await holdFiles?.future;
      final id = 'file${_files.length}';
      _files[id] = sent;
      response
        ..statusCode = 201
        ..headers.contentType = ContentType.json
        ..write(
          jsonEncode({
            'file_infos': [_info(id)],
            'client_ids': <String>[],
          }),
        );
    } else if (path.split('/') case [_, final id, 'info']) {
      response
        ..statusCode = _files.containsKey(id) ? 200 : 404
        ..headers.contentType = ContentType.json
        ..write(jsonEncode(_files.containsKey(id) ? _info(id) : {'id': 'none', 'message': 'Gone'}));
    } else {
      final id = path.split('/')[1];
      response
        ..headers.contentType = .parse(_info(id)['mime_type']! as String)
        ..add(_files[id]!.$2);
    }
    if (_log) stdout.writeln('${response.statusCode} ${request.method} ${request.uri}');
    await response.close();
  }

  Map<String, Object?> _info(String id, [String post = '']) {
    final (name, bytes) = _files[id]!;
    final kind = name.split('.').last.toLowerCase();
    final picture = const ['png', 'jpg', 'jpeg', 'gif'].contains(kind);
    return {
      'id': id,
      'post_id': post,
      'name': name,
      'extension': kind,
      'size': bytes.length,
      'mime_type': picture ? 'image/$kind' : 'application/octet-stream',
      'width': picture ? 800 : 0,
      'height': picture ? 600 : 0,
      'has_preview_image': picture,
    };
  }

  (int, Object?) _route(HttpRequest request, String path, Object? body) {
    const done = {'status': 'OK'};
    (int, Object?) refused(int status, String id, String message) =>
        (status, {'id': id, 'message': message, 'status_code': status});

    // It still says who asks, how to sign in, and takes the setup.
    if (mfaRequired && !mfaOn && path.startsWith('teams') ||
        mfaRequired && !mfaOn && path.startsWith('users/me/')) {
      return refused(403, 'api.context.mfa_required.app_error', 'Set up MFA.');
    }

    if (body case {'login_id': final String login, 'password': final String password}) {
      ldapOnly = body['ldap_only'] == true;
      if (password != 'right' || !const ['ada', 'mfa'].contains(login)) {
        return refused(401, 'api.user.login.invalid_credentials_email_username', 'Wrong.');
      }
      if (login == 'mfa' && body['token'] != '123456') {
        return refused(401, 'mfa.validate_token.authenticate.app_error', 'Invalid MFA token.');
      }
      request.response.headers.set('Token', 'secret');
      return (200, _user('ada'));
    }
    if (path == 'users/login/desktop_token') {
      if (body case {'token': 'handed'}) {
        request.response.headers.set('Token', 'secret');
        return (200, _user('ada'));
      }
      return refused(401, 'api.user.login_with_desktop_token.validate.app_error', 'No.');
    }
    final open = path == 'system/ping' || path == 'config/client' || path == 'license/client';
    if (!open && (ended || request.headers.value('Authorization') != 'Bearer secret')) {
      return refused(401, 'api.context.session_expired.app_error', 'Sign in again.');
    }
    if (path == 'users/logout') {
      if (keepsSessions) return refused(503, 'none', 'Busy.');
      signOuts++;
      return (200, done);
    }
    if (path.startsWith('/plugins/dev.karyalabs.matty/api/v1/') && notifies) {
      if (request.method == 'GET') {
        askedToNotify++;
        askedAbout = request.uri.queryParameters;
        return (200, {'ready': canNotify});
      }
      phone = body! as Map<String, Object?>;
      return (200, done);
    }
    if (path == '/oauth/deauthorize') {
      apps!.remove((body! as Map<String, Object?>)['client_id']);
      return (200, done);
    }
    final parts = path.replaceFirst('users/ada/', 'users/me/').split('/');
    return switch ((request.method, parts)) {
      ('GET', ['system', 'ping']) => (200, done),
      (final method, _) when answers.containsKey('$method $path') => (
        200,
        answers['$method $path'],
      ),
      ('GET', ['config', 'client']) => (
        200,
        {
          'Version': '10.5.0',
          'FeatureFlagContentFlagging': '${license == 'advanced'}',
          'EnableSignInWithEmail': '$ownAccounts',
          'EnableSignInWithUsername': '$ownAccounts',
          'EnableLdap': '$ldap',
          'EnableMultifactorAuthentication': '$mfa',
          'EnforceMultifactorAuthentication': '$mfaRequired',
          'EnableUserAccessTokens': '$hasTokens',
          'EnableEmailInvitations': 'true',
          'EnableGuestAccounts': 'true',
          'AllowPersistentNotifications': 'true',
          'PersistentNotificationIntervalMinutes': '5',
          'PersistentNotificationMaxRecipients': '2',
          'EnableCustomGroups': '${groups.isNotEmpty}',
          'EnableOAuthServiceProvider': '${apps != null}',
          'EnableSignUpWithGitLab': 'true',
          'CollapsedThreads': threadsHere,
          'TeammateNameDisplay': namesHere,
          'EnableEmojiPicker': '$offersEmoji',
          'UniqueEmojiReactionLimitPerPost': '$mostReactions',
          'LockTeammateNameDisplay': '$namesLocked',
          'EnableLinkPreviews': '$previewsHere',
          'SiteName': 'Example',
          'PasswordMinimumLength': '10',
          'SendPushNotifications': 'true',
          'MaxPostSize': '4000',
          'MaxFileSize': '${50 * 1024 * 1024}',
          'EnableFileAttachments': '$takesFiles',
          'ScheduledPosts': '$schedules',
          'PostPriority': '$prioritizes',
          'EnableConfirmNotificationsToChannel': '$asksFirst',
          'PasswordRequireNumber': 'true',
          for (final field in ['FirstName', 'LastName', 'Position', 'Picture'])
            'Ldap${field}AttributeSet': '$directory',
          ...config,
        },
      ),
      ('GET', ['license', 'client']) => (
        200,
        {
          'IsLicensed': '${groups.isNotEmpty || license.isNotEmpty || schedules}',
          if (license.isNotEmpty) ...{
            'SkuShortName': license,
            'GuestAccounts': 'true',
            'CustomTermsOfService': 'true',
          },
        },
      ),
      ('GET', ['groups']) => (200, _groupsWith()),
      ('GET', ['users', 'me', 'groups']) => (200, _groupsWith('ada')),
      ('POST', ['groups']) => () {
        final {'group': group as Map<String, Object?>, 'user_ids': people as List} =
            body! as Map<String, Object?>;
        final id = 'group${userGroups.length}';
        userGroups[id] = ({...group, 'id': id, 'delete_at': 0}, {...people.cast<String>()});
        return (201, userGroups[id]!.$1);
      }(),
      ('PUT', ['groups', final id, 'patch']) => () {
        userGroups[id]!.$1.addAll(body! as Map<String, Object?>);
        return (200, userGroups[id]!.$1);
      }(),
      ('GET', ['groups', final id, 'members']) => (
        200,
        {
          'members': [for (final user in userGroups[id]!.$2) _user(user)],
          'total_member_count': userGroups[id]!.$2.length,
        },
      ),
      ('POST' || 'DELETE', ['groups', final id, 'members']) => () {
        final ids = ((body! as Map<String, Object?>)['user_ids']! as List).cast<String>();
        final people = userGroups[id]!.$2;
        request.method == 'POST' ? people.addAll(ids) : people.removeAll(ids);
        return (200, const <Object>[]);
      }(),
      ('DELETE', ['groups', final id]) || ('POST', ['groups', final id, 'restore']) => () {
        userGroups[id]!.$1['delete_at'] = request.method == 'DELETE' ? 1 : 0;
        return (200, done);
      }(),
      ('GET', ['users', 'me']) => (200, {..._user('ada'), 'notify_props': ?settings}),
      ('PUT' || 'DELETE', ['users', 'me' || 'ada', 'status', 'custom']) => () {
        if (refusesProfile) return refused(400, 'none', 'Not now, please.');
        status = body as Map<String, Object?>?;
        _profile['props'] = {if (status != null) 'customStatus': jsonEncode(status)};
        return (200, done);
      }(),
      ('PUT', ['users', 'me' || 'ada', 'patch']) when refuses => refused(501, 'none', 'Not now.'),
      ('PUT', ['users', 'me' || 'ada', 'patch']) => () {
        final change = body! as Map<String, Object?>;
        if (refusesProfile) return refused(400, 'none', 'Not now, please.');
        if (change['notify_props'] case final Map<String, Object?> chosen) {
          settings = chosen.cast();
        } else {
          _profile.addAll(patched = change);
        }
        return (200, {..._user('ada'), 'notify_props': ?settings});
      }(),
      ('POST', ['users', 'me' || 'ada', 'mfa', 'generate']) => (
        200,
        {'secret': 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP', 'qr_code': ''},
      ),
      ('PUT', ['users', 'me' || 'ada', 'mfa']) => () {
        final {'activate': on as bool, 'code': code} = body! as Map<String, Object?>;
        if (on && code != '123456') {
          return refused(401, 'mfa.activate.bad_token.app_error', 'Invalid MFA token.');
        }
        mfaOn = on;
        return (200, done);
      }(),
      ('GET', ['users', 'me' || 'ada', 'oauth', 'apps', 'authorized']) => (
        200,
        [
          for (final MapEntry(key: id, value: (name, description)) in apps!.entries)
            {
              'id': id,
              'name': name,
              'description': description,
              'homepage': 'https://example.com/$id',
            },
        ],
      ),
      ('GET', ['users', 'me' || 'ada', 'tokens']) => (
        200,
        [
          for (final MapEntry(key: id, value: (description, active)) in tokens.entries)
            {'id': id, 'user_id': 'ada', 'description': description, 'is_active': active},
        ],
      ),
      ('POST', ['users', 'me' || 'ada', 'tokens']) => () {
        final description = (body! as Map<String, Object?>)['description']! as String;
        final id = 'token${tokens.length}';
        tokens[id] = (description, true);
        return (200, {'id': id, 'token': 'secret-$id', 'description': description});
      }(),
      ('POST', ['users', 'tokens', final change]) => () {
        final id = (body! as Map<String, Object?>)['token_id']! as String;
        final (description, _) = tokens.remove(id)!;
        if (change != 'revoke') tokens[id] = (description, change == 'enable');
        return (200, done);
      }(),
      ('PUT', ['users', 'me' || 'ada', 'password']) => () {
        final change = body! as Map<String, Object?>;
        if (change['current_password'] != (password ?? 'right')) {
          return refused(
            400,
            'api.user.check_user_password.invalid.app_error',
            'That is not your current password.',
          );
        }
        password = change['new_password']! as String;
        return (200, done);
      }(),
      ('POST', ['users', 'me' || 'ada', 'posts', final id, 'reminder']) => () {
        reminder = (id, (body! as Map<String, Object?>)['target_time']! as int);
        return (200, done);
      }(),
      ('GET', ['users', 'me' || 'ada', 'sessions']) => (
        200,
        [
          for (final (at, MapEntry(:key, :value)) in devices.entries.indexed)
            {
              'id': key,
              'last_activity_at': DateTime.now()
                  .subtract(Duration(minutes: at))
                  .millisecondsSinceEpoch,
              'props': value,
            },
        ],
      ),
      ('POST', ['users', 'me' || 'ada', 'sessions', 'revoke']) => () {
        devices.remove((body! as Map<String, Object?>)['session_id']);
        return (200, done);
      }(),
      ('DELETE', ['users', 'me' || 'ada', 'image']) => () {
        picture('ada', generated, removed: true);
        return (200, done);
      }(),
      ('GET', ['users', 'me', 'preferences']) => (
        200,
        [
          {'user_id': 'ada', 'category': 'direct_channel_show', 'name': 'cyd', 'value': 'true'},
          if (nameFormat case final format?)
            {
              'user_id': 'ada',
              'category': 'display_settings',
              'name': 'name_format',
              'value': format,
            },
          for (final id in _saved)
            {'user_id': 'ada', 'category': 'flagged_post', 'name': id, 'value': 'true'},
          for (final MapEntry(key: (category, name), :value) in preferences.entries)
            {'user_id': 'ada', 'category': category, 'name': name, 'value': value},
        ],
      ),
      ('GET', ['users', 'me', 'teams']) => (
        200,
        [
          _team,
          if (hasLab) {'id': 'lab', 'name': 'lab', 'display_name': 'Lab', 'type': 'O'},
        ],
      ),
      ('GET', ['teams']) => (
        200,
        [
          for (final (id, name, about) in const [
            ('team', 'Example', ''),
            ('lab', 'Lab', 'Experiments, and what came of them'),
          ])
            {
              'id': id,
              'name': id,
              'display_name': name,
              'description': about,
              'type': 'O',
              'allow_open_invite': true,
            },
        ],
      ),
      ('POST', ['teams', 'members', 'invite'])
          when request.uri.queryParameters['invite_id'] != 'labcode' =>
        refused(400, 'api.team.add_user_to_team.invalid_invite_id.app_error', 'No such invite.'),
      ('POST', ['teams', 'members', 'invite'] || ['teams', 'lab', 'members']) => () {
        hasLab = true;
        return (201, _teamMember('lab', 'ada'));
      }(),
      ('DELETE', ['teams', 'lab', 'members', 'ada']) => () {
        hasLab = false;
        return (200, done);
      }(),
      ('GET', ['teams', 'team']) => (200, {..._team}),
      ('DELETE', ['teams', 'team', 'image']) => () {
        picture('team', const [], removed: true);
        return (200, done);
      }(),
      ('PUT', ['teams', 'team', 'patch']) => () {
        _team.addAll(body! as Map<String, Object?>);
        return (200, _team);
      }(),
      ('POST', ['teams', 'team', 'regenerate_invite_id']) => () {
        _team['invite_id'] = '${_team['invite_id']}2';
        return (200, _team);
      }(),
      // The only team there is to make.
      ('POST', ['teams']) => () {
        hasLab = true;
        return (201, {'id': 'lab', 'name': 'lab', 'display_name': 'Lab', 'type': 'O'});
      }(),
      ('GET', ['teams', 'team', 'members']) => (
        200,
        [for (final user in teamPeople) _teamMember('team', user)],
      ),
      ('POST', ['teams', 'team', 'members', 'batch']) => () {
        final added = [
          for (final member in (body! as List).cast<Map<String, Object?>>())
            member['user_id']! as String,
        ];
        teamPeople.addAll(added);
        return (
          201,
          [
            for (final id in added) {'user_id': id},
          ],
        );
      }(),
      ('PUT', ['teams', 'team', 'members', final id, 'roles']) => () {
        final roles = (body! as Map<String, Object?>)['roles']! as String;
        roles.contains('team_admin') ? _teamAdmins.add(id) : _teamAdmins.remove(id);
        return (200, done);
      }(),
      ('DELETE', ['teams', 'team', 'members', final id]) => () {
        teamPeople.remove(id);
        return (200, done);
      }(),
      ('POST', ['teams', 'team', 'invite' || 'invite-guests', 'email']) => () {
        final addresses = switch (body!) {
          {'emails': final List<Object?> emails} => emails.cast<String>(),
          final list => (list as List).cast<String>(),
        };
        final sent = addresses.where((address) => address != 'bea@example.com');
        emailed.addAll(sent);
        return (
          200,
          [
            for (final address in addresses)
              {
                'email': address,
                if (!sent.contains(address))
                  'error': {'id': 'already', 'message': 'This person is already a team member.'},
              },
          ],
        );
      }(),
      ('GET', ['users', 'me', 'teams', 'lab', 'channels']) => (200, [_lab]),
      ('GET', ['users', 'me', 'teams', 'lab', 'channels', 'members']) => (
        200,
        [_member('bench', 'ada')],
      ),
      ('GET', ['users', 'me', 'teams', 'lab', 'channels', 'categories']) => (
        200,
        {
          'categories': [
            {
              'id': 'lab-channels',
              'team_id': 'lab',
              'user_id': 'ada',
              'type': 'channels',
              'display_name': 'Channels',
              'channel_ids': ['bench'],
            },
          ],
          'order': ['lab-channels'],
        },
      ),
      ('PUT', ['channels', final id, 'members', 'ada' || 'me', 'notify_props']) => () {
        notify(id).addAll(body! as Map<String, Object?>);
        return (200, done);
      }(),
      ('GET', ['users', 'me', 'teams', 'team', 'channels']) => (
        200,
        [for (final id in _channels.keys) _channel(id)],
      ),
      ('GET', ['users', 'me', 'teams', 'team', 'channels', 'members']) => (
        200,
        [
          for (final id in _channels.keys)
            {
              'channel_id': id,
              'user_id': 'ada',
              'msg_count': unseen.contains(id) ? 0 : 1 << 20,
              'msg_count_root': unseen.contains(id) ? 0 : 1 << 20,
              'last_viewed_at': unseen.contains(id) ? 1 : DateTime.now().millisecondsSinceEpoch,
              'notify_props': notify(id),
            },
        ],
      ),
      ('GET', ['users', 'me', 'teams', 'team', 'channels', 'categories']) => (
        200,
        {
          'categories': _categories,
          'order': [for (final category in _categories) category['id']],
        },
      ),
      ('POST', ['users', 'me', 'teams', 'team', 'channels', 'categories']) => () {
        final id = 'made${sections.length}';
        sections[id] = body! as Map<String, Object?>;
        _sectionOrder.insert(1, id);
        return (201, _categories.firstWhere((category) => category['id'] == id));
      }(),
      ('PUT', ['users', 'me', 'teams', 'team', 'channels', 'categories']) => () {
        (body! as List).cast<Map<String, Object?>>().forEach(_changeSection);
        return (200, body);
      }(),
      ('PUT', ['users', 'me', 'teams', 'team', 'channels', 'categories', 'order']) => () {
        _sectionOrder = (body! as List).cast<String>().toList();
        return (200, body);
      }(),
      ('DELETE', ['users', 'me', 'teams', 'team', 'channels', 'categories', final id]) => () {
        sections.remove(id);
        _sectionOrder.remove(id);
        return (200, done);
      }(),
      ('GET', ['emoji']) => (200, const <Object>[]),
      ('GET', ['users']) => (
        200,
        [
          for (final id in _users.keys.where((id) => id != 'helper'))
            if (switch (request.uri.queryParameters) {
              {'in_channel': final channel} => _in(channel).contains(id),
              {'not_in_channel': final channel} => !_in(channel).contains(id),
              {'in_team': 'team'} => teamPeople.contains(id),
              {'not_in_team': 'team'} => !teamPeople.contains(id),
              _ => true,
            })
              _user(id),
        ],
      ),
      ('GET', ['users', 'autocomplete']) => () {
        final {'name': name, 'in_channel': channel} = request.uri.queryParameters;
        final found = _users.keys.where((id) => id.startsWith(name));
        return (
          200,
          {
            'users': found.where(_in(channel).contains).map(_user).toList(),
            'out_of_channel': found.where((id) => !_in(channel).contains(id)).map(_user).toList(),
          },
        );
      }(),
      ('POST', ['users', 'usernames']) => (
        200,
        [
          for (final name in body! as List)
            if (_users.containsKey(name)) _user(name as String),
        ],
      ),
      ('GET', ['teams', 'team', 'channels', 'name', final name])
          when _others.containsKey(name) || _channels.containsKey(name) =>
        (200, _channel(name)),
      ('POST', ['users', 'ids']) => (
        200,
        [
          for (final id in body! as List)
            if (_users.containsKey(id)) _user(id as String),
        ],
      ),
      ('POST', ['users', 'status', 'ids']) => (
        200,
        [
          for (final id in body! as List)
            {'user_id': id, 'status': id == 'bea' ? 'online' : 'away'},
        ],
      ),
      ('GET', ['channels', _, 'posts'])
          when refusesPages && request.uri.queryParameters.containsKey('before') =>
        refused(501, 'none', 'Not now.'),
      ('GET', ['users', 'me', 'channels', final id, 'posts', 'unread']) when id == broken =>
        refused(501, 'none', 'Not now.'),
      ('GET', ['users', 'me', 'channels', final id, 'posts', 'unread']) ||
      ('GET', ['channels', final id, 'posts']) => (
        200,
        _page(
          _posts.where(
            (post) =>
                post['channel_id'] == id &&
                (post['root_id'] == '' ||
                    request.uri.queryParameters['collapsedThreads'] != 'true'),
          ),
          request.uri,
        ),
      ),
      ('GET', ['posts', final id]) when _posts.any((post) => post['id'] == id) => (
        200,
        _posts.firstWhere((post) => post['id'] == id),
      ),
      ('POST', ['teams', 'team' || 'lab', 'posts', 'search']) => () {
        final search = body! as Map<String, Object?>;
        final page = search['page'] as int? ?? 0;
        if (page > 0 && refusesOlder) return refused(503, 'none', 'Busy.');
        final size = search['per_page'] as int? ?? 60;
        final found = _byTime(_posts.where((post) => _matches(post, search))).toList().reversed;
        return (200, _list(found.skip(page * size).take(size)));
      }(),
      ('POST', ['posts', 'search']) => () {
        everywhere++;
        return (200, _list(_posts.where((post) => _matches(post, body! as Map<String, Object?>))));
      }(),
      ('POST', ['files', 'search']) => (
        200,
        {'order': const <String>[], 'file_infos': const <String, Object>{}},
      ),
      ('GET', ['channels', final id, 'pinned']) when id == broken => refused(
        501,
        'none',
        'Not now.',
      ),
      ('POST', ['teams', _, 'files', 'search'])
          when broken != '' && '${(body as Map?)?['terms']}' == 'channel:$broken' =>
        refused(501, 'none', 'Not now.'),
      ('POST', ['teams', 'team' || 'lab', 'files', 'search']) => () {
        final terms = ((body! as Map<String, Object?>)['terms']! as String).toLowerCase();
        final found = [
          for (final post in _posts)
            for (final id in (post['file_ids'] as List? ?? const []).cast<String>())
              if (terms == 'channel:${post['channel_id']}' ||
                  _files[id]!.$1.toLowerCase().contains(terms))
                {
                  ..._info(id, post['id']! as String),
                  'channel_id': post['channel_id'],
                  'user_id': post['user_id'],
                  'create_at': post['create_at'],
                  'delete_at': 0,
                },
        ];
        return (
          200,
          {
            'order': [for (final file in found) file['id']],
            'file_infos': {for (final file in found) file['id']! as String: file},
          },
        );
      }(),
      ('PUT', ['users', 'me', 'preferences']) => () {
        for (final preference in (body! as List).cast<Map<String, Object?>>()) {
          final name = preference['name']! as String;
          switch (preference['category']) {
            case 'flagged_post':
              _saved.add(name);
            case 'favorite_channel':
              preference['value'] == 'true' ? _favorites.add(name) : _favorites.remove(name);
              _tell('sidebar_category_updated', {'updatedCategories': jsonEncode(_categories)}, '');
            case final String category:
              preferences[(category, name)] = preference['value']! as String;
          }
        }
        return (200, done);
      }(),
      ('POST', ['users', 'me', 'preferences', 'delete']) => () {
        for (final preference in (body! as List).cast<Map<String, Object?>>()) {
          if (preference['category'] == 'flagged_post') _saved.remove(preference['name']);
          preferences.remove((preference['category'], preference['name']));
        }
        return (200, done);
      }(),
      ('GET', ['users', 'me', 'posts', 'flagged']) => (
        200,
        _list(_posts.where((post) => _saved.contains(post['id']))),
      ),
      ('GET', ['channels', final id, 'stats']) => (
        200,
        {
          'channel_id': id,
          'member_count': _in(id).length + crowd,
          'pinnedpost_count': _pinned(id).length,
        },
      ),
      ('GET', ['teams', 'team', 'channels']) => (
        200,
        [
          for (final MapEntry(:key, :value) in {..._channels, ..._others}.entries)
            if (value.$1 == 'O') _channel(key),
        ],
      ),
      ('GET', ['teams', 'team', 'channels', 'deleted']) => (
        200,
        [for (final id in _archived.keys) _channel(id)],
      ),
      ('POST', ['channels', 'stats', 'member_count']) => (
        200,
        {for (final id in (body! as List).cast<String>()) id: _in(id).length},
      ),
      ('POST', ['channels']) => () {
        final made = body! as Map<String, Object?>;
        final id = made['name']! as String;
        if ({..._channels, ..._others}.containsKey(id)) {
          return refused(
            400,
            'store.sql_channel.save_channel.exists.app_error',
            'A channel with that name already exists on the same team.',
          );
        }
        _channels[id] = (made['type']! as String, made['display_name']! as String);
        _purposes[id] = made['purpose'] as String? ?? '';
        _members[id] = {};
        return (201, _channel(id));
      }(),
      ('POST', ['channels', 'direct']) => () {
        final other = (body! as List).cast<String>().firstWhere((user) => user != 'ada');
        final id = other == 'cyd' ? 'dm' : 'dm-$other';
        _channels[id] = ('D', '');
        _members[id] = {other};
        return (201, _channel(id));
      }(),
      ('GET', ['channels', final id]) => (200, id == 'bench' ? _lab : _channel(id)),
      ('PUT', ['channels', final id, 'patch']) => () {
        final patch = body! as Map<String, Object?>;
        if (patch['display_name'] == 'Taken') {
          return refused(400, 'api.channel.patch_update_channel.app_error', 'That name is taken.');
        }
        _channels[id] = (_channels[id]!.$1, patch['display_name']! as String);
        _purposes[id] = patch['purpose']! as String;
        _headers[id] = patch['header']! as String;
        _updated[id] = DateTime.now().millisecondsSinceEpoch;
        _tell('channel_updated', {'channel': jsonEncode(_channel(id))}, id);
        return (200, _channel(id));
      }(),
      ('POST', ['channels', 'members', _, 'view']) => () {
        read.add((body! as Map<String, Object?>)['channel_id']! as String);
        unseen.remove(read.last);
        return (200, done);
      }(),
      ('GET', ['channels', final id, 'members', 'me']) => (200, _member(id, 'ada')),
      ('GET', ['channels', final id, 'members']) => (
        200,
        [for (final user in _in(id)) _member(id, user)],
      ),
      ('POST', ['channels', _, 'members']) when refuses => refused(501, 'none', 'Not now.'),
      ('POST', ['channels', final id, 'members']) => () {
        final user = (body! as Map<String, Object?>)['user_id']! as String;
        if (user == 'ada') {
          _channels[id] = _others.remove(id) ?? _channels[id]!;
        } else {
          _members[id] = {..._in(id), user}..remove('ada');
        }
        return (201, _member(id, user));
      }(),
      ('PUT', ['channels', final id, 'members', final user, 'schemeRoles']) => () {
        final admin = (body! as Map<String, Object?>)['scheme_admin']! as bool;
        final admins = _admins[id] ??= {};
        admin ? admins.add(user) : admins.remove(user);
        return (200, done);
      }(),
      ('DELETE', ['channels', final id, 'members', 'ada' || 'me']) => () {
        _others[id] = _channels.remove(id)!;
        return (200, done);
      }(),
      ('DELETE', ['channels', final id, 'members', final user]) => () {
        _members[id] = _in(id).difference({user, 'ada'});
        return (200, done);
      }(),
      ('DELETE', ['channels', final id]) => () {
        _archived[id] = _channels.remove(id)!;
        _tell('channel_deleted', {'channel_id': id, 'delete_at': 2}, '');
        return (200, done);
      }(),
      ('POST', ['channels', final id, 'restore']) => () {
        _channels[id] = _archived.remove(id)!;
        _tell('channel_restored', {'channel_id': id}, '');
        return (200, _channel(id));
      }(),
      ('PUT', ['channels', final id, 'privacy']) => () {
        _channels[id] = ((body! as Map<String, Object?>)['privacy']! as String, _channels[id]!.$2);
        _tell('channel_converted', {'channel_id': id}, '');
        return (200, _channel(id));
      }(),
      ('GET', ['channels', final id, 'bookmarks']) => (200, bookmarks[id] ?? const <Object>[]),
      ('POST', ['channels', final id, 'bookmarks']) => () {
        final made = _bookmark(id, body! as Map<String, Object?>);
        (bookmarks[id] ??= []).add(made);
        return (201, made);
      }(),
      ('PATCH', ['channels', final id, 'bookmarks', final bookmark]) => () {
        final changed = bookmarks[id]!.firstWhere((other) => other['id'] == bookmark)
          ..addAll(body! as Map<String, Object?>);
        return (200, {'updated': changed});
      }(),
      ('DELETE', ['channels', final id, 'bookmarks', final bookmark]) => () {
        final gone = bookmarks[id]!.firstWhere((other) => other['id'] == bookmark);
        bookmarks[id]!.remove(gone);
        return (200, {...gone, 'delete_at': 2});
      }(),
      ('POST', ['channels', final id, 'bookmarks', final bookmark, 'sort_order']) => () {
        final all = bookmarks[id]!;
        final moved = all.firstWhere((other) => other['id'] == bookmark);
        all
          ..remove(moved)
          ..insert(body! as int, moved);
        for (final (index, other) in all.indexed) {
          other['sort_order'] = index;
        }
        return (200, all);
      }(),
      ('GET', ['channels', final id, 'pinned']) => (200, _list(_pinned(id))),
      ('GET', ['posts', _, 'thread']) when refusesReplies => refused(501, 'none', 'Not now.'),
      ('GET', ['posts', final id, 'thread']) when _posts.any((post) => post['id'] == id) => (
        200,
        _replies(id, request.uri.queryParameters),
      ),
      ('POST', ['posts', final id, 'pin']) => () {
        _change(id, 'post_edited', {'is_pinned': true});
        return (200, done);
      }(),
      ('GET', ['users', 'me', 'teams', 'members']) => (
        200,
        [
          for (final team in ['team', if (hasLab) 'lab'])
            {'team_id': team, 'user_id': 'ada', 'roles': 'team_user', 'delete_at': 0},
        ],
      ),
      ('POST', ['roles', 'names']) => (
        200,
        [
          for (final name in body! as List)
            {
              'name': name,
              'permissions': [
                if (name == 'system_user') 'create_team',
                if (name == 'team_user') ...[
                  ...granted,
                  'create_private_channel',
                  'create_public_channel',
                  'join_public_channels',
                  'add_user_to_team',
                  'manage_team',
                ],
                if (name == 'channel_user') ...[
                  'add_reaction',
                  'convert_public_channel_to_private',
                  'create_post',
                  'delete_post',
                  'edit_post',
                  'manage_channel_roles',
                  'use_channel_mentions',
                  'use_group_mentions',
                  for (final kind in ['public', 'private']) ...[
                    'manage_${kind}_channel_members',
                    'manage_${kind}_channel_properties',
                    'delete_${kind}_channel',
                    for (final what in ['add', 'edit', 'delete', 'order'])
                      '${what}_bookmark_${kind}_channel',
                  ],
                ],
              ].where((permission) => !denied.contains(permission)).toList(),
            },
        ],
      ),
      ('GET', ['users', 'me', 'teams', _, 'threads'])
          when refusesOlder && request.uri.queryParameters.containsKey('before') =>
        refused(400, 'none', 'Not now.'),
      ('PUT', ['users', 'me', 'teams', _, 'threads', final id, 'read', _]) => () {
        read.add(id);
        _tell('thread_read_changed', {
          'thread_id': id,
          'timestamp': DateTime.now().millisecondsSinceEpoch,
          'unread_replies': 0,
          'unread_mentions': 0,
        }, '');
        return (200, done);
      }(),
      ('GET', ['users', 'me', 'teams', 'team' || 'lab', 'threads']) => (
        200,
        _threads(request.uri.queryParameters),
      ),
      ('GET', ['posts', 'scheduled', 'team', final team]) => (
        200,
        {
          if (team == 'team') team: [...scheduled.values],
        },
      ),
      ('POST' || 'PUT', ['posts', 'schedule', ...]) => () {
        final message = body! as Map<String, Object?>;
        if (message['message'] == 'Refused') {
          return refused(400, 'none', 'The server does not take this.');
        }
        return (200, _schedule(message));
      }(),
      ('DELETE', ['posts', 'schedule', final id]) => (200, scheduled.remove(id)),
      // Refused once, to try again.
      ('POST', ['posts'])
          when (body! as Map<String, Object?>)['message'] == 'Refused' && !_refused =>
        () {
          _refused = true;
          return refused(400, 'none', 'The server does not take this.');
        }(),
      ('POST', ['posts']) => (201, _write(body! as Map<String, Object?>)),
      ('PUT', ['posts', final id, 'patch']) => () {
        final now = _posts.firstWhere((post) => post['id'] == id);
        final earlier = _versions[id] ??= [];
        earlier.insert(0, {...now, 'id': '$id${earlier.length}', 'original_id': id});
        return (
          200,
          _change(id, 'post_edited', {
            for (final MapEntry(:key, :value) in (body! as Map<String, Object?>).entries)
              if (const {'message', 'props'}.contains(key)) key: value,
            // Only its text makes it an edited one.
            if ((body as Map).containsKey('message'))
              'edit_at': DateTime.now().millisecondsSinceEpoch,
          }),
        );
      }(),
      ('GET', ['content_flagging', 'team', _, 'status']) => (200, {'enabled': true}),
      ('GET', ['content_flagging', 'flag', 'config']) => (
        200,
        {
          'reasons': ['Classification mismatch', 'Need-to-know violation', 'Other'],
          'reporter_comment_required': true,
        },
      ),
      ('POST', ['content_flagging', 'post', final id, 'flag']) => () {
        reports.add((id, body));
        return (200, done);
      }(),
      ('GET', ['posts', final id, 'edit_history']) => (200, _versions[id] ?? const <Object>[]),
      ('POST', ['reactions']) => (201, body),
      ('POST', ['users', 'me', 'posts', final id, 'ack']) => (200, acknowledge('ada', id)),
      ('DELETE', ['users', 'me', 'posts', final id, 'ack']) => () {
        acknowledge('ada', id, at: 0);
        return (200, done);
      }(),
      ('DELETE', ['posts', final id]) => () {
        _change(id, 'post_deleted', {'delete_at': DateTime.now().millisecondsSinceEpoch});
        _posts.removeWhere((post) => post['id'] == id || post['root_id'] == id);
        return (200, done);
      }(),
      ('POST', ['posts', final id, 'actions', final action]) => _press(
        id,
        action,
        body! as Map<String, Object?>,
      ),
      ('GET', ['teams', _, 'commands', 'autocomplete_suggestions']) => (
        200,
        _suggest(request.uri.queryParameters['user_input']!),
      ),
      ('POST', ['commands', 'execute']) => _run(body! as Map<String, Object?>),
      ('POST', ['actions', 'dialogs', 'submit']) => (200, _submit(body! as Map<String, Object?>)),
      ('POST', ['actions', 'dialogs', 'lookup']) => (200, _clusters(body! as Map<String, Object?>)),
      ('POST' || 'PUT' || 'DELETE', _) => (200, done),
      _ => refused(404, 'none', 'Nothing here.'),
    };
  }

  /// The picture the server makes for someone who has none: a gray square.
  static final generated = base64Decode(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR42mM4AQAAygDJNEIn8wAAAABJRU5ErkJggg==',
  );

  /// How many threads Ada follows, each a day older than the one before. The
  /// server lists 25 at a time.
  int follows = 0;

  /// Mentions Ada `times`, once a day, the last on 30 November.
  void mentionOften(int times) => _posts.addAll([
    for (var n = 0; n < times; n++)
      _post(
        'mention$n',
        'bea',
        'town',
        'Question $n for @ada',
        DateTime(2026, 11, 30, 12).subtract(Duration(days: n)),
      ),
  ]);

  /// Whether it refuses to list older threads, mentions and messages found.
  bool refusesOlder = false;

  Map<String, Object?> _threads(Map<String, String> asked) {
    final from = switch (asked['before']) {
      final id? => int.parse(id.substring('followed'.length)) + 1,
      null => 0,
    };
    return {
      'total': follows,
      'threads': [
        for (var n = from; n < min(from + 25, follows); n++)
          if (DateTime(2026, 11, 30).subtract(Duration(days: n)) case final at)
            {
              'id': 'followed$n',
              'reply_count': 1,
              'last_reply_at': at.millisecondsSinceEpoch,
              'last_viewed_at': at.millisecondsSinceEpoch,
              'participants': [_user('bea')],
              'post': _post('followed$n', 'bea', 'town', 'Thread number $n', at),
            },
      ],
    };
  }

  /// Whether it refuses to list the replies in a thread.
  bool refusesReplies = false;

  /// The channels and threads Ada read, by id, in order.
  final read = <String>[];

  /// A thread she follows that the list of them does not have.
  String followed = '';

  /// Another device marks a channel's newest message unread.
  void markUnread(String channel) {
    final posts = _posts.where((post) => post['channel_id'] == channel).toList();
    final roots = posts.where((post) => post['root_id'] == '').length;
    _tell('post_unread', {
      'post_id': posts.last['id'],
      'last_viewed_at': (posts.last['create_at']! as int) - 1,
      'msg_count': posts.length - 1,
      'msg_count_root': roots - 1,
      'mention_count': 0,
      'mention_count_root': 0,
      'urgent_mention_count': 0,
    }, channel);
  }

  /// Tells Ada of the replies she has not read in a thread she follows.
  void follow(String root, {required int unread, int mentions = 0}) {
    final post = _posts.firstWhere((post) => post['id'] == root);
    final at = _byTime(_posts.where((post) => post['root_id'] == root)).last['create_at'];
    _tell('thread_updated', {
      'thread': jsonEncode({
        'id': root,
        'reply_count': 1,
        'last_reply_at': at,
        'last_viewed_at': 1,
        'unread_replies': unread,
        'unread_mentions': mentions,
        'participants': [_user('bea')],
        'post': post,
      }),
    }, post['channel_id']! as String);
  }

  /// A thread's first message, and the page of replies before the one asked
  /// for, or its newest.
  Map<String, Object?> _replies(String id, Map<String, String> asked) {
    final all = _byTime(_posts.where((post) => post['root_id'] == id)).toList();
    final before = asked['fromPost'];
    final to = before == null ? all.length : all.indexWhere((post) => post['id'] == before);
    final from = max(0, to - int.parse(asked['perPage'] ?? '200'));
    final root = {
      ..._posts.firstWhere((post) => post['id'] == id),
      if (id == followed) 'is_following': true,
    };
    return {
      ..._list([root, ...all.sublist(from, to)]),
      'has_next': from > 0,
    };
  }

  bool _refused = false;
  final _saved = <String>{};

  /// The part of [posts] a request asks for: a page of those before or after
  /// one, or of the newest.
  Map<String, Object?> _page(Iterable<Map<String, Object?>> posts, Uri uri) {
    final asked = uri.queryParameters;
    final size = int.parse(asked['per_page'] ?? '60');
    final all = _byTime(posts);
    // The app can know messages from before a restart.
    int at(String? id) => max(0, all.indexWhere((post) => post['id'] == id));
    final (from, to) = switch (asked) {
      {'after': final id} => (at(id) + 1, at(id) + 1 + size),
      {'before': final id} => (at(id) - size, at(id)),
      _ => (all.length - size, all.length),
    };
    return {
      ..._list(all.sublist(max(from, 0), min(to, all.length))),
      'prev_post_id': from > 0 ? all[from - 1]['id'] : '',
      'next_post_id': to < all.length ? all[to]['id'] : '',
    };
  }

  /// What each message said before it was edited, newest first.
  final _versions = <String, List<Map<String, Object?>>>{};

  Map<String, Object?> _change(String id, String event, Map<String, Object?> changes) {
    final post = _posts.firstWhere((post) => post['id'] == id)
      ..addAll(changes)
      ..['update_at'] = DateTime.now().millisecondsSinceEpoch;
    _tell(event, {'post': jsonEncode(post)}, post['channel_id']! as String);
    return post;
  }

  Map<String, Object?> _write(Map<String, Object?> sent) {
    final id = 'made${++_made}';
    priority = (sent['metadata'] as Map?)?['priority'];
    final post = {
      ..._post(
        id,
        'ada',
        sent['channel_id']! as String,
        sent['message']! as String,
        DateTime.now(),
        root: sent['root_id'] as String? ?? '',
        files: sent['file_ids'],
      ),
      'pending_post_id': sent['pending_post_id'],
      'metadata': {
        'priority': ?priority,
        'files': [
          for (final file in sent['file_ids'] as List? ?? const []) _info(file as String, id),
        ],
      },
    };
    _posts.add(post);
    _tell('posted', {'post': jsonEncode(post)}, post['channel_id']! as String);
    return post;
  }

  Future<void> stop() => _http.close(force: true);
}
