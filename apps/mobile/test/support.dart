// The app over the real Rust library and a stand-in server.

import 'dart:async';
import 'dart:collection';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_web_auth_2_platform_interface/flutter_web_auth_2_platform_interface.dart';
import 'package:image_picker_platform_interface/image_picker_platform_interface.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/channels.dart';
import 'package:matty/conversation.dart';
import 'package:matty/core.dart';
import 'package:matty/lists.dart';
import 'package:matty/main.dart';
import 'package:matty/parts.dart';
import 'package:matty/sign_in.dart';
import 'package:path_provider_platform_interface/path_provider_platform_interface.dart';
import 'package:plugin_platform_interface/plugin_platform_interface.dart';
import 'package:url_launcher_platform_interface/link.dart';
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart';

import '../tool/server.dart';
import 'rust.dart';

export '../tool/server.dart';
export 'rust.dart';

/// Where the app of this test keeps its files.
late Directory folder;
late FakeServer server;
late MattyCore core;

/// Rust and the server answer on their own time. This waits for [ready] and,
/// where it is to [settle], for what still loads or moves.
Future<void> waitFor(WidgetTester tester, bool Function() ready, {bool settle = true}) async {
  bool waiting() =>
      !ready() || settle && find.byType(CircularProgressIndicator).evaluate().isNotEmpty;
  bool moving() => settle && tester.binding.hasScheduledFrame;
  for (var tries = 0; tries < 400 && (waiting() || moving()); tries++) {
    final answer = waiting();
    if (answer) await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
    await tester.pump(Duration(milliseconds: answer ? 20 : 100));
  }
  if (!ready()) fail('This did not come. On screen: ${_words()}');
  if (waiting()) fail('This loads without end: ${_words()}');
}

/// Everything that can be read on screen, to see why a test failed.
String _words() => [
  for (final text in find.byType(RichText).hitTestable().evaluate())
    (text.widget as RichText).text.toPlainText(),
].join(' | ');

bool shows(String text) => find.text(text).evaluate().isNotEmpty;

/// Gives the app the screen of a phone, not the wide one that tests have.
void onPhone(WidgetTester tester) {
  tester.view
    ..physicalSize = const Size(400, 860)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
}

/// The smallest phone, with text at twice the size. What does not fit throws.
void onSmallPhone(WidgetTester tester) {
  tester.view
    ..physicalSize = const Size(320, 568)
    ..devicePixelRatio = 1;
  tester.platformDispatcher.textScaleFactorTestValue = 2;
  addTearDown(tester.view.reset);
  addTearDown(tester.platformDispatcher.clearAllTestValues);
}

/// In the app this lives until the phone ends it, so the answer to something
/// asked before may still come.
class _Core extends MattyCore {
  bool _closed = false;

  @override
  void notifyListeners() {
    if (!_closed) super.notifyListeners();
  }

  @override
  void dispose() {
    _closed = true;
    super.dispose();
  }
}

/// Starts the app, as if someone tapped its icon.
Future<void> start(WidgetTester tester) async {
  core = _Core();
  await tester.pumpWidget(Core(key: UniqueKey(), core: core, child: const MattyApp()));
  await tester.runAsync(core.start);
  await tester.pump();
}

/// Closes the app, as if the phone did.
Future<void> stop(WidgetTester tester) async {
  await tester.pumpWidget(const SizedBox());
  core.dispose();
}

/// Starts the app on a new phone, next to a new [server].
Future<void> begin(WidgetTester tester, {bool small = false}) async {
  small ? onSmallPhone(tester) : onPhone(tester);
  FlutterSecureStorage.setMockInitialValues({});
  await tester.runAsync(() async {
    folder = await Directory.systemTemp.createTemp('matty');
    server = await FakeServer.start();
  });
  PathProviderPlatform.instance = Folders(folder.path);
  addTearDown(() => server.stop());
  await start(tester);
  expect(find.byType(ServerScreen), findsOneWidget);
}

Future<void> findServer(WidgetTester tester) async {
  await tester.enterText(find.byType(TextField), server.address);
  await tester.ensureVisible(find.text('Continue'));
  await tester.pump();
  await tester.tap(find.text('Continue'));
  await waitFor(tester, () => find.byType(SignInScreen).evaluate().isNotEmpty);
}

Future<void> signIn(WidgetTester tester, String name, String password) async {
  await tester.enterText(find.byType(TextField).first, name);
  await tester.enterText(find.byType(TextField).last, password);
  await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
}

/// Signs in, and waits for everything from the server and for [text].
Future<void> enter(WidgetTester tester, [String text = 'Design']) async {
  await findServer(tester);
  await signIn(tester, 'ada', 'right');
  await waitFor(tester, () => shows(text) && core.loaded);
}

/// Taps [what] once it is on screen.
Future<void> press(WidgetTester tester, Finder what) async {
  await tester.ensureVisible(what);
  await tester.pumpAndSettle();
  await tester.tap(what);
}

/// From Home to the screen that finds channels, people and messages.
Future<void> openSearch(WidgetTester tester) async {
  if (find.byType(SearchBox).evaluate().isEmpty) {
    await tester.drag(find.byType(CustomScrollView), const Offset(0, 2000));
    await tester.pumpAndSettle();
  }
  // A button lies over it.
  await tester.tap(find.byType(SearchBox).first, warnIfMissed: false);
  await waitFor(tester, () => find.byType(SearchScreen).evaluate().isNotEmpty);
}

/// Searches the messages for [terms] on that screen.
Future<void> search(WidgetTester tester, String terms) async {
  await tester.enterText(find.byType(TextField).last, terms);
  await tester.testTextInput.receiveAction(.search);
  await tester.pump();
  await waitFor(tester, () => core.found?.terms == terms);
}

/// Picks [what] from what Home can add.
Future<void> add(WidgetTester tester, String what) async {
  await tester.tap(find.byTooltip('Add'));
  await tester.pumpAndSettle();
  await tester.tap(find.text(what));
}

Future<void> browse(WidgetTester tester) async {
  await add(tester, 'Browse channels');
  await waitFor(tester, () => find.byType(BrowseScreen).evaluate().isNotEmpty);
}

/// The messages of the conversation on screen, which it can show in two kinds of lists.
final messageList = find.descendant(
  of: find.byType(Conversation),
  matching: find.byWidgetPredicate((widget) => widget is ScrollView && widget.reverse),
);

/// Scrolls through the conversation until [what] is in its list.
Future<void> seek(WidgetTester tester, FinderBase<Object?> what) async {
  if (what.evaluate().isEmpty) await toNewest(tester);
  for (var tries = 0; what.evaluate().isEmpty && tries < 20; tries++) {
    await tester.drag(messageList, const Offset(0, 300));
    await tester.pumpAndSettle();
  }
}

/// Taps the words [text] in a message of the conversation on screen.
Future<void> pressText(WidgetTester tester, FinderBase<TextRangeContext> text) async {
  await seek(tester, text);
  final box = text.evaluate().first.renderObject;
  await tester.ensureVisible(find.byElementPredicate((it) => it.renderObject == box).first);
  await tester.pumpAndSettle();
  await tester.tapOnText(text);
}

/// Mutes the channel whose details are open.
Future<void> mute(WidgetTester tester) async {
  await tester.tap(find.text('Mute'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('Until I unmute it'));
  await tester.pumpAndSettle();
}

/// Goes back until there is nowhere to go back to.
Future<void> home(WidgetTester tester) async {
  while (find.byType(BackButton).evaluate().isNotEmpty) {
    await tester.pageBack();
    await tester.pumpAndSettle();
  }
}

/// Scrolls to the end of the conversation, which opens at its first new message.
Future<void> toNewest(WidgetTester tester) async {
  await tester.drag(messageList, const Offset(0, -5000));
  await tester.pumpAndSettle();
}

/// Scrolls to [text] in the list on screen.
Future<void> reveal(WidgetTester tester, String text) async {
  await tester.scrollUntilVisible(find.text(text), 100, scrollable: find.byType(Scrollable).last);
  await tester.pumpAndSettle();
}

/// A red dot.
final red = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR42mM4oaEBAALUARk7rVwIAAAAAElFTkSuQmCC',
);

/// What the phone keeps, which it does not say while it is [locked].
class Keychain(final Map<String, String> _kept) extends MapBase<String, String> {
  bool locked = false;

  @override
  String? operator [](Object? key) => locked ? throw PlatformException(code: 'locked') : _kept[key];

  @override
  void operator []=(String key, String value) => _kept[key] = value;

  @override
  Iterable<String> get keys => _kept.keys;

  @override
  void clear() => _kept.clear();

  @override
  String? remove(Object? key) => _kept.remove(key);
}

/// The phone's photos, where someone picks [red].
class Photos(final String folder) extends ImagePickerPlatform {
  ImagePickerOptions? asked;

  @override
  Future<XFile?> getImageFromSource({
    required ImageSource source,
    ImagePickerOptions options = const ImagePickerOptions(),
  }) async {
    asked = options;
    return XFile((File('$folder/image_picker_1.png')..writeAsBytesSync(red)).path);
  }
}

/// Stands in for the iPhone's side of notifications.
class Phone {
  static const _channel = MethodChannel('matty/notifications');
  final calls = <MethodCall>[];
  final TestDefaultBinaryMessenger _messenger;
  Map<String, String>? _tapped;

  /// When the user allows notifications, if not at once.
  Completer<void>? allowed;

  /// What Apple or Google know this build as, if they deliver to it.
  Map<String, String>? app = {'platform': 'apple', 'app': 'dev.karyalabs.matty'};

  /// What they call the app on this phone.
  String token = 'c0ffee';

  Phone(WidgetTester tester) : _messenger = tester.binding.defaultBinaryMessenger {
    _messenger.setMockMethodCallHandler(_channel, (call) async {
      calls.add(call);
      if (call.method == 'register') await allowed?.future;
      return switch (call.method) {
        'app' => app,
        'register' => {'token': token, 'sandbox': true},
        'key' => 'a2V5',
        'tapped' => _tapped,
        _ => null,
      };
    });
  }

  /// What it was last asked to do with [method].
  Object? asked(String method) => calls.lastWhere((call) => call.method == method).arguments;

  /// Google calls the app on this phone something else from now on.
  Future<void> rename(String token) async {
    this.token = token;
    final call = _channel.codec.encodeMethodCall(const MethodCall('renewed'));
    await _messenger.handlePlatformMessage(_channel.name, call, (_) {});
  }

  Future<void> tap(Map<String, String> notification) async {
    _tapped = notification;
    final call = _channel.codec.encodeMethodCall(const MethodCall('tapped'));
    await _messenger.handlePlatformMessage(_channel.name, call, (_) {});
  }
}

/// Stands in for the phone's browser sheet.
class Browser() extends FlutterWebAuth2Platform with MockPlatformInterfaceMixin {
  late String Function(Uri asked) answer;

  @override
  Future<String> authenticate({
    required String url,
    required String callbackUrlScheme,
    required Map<String, dynamic> options,
  }) async => answer(Uri.parse(url));
}

/// Stands in for the phone's browser.
class Launcher(final ValueChanged<String> onOpen)
    extends UrlLauncherPlatform
    with MockPlatformInterfaceMixin {
  @override
  LinkDelegate? get linkDelegate => null;

  @override
  Future<bool> launchUrl(String url, LaunchOptions options) async {
    onOpen(url);
    return true;
  }
}
