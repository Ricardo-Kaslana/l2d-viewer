import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:live2d_viewer/theme/app_theme.dart';

/// The effective font family of [text], after the ambient `DefaultTextStyle`
/// and the widget's own style are merged the way `Text` merges them.
String? effectiveFontFamily(WidgetTester tester, String text) {
  final finder = find.text(text);
  expect(finder, findsWidgets, reason: 'expected a Text widget "$text"');
  final element = tester.element(finder.first);
  final style = (element.widget as Text).style;
  return DefaultTextStyle.of(element).style.merge(style).fontFamily;
}

void expectWindowsFont(WidgetTester tester, String text) {
  expect(
    effectiveFontFamily(tester, text),
    AppTheme.windowsFontFamily,
    reason: '"$text" should render on the Windows CJK family',
  );
}

void main() {
  group('AppTheme font selection', () {
    tearDown(() => debugDefaultTargetPlatformOverride = null);

    test('Windows pins Microsoft YaHei across the text theme', () {
      debugDefaultTargetPlatformOverride = TargetPlatform.windows;

      final theme = AppTheme.light();

      expect(
        theme.textTheme.bodyMedium?.fontFamily,
        AppTheme.windowsFontFamily,
      );
      expect(
        theme.textTheme.labelLarge?.fontFamily,
        AppTheme.windowsFontFamily,
      );
      expect(
        theme.primaryTextTheme.bodyMedium?.fontFamily,
        AppTheme.windowsFontFamily,
      );
    });

    test('other platforms keep the Material platform default', () {
      debugDefaultTargetPlatformOverride = TargetPlatform.android;

      final theme = AppTheme.light();

      expect(
        theme.textTheme.bodyMedium?.fontFamily,
        isNot(AppTheme.windowsFontFamily),
      );
    });
  });

  testWidgets('Material component text stays on the Windows CJK font', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.windows;
    try {
      final messengerKey = GlobalKey<ScaffoldMessengerState>();
      await tester.pumpWidget(
        MaterialApp(
          theme: AppTheme.light(),
          scaffoldMessengerKey: messengerKey,
          home: Scaffold(
            appBar: AppBar(title: const Text('App bar')),
            body: ListView(
              children: [
                const Text('Plain body'),
                FilledButton(
                  onPressed: () {},
                  child: const Text('Filled button'),
                ),
                TextButton(onPressed: () {}, child: const Text('Text button')),
                const ListTile(
                  title: Text('List title'),
                  subtitle: Text('List subtitle'),
                ),
                PopupMenuButton<int>(
                  child: const Text('Open menu'),
                  itemBuilder: (_) => const [
                    PopupMenuItem<int>(value: 1, child: Text('Popup item')),
                  ],
                ),
              ],
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      // Plain text, AppBar title, and buttons all replace or derive their own
      // DefaultTextStyle. None may fall back to a system CJK face.
      expectWindowsFont(tester, 'App bar');
      expectWindowsFont(tester, 'Plain body');
      expectWindowsFont(tester, 'Filled button');
      expectWindowsFont(tester, 'Text button');
      expectWindowsFont(tester, 'List title');
      expectWindowsFont(tester, 'List subtitle');

      // Popup menus and snack bars install a fresh DefaultTextStyle.
      await tester.tap(find.text('Open menu'));
      await tester.pumpAndSettle();
      expectWindowsFont(tester, 'Popup item');
      await tester.tapAt(const Offset(5, 5));
      await tester.pumpAndSettle();

      messengerKey.currentState!.showSnackBar(
        const SnackBar(content: Text('Snack text')),
      );
      await tester.pumpAndSettle();
      expectWindowsFont(tester, 'Snack text');

      // Dialog title and content each get their own DefaultTextStyle.
      final context = tester.element(find.text('Plain body'));
      showDialog<void>(
        context: context,
        builder: (dialogContext) => AlertDialog(
          title: const Text('Dialog title'),
          content: const Text('Dialog content'),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(dialogContext).pop(),
              child: const Text('Dialog action'),
            ),
          ],
        ),
      );
      await tester.pumpAndSettle();
      expectWindowsFont(tester, 'Dialog title');
      expectWindowsFont(tester, 'Dialog content');
      expectWindowsFont(tester, 'Dialog action');
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });
}
