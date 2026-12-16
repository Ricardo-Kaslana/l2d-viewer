import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:live2d_viewer/data/expression_library_repo.dart';
import 'package:live2d_viewer/data/settings_repo.dart';
import 'package:live2d_viewer/providers/expression_library_provider.dart';
import 'package:live2d_viewer/providers/motion_library_provider.dart';
import 'package:live2d_viewer/providers/renderer_provider.dart';

import '../support/empty_motion_library_repository.dart';
import '../support/expression_library_repository.dart';
import '../support/stub_renderer_api.dart';

/// Fake that serves a controllable expression list and records play/clear.
class _ExpressionApi extends StubRendererApi {
  List<String> expressions = const [];
  final List<String> played = [];
  final List<List<ExpressionInput>> received = [];
  int clearCalls = 0;
  bool failPlay = false;

  @override
  Future<ModelLoadResult> loadModel(
    String path, {
    List<MotionGroupInput> importedMotions = const [],
    List<ExpressionInput> importedExpressions = const [],
  }) async {
    received.add(importedExpressions);
    return ModelLoadResult(
      motionGroups: const ['Idle'],
      expressions: expressions,
      importedExpressions: importedExpressions.map((e) => e.name).toList(),
    );
  }

  @override
  Future<ExpressionsResult> replaceImportedExpressions(
    List<ExpressionInput> importedExpressions,
  ) async {
    final names = importedExpressions.map((e) => e.name).toList();
    return ExpressionsResult(
      expressions: [...expressions, ...names],
      importedExpressions: names,
    );
  }

  @override
  Future<void> playExpression(String name) async {
    if (failPlay) throw StateError('play boom');
    played.add(name);
  }

  @override
  Future<void> clearExpressions() async {
    clearCalls++;
  }
}

/// First play call blocks until the gate opens; later calls complete at once.
class _GatedExpressionApi extends _ExpressionApi {
  Completer<void>? firstGate;
  int calls = 0;

  @override
  Future<void> playExpression(String name) async {
    calls++;
    final gate = firstGate;
    if (calls == 1 && gate != null) {
      await gate.future;
    }
    played.add(name);
  }
}

/// Reports a model-native expression as still playing after a library refresh.
class _NativeActiveApi extends _ExpressionApi {
  @override
  Future<ExpressionsResult> replaceImportedExpressions(
    List<ExpressionInput> importedExpressions,
  ) async {
    final names = importedExpressions.map((e) => e.name).toList();
    return ExpressionsResult(
      expressions: [...expressions, ...names],
      importedExpressions: names,
      activeExpression: 'Smile',
    );
  }
}

ProviderContainer _container(
  RendererApi api, {
  ExpressionLibraryRepository? expressionLibrary,
}) {
  final container = ProviderContainer(
    overrides: [
      rendererApiProvider.overrideWithValue(api),
      motionLibraryRepoProvider.overrideWith(
        (_) => EmptyMotionLibraryRepository(),
      ),
      expressionLibraryRepoProvider.overrideWith(
        (_) => expressionLibrary ?? InMemoryExpressionLibraryRepository(),
      ),
      settingsRepoProvider.overrideWith((_) async => SettingsRepo.empty()),
    ],
  );
  addTearDown(container.dispose);
  return container;
}

Future<void> _drain() async {
  for (var i = 0; i < 10; i++) {
    await Future<void>.delayed(Duration.zero);
  }
}

void main() {
  test(
    'loading a model publishes its expressions and starts unselected',
    () async {
      final api = _ExpressionApi()..expressions = ['Smile', 'Sad'];
      final container = _container(api);
      final notifier = container.read(rendererProvider.notifier);

      await notifier.loadModel('/models/test.model3.json');

      final loaded = container.read(rendererProvider);
      expect(loaded.expressions, ['Smile', 'Sad']);
      expect(loaded.activeExpression, isNull);

      await notifier.playExpression('Smile');
      expect(container.read(rendererProvider).activeExpression, 'Smile');
      expect(api.played, ['Smile']);
    },
  );

  test('a new model replaces the list and drops the old selection', () async {
    final api = _ExpressionApi()..expressions = ['Smile'];
    final container = _container(api);
    final notifier = container.read(rendererProvider.notifier);
    await notifier.loadModel('/models/first.model3.json');
    await notifier.playExpression('Smile');
    expect(container.read(rendererProvider).activeExpression, 'Smile');

    api.expressions = ['Angry'];
    await notifier.loadModel('/models/second.model3.json');

    final reloaded = container.read(rendererProvider);
    expect(reloaded.expressions, ['Angry']);
    expect(
      reloaded.activeExpression,
      isNull,
      reason: 'the runtime that applied the expression was replaced',
    );
  });

  test('playExpression is ignored before a model is loaded', () async {
    final api = _ExpressionApi()..expressions = ['Smile'];
    final container = _container(api);
    final notifier = container.read(rendererProvider.notifier);

    await notifier.playExpression('Smile');
    await _drain();

    expect(api.played, isEmpty);
    expect(container.read(rendererProvider).activeExpression, isNull);
  });

  test('a failed play keeps the previous selection', () async {
    final api = _ExpressionApi()..expressions = ['Smile', 'Sad'];
    final container = _container(api);
    final notifier = container.read(rendererProvider.notifier);
    await notifier.loadModel('/models/test.model3.json');
    await notifier.playExpression('Smile');

    api.failPlay = true;
    await notifier.playExpression('Sad');
    await _drain();

    expect(container.read(rendererProvider).activeExpression, 'Smile');
    expect(api.played, ['Smile']);
  });

  test(
    'clearExpressions reaches the runtime and clears the selection',
    () async {
      final api = _ExpressionApi()..expressions = ['Smile'];
      final container = _container(api);
      final notifier = container.read(rendererProvider.notifier);
      await notifier.loadModel('/models/test.model3.json');
      await notifier.playExpression('Smile');

      await notifier.clearExpressions();

      expect(api.clearCalls, 1);
      expect(container.read(rendererProvider).activeExpression, isNull);
    },
  );

  test(
    'an out-of-order play result cannot overwrite the newest selection',
    () async {
      final api = _GatedExpressionApi()..expressions = ['A', 'B'];
      final gate = Completer<void>();
      api.firstGate = gate;
      final container = _container(api);
      final notifier = container.read(rendererProvider.notifier);
      await notifier.loadModel('/models/test.model3.json');

      final first = notifier.playExpression('A');
      await _drain();
      await notifier.playExpression('B');
      expect(container.read(rendererProvider).activeExpression, 'B');

      gate.complete();
      await first;
      await _drain();

      expect(
        container.read(rendererProvider).activeExpression,
        'B',
        reason: 'a slow response for A must not replace the newer B selection',
      );
    },
  );

  test('the imported expression library is sent with the model load', () async {
    final repo = InMemoryExpressionLibraryRepository([
      expressionEntry(name: 'Wink', filePath: '/library/wink.exp3.json'),
    ]);
    final api = _ExpressionApi()..expressions = ['Smile'];
    final container = _container(api, expressionLibrary: repo);
    final notifier = container.read(rendererProvider.notifier);

    await notifier.loadModel('/models/test.model3.json');

    expect(api.received.single, hasLength(1));
    expect(api.received.single.single.name, 'Wink');
    expect(api.received.single.single.file, '/library/wink.exp3.json');
    final state = container.read(rendererProvider);
    expect(state.expressions, ['Smile']);
    expect(state.importedExpressions, ['Wink']);
  });

  test(
    'a library refresh clears a deleted active imported expression',
    () async {
      final repo = InMemoryExpressionLibraryRepository([
        expressionEntry(
          name: 'Wink',
          id: 'wink',
          filePath: '/library/wink.exp3.json',
        ),
      ]);
      final api = _ExpressionApi()..expressions = ['Smile'];
      final container = _container(api, expressionLibrary: repo);
      final notifier = container.read(rendererProvider.notifier);
      await notifier.loadModel('/models/test.model3.json');
      await notifier.playExpression('Wink');
      expect(container.read(rendererProvider).activeExpression, 'Wink');

      repo.entries.clear();
      final result = await notifier.reloadImportedExpressions();

      expect(result, isNotNull);
      final state = container.read(rendererProvider);
      expect(state.expressions, ['Smile']);
      expect(state.importedExpressions, isEmpty);
      expect(
        state.activeExpression,
        isNull,
        reason: 'the runtime stopped the deleted expression during the refresh',
      );
    },
  );

  test('a library refresh keeps a native expression playing', () async {
    final repo = InMemoryExpressionLibraryRepository();
    final api = _NativeActiveApi()..expressions = ['Smile'];
    final container = _container(api, expressionLibrary: repo);
    final notifier = container.read(rendererProvider.notifier);
    await notifier.loadModel('/models/test.model3.json');
    await notifier.playExpression('Smile');

    repo.entries.add(expressionEntry(name: 'Wink'));
    await notifier.reloadImportedExpressions();

    final state = container.read(rendererProvider);
    expect(state.activeExpression, 'Smile');
    expect(state.importedExpressions, ['Wink']);
    expect(state.expressions, ['Smile', 'Wink']);
  });
}
