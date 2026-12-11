import '../../src/rust/render/parameters.dart';

/// Whether the model declares a usable range for [parameter].
///
/// A degenerate range (`minimum == maximum`) cannot be moved. The panel still
/// lists the row so the parameter stays discoverable, but disables its slider.
bool parameterIsAdjustable(ParameterSnapshot parameter) =>
    parameter.maximum > parameter.minimum;

/// Whether the parameter panel has pinned [parameter] to a manual value.
bool parameterIsPinned(ParameterSnapshot parameter) =>
    parameter.overrideValue != null;

/// Slider position (`0.0..=1.0`) for a native [value], clamped.
///
/// Mirrors Mocari's `normalized_parameter_value`, so the slider shows where the
/// runtime currently has the parameter. A degenerate range reports `0.0`
/// instead of dividing by zero.
double parameterNormalizedValue(ParameterSnapshot parameter, double value) {
  if (!parameterIsAdjustable(parameter)) return 0.0;
  final normalized =
      (value - parameter.minimum) / (parameter.maximum - parameter.minimum);
  return normalized.clamp(0.0, 1.0);
}

/// Native value at slider position [normalized].
double parameterValueAt(ParameterSnapshot parameter, double normalized) {
  final amount = normalized.clamp(0.0, 1.0);
  return parameter.minimum + (parameter.maximum - parameter.minimum) * amount;
}

/// Decimal places that keep a readout useful across parameter scales.
///
/// Parameters range from unit offsets (`ParamEyeBallX`, -1..1) to degrees
/// (`ParamAngleX`, -30..30) and large angles on some models; two decimals on a
/// 0..1000 range would be noise, zero decimals on -1..1 would round every
/// movement away.
int parameterDecimals(double minimum, double maximum) {
  final span = (maximum - minimum).abs();
  if (span >= 1000) return 0;
  if (span >= 10) return 1;
  return 2;
}

/// Formats a native value for the panel readout.
///
/// Centred sliders can land on `-0.00`, which reads like a bug, so a negative
/// zero is printed as a plain zero.
String formatParameterValue(
  double value, {
  required double minimum,
  required double maximum,
}) {
  final text = value.toStringAsFixed(parameterDecimals(minimum, maximum));
  if (text.startsWith('-') && (double.tryParse(text) ?? 1.0) == 0.0) {
    return text.substring(1);
  }
  return text;
}
