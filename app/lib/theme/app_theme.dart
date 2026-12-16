import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

/// Application-wide presentation theme.
///
/// Kept in one place so platform differences (currently the Windows CJK
/// font) are applied consistently to every Material component instead of
/// being patched per page.
class AppTheme {
  AppTheme._();

  /// Font family pinned on Windows.
  ///
  /// Windows Material typography defaults to Segoe UI, which has no Han
  /// glyphs. Flutter resolves each missing character through the system font
  /// fallback, which may pick a face from a different family and weight than
  /// the Latin text around it. Chinese strings can therefore render with a
  /// different glyph shape and apparent weight from the rest of the same
  /// label; CJK-only strings can also pick up a weight unrelated to the
  /// requested [FontWeight].
  ///
  /// Microsoft YaHei ships with Windows and covers both Han and Latin, so
  /// making it the primary family keeps a label on one face. Android and
  /// other targets keep their platform default (Noto Sans CJK, PingFang,
  /// etc.), which already resolves Han correctly.
  static const String windowsFontFamily = 'Microsoft YaHei';

  /// Platform-appropriate primary font family.
  static String? get _defaultFontFamily =>
      defaultTargetPlatform == TargetPlatform.windows
      ? windowsFontFamily
      : null;

  /// The app's Material 3 light theme.
  ///
  /// `ThemeData.fontFamily` is applied to the default text theme, and
  /// Material components derive their own `TextStyle`s from that text theme
  /// (buttons use `labelLarge`, snack bars `bodyMedium`, popup menus
  /// `labelLarge`, and so on). Keeping the family in the theme therefore
  /// covers component-level text styles that replace the ambient
  /// `DefaultTextStyle`, not just plain [Text] widgets.
  static ThemeData light() => ThemeData(
    useMaterial3: true,
    colorSchemeSeed: Colors.indigo,
    fontFamily: _defaultFontFamily,
  );
}
