import 'dart:async';
import 'dart:io';

import 'package:live2d_viewer/util/app_paths.dart';

/// Global test configuration: never let a widget/unit test resolve the real
/// Windows user profile or platform app-support directory.
///
/// Individual repository tests may override
/// [debugApplicationSupportOverride] with their own temp root in `setUp`.
/// The temporary directory created here is intentionally left for the OS to
/// clean up: `testMain` only registers tests and returns before they run, so
/// deleting it in a `finally` would race the tests themselves.
Future<void> testExecutable(FutureOr<void> Function() testMain) async {
  debugApplicationSupportOverride = await Directory.systemTemp.createTemp(
    'l2d_viewer_test_data_',
  );
  await testMain();
}
