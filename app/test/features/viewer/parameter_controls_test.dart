import 'package:flutter_test/flutter_test.dart';
import 'package:live2d_viewer/features/viewer/parameter_controls.dart';

import '../../support/parameter_fixtures.dart';

void main() {
  test('a degenerate range is not adjustable but stays listed', () {
    final flat = parameterSnapshot(minimum: 1, maximum: 1);
    expect(parameterIsAdjustable(flat), isFalse);
    expect(parameterNormalizedValue(flat, 1), 0.0);
    expect(parameterIsAdjustable(parameterSnapshot()), isTrue);
  });

  test('normalized value mirrors the model range and clamps outside it', () {
    final angle = parameterSnapshot();
    expect(parameterNormalizedValue(angle, -30), closeTo(0.0, 1e-9));
    expect(parameterNormalizedValue(angle, 0), closeTo(0.5, 1e-9));
    expect(parameterNormalizedValue(angle, 30), closeTo(1.0, 1e-9));
    // The runtime can overshoot through physics or a wrapping parameter; the
    // slider must stay inside 0..1 instead of overflowing its track.
    expect(parameterNormalizedValue(angle, 90), 1.0);
    expect(parameterNormalizedValue(angle, -90), 0.0);
  });

  test('a slider position maps back to the model value', () {
    final eyeball = parameterSnapshot(
      id: 'ParamEyeBallX',
      minimum: -1,
      maximum: 1,
    );
    expect(parameterValueAt(eyeball, 0), closeTo(-1.0, 1e-9));
    expect(parameterValueAt(eyeball, 0.5), closeTo(0.0, 1e-9));
    expect(parameterValueAt(eyeball, 1), closeTo(1.0, 1e-9));
    expect(parameterValueAt(eyeball, 2), closeTo(1.0, 1e-9));
  });

  test('round-tripping a native value through the slider is stable', () {
    final angle = parameterSnapshot();
    for (final value in [-30.0, -12.5, 0.0, 7.25, 30.0]) {
      final normalized = parameterNormalizedValue(angle, value);
      expect(parameterValueAt(angle, normalized), closeTo(value, 1e-6));
    }
  });

  test('decimals follow the parameter scale', () {
    expect(parameterDecimals(-30, 30), 1);
    expect(parameterDecimals(-1, 1), 2);
    expect(parameterDecimals(0, 1000), 0);
  });

  test('formatting keeps a useful precision and drops negative zero', () {
    expect(formatParameterValue(0, minimum: -30, maximum: 30), '0.0');
    expect(formatParameterValue(12.34, minimum: -30, maximum: 30), '12.3');
    // A centred slider landing just below zero must not read "-0.00".
    expect(formatParameterValue(-0.001, minimum: -1, maximum: 1), '0.00');
    expect(formatParameterValue(1250, minimum: 0, maximum: 2000), '1250');
  });

  test('pin detection follows the pending override', () {
    expect(parameterIsPinned(parameterSnapshot()), isFalse);
    expect(
      parameterIsPinned(parameterSnapshot(value: 4, overrideValue: 0.5)),
      isTrue,
    );
  });
}
