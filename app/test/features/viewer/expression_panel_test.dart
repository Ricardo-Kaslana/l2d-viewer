import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:live2d_viewer/features/viewer/expression_panel.dart';

Widget _harness(Widget child) {
  return MaterialApp(home: Scaffold(body: child));
}

void main() {
  testWidgets('lists every expression and reports taps', (tester) async {
    final selected = <String>[];
    await tester.pumpWidget(
      _harness(
        ExpressionPanel(
          expressions: const ['Smile', 'Sad'],
          onSelect: selected.add,
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('Expressions (2)'), findsOneWidget);
    expect(find.text('Smile'), findsOneWidget);
    expect(find.text('Sad'), findsOneWidget);

    await tester.tap(find.text('Sad'));
    await tester.pumpAndSettle();
    expect(selected, ['Sad']);
  });

  testWidgets('highlights the active expression and clears it', (tester) async {
    var cleared = 0;
    await tester.pumpWidget(
      _harness(
        ExpressionPanel(
          expressions: const ['Smile', 'Sad'],
          active: 'Smile',
          onSelect: (_) {},
          onClear: () => cleared++,
        ),
      ),
    );
    await tester.pumpAndSettle();

    final check = find.byIcon(Icons.check);
    expect(check, findsOneWidget);
    // The check lives in the active row, which is tinted as selected.
    final activeMaterial = tester.widget<Material>(
      find.ancestor(of: check, matching: find.byType(Material)).first,
    );
    final scheme = Theme.of(tester.element(check)).colorScheme;
    expect(activeMaterial.color, scheme.primaryContainer);
    expect(find.text('Smile'), findsOneWidget);

    await tester.tap(find.byTooltip('Clear expression'));
    await tester.pumpAndSettle();
    expect(cleared, 1);
  });

  testWidgets('the clear action is disabled while nothing is active', (
    tester,
  ) async {
    await tester.pumpWidget(
      _harness(
        ExpressionPanel(
          expressions: const ['Smile'],
          onSelect: (_) {},
          onClear: () {},
        ),
      ),
    );
    await tester.pumpAndSettle();

    final clear = tester.widget<IconButton>(
      find.widgetWithIcon(IconButton, Icons.layers_clear),
    );
    expect(clear.onPressed, isNull);
  });

  testWidgets('shows the empty message when the model has no expressions', (
    tester,
  ) async {
    await tester.pumpWidget(
      _harness(
        ExpressionPanel(
          expressions: const [],
          onSelect: (_) {},
          emptyMessage: 'No expressions here.',
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('Expressions (0)'), findsOneWidget);
    expect(find.text('No expressions here.'), findsOneWidget);
  });

  testWidgets('collapses and expands through the chevron', (tester) async {
    final expanded = <bool>[];
    await tester.pumpWidget(
      _harness(
        ExpressionPanel(
          expressions: const ['Smile'],
          onSelect: (_) {},
          onExpandToggle: expanded.add,
        ),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Collapse expression list'));
    await tester.pumpAndSettle();
    expect(find.text('Smile'), findsNothing);
    expect(find.text('Tap to expand'), findsOneWidget);

    await tester.tap(find.byTooltip('Expand expression list'));
    await tester.pumpAndSettle();
    expect(find.text('Smile'), findsOneWidget);
    expect(expanded, [false, true]);
  });

  testWidgets('the expanding variant fits a flex parent without overflow', (
    tester,
  ) async {
    await tester.pumpWidget(
      _harness(
        Column(
          children: [
            Expanded(
              child: ExpressionPanel(
                expressions: const ['Smile', 'Sad', 'Angry'],
                onSelect: (_) {},
                scrollable: true,
                expand: true,
              ),
            ),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(tester.takeException(), isNull);
    expect(find.text('Angry'), findsOneWidget);
  });
}
