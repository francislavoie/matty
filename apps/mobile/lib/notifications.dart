import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'accounts.dart';
import 'core.dart';
import 'links.dart';
import 'src/rust/api/account.dart' as account_api;
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// What Apple or Google calls the app on this phone, once it has.
typedef _Phone = ({String token, bool sandbox});

/// Which app this is to them. Null in a build that neither delivers to.
typedef _App = ({String platform, String app});

const _channel = MethodChannel('matty/notifications');

/// Whether the user does not let Matty notify them on this phone.
Future<bool> notificationsRefused() async => await _channel.invokeMethod<bool>('refused') ?? false;

/// Opens the phone's settings for Matty's notifications.
void openNotificationSettings() => unawaited(_channel.invokeMethod('settings'));

/// Notifications. While the app is closed each server sends them to this phone
/// through Matty's plugin, and docs/notifications.md says how. For a server
/// without it, and in a build that Apple and Google do not deliver to, the app
/// notifies about what comes while it runs. The phone's side is in
/// AppDelegate.swift and Notifications.kt.
class Notifications(final MattyCore _core, final GlobalKey<NavigatorState> _navigator) {
  /// The accounts whose server was told about this phone, with the sessions
  /// they had then.
  final _told = <String>{};

  /// Those it did not work for, to try once more.
  final _again = <String>{};

  /// Those whose server sends its notifications here.
  final _sending = <String>{};
  StreamSubscription<void>? _notices;
  Future<_Phone?>? _phone;
  late final Future<_App?> _app = _whichApp();

  /// Whether servers can send here at all, once the phone has said.
  bool _reachable = defaultTargetPlatform != .android;
  int _badge = -1;

  /// Who was on the phone when this last looked, once it has.
  Set<String>? _known;
  bool _on = true;

  void start() {
    _channel.setMethodCallHandler((call) async {
      switch (call.method) {
        case 'tapped':
          unawaited(_open());
        case 'asked':
          unawaited(_answer());
        case 'renewed':
          // The servers know the phone by what it was called before.
          _told.clear();
          _phone = null;
          _follow();
      }
    });
    _core
      ..addListener(_follow)
      ..places.addListener(_quiet);
    _notices = _core.notices.stream.listen(_notify);
    unawaited(_open());
    unawaited(_answer());
  }

  void dispose() {
    _channel.setMethodCallHandler(null);
    unawaited(_notices?.cancel());
    _core
      ..removeListener(_follow)
      ..places.removeListener(_quiet);
  }

  /// The app is on screen again. What arrived meanwhile is read here now.
  void resumed() {
    unawaited(_core.endSessions());
    _told.removeAll(_again);
    _again.clear();
    _badge = -1;
    _quiet();
    _follow();
  }

  void _follow() {
    if (_core.stage == .starting) return;
    final accounts = _core.accounts;
    final here = {for (final account in accounts.all) account.key};
    if (!setEquals(here, _known)) {
      _known = here;
      // The iPhone drops the notifications of everyone else, also those of
      // someone who left while the app was closing.
      unawaited(
        _channel.invokeMethod('accounts', {
          'keys': [...here],
        }),
      );
    }
    // Someone who signed out does not want to read on in the notifications. A
    // server that was not told keeps sending them, so then none are taken. A
    // phone that no server reaches has only what this app says.
    final on = here.isNotEmpty && (!_reachable || !accounts.isEnding);
    if (on != _on) {
      _on = on;
      _told.clear();
      _sending.clear();
      _phone = null;
      if (!on) unawaited(_channel.invokeMethod('unregister'));
    }
    // The question to the user would come over the sign-in screens.
    if (on && _core.stage == .open && !_core.entering) {
      for (final account in accounts.all) {
        if (!account.expired && _told.add(account.account)) unawaited(_tell(account));
      }
    }
    // What waits is not known until the server says.
    final waiting = here.isEmpty ? 0 : _core.waiting;
    if (waiting == _badge || here.isNotEmpty && !_core.loaded) return;
    _badge = waiting;
    unawaited(_channel.invokeMethod('badge', {'count': waiting}));
  }

  /// The conversation on screen stays quiet, which the iPhone's side sees to.
  void _notify((SavedAccount, Notice) said) {
    final (account, notice) = said;
    if (!_on || _sending.contains(account.account)) return;
    unawaited(
      _channel.invokeMethod('notify', {
        'title': notice.title,
        // With several servers, which one it is from.
        if (_core.accounts.all.length > 1) 'server': account.name,
        'body': notice.body,
        'author': notice.author,
        'words': notice.words,
        'account': account.key,
        'channel': notice.channelId,
        'root': notice.rootId,
        'post': notice.postId,
        'reply': notice.replyTo,
      }),
    );
  }

  /// Has the account's server send its notifications here, if it can. Either
  /// way the user is asked whether Matty may show any.
  Future<void> _tell(SavedAccount account) async {
    final session = account.account;
    // Someone can sign out while the server or the user is still to answer.
    bool left() => !_on || !_core.accounts.all.contains(account);
    final app = await _app;
    if (left()) return;
    final can = app == null
        ? false
        : await account_api.canNotify(account: session, platform: app.platform, app: app.app);
    if (left()) return;
    if (can != null) _core.knowCanNotify(account, can);
    if (can == false) {
      // Now rather than with the first message, which would interrupt someone.
      await _channel.invokeMethod('ask');
      // Perhaps only until the plugin has reached Apple, or an admin adds it.
      _again.add(session);
      return;
    }
    final phone = can == null || app == null ? null : await (_phone ??= _register());
    if (left()) return;
    if (phone != null && app != null) {
      // The server seals with it what goes through a relay. Each account has
      // its own, so no server can read what another sends.
      final key = await _channel.invokeMethod<String>('key', {'account': account.key});
      if (left()) return;
      final here = account_api.PushPhone(
        platform: app.platform,
        app: app.app,
        token: phone.token,
        sandbox: phone.sandbox,
        key: key ?? '',
      );
      if (await account_api.notifyHere(account: session, phone: here)) {
        _sending.add(session);
        return;
      }
    }
    // The next time the app is on screen, then.
    _phone = null;
    _again.add(session);
  }

  Future<_App?> _whichApp() async {
    final app = switch (await _channel.invokeMapMethod<String, Object>('app')) {
      {'platform': final String platform, 'app': final String app} => (
        platform: platform,
        app: app,
      ),
      _ => null,
    };
    if (app != null && !_reachable) {
      _reachable = true;
      _follow();
    }
    _core.isReachable = app != null;
    return app;
  }

  Future<_Phone?> _register() async =>
      switch (await _channel.invokeMapMethod<String, Object>('register')) {
        {'token': final String token, 'sandbox': final bool sandbox} => (
          token: token,
          sandbox: sandbox,
        ),
        _ => null,
      };

  /// Keeps the conversation on screen quiet, and takes its notifications away.
  void _quiet() {
    final place = _core.places.value.lastOrNull;
    unawaited(
      _channel.invokeMethod('showing', {
        if (place != null) ...{
          'account': ?_core.accounts.open,
          'channel': place.channel,
          'root': place.root,
        },
      }),
    );
  }

  /// Sends what the user wrote in notifications, and marks as read what they
  /// did there.
  Future<void> _answer() async {
    final asked = await _channel.invokeListMethod<Map<Object?, Object?>>('asked') ?? const [];
    if (asked.isEmpty) return;
    await _core.until(() => _core.stage != .starting, const Duration(seconds: 15));
    for (final one in asked) {
      if (one case {
        'account': final String key,
        'channel': final String channel,
        'root': final String root,
        'reply': final String reply,
        'text': final String text,
      }) {
        final account = _core.accounts.all.where((account) => account.key == key).firstOrNull;
        if (account == null) continue;
        final session = account.account;
        // Whoever answers a message has read it.
        final read = account_api.readNotice(account: session, channelId: channel, rootId: root);
        final sent =
            text.isEmpty ||
            await account_api.answerNotice(
              account: session,
              channelId: channel,
              replyTo: reply,
              text: text,
            );
        await read;
        await _channel.invokeMethod('over', {'account': key, 'channel': channel, 'root': root});
        if (sent) continue;
        await _channel.invokeMethod('notify', {
          ...one.cast<String, Object?>(),
          'title': 'Your reply was not sent',
          'body': text,
          'reply': '',
        });
      }
    }
    await _channel.invokeMethod('done');
  }

  /// Goes to the message whose notification was tapped, also when that is what
  /// opened the app.
  Future<void> _open() async {
    final tapped = await _channel.invokeMapMethod<String, Object>('tapped');
    if (tapped case {'account': final String key, 'post': final String post}) {
      await _core.until(() => _core.stage != .starting, const Duration(seconds: 15));
      final account = _core.accounts.all.where((account) => account.key == key).firstOrNull;
      if (account == null || account.expired) return;
      _navigator.currentState?.popUntil((route) => route.isFirst);
      if (_core.accounts.open != key) await _core.show(account);
      await _core.until(() => _core.sections.isNotEmpty, const Duration(seconds: 15));
      final context = _navigator.currentContext;
      if (context == null || !context.mounted || _core.accounts.open != key) return;
      await followLink(context, rust.linkTo(postId: post), disguise: null);
    }
  }
}
