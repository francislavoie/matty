import 'dart:async';
import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'accounts.dart';
import 'core.dart';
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

  /// The phone was asked since [shut] and gave an answer.
  bool answered = false;

  /// What this iPhone knows the user by. Null on Android, which asks its own
  /// way, and when there is only a passcode.
  Biometry? biometry;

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
    if (_isIPhone) unawaited(_ask<String>('biometry').then(_know));
    _lifecycle = AppLifecycleListener(onHide: _hide, onShow: _show, onResume: _resume);
    _follow();
  }

  void _know(String? name) {
    final next = Biometry.values.asNameMap()[name];
    if (next == biometry) return;
    biometry = next;
    notifyListeners();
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
      answered = false;
      if (account != null) {
        if (_isLong(_opened[account.key])) _opened.remove(account.key);
        if (_admitted case (final address, final since)
            when address == account.info.address && !_isLong(since)) {
          _opened[account.key] = now;
        }
        _admitted = null;
      }
      // The lock of the one before says nothing about this one.
      return _look(moved: true);
    }
    _look();
  }

  /// Also when the phone's clock was set back meanwhile.
  static bool _isLong(DateTime? since) {
    if (since == null) return false;
    final away = DateTime.now().difference(since);
    return away.isNegative || away >= _short;
  }

  /// [moved] when another account is there than the last time.
  void _look({bool moved = false}) {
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
    if (next == shut && !(moved && next != null)) return;
    final wasOpen = moved || shut == null || shut == .checking;
    shut = next;
    if (wasOpen) answered = false;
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
    if (_isIPhone) unawaited(_ask<String>('biometry').then(_know));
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
      answered = true;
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

enum Biometry { face, touch }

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
            // It covers at once, and goes softly.
            AnimatedSwitcher(
              duration: .zero,
              reverseDuration: MediaQuery.reduceMotionOf(context) ? .zero : Durations.short4,
              layoutBuilder: (current, previous) => Stack(
                fit: .expand,
                children: [
                  for (final old in previous) IgnorePointer(key: old.key, child: old),
                  ?current,
                ],
              ),
              child: shut == null ? null : _Lock(shut, accounts.current),
            ),
          ],
        );
      },
    );
  }
}

/// What shows in place of an account that is shut: the splash, which stays
/// where it was as the app starts, with what to do at the bottom.
class const _Lock(final Shut shut, final SavedAccount? account) extends StatefulWidget {
  @override
  State<_Lock> createState() => _LockState();
}

class _LockState extends State<_Lock> {
  /// Signing out was tapped once. No dialog can come over this.
  bool _leaving = false;

  @override
  Widget build(BuildContext context) {
    final guard = Core.of(context).guard;
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final site = widget.account?.name ?? '';
    final (title, about) = switch (widget.shut) {
      _ when _leaving => (
        'Sign out?',
        'Drafts and messages that were not sent are deleted from this phone.',
      ),
      .checking => ('', ''),
      .untrusted => ('This phone is not trusted', Guard._untrusted(site)),
      .unsecured => ('Your phone has no lock', Guard._unsecured(site)),
      .locked => ('$site is locked', guard.problem ?? ''),
    };
    // The phone asks by itself first, over the splash alone.
    final waits = widget.shut == .checking || widget.shut == .locked && !guard.answered;
    return AnnotatedRegion(
      value: AppBarTheme.of(context).systemOverlayStyle!,
      child: Material(
        color: colors.surface,
        child: LayoutBuilder(
          builder: (context, room) {
            // On its side, or with large text, there is no room for both.
            final below = room.maxHeight / 2 - Splash.height / 2 - 24;
            final both = below >= MediaQuery.textScalerOf(context).scale(240);
            return Stack(
              children: [
                if (both || waits) const Positioned.fill(child: Splash()),
                Align(
                  alignment: both ? .bottomCenter : .center,
                  child: AnimatedOpacity(
                    opacity: waits ? 0 : 1,
                    duration: waits || MediaQuery.reduceMotionOf(context)
                        ? .zero
                        : Durations.short4,
                    child: IgnorePointer(
                      ignoring: waits,
                      child: ExcludeSemantics(
                        excluding: waits,
                        child: ConstrainedBox(
                          constraints: BoxConstraints(
                            maxWidth: 480,
                            maxHeight: both ? below : .infinity,
                          ),
                          child: SafeArea(
                            child: SingleChildScrollView(
                              padding: const .fromLTRB(24, 16, 24, 16),
                              child: Column(
                                mainAxisSize: .min,
                                crossAxisAlignment: .stretch,
                                children: [
                                  Semantics(
                                    header: true,
                                    child: Text(title, textAlign: .center, style: text.titleMedium),
                                  ),
                                  if (about.isNotEmpty) ...[
                                    const SizedBox(height: 4),
                                    Text(
                                      about,
                                      textAlign: .center,
                                      style: text.bodyMedium!.copyWith(
                                        color: colors.onSurfaceVariant,
                                      ),
                                    ),
                                  ],
                                  const SizedBox(height: 16),
                                  ..._buttons(context),
                                ],
                              ),
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ],
            );
          },
        ),
      ),
    );
  }

  List<Widget> _buttons(BuildContext context) {
    final core = Core.of(context);
    final guard = core.guard;
    if (_leaving) {
      return [
        FilledButton(onPressed: core.signOut, child: const Text('Sign out')),
        const SizedBox(height: 4),
        TextButton(onPressed: () => setState(() => _leaving = false), child: const Text('Cancel')),
      ];
    }
    final others = core.accounts.all.where((other) => other != widget.account && !other.expired);
    return [
      if (widget.shut == .unsecured)
        FilledButton(onPressed: guard.unlock, child: const Text('Try again'))
      else if (widget.shut == .locked)
        FilledButton.icon(
          onPressed: guard.unlock,
          icon: switch (guard.biometry) {
            .face => const Icon(LucideIcons.scanFace, size: 20),
            .touch => const Icon(LucideIcons.fingerprint, size: 20),
            null => null,
          },
          label: Text(switch (guard.biometry) {
            .face => 'Unlock with Face ID',
            .touch => 'Unlock with Touch ID',
            null => 'Unlock',
          }),
        ),
      const SizedBox(height: 4),
      for (final other in others)
        TextButton(
          onPressed: () => core.show(other),
          child: Text('Go to ${other.exactName}', textAlign: .center),
        ),
      TextButton(onPressed: () => setState(() => _leaving = true), child: const Text('Sign out')),
    ];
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
