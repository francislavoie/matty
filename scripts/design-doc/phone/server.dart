import 'dart:io';
import 'dart:typed_data';

import '../../../apps/mobile/tool/server.dart';

/// The made-up server behind the screens that phone.screens takes from `server`.
///
///     dart scripts/design-doc/phone/server.dart
///
/// Sign in at `http://localhost:8066` as ada, password right. The one on port
/// 8067 locks the app, marks its screens and has terms to agree to. The one on
/// 8068 wants the secret `sesame` first, which a line typed here changes.
Future<void> main() async {
  final server = await FakeServer.start(port: 8066);
  _fill(server);
  final strict = await FakeServer.start(port: 8067);
  _fill(strict);
  strict.config.addAll(const {
    'MobileEnableBiometrics': 'true',
    'ExperimentalEnableWatermark': 'true',
    'EnableCustomTermsOfService': 'true',
  });
  strict.answers['GET terms_of_service'] = {
    'id': 'terms',
    'create_at': 1,
    'user_id': 'ada',
    'text':
        '# Using this server\n\nKeep customers\' data here, and do not forward it.\n\n'
        '- Be kind.\n- Ask IT when in doubt.',
  };
  final closed = await FakeServer.start(port: 8068);
  _fill(closed);
  closed.secret = 'sesame';
  await for (final line in stdin.transform(const SystemEncoding().decoder)) {
    closed.secret = line.trim();
  }
}

void _fill(FakeServer server) {
  server
    ..welcome(const {
      'dan': ('Daniel', 'Okafor'),
      'eve': ('Eve', 'Lindqvist'),
      'fay': ('Fay', 'Nakamura'),
      'gus': ('Gus', 'Pereira'),
      'hana': ('Hana', 'Kowalski'),
      'ivo': ('Ivo', 'Petrov'),
      'jun': ('Jun', 'Park'),
      'kim': ('Kim', 'Larsen'),
      'leo': ('Leo', 'Rossi'),
      'mia': ('Mia', 'Haddad'),
    })
    ..keepBookmarks()
    ..license = 'advanced'
    ..groups = const ['developers', 'sales']
    ..hasTokens = true
    ..mfa = true
    ..hasLab = true
    ..schedules = true
    ..apps = {
      'release': ('Release bot', 'Tells the team what shipped.'),
      'calendar': ('Calendar', 'Shows your next meeting as a status.'),
    }
    ..config.addAll(const {
      'EnableBanner': 'true',
      'BannerText': 'The server restarts tonight at 22:00.',
      'BannerColor': '#f2a93b',
      'BannerTextColor': '#1b1d22',
      'AllowBannerDismissal': 'true',
      'EnableBotAccountCreation': 'true',
      'EnableCommands': 'true',
      'EnableIncomingWebhooks': 'true',
      'EnableOutgoingWebhooks': 'true',
      'EnableOutgoingOAuthConnections': 'true',
      'EnablePostUsernameOverride': 'true',
      'EnablePostIconOverride': 'true',
      'EnableCustomEmoji': 'true',
      'EnablePublicLink': 'true',
      'EnableUserDeactivation': 'true',
      'FeatureFlagBurnOnRead': 'true',
      'EnableBurnOnRead': 'true',
      'BurnOnReadDurationSeconds': '60',
      'FeatureFlagCustomProfileAttributes': 'true',
    })
    ..granted.addAll(const [
      'manage_incoming_webhooks',
      'manage_own_incoming_webhooks',
      'manage_outgoing_webhooks',
      'manage_own_outgoing_webhooks',
      'manage_slash_commands',
      'manage_own_slash_commands',
      'manage_oauth',
      'manage_outgoing_oauth_connections',
      'create_bot',
      'read_bots',
      'manage_bots',
      'read_others_bots',
      'manage_others_bots',
      'create_custom_group',
      'edit_custom_group',
      'delete_custom_group',
      'manage_custom_group_members',
      'manage_public_channel_banner',
      'manage_private_channel_banner',
      'invite_guest',
      'create_emojis',
      'delete_emojis',
    ])
    ..answers.addAll({
      'GET hooks/incoming': [
        _hook('n1q7x3m9k2w5t8r4y6p1z3b7c9', 'design', 'Build alerts', 'Says when a build breaks.'),
        _hook('m4w8x1n6k3v7t2r9y5p8z1b4c6', 'other', '', ''),
      ],
      'POST hooks/incoming': _hook('n1q7x3m9k2w5t8r4y6p1z3b7c9', 'design', 'Build alerts', ''),
      'GET hooks/outgoing': [
        _outgoing('out1', 'design', 'Ticket finder', const ['ticket', 'bug']),
        _outgoing('out2', '', 'Weather', const ['weather']),
      ],
      'GET commands': [
        _command('command1', 'deploy', 'Deploy', 'Puts a branch on staging.'),
        _command('command2', 'lunch', '', ''),
      ],
      'GET bots': [
        _bot('build-bot', 'Build bot', 'Posts how each build went.'),
        _bot('zeppelin', '', ''),
        {..._bot('archie', 'Archie', ''), 'delete_at': 1},
      ],
      'POST bots': _bot('build-bot', 'Build bot', ''),
      'GET oauth/apps': [_app],
      'POST oauth/apps': _app,
      'GET oauth/outgoing_connections': [
        {
          'id': 'connection',
          'creator_id': 'ada',
          'name': 'Ticket service',
          'client_id': 'matty-tickets',
          'oauth_token_url': 'https://tickets.example.com/oauth/token',
          'grant_type': 'client_credentials',
          'audiences': ['https://tickets.example.com'],
        },
      ],
      'POST users/build-bot/tokens': {
        'id': 'bot-token',
        'token': 'h7f3k9m2x5q8w1e4r6t0y2u4i6',
        'description': 'Build bot',
      },
      'GET emoji': [
        {'id': 'done', 'creator_id': 'ada', 'name': 'all-done', 'create_at': 1, 'delete_at': 0},
      ],
    })
    ..offerDeploy(at: .now().subtract(const Duration(hours: 1)))
    ..say(
      'bea',
      'town',
      'Notes from the standup, if you missed it.',
      at: .now().subtract(const Duration(hours: 2)),
      file: ('Standup.m4a', Uint8List(184000)),
    )
    ..say('cyd', 'town', 'https://example.com/docs', at: .now().subtract(const Duration(hours: 1)))
    ..say(
      'cyd',
      'hiring',
      'The offer goes out today.',
      at: .now().subtract(const Duration(hours: 1)),
      type: 'burn_on_read',
    );
}

Map<String, Object?> _hook(String id, String channel, String name, String about) => {
  'id': id,
  'team_id': 'team',
  'user_id': 'ada',
  'channel_id': channel,
  'display_name': name,
  'description': about,
};

Map<String, Object?> _outgoing(String id, String channel, String name, List<String> words) => {
  'id': id,
  'team_id': 'team',
  'creator_id': 'ada',
  'channel_id': channel,
  'display_name': name,
  'token': 'a1b2c3d4',
  'trigger_words': words,
  'callback_urls': ['https://${words.first}.example.com/hook'],
  'content_type': 'application/json',
};

Map<String, Object?> _command(String id, String trigger, String name, String about) => {
  'id': id,
  'team_id': 'team',
  'creator_id': 'ada',
  'trigger': trigger,
  'display_name': name,
  'description': about,
  'auto_complete': true,
  'method': 'P',
  'url': 'https://$trigger.example.com/today',
};

Map<String, Object?> _bot(String name, String display, String about) => {
  'user_id': name,
  'username': name,
  'display_name': display,
  'description': about,
  'owner_id': 'ada',
  'create_at': 1,
  'delete_at': 0,
};

const _app = {
  'id': 'c8m2x4p6q1w3e5r7t9y0u2i4o6',
  'creator_id': 'ada',
  'name': 'Calendar',
  'description': 'Shows your next meeting as a status.',
  'homepage': 'https://calendar.example.com',
  'client_secret': 'a1b2c3d4e5f6g7h8j9k0m1n2p3',
  'callback_urls': ['https://calendar.example.com/done'],
  'is_trusted': true,
  'create_at': 1,
};
