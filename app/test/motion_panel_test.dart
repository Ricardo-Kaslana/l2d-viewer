import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:live2d_viewer/features/viewer/motion_panel.dart';

void main() {
  testWidgets('empty motion panel still exposes the import action', (
    tester,
  ) async {
    var importCalls = 0;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: MotionPanel(
            groups: const [],
            onTap: (_) {},
            onImport: () => importCalls++,
          ),
        ),
      ),
    );

    expect(find.text('Motions (0)'), findsOneWidget);
    expect(find.textContaining('No motions yet'), findsOneWidget);
    await tester.tap(find.byTooltip('Import motions'));
    expect(importCalls, 1);
  });

  testWidgets('imported rows expose rename and delete menu actions', (
    tester,
  ) async {
    String? renamed;
    String? deleted;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: MotionPanel(
            groups: const ['Wave'],
            importedGroups: const {'Wave'},
            onTap: (_) {},
            onRename: (name) => renamed = name,
            onDelete: (name) => deleted = name,
          ),
        ),
      ),
    );

    expect(find.text('imported'), findsOneWidget);
    await tester.tap(find.byTooltip('Imported motion actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Rename'));
    await tester.pumpAndSettle();
    expect(renamed, 'Wave');

    await tester.tap(find.byTooltip('Imported motion actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    expect(deleted, 'Wave');
  });
}
