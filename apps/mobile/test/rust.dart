import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:matty/src/rust/frb_generated.dart';
import 'package:path_provider_platform_interface/path_provider_platform_interface.dart';
import 'package:plugin_platform_interface/plugin_platform_interface.dart';

/// `RustLib.init` for tests: `flutter test` builds the library for this
/// computer but leaves it outside of any app, so it is loaded by its path.
/// There is no keychain either, so an empty one stands in, and no iPhone to
/// show notifications.
Future<void> loadRust() {
  FlutterSecureStorage.setMockInitialValues({});
  final phone = TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
  for (final channel in const ['matty/notifications', 'matty/share', 'matty/guard']) {
    phone.setMockMethodCallHandler(MethodChannel(channel), (_) async => null);
  }
  final (system, file) = Platform.isMacOS
      ? ('macos', 'libmatty_mobile.dylib')
      : ('linux', 'libmatty_mobile.so');
  final library = ExternalLibrary.open(
    '${Directory.current.path}/build/native_assets/$system/$file',
  );
  return RustLib.init(externalLibrary: library);
}

/// The app's folders on this computer, in [path].
class Folders(final String path) extends PathProviderPlatform with MockPlatformInterfaceMixin {
  @override
  Future<String?> getApplicationSupportPath() async => path;
  @override
  Future<String?> getApplicationCachePath() async => '$path/cache';
}

/// Folders of a phone that has loaded the demo before.
void demoFolders() {
  final folder = Directory.systemTemp.createTempSync('matty');
  Directory('${folder.path}/cache').createSync();
  File('../../crates/matty-web/demo/demo.sqlite').copySync('${folder.path}/cache/demo.sqlite');
  PathProviderPlatform.instance = Folders(folder.path);
  addTearDown(() => folder.deleteSync(recursive: true));
}
