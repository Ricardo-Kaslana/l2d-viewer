import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:live2d_viewer/features/viewer/parameter_panel.dart';
import 'package:live2d_viewer/src/rust/render/parameters.dart';

import '../../support/parameter_fixtures.dart';

/// Hosts the panel at a phone-ish width inside a bounded height, the shape the
/// control sheet gives it.
Widget _host(ParameterPanel panel) {
  return MaterialApp(
    home: Scaffold(
      body: Center(child: SizedBox(width: 420, height: 560, child: panel)),
    ),
  );
}

void main() {
  testWidgets('renders one row per parameter with its id and value', (
    tester,
  ) async {
    final parameters = [
      parameterSnapshot(),
      parameterSnapshot(index: 1, id: 'ParamAngleY', value: -4.5),
      parameterSnapshot(
        index: 2,
        id: 'ParamEyeBallX',
        minimum: -1,
        maximum: 1,
        value: 0.25,
      ),
    ];
    await tester.pumpWidget(_host(ParameterPanel(parameters: parameters)));

    expect(find.text('ParamAngleX'), findsOneWidget);
    expect(find.text('ParamAngleY'), findsOneWidget);
    expect(find.text('ParamEyeBallX'), findsOneWidget);
    expect(find.byType(Slider), findsNWidgets(3));
    expect(find.text('0 pinned / 3'), findsOneWidget);
    // Values render in the model's own units, at a scale-appropriate precision.
    expect(find.text('-4.5'), findsOneWidget);
    expect(find.text('0.25'), findsOneWidget);
  });

  testWidgets('dragging a slider forwards a normalized position and pins the '
      'row', (tester) async {
    final calls = <(ParameterSnapshot, double)>[];
    await tester.pumpWidget(
      _host(
        ParameterPanel(
          parameters: [parameterSnapshot()],
          onOverrideChanged: (parameter, normalized) =>
              calls.add((parameter, normalized)),
        ),
      ),
    );
    expect(find.text('0 pinned / 1'), findsOneWidget);

    await tester.drag(find.byType(Slider), const Offset(40, 0));
    await tester.pump();

    expect(calls, isNotEmpty);
    final (parameter, normalized) = calls.last;
    expect(parameter.id, 'ParamAngleX');
    expect(normalized, greaterThan(0.5));
    expect(normalized, lessThanOrEqualTo(1.0));
    // The panel pessimistically marks the row pinned until a fresh snapshot
    // arrives, so the user sees the drag take effect immediately.
    expect(find.text('1 pinned / 1'), findsOneWidget);
  });

  testWidgets('a tab switch keeps the pin, so the runtime cannot hold a hidden '
      'override', (tester) async {
    final calls = <(ParameterSnapshot, double)>[];
    await tester.pumpWidget(
      MaterialApp(
        home: DefaultTabController(
          length: 2,
          child: Scaffold(
            appBar: AppBar(
              bottom: const TabBar(
                tabs: [
                  Tab(text: 'Motions'),
                  Tab(text: 'Parameters'),
                ],
              ),
            ),
            body: TabBarView(
              children: [
                const Center(child: Text('motions')),
                ParameterPanel(
                  parameters: [parameterSnapshot()],
                  onOverrideChanged: (parameter, normalized) =>
                      calls.add((parameter, normalized)),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Parameters'));
    await tester.pumpAndSettle();

    await tester.drag(find.byType(Slider), const Offset(40, 0));
    await tester.pump();
    expect(find.text('1 pinned / 1'), findsOneWidget);

    // The control sheet hosts the panel in a TabBarView, whose offscreen page
    // is normally disposed. Keep-alive must retain the session pin; otherwise
    // the panel comes back showing "0 pinned" while the runtime still applies
    // the override, and the user cannot release it from this sheet.
    await tester.tap(find.text('Motions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Parameters'));
    await tester.pumpAndSettle();

    expect(find.text('1 pinned / 1'), findsOneWidget);
    expect(calls, isNotEmpty);
  });

  testWidgets('a pinned parameter shows its value and can be released', (
    tester,
  ) async {
    final cleared = <ParameterSnapshot>[];
    // Pinned at 7.5 while the last evaluated frame had the parameter at -3:
    // the row must show the pin until it is released.
    final pinned = parameterSnapshot(value: -3, overrideValue: 7.5);
    await tester.pumpWidget(
      _host(
        ParameterPanel(parameters: [pinned], onOverrideCleared: cleared.add),
      ),
    );

    expect(find.text('1 pinned / 1'), findsOneWidget);
    expect(find.text('7.5'), findsOneWidget);

    await tester.tap(find.byTooltip('Release pin'));
    await tester.pump();

    expect(cleared.single.id, 'ParamAngleX');
    expect(find.text('0 pinned / 1'), findsOneWidget);
    // Once released the row falls back to the snapshot value, not the pin.
    expect(find.text('-3.0'), findsOneWidget);
    expect(find.text('7.5'), findsNothing);
  });

  testWidgets('an unpinned parameter has no release action', (tester) async {
    await tester.pumpWidget(
      _host(ParameterPanel(parameters: [parameterSnapshot()])),
    );
    expect(find.byTooltip('Not pinned'), findsOneWidget);
    final button = tester.widget<IconButton>(
      find.ancestor(
        of: find.byTooltip('Not pinned'),
        matching: find.byType(IconButton),
      ),
    );
    expect(button.onPressed, isNull);
  });

  testWidgets('the repeat menu can override and restore the authored flag', (
    tester,
  ) async {
    final calls = <(ParameterSnapshot, bool?)>[];
    await tester.pumpWidget(
      _host(
        ParameterPanel(
          parameters: [parameterSnapshot()],
          onRepeatChanged: (parameter, repeat) async {
            calls.add((parameter, repeat));
            return true;
          },
        ),
      ),
    );

    // The model authored `repeat = false`, so the row shows Clamp.
    await tester.tap(find.byTooltip('Repeat: Clamp'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('repeat-menu-wrap')));
    await tester.pumpAndSettle();

    expect(calls.single.$2, isTrue);
    expect(find.byTooltip('Repeat: Wrap'), findsOneWidget);

    // The menu can also drop the override entirely, not only flip it.
    await tester.tap(find.byTooltip('Repeat: Wrap'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('repeat-menu-model')));
    await tester.pumpAndSettle();
    expect(calls.last.$2, isNull);
  });

  testWidgets('the model-wide repeat chips drive the override', (tester) async {
    final calls = <bool?>[];
    await tester.pumpWidget(
      _host(
        ParameterPanel(
          parameters: [parameterSnapshot()],
          onModelRepeatChanged: calls.add,
        ),
      ),
    );

    await tester.tap(find.text('Wrap'));
    await tester.pump();
    await tester.tap(find.text('Clamp'));
    await tester.pump();
    await tester.tap(find.text('Model'));
    await tester.pump();

    expect(calls, [true, false, null]);
  });

  testWidgets('the filter narrows the list by parameter id', (tester) async {
    await tester.pumpWidget(
      _host(
        ParameterPanel(
          parameters: [
            parameterSnapshot(),
            parameterSnapshot(index: 1, id: 'ParamBreath'),
            parameterSnapshot(index: 2, id: 'ParamEyeLOpen'),
          ],
        ),
      ),
    );

    await tester.enterText(find.byType(TextField), 'angle');
    await tester.pump();

    expect(find.text('ParamAngleX'), findsOneWidget);
    expect(find.text('ParamBreath'), findsNothing);
    expect(find.text('ParamEyeLOpen'), findsNothing);

    await tester.enterText(find.byType(TextField), 'zzz');
    await tester.pump();
    expect(find.text('No parameter matches "zzz".'), findsOneWidget);
  });

  testWidgets('reset all is offered and forwarded', (tester) async {
    var resets = 0;
    await tester.pumpWidget(
      _host(
        ParameterPanel(
          parameters: [parameterSnapshot(overrideValue: 0.1)],
          onResetAll: () => resets++,
        ),
      ),
    );

    await tester.tap(find.text('Reset all'));
    await tester.pump();
    expect(resets, 1);
  });

  testWidgets('a degenerate range keeps the row but disables the slider', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(
        ParameterPanel(
          parameters: [parameterSnapshot(minimum: 5, maximum: 5, value: 5)],
        ),
      ),
    );
    final slider = tester.widget<Slider>(find.byType(Slider));
    expect(slider.onChanged, isNull);
    expect(find.text('ParamAngleX'), findsOneWidget);
  });

  testWidgets('empty and loading snapshots show their own state', (
    tester,
  ) async {
    await tester.pumpWidget(_host(const ParameterPanel(parameters: [])));
    expect(
      find.text('Load a model to inspect and pin its parameters.'),
      findsOneWidget,
    );
    expect(find.byType(CircularProgressIndicator), findsNothing);

    await tester.pumpWidget(
      _host(const ParameterPanel(parameters: [], loading: true)),
    );
    expect(find.byType(CircularProgressIndicator), findsOneWidget);
  });
}
