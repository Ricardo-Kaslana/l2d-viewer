import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:live2d_viewer/data/settings_repo.dart';
import 'package:live2d_viewer/pages/home_page.dart';
import 'package:live2d_viewer/pages/viewer_page.dart';
import 'package:live2d_viewer/providers/expression_library_provider.dart';
import 'package:live2d_viewer/providers/model_provider.dart';
import 'package:live2d_viewer/providers/motion_library_provider.dart';
import 'package:live2d_viewer/providers/renderer_provider.dart';
import 'package:live2d_viewer/src/rust/render/frame_driver.dart';
import 'package:live2d_viewer/src/rust/render/parameters.dart';

import 'support/empty_motion_library_repository.dart';
import 'support/expression_library_repository.dart';

class _FakeRendererApi implements RendererApi {
  int resetCalls = 0;
  int tapCalls = 0;
  final List<double> zoomFactors = [];
  final List<String> triggeredMotions = [];
  final List<(double, double, int, int)> panDeltas = [];

  @override
  Future<void> initialize() async {}
  @override
  Future<ModelLoadResult> loadModel(
    String path, {
    List<MotionGroupInput> importedMotions = const [],
    List<ExpressionInput> importedExpressions = const [],
  }) async => ModelLoadResult(
    motionGroups: [
      ...['Idle', 'Wave'],
      ...importedMotions.map((group) => group.name),
    ],
    importedMotionGroups: importedMotions.map((group) => group.name).toList(),
    importedExpressions: importedExpressions.map((e) => e.name).toList(),
  );
  @override
  Future<ExpressionsResult> replaceImportedExpressions(
    List<ExpressionInput> importedExpressions,
  ) async => ExpressionsResult(
    expressions: importedExpressions.map((e) => e.name).toList(),
    importedExpressions: importedExpressions.map((e) => e.name).toList(),
  );
  @override
  Future<MotionGroupsResult> replaceImportedMotions(
    List<MotionGroupInput> importedMotions,
  ) async => MotionGroupsResult(
    motionGroups: [
      'Idle',
      'Wave',
      ...importedMotions.map((group) => group.name),
    ],
    importedMotionGroups: importedMotions.map((group) => group.name).toList(),
  );
  @override
  Future<void> triggerMotion(String group) async {
    triggeredMotions.add(group);
  }

  @override
  Future<void> playExpression(String name) async {}

  @override
  Future<void> clearExpressions() async {}

  @override
  Future<void> resetGesture() async {
    resetCalls++;
  }

  @override
  Future<void> setTargetFps(int fps) async {}
  @override
  Future<void> tap() async {
    tapCalls++;
  }

  @override
  Future<void> zoom(double factor) async {
    zoomFactors.add(factor);
  }

  @override
  Future<void> panStart() async {}
  @override
  Future<void> panDelta(double dx, double dy, int w, int h) async {
    panDeltas.add((dx, dy, w, h));
  }

  @override
  Future<void> panEnd() async {}

  @override
  Future<void> setLookAt(
    double x,
    double y,
    int surfaceW,
    int surfaceH,
  ) async {}

  @override
  Future<void> clearLookAt() async {}

  @override
  Future<List<ParameterSnapshot>> getParameters() async => const [];

  @override
  Future<void> setParameterOverride(int index, double normalized) async {}

  @override
  Future<void> clearParameterOverride(int index) async {}

  @override
  Future<void> clearParameterSettings() async {}

  @override
  Future<void> setParameterRepeat(int index, bool? repeat) async {}

  @override
  Future<void> setModelRepeatOverride(bool? repeat) async {}
  @override
  Future<void> resize(int width, int height) async {}
  @override
  Future<List<String>> getMotionGroups() async => ['Idle', 'Wave'];
  @override
  Future<void> setWindowSize(int width, int height) async {}
  @override
  Stream<FrameEvent> startFrameLoop() => StreamController<FrameEvent>().stream;
  @override
  Future<void> stopFrameLoop() async {}
  @override
  Future<(double, double, double, double)> getGestureState() async =>
      (1.0, 1.0, 0.0, 0.0);
  @override
  Future<void> setGestureState(
    double sx,
    double sy,
    double tx,
    double ty,
  ) async {}
  @override
  Future<void> attachSurface(int nativeWindow, int width, int height) async {}
  @override
  Future<void> detachSurface() async {}
}

class _EmptyModelRepository implements ModelRepository {
  @override
  Future<List<ManifestEntry>> listModels() async => const [];
}

class _PreSelectedModelNotifier extends ModelNotifier {
  _PreSelectedModelNotifier(super.repo, String path) {
    selectModel(path);
  }
}

void main() {
  late List<MethodCall> immersiveCalls;

  setUp(() {
    debugForceFullscreenAvailable = true;
    immersiveCalls = [];
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(
          const MethodChannel('live2d_viewer/immersive'),
          (call) async {
            immersiveCalls.add(call);
            return null;
          },
        );
  });

  tearDown(() {
    debugForceFullscreenAvailable = false;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(
          const MethodChannel('live2d_viewer/immersive'),
          null,
        );
  });

  Widget harness({_FakeRendererApi? rendererApi, SettingsRepo? settings}) {
    final api = rendererApi ?? _FakeRendererApi();
    return ProviderScope(
      overrides: [
        rendererApiProvider.overrideWith((_) => api),
        motionLibraryRepoProvider.overrideWith(
          (_) => EmptyMotionLibraryRepository(),
        ),
        expressionLibraryRepoProvider.overrideWith(
          (_) => InMemoryExpressionLibraryRepository(),
        ),
        modelRepositoryProvider.overrideWith((_) => _EmptyModelRepository()),
        modelProvider.overrideWith(
          (_) => _PreSelectedModelNotifier(
            _EmptyModelRepository(),
            '/fake/model.model3.json',
          ),
        ),
        if (settings != null)
          settingsRepoProvider.overrideWith((_) async => settings),
      ],
      child: MaterialApp(home: const ViewerPage()),
    );
  }

  Widget shellHarness() {
    return ProviderScope(
      overrides: [
        rendererApiProvider.overrideWith((_) => _FakeRendererApi()),
        motionLibraryRepoProvider.overrideWith(
          (_) => EmptyMotionLibraryRepository(),
        ),
        expressionLibraryRepoProvider.overrideWith(
          (_) => InMemoryExpressionLibraryRepository(),
        ),
        modelRepositoryProvider.overrideWith((_) => _EmptyModelRepository()),
        settingsRepoProvider.overrideWith((_) async => SettingsRepo.empty()),
      ],
      child: const MaterialApp(home: HomePage()),
    );
  }

  group('Windows fullscreen toggle button', () {
    testWidgets('fullscreen button exists in wide layout', (tester) async {
      tester.view.physicalSize = const Size(1280, 720);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(harness());
      await tester.pumpAndSettle();

      expect(find.byIcon(Icons.fullscreen), findsOneWidget);
    });

    testWidgets('tapping fullscreen button sends enable then disable', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(1280, 720);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(harness());
      await tester.pumpAndSettle();

      await tester.tap(find.byIcon(Icons.fullscreen));
      await tester.pumpAndSettle();
      expect(immersiveCalls.map((c) => c.method), contains('enable'));

      // Hover left edge to reveal overlay panel with exit button.
      final gesture = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await gesture.addPointer(location: const Offset(5, 360));
      addTearDown(gesture.removePointer);
      await tester.pump();
      await gesture.moveTo(const Offset(5, 360));
      await tester.pumpAndSettle();

      await tester.tap(find.byIcon(Icons.fullscreen_exit));
      await tester.pumpAndSettle();
      expect(immersiveCalls.map((c) => c.method), contains('disable'));
    });
  });

  group('keyboard shortcuts', () {
    testWidgets('F11 toggles fullscreen', (tester) async {
      tester.view.physicalSize = const Size(1280, 720);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(harness());
      await tester.pumpAndSettle();

      await tester.sendKeyEvent(LogicalKeyboardKey.f11);
      await tester.pumpAndSettle();
      expect(immersiveCalls.map((c) => c.method), contains('enable'));

      await tester.sendKeyEvent(LogicalKeyboardKey.f11);
      await tester.pumpAndSettle();
      expect(immersiveCalls.map((c) => c.method), contains('disable'));
    });

    testWidgets('Esc exits fullscreen only when fullscreen', (tester) async {
      tester.view.physicalSize = const Size(1280, 720);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(harness());
      await tester.pumpAndSettle();

      // Esc when not fullscreen: no disable call.
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(immersiveCalls, isEmpty);

      // Enter fullscreen, then Esc exits.
      await tester.sendKeyEvent(LogicalKeyboardKey.f11);
      await tester.pumpAndSettle();
      immersiveCalls.clear();

      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(immersiveCalls.map((c) => c.method), contains('disable'));
    });

    testWidgets('gesture keys drive reset, zoom, and tap', (tester) async {
      final api = _FakeRendererApi();
      await tester.pumpWidget(harness(rendererApi: api));
      await tester.pumpAndSettle();
      // loadModel restores the saved gesture through resetGesture.
      final resetsBefore = api.resetCalls;

      await tester.sendKeyEvent(LogicalKeyboardKey.keyR);
      await tester.sendKeyEvent(LogicalKeyboardKey.equal);
      await tester.sendKeyEvent(LogicalKeyboardKey.minus);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyT);
      await tester.pumpAndSettle();

      expect(api.resetCalls, resetsBefore + 1);
      expect(api.tapCalls, 1);
      final zoomProduct = api.zoomFactors.fold<double>(
        1.0,
        (product, factor) => product * factor,
      );
      expect(zoomProduct, closeTo(0.99, 1e-6));
    });

    testWidgets('digit keys trigger motion groups by index', (tester) async {
      final api = _FakeRendererApi();
      await tester.pumpWidget(harness(rendererApi: api));
      await tester.pumpAndSettle();

      await tester.sendKeyEvent(LogicalKeyboardKey.digit1);
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.numpad2);
      await tester.pumpAndSettle();

      expect(api.triggeredMotions, ['Idle', 'Wave']);
    });

    testWidgets('arrow keys pan using the reported surface size', (
      tester,
    ) async {
      final api = _FakeRendererApi();
      await tester.pumpWidget(harness(rendererApi: api));
      await tester.pumpAndSettle();

      final container = ProviderScope.containerOf(
        tester.element(find.byType(ViewerPage)),
      );
      await container.read(rendererProvider.notifier).setWindowSize(1280, 720);
      await tester.pump();

      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await tester.pumpAndSettle();

      expect(api.panDeltas, isNotEmpty);
      final (dx, dy, width, height) = api.panDeltas.last;
      expect(dx, greaterThan(0));
      expect(dy, 0);
      expect(width, 1280);
      expect(height, 720);
    });

    testWidgets('F toggles and persists the FPS overlay setting', (
      tester,
    ) async {
      final settings = SettingsRepo.empty();
      await tester.pumpWidget(harness(settings: settings));
      await tester.pumpAndSettle();

      await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
      // Let the settings debounce timer fire so no fake timer outlives
      // the test.
      await tester.pump(const Duration(milliseconds: 400));
      expect(settings.showFps, isTrue);

      await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
      await tester.pump(const Duration(milliseconds: 400));
      expect(settings.showFps, isFalse);
    });

    testWidgets('H toggles no-UI mode in fullscreen', (tester) async {
      tester.view.physicalSize = const Size(1280, 720);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(harness());
      await tester.pumpAndSettle();

      await tester.sendKeyEvent(LogicalKeyboardKey.f11);
      await tester.pumpAndSettle();
      expect(find.byType(AppBar), findsOneWidget);

      await tester.sendKeyEvent(LogicalKeyboardKey.keyH);
      await tester.pumpAndSettle();
      expect(find.byType(AppBar), findsNothing);

      await tester.sendKeyEvent(LogicalKeyboardKey.keyH);
      await tester.pumpAndSettle();
      expect(find.byType(AppBar), findsOneWidget);
    });

    testWidgets('F1 opens the keyboard shortcut help dialog', (tester) async {
      await tester.pumpWidget(harness());
      await tester.pumpAndSettle();

      await tester.sendKeyEvent(LogicalKeyboardKey.f1);
      await tester.pumpAndSettle();

      expect(find.text('Keyboard shortcuts'), findsOneWidget);
      expect(find.text('Pan (hold Shift for larger steps)'), findsOneWidget);

      await tester.tap(find.text('Close'));
      await tester.pumpAndSettle();
      expect(find.text('Keyboard shortcuts'), findsNothing);
    });
  });

  group('fullscreen layout', () {
    testWidgets('control column removed from main layout when fullscreen', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(1280, 720);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(harness());
      await tester.pumpAndSettle();

      // Before fullscreen: Gestures label visible in the control column.
      expect(find.text('Gestures'), findsOneWidget);

      await tester.sendKeyEvent(LogicalKeyboardKey.f11);
      await tester.pumpAndSettle();

      // After fullscreen: the static control column is gone.
      expect(find.text('Gestures'), findsNothing);
    });

    testWidgets('hover left edge shows overlay panel, leaving hides it', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(1280, 720);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(harness());
      await tester.pumpAndSettle();

      // Enter fullscreen.
      await tester.sendKeyEvent(LogicalKeyboardKey.f11);
      await tester.pumpAndSettle();
      expect(find.text('Gestures'), findsNothing);

      // Hover the left-edge hot zone (x=5, y=center).
      final gesture = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await gesture.addPointer(location: const Offset(5, 360));
      addTearDown(gesture.removePointer);
      await tester.pump();
      await gesture.moveTo(const Offset(5, 360));
      await tester.pumpAndSettle();

      // Overlay panel should now be visible.
      expect(find.text('Gestures'), findsOneWidget);

      // Move mouse far away from panel and hot zone.
      await gesture.moveTo(const Offset(700, 360));
      // Wait for the 600ms hide delay.
      await tester.pump(const Duration(milliseconds: 700));
      await tester.pumpAndSettle();

      expect(find.text('Gestures'), findsNothing);
    });

    testWidgets('overlay panel uses the app surface color', (tester) async {
      tester.view.physicalSize = const Size(1280, 720);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(harness());
      await tester.pumpAndSettle();

      await tester.sendKeyEvent(LogicalKeyboardKey.f11);
      await tester.pumpAndSettle();

      // Hover to reveal panel.
      final gesture = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await gesture.addPointer(location: const Offset(5, 360));
      addTearDown(gesture.removePointer);
      await tester.pump();
      await gesture.moveTo(const Offset(5, 360));
      await tester.pumpAndSettle();

      // The overlay is an app surface, not a black scrim over the render
      // area; it must use the same surface color as the wide sidebar.
      final panel = tester.widget<Material>(
        find.ancestor(
          of: find.text('Gestures'),
          matching: find.byWidgetPredicate(
            (widget) => widget is Material && widget.elevation == 8,
          ),
        ),
      );
      final appTheme = Theme.of(tester.element(find.byType(Scaffold)));
      expect(panel.color, appTheme.colorScheme.surfaceContainerLow);
    });

    testWidgets('Hide UI removes all overlays and Esc restores them', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(1280, 720);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(harness());
      await tester.pumpAndSettle();

      await tester.sendKeyEvent(LogicalKeyboardKey.f11);
      await tester.pumpAndSettle();

      final gesture = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await gesture.addPointer(location: const Offset(5, 360));
      addTearDown(gesture.removePointer);
      await tester.pump();
      await gesture.moveTo(const Offset(5, 360));
      await tester.pumpAndSettle();

      await tester.tap(find.text('Hide UI'));
      await tester.pumpAndSettle();

      // No panel, AppBar, badges, placeholder, or mouse cursor.
      expect(find.text('Gestures'), findsNothing);
      expect(find.text('Hide UI'), findsNothing);
      expect(find.byType(AppBar), findsNothing);
      expect(find.byIcon(Icons.fullscreen_exit), findsNothing);
      expect(
        find.byWidgetPredicate(
          (widget) =>
              widget is MouseRegion && widget.cursor == SystemMouseCursors.none,
        ),
        findsOneWidget,
      );

      // The left-edge hot zone is gone, so hovering cannot reveal the
      // panel while no-UI mode is active.
      await gesture.moveTo(const Offset(5, 360));
      await tester.pump(const Duration(milliseconds: 700));
      await tester.pumpAndSettle();
      expect(find.text('Gestures'), findsNothing);

      // First Esc restores the UI but stays fullscreen.
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.byType(AppBar), findsOneWidget);
      expect(find.byIcon(Icons.fullscreen_exit), findsOneWidget);
      expect(immersiveCalls.map((c) => c.method), isNot(contains('disable')));

      // Second Esc leaves fullscreen.
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(immersiveCalls.map((c) => c.method), contains('disable'));
    });

    testWidgets('shell hides its navigation rail in no-UI mode', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(1280, 720);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(shellHarness());
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(const Key('rail-item-Viewer')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('rail-item-Library')), findsOneWidget);

      await tester.sendKeyEvent(LogicalKeyboardKey.f11);
      await tester.pumpAndSettle();

      // The embedded viewer's hot zone starts after the 220dp rail and
      // its 1dp divider.
      final gesture = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await gesture.addPointer(location: const Offset(230, 360));
      addTearDown(gesture.removePointer);
      await tester.pump();
      await gesture.moveTo(const Offset(230, 360));
      await tester.pumpAndSettle();
      expect(find.text('Gestures'), findsOneWidget);

      await tester.tap(find.text('Hide UI'));
      await tester.pumpAndSettle();

      // The rail and the embedded reload/fullscreen header are gone.
      expect(find.byKey(const Key('rail-item-Library')), findsNothing);
      expect(find.byIcon(Icons.fullscreen_exit), findsNothing);
      expect(find.text('Gestures'), findsNothing);

      // First Esc restores the UI (still fullscreen).
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('rail-item-Library')), findsOneWidget);
      expect(find.byIcon(Icons.fullscreen_exit), findsOneWidget);
      expect(immersiveCalls.map((c) => c.method), isNot(contains('disable')));

      // Second Esc leaves fullscreen.
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(immersiveCalls.map((c) => c.method), contains('disable'));
    });

    testWidgets('no-UI state does not leak across a narrow resize', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(1280, 720);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(shellHarness());
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('rail-item-Viewer')));
      await tester.pumpAndSettle();

      await tester.sendKeyEvent(LogicalKeyboardKey.f11);
      await tester.pumpAndSettle();
      final gesture = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await gesture.addPointer(location: const Offset(230, 360));
      addTearDown(gesture.removePointer);
      await tester.pump();
      await gesture.moveTo(const Offset(230, 360));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Hide UI'));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('rail-item-Library')), findsNothing);

      // Shrink below the wide breakpoint, then grow back. The embedded
      // Viewer is disposed during the resize; its no-UI state must not
      // leave the wide shell without navigation.
      tester.view.physicalSize = const Size(600, 800);
      await tester.pumpAndSettle();
      tester.view.physicalSize = const Size(1280, 720);
      await tester.pumpAndSettle();

      expect(find.byKey(const Key('rail-item-Library')), findsOneWidget);
      expect(find.byIcon(Icons.fullscreen), findsOneWidget);
    });

    testWidgets('overlay panel has fullscreen exit button', (tester) async {
      tester.view.physicalSize = const Size(1280, 720);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(harness());
      await tester.pumpAndSettle();

      await tester.sendKeyEvent(LogicalKeyboardKey.f11);
      await tester.pumpAndSettle();

      // Hover to reveal panel.
      final gesture = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await gesture.addPointer(location: const Offset(5, 360));
      addTearDown(gesture.removePointer);
      await tester.pump();
      await gesture.moveTo(const Offset(5, 360));
      await tester.pumpAndSettle();

      // Exit button in overlay panel.
      expect(find.byIcon(Icons.fullscreen_exit), findsOneWidget);

      // Tapping it exits fullscreen.
      await tester.tap(find.byIcon(Icons.fullscreen_exit));
      await tester.pumpAndSettle();
      expect(immersiveCalls.map((c) => c.method), contains('disable'));
      // Back to normal layout with static Gestures column.
      expect(find.text('Gestures'), findsOneWidget);
    });
  });
}
