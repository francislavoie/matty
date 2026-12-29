import 'dart:async';
import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'accounts.dart';
import 'core.dart';
import 'form.dart';
import 'src/rust/api/rows.dart';
import 'welcome.dart';

/// Why the app shows nothing of the open account.
enum Shut {
  /// Whether the phone can be trusted is not known yet.
  checking,

  /// The phone is jailbroken or rooted.
  untrusted,

  /// It waits for Face ID, a fingerprint or the phone's passcode.
  locked,

  /// The phone has none of them.
  unsecured,
}

/// Does on this phone what a server's admin asks of phones, as Mattermost's own
/// app does: Guard.swift on an iPhone and Guard.kt on Android know how.
class Guard(final MattyCore _core) extends ChangeNotifier {
  static const _channel = MethodChannel('matty/guard');

  /// Away for less, the app opens without asking again.
  static const _short = Duration(minutes: 5);

  Shut? shut;

  /// Why it did not open when the user last tried.
  String? problem;

  /// The accounts opened since the app started, with when each was left. The
  /// one on screen is among them.
  final _opened = <String, DateTime>{};

  /// The account on screen.
  String? _key;

  /// The address of the server someone was let in to sign in on, and when.
  (String, DateTime)? _admitted;

  bool? _trusted;
  bool _asking = false;

  /// The phone is to ask once the app is in front.
  bool _due = false;

  /// What the phone was told last about pictures of the app.
  (bool, bool) _told = (false, false);

  DateTime? _hidden;
  late final AppLifecycleListener _lifecycle;

  void start() {
    _core.addListener(_follow);
    _lifecycle = AppLifecycleListener(onHide: _hide, onShow: _show, onResume: _resume);
    _follow();
  }

  @override
  void dispose() {
    _core.removeListener(_follow);
    _lifecycle.dispose();
    super.dispose();
  }

  SavedAccount? get _account => _core.stage == .open ? _core.accounts.current : null;

  void _follow() {
    final account = _account;
    if (account?.key != _key) {
      final now = DateTime.now();
      if (_key case final left? when _opened.containsKey(left)) _opened[left] = now;
      _key = account?.key;
      problem = null;
      if (account != null) {
        if (_isLong(_opened[account.key])) _opened.remove(account.key);
        if (_admitted case (final address, final since)
            when address == account.info.address && !_isLong(since)) {
          _opened[account.key] = now;
        }
        _admitted = null;
      }
    }
    _look();
  }

  /// Also when the phone's clock was set back meanwhile.
  static bool _isLong(DateTime? since) {
    if (since == null) return false;
    final away = DateTime.now().difference(since);
    return away.isNegative || away >= _short;
  }

  void _look() {
    final rules = _account?.rules;
    final pictures = (rules?.hideScreen ?? false, rules?.unlock ?? false);
    if (pictures != _told) {
      _told = pictures;
      unawaited(_ask<void>('screen', {'hide': pictures.$1, 'cover': pictures.$2}));
    }
    final Shut? next;
    if (rules != null && rules.trustedOnly && _trusted != true) {
      next = _trusted == null ? .checking : .untrusted;
      if (_trusted == null) unawaited(_check());
    } else if (rules != null && rules.unlock && !_opened.containsKey(_key)) {
      next = shut == .unsecured ? .unsecured : .locked;
    } else {
      next = null;
    }
    if (next == shut) return;
    final wasOpen = shut == null || shut == .checking;
    shut = next;
    notifyListeners();
    if (wasOpen && next != null) unawaited(_ask<void>('close'));
    if (wasOpen && next == .locked) {
      _due = true;
      if (WidgetsBinding.instance.lifecycleState == .resumed) _resume();
    }
  }

  /// Asks the phone, which may not know how to.
  static Future<T?> _ask<T>(String what, [Map<String, Object?>? about]) async {
    try {
      return await _channel.invokeMethod<T>(what, about);
    } on PlatformException {
      return null;
    }
  }

  Future<void>? _checking;
  Future<void> _check() => _checking ??= _ask<bool>('trusted').then((trusted) {
    _trusted = trusted ?? false;
    _look();
  });

  void _hide() => _hidden = .now();

  void _show() {
    if (_isLong(_hidden)) {
      _opened.clear();
      _admitted = null;
    }
    // It may have a passcode by now.
    if (shut == .unsecured) shut = .locked;
    // Android can ask on a screen of its own, which this comes back from.
    if (shut == .locked && !_asking) _due = true;
    _look();
    notifyListeners();
  }

  void _resume() {
    // The phone keeps its own cover on until this is drawn.
    if (_told != (false, false)) {
      unawaited(WidgetsBinding.instance.endOfFrame.then((_) => _ask<void>('uncover')));
    }
    if (_due) unawaited(unlock());
  }

  /// Has the phone ask who this is.
  Future<void> unlock() async {
    final account = _account;
    if (_asking || account == null || shut != .locked && shut != .unsecured) return;
    final answer = await _unlock(account.name);
    if (answer == .open) {
      _opened[account.key] = .now();
      problem = null;
    } else if (account.key == _key) {
      shut = answer == .unsecured ? .unsecured : .locked;
      problem = answer == .failed ? 'That did not work. Try again.' : null;
    }
    _look();
    notifyListeners();
    // Another one opened meanwhile.
    if (account.key != _key && shut == .locked) unawaited(unlock());
  }

  Future<_Answer> _unlock(String site) async {
    _asking = true;
    _due = false;
    final answer = await _ask<String>('unlock', {'reason': 'Unlock $site'});
    _asking = false;
    return _Answer.values.asNameMap()[answer] ?? .canceled;
  }

  /// Lets someone go on to sign in on the server at [address], or says why not.
  Future<String?> admit(PhoneRules rules, String site, String address) async {
    if (rules.trustedOnly) {
      await _check();
      if (_trusted != true) return _untrusted(site);
    }
    if (!rules.unlock) return null;
    if (_asking) return '';
    switch (await _unlock(site)) {
      case .open:
        _admitted = (address, .now());
        return null;
      case .unsecured:
        return _unsecured(site);
      case .failed || .canceled:
        return '$site asks you to unlock your phone first.';
    }
  }

  static String _untrusted(String site) =>
      '$site does not open on ${_isIPhone ? 'jailbroken iPhones' : 'rooted phones'}.';

  static String _unsecured(String site) =>
      '$site only opens on phones with a ${_isIPhone ? 'passcode' : 'screen lock'}. '
      'Set one up in your phone’s settings first.';

  static bool get _isIPhone => defaultTargetPlatform == .iOS;
}

enum _Answer { open, failed, canceled, unsecured }

/// Keeps what is under it out of sight while [Guard] has it shut, and writes the
/// watermark over it.
class const Guarded({super.key, required final Widget child}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    return ListenableBuilder(
      listenable: core.guard,
      builder: (context, _) {
        final shut = core.guard.shut;
        final MattyCore(:me, :accounts) = core;
        return Stack(
          fit: .expand,
          children: [
            // Or the keyboard would come up over the lock.
            ExcludeFocus(
              excluding: shut != null,
              child: ExcludeSemantics(excluding: shut != null, child: child),
            ),
            if (me != null && (accounts.current?.rules?.watermark ?? false))
              _Watermark('${me.username}  ${me.server}'),
            if (shut != null) _Lock(shut),
          ],
        );
      },
    );
  }
}

/// What shows in place of an account that is shut.
class const _Lock(final Shut shut) extends StatefulWidget {
  @override
  State<_Lock> createState() => _LockState();
}

class _LockState extends State<_Lock> {
  /// Signing out was tapped once. No dialog can come over this.
  bool _leaving = false;

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final guard = core.guard;
    final text = TextTheme.of(context);
    final colors = ColorScheme.of(context);
    final account = core.accounts.current;
    final site = account?.name ?? '';
    final (title, about) = switch (widget.shut) {
      _ when _leaving => (
        'Sign out?',
        'Drafts and messages that were not sent are deleted from this phone.',
      ),
      .checking => ('', ''),
      .untrusted => ('This phone is not trusted', Guard._untrusted(site)),
      .unsecured => ('Your phone has no lock', Guard._unsecured(site)),
      .locked => ('$site is locked', guard.problem ?? 'Unlock it the way you unlock your phone.'),
    };
    final others = core.accounts.all.where((other) => other != account && !other.expired);
    return AnnotatedRegion(
      value: AppBarTheme.of(context).systemOverlayStyle!,
      child: Material(
        color: colors.surface,
        child: SafeArea(
          child: Center(
            child: SingleChildScrollView(
              padding: const .all(24),
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 400),
                child: Column(
                  mainAxisSize: .min,
                  crossAxisAlignment: .stretch,
                  children: [
                    const Center(child: MattyMark(width: 56)),
                    if (widget.shut != .checking) ...[
                      const SizedBox(height: 20),
                      Text(title, textAlign: .center, style: text.titleLarge),
                      const SizedBox(height: 6),
                      Text(
                        about,
                        textAlign: .center,
                        style: text.bodyMedium!.copyWith(color: colors.onSurfaceVariant),
                      ),
                      const SizedBox(height: 28),
                      if (_leaving) ...[
                        MainButton('Sign out', busy: false, onPressed: core.signOut),
                        TextButton(
                          onPressed: () => setState(() => _leaving = false),
                          child: const Text('Cancel'),
                        ),
                      ] else ...[
                        if (widget.shut != .untrusted)
                          MainButton(
                            widget.shut == .unsecured ? 'Try again' : 'Unlock',
                            busy: false,
                            onPressed: guard.unlock,
                          ),
                        for (final other in others)
                          TextButton(
                            onPressed: () => core.show(other),
                            child: Text('Go to ${other.name}', textAlign: .center),
                          ),
                        TextButton(
                          onPressed: () => setState(() => _leaving = true),
                          child: const Text('Sign out'),
                        ),
                      ],
                    ],
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Who is signed in, where and when, across the whole screen.
class const _Watermark(final String who) extends StatefulWidget {
  @override
  State<_Watermark> createState() => _WatermarkState();
}

class _WatermarkState extends State<_Watermark> {
  late final Timer _minutes;

  @override
  void initState() {
    super.initState();
    _minutes = Timer.periodic(const Duration(minutes: 1), (_) => setState(() {}));
  }

  @override
  void dispose() {
    _minutes.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final words = MaterialLocalizations.of(context);
    final now = DateTime.now();
    final time = words.formatTimeOfDay(
      .fromDateTime(now),
      alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
    );
    return IgnorePointer(
      child: ExcludeSemantics(
        child: RepaintBoundary(
          child: CustomPaint(
            painter: _WatermarkPainter(
              '${widget.who}  ${words.formatCompactDate(now)}  $time',
              TextTheme.of(context).labelSmall!.copyWith(color: const Color(0x55808080)),
            ),
          ),
        ),
      ),
    );
  }
}

class _WatermarkPainter(final String text, final TextStyle style) extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    final words = TextPainter(
      text: TextSpan(text: text, style: style),
      textDirection: .ltr,
    )..layout();
    final step = words.width + 50;
    // A square that covers the screen however it is turned.
    final half = sqrt(size.width * size.width + size.height * size.height) / 2;
    canvas
      ..clipRect(Offset.zero & size)
      ..translate(size.width / 2, size.height / 2)
      ..rotate(-pi / 4);
    for (var (y, odd) = (-half, false); y < half; (y, odd) = (y + 130, !odd)) {
      for (var x = -half - (odd ? step / 2 : 0); x < half; x += step) {
        words.paint(canvas, Offset(x, y));
      }
    }
    words.dispose();
  }

  @override
  bool shouldRepaint(_WatermarkPainter old) => (old.text, old.style) != (text, style);
}
