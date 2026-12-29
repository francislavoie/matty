import 'package:flutter_rust_bridge_hooks/flutter_rust_bridge_hooks.dart';

/// Flutter runs this before every build: it compiles `crates/matty-mobile`
/// for the phone and puts the library in the app.
void main(List<String> args) async {
  await build(args, (input, output) async {
    // Flutter links only release builds, so a debug run gets a debug build of
    // the Rust code, which is much quicker to rebuild after an edit.
    await FlutterRustBridgeNativeAssetsBuilder(
      cratePath: '../../crates/matty-mobile',
      // One folder for every phone and for the tests, so they share what they
      // can, and at a fixed place, so CI can cache it (mobile.yml).
      extraCargoEnvironmentVariables: {
        'CARGO_TARGET_DIR': input.packageRoot.resolve('.dart_tool/rust').toFilePath(),
        // The oldest iOS the app runs on, as in the Xcode project. Without it
        // Rust links for iOS 10, which fails for a real iPhone.
        'IPHONEOS_DEPLOYMENT_TARGET': '15.0',
        // Takes a tenth off the library, and a little longer to build.
        'CARGO_PROFILE_RELEASE_LTO': 'fat',
      },
      buildMode: input.config.linkingEnabled
          ? FlutterRustBridgeBuildMode.release
          : FlutterRustBridgeBuildMode.debug,
    ).run(input: input, output: output);
  });
}
