import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:image_picker_android/image_picker_android.dart';
import 'package:image_picker_platform_interface/image_picker_platform_interface.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'about.dart';
import 'core.dart';
import 'display.dart';
import 'files.dart';
import 'guard.dart';
import 'home.dart';
import 'integrations.dart';
import 'links.dart';
import 'notifications.dart';
import 'sharing.dart';
import 'sign_in.dart';
import 'src/rust/api/account.dart' as rust;
import 'src/rust/frb_generated.dart';
import 'terms.dart';
import 'theme.dart';
import 'transitions.dart';
import 'welcome.dart';

Future<void> main() async {
  // Leaves the icons nobody uses out of the app, in all seven of Lucide's fonts.
  LucideIcons.forceCompileTimeTreeShaking();
  WidgetsFlutterBinding.ensureInitialized();
  LicenseRegistry.addLicense(rustLicenses);
  // Below Android 16 it would open the file browser for photos.
  if (ImagePickerPlatform.instance case final ImagePickerAndroid photos) {
    photos.useAndroidPhotoPicker = true;
  }
  await RustLib.init();
  runApp(Core(core: MattyCore()..start(), child: const MattyApp()));
}

class const MattyApp({super.key}) extends StatefulWidget {
  @override
  State<MattyApp> createState() => _MattyAppState();
}

class _MattyAppState extends State<MattyApp> with WidgetsBindingObserver {
  final _messenger = GlobalKey<ScaffoldMessengerState>();
  final _navigator = GlobalKey<NavigatorState>();
  late final _transitions = Transitions(_core);
  late final MattyCore _core;
  late final StreamSubscription<String> _failures;
  late final AppLifecycleListener _lifecycle;
  Notifications? _notifications;
  late final Sharing _sharing;
  Stage? _stage;
  late int _workspace;

  /// When the app last left the screen.
  DateTime _hidden = .fromMillisecondsSinceEpoch(0);

  @override
  void initState() {
    super.initState();
    _core = Core.read(context)
      ..addListener(_followStage)
      ..addListener(_openForm);
    _workspace = _core.workspace;
    // The phone closes connections while the app is away.
    _lifecycle = AppLifecycleListener(
      onHide: () {
        _core.visible = false;
        _hidden = DateTime.now();
      },
      onShow: () {
        _core.visible = true;
        // After a moment, such as picking a photo, they are mostly still open,
        // and connecting again would hold up what is sent next.
        final away = DateTime.now().difference(_hidden);
        rust.resumed(long: away.isNegative || away > const Duration(seconds: 5));
        _notifications?.resumed();
        unawaited(_sharing.look());
      },
    );
    if (defaultTargetPlatform case .iOS || .android) {
      _notifications = Notifications(_core, _navigator)..start();
    }
    _sharing = Sharing(_core, _navigator)..start();
    _core.guard.start();
    unawaited(Unpicked.takeBack(_core));
    WidgetsBinding.instance.addObserver(this);
    // Android names the link that started the app here. The iPhone sends it
    // once the app is on screen.
    final link = WidgetsBinding.instance.platformDispatcher.defaultRouteName;
    if (link != Navigator.defaultRouteName) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _arrive(link));
    }
    _failures = _core.failures.stream.listen(
      (message) => _messenger.currentState!
        ..hideCurrentSnackBar()
        ..showSnackBar(SnackBar(content: Text(message))),
    );
  }

  void _arrive(String link) => unawaited(
    Sharing.opens(link) ? _sharing.look() : followFromOutside(_navigator.currentState!, link),
  );

  /// A link another app opened. Matty's own screens have no addresses.
  @override
  Future<bool> didPushRouteInformation(RouteInformation routeInformation) async {
    _arrive('${routeInformation.uri}');
    return true;
  }

  /// Android's back would go on under the lock.
  @override
  Future<bool> didPopRoute() async {
    if (_core.guard.shut == null) return false;
    await SystemNavigator.pop();
    return true;
  }

  bool _keyboard = false;

  /// Android's back puts the keyboard away and leaves the cursor, so it would
  /// come back by itself when a sheet closes.
  @override
  void didChangeMetrics() {
    if (defaultTargetPlatform != .android) return;
    final wasOpen = _keyboard;
    _keyboard = View.of(context).viewInsets.bottom > 0;
    if (!wasOpen || _keyboard) return;
    final focus = FocusManager.instance.primaryFocus;
    if (focus?.context?.findAncestorStateOfType<EditableTextState>() != null) focus!.unfocus();
  }

  /// Signing out closes every screen that was open. What a snack bar says or
  /// offers is about the account it came up in, and goes when another opens.
  void _followStage() {
    if (_stage == .open && (_core.stage != .open || _core.terms != null)) {
      _navigator.currentState!.popUntil((route) => route.isFirst);
    }
    _stage = _core.stage;
    if (_workspace != _core.workspace) {
      _workspace = _core.workspace;
      _messenger.currentState?.clearSnackBars();
    }
  }

  bool _formOpen = false;

  /// A form opens over whatever is on screen. The next one shows in its place.
  Future<void> _openForm() async {
    final form = _core.form;
    if (form == null || _formOpen) return;
    _formOpen = true;
    await _navigator.currentState!.push(
      MaterialPageRoute<void>(fullscreenDialog: true, builder: (_) => FormScreen(form)),
    );
    _formOpen = false;
    // One that came while that one closed.
    if (mounted) unawaited(_openForm());
  }

  @override
  void dispose() {
    _core
      ..removeListener(_followStage)
      ..removeListener(_openForm);
    WidgetsBinding.instance.removeObserver(this);
    _lifecycle.dispose();
    _notifications?.dispose();
    _sharing.dispose();
    _core.guard.dispose();
    _failures.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: _core.appearance,
    builder: (context, appearance, _) => MaterialApp(
      navigatorKey: _navigator,
      scaffoldMessengerKey: _messenger,
      navigatorObservers: [_transitions],
      title: 'Matty',
      debugShowCheckedModeBanner: false,
      theme: mattyTheme(lightColors),
      darkTheme: mattyTheme(darkColors),
      themeMode: appearance,
      builder: (context, child) => Guarded(child: ClockChoice(child: child!)),
      home: const _Home(),
    ),
  );
}

/// The first screen: the account that is open, or signing in to one.
class const _Home() extends StatefulWidget {
  @override
  State<_Home> createState() => _HomeState();
}

class _HomeState extends State<_Home> {
  /// Nothing but the splash was shown so far.
  bool _new = true;

  @override
  Widget build(BuildContext context) {
    final core = Core.read(context);
    Core.watch(context, #stage, (core) => (core.stage, core.accounts.open, core.terms));
    if (core.stage == .open) _new = false;
    return switch (core.stage) {
      .starting => const Splash(),
      .signedOut => ServerScreen(again: core.accounts.current, arriving: _new),
      .open when core.terms != null => TermsScreen(core.terms!),
      // Another account starts over on Home.
      .open => Shell(key: ValueKey(core.accounts.open)),
    };
  }
}
