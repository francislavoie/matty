import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

/// Plain on purpose: the phone's own font, neutral greys, and one blue for
/// what can be tapped. `tertiaryContainer` marks a mention of the user.
const lightColors = ColorScheme.light(
  primary: Color(0xff1c62cf),
  onPrimary: Color(0xffffffff),
  surface: Color(0xffffffff),
  onSurface: Color(0xff17181a),
  onSurfaceVariant: Color(0xff64666c),
  surfaceContainer: Color(0xfff1f1f4),
  outline: Color(0xff64666c),
  outlineVariant: Color(0xffdedee3),
  error: Color(0xffd3281e),
  onError: Color(0xffffffff),
  tertiaryContainer: Color(0xfffff0c2),
  onTertiaryContainer: Color(0xff5c4300),
);

const darkColors = ColorScheme.dark(
  primary: Color(0xff74a9ff),
  onPrimary: Color(0xff0d1420),
  surface: Color(0xff121315),
  onSurface: Color(0xffececef),
  onSurfaceVariant: Color(0xffa3a5ac),
  surfaceContainer: Color(0xff222327),
  outline: Color(0xffa3a5ac),
  outlineVariant: Color(0xff2e3035),
  error: Color(0xffff8279),
  onError: Color(0xff000000),
  tertiaryContainer: Color(0xff4a3c14),
  onTertiaryContainer: Color(0xffffe19a),
);

/// Above and below what is in a field, which makes it 44 high.
const fieldInset = 11.0;

/// From a button 44 wide to what is above or below the icon in it.
const besideButton = 10.0;

/// Around a pill 32 high, so that 44 of it can be tapped.
const aroundPill = 6.0;

/// Sizes, weights and spacing; colors come from [colors].
///
/// `scripts/mobile-sizes.py` checks that every screen keeps to these.
///
/// Space is 4, 8, 12, 16, 24 or 32. A screen and a sheet keep 16 from their
/// sides, and 24 when there is only something to fill in, in their middle. What
/// a row says begins at 52 after an icon and at 68 after a picture. A button 44
/// wide with an icon in it, or words 10 from its sides, goes 4 or 6 from the
/// side, so that what is seen is 16 from it. What is next to such a button is
/// [besideButton] further in.
///
/// A row is 52 high with one line, 60 with two and 72 with a conversation. What
/// can be tapped is 44 high to a finger, and pills in it are seen 32 high. An
/// icon is 16 in small text and as a chevron, 20 in a row or a button, and 24
/// in a bar. A picture is 24 or 32 in a line of text, 40 in a row, 56 on top of
/// a screen and 96 when the screen is about it. Corners are 10, and 4 or 8 for
/// what is small or in such a box.
ThemeData mattyTheme(ColorScheme colors) {
  final base = ThemeData(colorScheme: colors);
  final iOS = base.platform == .iOS;
  final isDark = colors.brightness == .dark;
  TextStyle size(double size, [FontWeight weight = .w400]) => TextStyle(
    fontSize: size,
    height: 1.375,
    fontWeight: weight,
    // iPhone's font is set tighter as it grows, which Flutter leaves to us.
    letterSpacing: iOS
        ? switch (size) {
            >= 28 => -.6,
            >= 17 => -.43,
            16 => -.31,
            15 => -.23,
            14 => -.15,
            _ => -.08,
          }
        : 0,
  );
  return base.copyWith(
    scaffoldBackgroundColor: colors.surface,
    // iPhone rows darken when pressed; they do not ripple.
    splashFactory: iOS ? NoSplash.splashFactory : null,
    textTheme: base.textTheme
        .copyWith(
          headlineMedium: size(28, .w700).copyWith(height: 1.2),
          titleLarge: size(20, .w700),
          titleMedium: size(17, .w600).copyWith(height: 1.25),
          bodyLarge: size(16),
          bodyMedium: size(15),
          bodySmall: size(13),
          labelLarge: size(14, .w600),
        )
        .apply(bodyColor: colors.onSurface, displayColor: colors.onSurface),
    appBarTheme: AppBarThemeData(
      // Android's own buttons sit on the app's color, not on a grey bar.
      systemOverlayStyle: (isDark ? SystemUiOverlayStyle.light : SystemUiOverlayStyle.dark)
          .copyWith(
            statusBarColor: Colors.transparent,
            systemNavigationBarColor: colors.surface,
            systemNavigationBarIconBrightness: isDark ? .light : .dark,
            systemNavigationBarContrastEnforced: false,
          ),
      backgroundColor: colors.surface,
      foregroundColor: colors.onSurface,
      iconTheme: IconThemeData(color: colors.primary),
      actionsPadding: const .only(right: 6),
      scrolledUnderElevation: 0,
      centerTitle: false,
      toolbarHeight: 52,
      leadingWidth: 48,
    ),
    dividerTheme: DividerThemeData(color: colors.outlineVariant, thickness: 1, space: 1),
    actionIconTheme: ActionIconThemeData(
      backButtonIconBuilder: (_) =>
          Icon(iOS ? LucideIcons.chevronLeft : LucideIcons.arrowLeft, size: iOS ? 28 : 24),
    ),
    iconButtonTheme: IconButtonThemeData(
      style: IconButton.styleFrom(
        foregroundColor: colors.primary,
        fixedSize: const .square(44),
        tapTargetSize: .shrinkWrap,
      ),
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        minimumSize: const .new(44, 44),
        padding: const .symmetric(horizontal: 16, vertical: 8),
        shape: const RoundedSuperellipseBorder(borderRadius: .all(.circular(10))),
        tapTargetSize: .shrinkWrap,
        textStyle: size(16, .w600),
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        foregroundColor: colors.onSurface,
        minimumSize: const .new(44, 44),
        padding: const .symmetric(horizontal: 16, vertical: 8),
        tapTargetSize: .shrinkWrap,
        side: BorderSide(color: colors.outlineVariant),
        shape: const RoundedSuperellipseBorder(borderRadius: .all(.circular(10))),
        textStyle: size(16, .w500),
      ),
    ),
    textButtonTheme: TextButtonThemeData(
      style: TextButton.styleFrom(
        minimumSize: const .new(44, 44),
        padding: const .symmetric(horizontal: 10, vertical: 8),
        tapTargetSize: .shrinkWrap,
        textStyle: size(16, .w500),
      ),
    ),
    // Above the box a message is written in.
    snackBarTheme: const SnackBarThemeData(
      shape: RoundedSuperellipseBorder(borderRadius: .all(.circular(10))),
      behavior: .floating,
      insetPadding: .fromLTRB(16, 0, 16, 72),
    ),
    bottomSheetTheme: BottomSheetThemeData(
      backgroundColor: colors.surface,
      shape: const RoundedSuperellipseBorder(borderRadius: .vertical(top: .circular(20))),
    ),
    listTileTheme: const ListTileThemeData(
      contentPadding: .symmetric(horizontal: 16),
      horizontalTitleGap: 12,
      minLeadingWidth: 24,
      minTileHeight: 52,
      minVerticalPadding: 8,
    ),
    inputDecorationTheme: InputDecorationThemeData(
      filled: true,
      fillColor: colors.surfaceContainer,
      hintStyle: size(16).copyWith(color: colors.onSurfaceVariant),
      // 44 high with one line in it.
      isDense: true,
      contentPadding: const .symmetric(horizontal: 16, vertical: fieldInset),
      border: const OutlineInputBorder(borderRadius: .all(.circular(22)), borderSide: .none),
    ),
  );
}
