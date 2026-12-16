import 'package:live2d_viewer/src/rust/render/parameters.dart';

/// Builds a [ParameterSnapshot] with sensible defaults for UI tests.
///
/// Defaults describe `ParamAngleX` (`-30..30`, centred, not pinned, clamping).
ParameterSnapshot parameterSnapshot({
  int index = 0,
  String id = 'ParamAngleX',
  double minimum = -30,
  double maximum = 30,
  double defaultValue = 0,
  double value = 0,
  double? overrideValue,
  bool repeat = false,
}) {
  return ParameterSnapshot(
    index: index,
    id: id,
    minimum: minimum,
    maximum: maximum,
    defaultValue: defaultValue,
    value: value,
    overrideValue: overrideValue,
    repeat: repeat,
  );
}
