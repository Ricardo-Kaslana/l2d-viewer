import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:live2d_viewer/providers/renderer_provider.dart';

import '../support/stub_renderer_api.dart';

/// Stub that records look-at calls in order and yields once per call so
/// samples can accumulate while a call is "in flight".
class _RecordingLookAtApi extends StubRendererApi {
  final List<String> operations = [];
  final List<(double, double, int, int)> samples = [];

  @override
  Future<void> setLookAt(double x, double y, int surfaceW, int surfaceH) async {
    operations.add('set');
    samples.add((x, y, surfaceW, surfaceH));
    await Future<void>.delayed(Duration.zero);
  }

  @override
  Future<void> clearLookAt() async {
    operations.add('clear');
    await Future<void>.delayed(Duration.zero);
  }
}

void main() {
  test(
    'rapid pointer samples coalesce to the newest look-at position',
    () async {
      final api = _RecordingLookAtApi();
      final container = ProviderContainer(
        overrides: [rendererApiProvider.overrideWithValue(api)],
      );
      addTearDown(container.dispose);
      final notifier = container.read(rendererProvider.notifier);

      final futures = <Future<void>>[];
      for (var i = 0; i < 10; i++) {
        futures.add(notifier.setLookAt(i.toDouble(), i.toDouble(), 100, 100));
      }
      await Future.wait(futures);

      expect(
        api.samples.length,
        lessThan(10),
        reason: 'in-flight coalescing must batch rapid hover samples',
      );
      // Unlike pan deltas, gaze samples replace instead of accumulate: only the
      // newest position matters, so the last sample must be the last one sent.
      expect(api.samples.last, (9.0, 9.0, 100, 100));
    },
  );

  test('a pointer-leave ordered after an in-flight sample still '
      'recentres the gaze', () async {
    final api = _RecordingLookAtApi();
    final container = ProviderContainer(
      overrides: [rendererApiProvider.overrideWithValue(api)],
    );
    addTearDown(container.dispose);
    final notifier = container.read(rendererProvider.notifier);

    // The hover sample is still in flight when the pointer leaves.
    final sample = notifier.setLookAt(80.0, 10.0, 100, 100);
    final cleared = notifier.clearLookAt();
    await Future.wait([sample, cleared]);

    expect(
      api.operations,
      ['set', 'clear'],
      reason:
          'the reset must be serialized after the in-flight sample, '
          'otherwise the eyes stop at the last hover position',
    );
  });
}
