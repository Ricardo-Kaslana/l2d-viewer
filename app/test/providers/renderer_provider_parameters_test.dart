import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:live2d_viewer/data/settings_repo.dart';
import 'package:live2d_viewer/providers/motion_library_provider.dart';
import 'package:live2d_viewer/providers/renderer_provider.dart';
import 'package:live2d_viewer/src/rust/render/parameters.dart';

import '../support/empty_motion_library_repository.dart';
import '../support/parameter_fixtures.dart';
import '../support/stub_renderer_api.dart';

/// Stub that records parameter calls in order and yields once per call so
/// samples can accumulate while a call is "in flight".
class _RecordingParameterApi extends StubRendererApi {
  List<ParameterSnapshot> snapshot = const [];
  int getParametersCalls = 0;
  int clearSettingsCalls = 0;
  final List<String> operations = [];

  @override
  Future<List<ParameterSnapshot>> getParameters() async {
    getParametersCalls++;
    return snapshot;
  }

  @override
  Future<void> setParameterOverride(int index, double normalized) async {
    operations.add('set:$index:${normalized.toStringAsFixed(2)}');
    await Future<void>.delayed(Duration.zero);
  }

  @override
  Future<void> clearParameterOverride(int index) async {
    operations.add('clear:$index');
    await Future<void>.delayed(Duration.zero);
  }

  @override
  Future<void> clearParameterSettings() async {
    clearSettingsCalls++;
    operations.add('clear-settings');
  }

  @override
  Future<void> setParameterRepeat(int index, bool? repeat) async {
    operations.add('repeat:$index:${repeat ?? 'inherit'}');
  }

  @override
  Future<void> setModelRepeatOverride(bool? repeat) async {
    operations.add('model-repeat:${repeat ?? 'model'}');
  }
}

/// Fails the snapshot fetch; the panel must not take the renderer down with it.
class _FailingParameterApi extends StubRendererApi {
  @override
  Future<List<ParameterSnapshot>> getParameters() async {
    throw StateError('bridge gone');
  }
}

/// Succeeds for a good path and fails for one marked `broken`, so a failed
/// load can be exercised after a working model exists.
class _FailOnBrokenApi extends StubRendererApi {
  @override
  Future<ModelLoadResult> loadModel(
    String path, {
    List<MotionGroupInput> importedMotions = const [],
    List<ExpressionInput> importedExpressions = const [],
  }) async {
    if (path.contains('broken')) throw StateError('bad manifest');
    return super.loadModel(
      path,
      importedMotions: importedMotions,
      importedExpressions: importedExpressions,
    );
  }
}

/// Holds `clearParameterSettings` open so a slider sample can arrive mid-reset.
class _GatedResetApi extends _RecordingParameterApi {
  final Completer<void> clearGate = Completer<void>();

  @override
  Future<void> clearParameterSettings() async {
    clearSettingsCalls++;
    operations.add('clear-settings');
    await clearGate.future;
  }
}

/// Holds one parameter write open so a second sample can queue behind it.
class _GatedWriteApi extends _RecordingParameterApi {
  final Completer<void> writeGate = Completer<void>();

  @override
  Future<void> setParameterOverride(int index, double normalized) async {
    operations.add('set:$index:${normalized.toStringAsFixed(2)}');
    if (index == 1) await writeGate.future;
  }
}

/// Rejects every repeat override so the panel's revert path can be tested.
class _FailingRepeatApi extends _RecordingParameterApi {
  @override
  Future<void> setParameterRepeat(int index, bool? repeat) async {
    throw StateError('repeat rejected');
  }
}

ProviderContainer _container(StubRendererApi api) {
  final container = ProviderContainer(
    overrides: [
      rendererApiProvider.overrideWithValue(api),
      motionLibraryRepoProvider.overrideWith(
        (_) => EmptyMotionLibraryRepository(),
      ),
      settingsRepoProvider.overrideWith((_) async => SettingsRepo.empty()),
    ],
  );
  addTearDown(container.dispose);
  return container;
}

/// Lets the coalescing flush loops drain.
Future<void> _drain() async {
  for (var i = 0; i < 10; i++) {
    await Future<void>.delayed(Duration.zero);
  }
}

void main() {
  test('loadParameters only fills the snapshot for a loaded model', () async {
    final api = _RecordingParameterApi()
      ..snapshot = [
        parameterSnapshot(),
        parameterSnapshot(index: 1, id: 'ParamAngleY'),
      ];
    final container = _container(api);
    final notifier = container.read(rendererProvider.notifier);

    await notifier.loadParameters();
    expect(
      container.read(rendererProvider).parameters,
      isEmpty,
      reason: 'no model is loaded, so there is nothing to inspect',
    );
    expect(api.getParametersCalls, 0);

    await notifier.loadModel('/models/test.model3.json');
    await notifier.loadParameters();
    final loaded = container.read(rendererProvider);
    expect(loaded.parameters, hasLength(2));
    expect(loaded.parametersLoaded, isTrue);

    // A new model brings its own parameters: the load kicks off a fresh
    // fetch, so the old snapshot (and the pins that went with it) must not
    // survive.
    api.snapshot = [parameterSnapshot(index: 7, id: 'FreshParam')];
    await notifier.loadModel('/models/other.model3.json');
    await _drain();
    final reloaded = container.read(rendererProvider);
    expect(reloaded.parametersLoaded, isTrue);
    expect(reloaded.parameters.single.id, 'FreshParam');
  });

  test('rapid slider samples coalesce per parameter, newest wins', () async {
    final api = _RecordingParameterApi();
    final container = _container(api);
    final notifier = container.read(rendererProvider.notifier);
    await notifier.loadModel('/models/test.model3.json');

    for (var i = 0; i <= 10; i++) {
      notifier.setParameterOverride(3, i / 10);
    }
    await _drain();

    final sets = api.operations.where((op) => op.startsWith('set:3:')).toList();
    expect(
      sets.length,
      lessThan(11),
      reason: 'in-flight coalescing must batch rapid slider samples',
    );
    expect(sets.last, 'set:3:1.00');
  });

  test(
    'a release ordered after an in-flight write still clears the pin',
    () async {
      final api = _RecordingParameterApi();
      final container = _container(api);
      final notifier = container.read(rendererProvider.notifier);
      await notifier.loadModel('/models/test.model3.json');

      notifier.setParameterOverride(3, 0.4);
      notifier.clearParameterOverride(3);
      await _drain();

      expect(
        api.operations,
        ['set:3:0.40', 'clear:3'],
        reason:
            'the release must be serialized after the pending write, '
            'otherwise the last drag value sticks as a pin',
      );
    },
  );

  test(
    'the model-wide repeat override is mirrored in state and reset',
    () async {
      final api = _RecordingParameterApi()
        ..snapshot = [parameterSnapshot(value: 2, overrideValue: 0.3)];
      final container = _container(api);
      final notifier = container.read(rendererProvider.notifier);
      await notifier.loadModel('/models/test.model3.json');
      await notifier.loadParameters();

      await notifier.setModelRepeatOverride(true);
      expect(container.read(rendererProvider).modelRepeatOverride, isTrue);
      await notifier.setModelRepeatOverride(false);
      expect(container.read(rendererProvider).modelRepeatOverride, isFalse);

      await notifier.resetParameterSettings();
      expect(api.clearSettingsCalls, 1);
      expect(
        container.read(rendererProvider).modelRepeatOverride,
        isNull,
        reason: 'reset all restores the model\'s authored repeat flags',
      );
      expect(
        container.read(rendererProvider).parametersLoaded,
        isTrue,
        reason:
            'reset all refreshes the snapshot so the panel stops showing pins',
      );
    },
  );

  test('reset drains an in-flight slider write before clearing', () async {
    final api = _RecordingParameterApi();
    final container = _container(api);
    final notifier = container.read(rendererProvider.notifier);
    await notifier.loadModel('/models/test.model3.json');

    // The write is already on its way when the user hits reset. Clearing the
    // runtime first would let the late write re-pin the parameter invisibly.
    notifier.setParameterOverride(2, 0.75);
    await notifier.resetParameterSettings();

    expect(api.operations.indexOf('clear-settings'), greaterThan(-1));
    expect(
      api.operations.indexOf('set:2:0.75'),
      lessThan(api.operations.indexOf('clear-settings')),
      reason: 'the in-flight write must land before the reset',
    );
    expect(
      api.operations.where((op) => op == 'set:2:0.75').length,
      1,
      reason: 'dropping the queued sample keeps the reset authoritative',
    );
  });

  test('per-parameter repeat overrides reach the bridge in order', () async {
    final api = _RecordingParameterApi();
    final container = _container(api);
    final notifier = container.read(rendererProvider.notifier);

    await notifier.setParameterRepeat(4, true);
    await notifier.setParameterRepeat(4, null);

    expect(api.operations, ['repeat:4:true', 'repeat:4:inherit']);
  });

  test('a failed snapshot fetch keeps the renderer ready', () async {
    final container = _container(_FailingParameterApi());
    final notifier = container.read(rendererProvider.notifier);
    await notifier.loadModel('/models/test.model3.json');

    await notifier.loadParameters();

    final loaded = container.read(rendererProvider);
    expect(
      loaded.status,
      RendererStatus.ready,
      reason: 'a failed parameter read must not stop the model from rendering',
    );
    expect(loaded.errorMessage, isNull);
    expect(
      loaded.parametersError,
      isNotNull,
      reason: 'the panel shows the message and a retry instead of spinning',
    );
    expect(loaded.parametersLoaded, isFalse);
  });

  test(
    'a slider sample during reset is dropped instead of re-pinning',
    () async {
      final api = _GatedResetApi();
      final container = _container(api);
      final notifier = container.read(rendererProvider.notifier);
      await notifier.loadModel('/models/test.model3.json');

      final reset = notifier.resetParameterSettings();
      await _drain();
      expect(api.operations, contains('clear-settings'));

      // The user drags a slider while "reset all" is clearing the runtime.
      notifier.setParameterOverride(5, 0.5);
      api.clearGate.complete();
      await reset;
      await _drain();

      expect(
        api.operations.where((op) => op.startsWith('set:5:')),
        isEmpty,
        reason:
            'a write accepted during the reset would land after the clear and '
            're-pin a parameter the panel shows as released',
      );
    },
  );

  test('queued pin writes do not land on a newly loaded model', () async {
    final api = _GatedWriteApi();
    final container = _container(api);
    final notifier = container.read(rendererProvider.notifier);
    await notifier.loadModel('/models/test.model3.json');

    notifier.setParameterOverride(1, 0.25); // blocks in the gate
    await _drain();
    expect(api.operations, ['set:1:0.25']);

    notifier.setParameterOverride(2, 0.5); // queued behind the blocked write
    final loading = notifier.loadModel('/models/other.model3.json');
    await _drain();
    api.writeGate.complete();
    await loading;
    await _drain();

    expect(
      api.operations.where((op) => op.startsWith('set:2:')),
      isEmpty,
      reason: 'index 2 was queued for the model that just went away',
    );
  });

  test('a model load fetches the snapshot for an open panel', () async {
    final api = _RecordingParameterApi()..snapshot = [parameterSnapshot()];
    final container = _container(api);
    final notifier = container.read(rendererProvider.notifier);

    await notifier.loadModel('/models/test.model3.json');
    await _drain();

    final loaded = container.read(rendererProvider);
    expect(
      loaded.parametersLoaded,
      isTrue,
      reason:
          'an Android surface reattach reloads the model while the sheet is '
          'open; without this fetch the panel waits on a spinner',
    );
    expect(loaded.parameters, hasLength(1));
  });

  test('a failed load keeps the previous model addressable', () async {
    final container = _container(_FailOnBrokenApi());
    final notifier = container.read(rendererProvider.notifier);

    await notifier.loadModel('/models/good.model3.json');
    final before = container.read(rendererProvider);
    expect(before.isModelLoaded, isTrue);
    expect(before.currentModelPath, '/models/good.model3.json');

    await notifier.loadModel('/models/broken.model3.json');

    final after = container.read(rendererProvider);
    expect(after.status, RendererStatus.error);
    expect(
      after.isModelLoaded,
      isTrue,
      reason: 'the Rust renderer only replaces its stage on success',
    );
    expect(
      after.currentModelPath,
      before.currentModelPath,
      reason: 'controls must keep addressing the model that is on screen',
    );
  });

  test(
    'a rejected repeat write reports failure so the panel can revert',
    () async {
      final container = _container(_FailingRepeatApi());
      final notifier = container.read(rendererProvider.notifier);
      await notifier.loadModel('/models/test.model3.json');

      expect(await notifier.setParameterRepeat(0, true), isFalse);
    },
  );

  test('reset all marks the panel busy until the clear returns', () async {
    final api = _GatedResetApi();
    final container = _container(api);
    final notifier = container.read(rendererProvider.notifier);
    await notifier.loadModel('/models/test.model3.json');

    final reset = notifier.resetParameterSettings();
    await _drain();
    expect(container.read(rendererProvider).parametersResetting, isTrue);

    api.clearGate.complete();
    await reset;
    expect(container.read(rendererProvider).parametersResetting, isFalse);
  });
}
