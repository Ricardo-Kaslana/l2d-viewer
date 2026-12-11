import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:live2d_viewer/util/app_paths.dart';

void main() {
  test('windowsDataRootFor uses the user profile dot-directory', () {
    expect(
      windowsDataRootFor(r'C:\Users\alice'),
      r'C:\Users\alice\.l2d-viewer',
    );
    expect(
      windowsDataRootFor(r'C:\Users\alice\'),
      r'C:\Users\alice\.l2d-viewer',
    );
  });

  test(
    'appDataRoot appends live2d-viewer under the support override',
    () async {
      final previous = debugApplicationSupportOverride;
      final tmp = await Directory.systemTemp.createTemp('app_paths_test_');
      debugApplicationSupportOverride = tmp;
      try {
        final root = await appDataRoot();
        expect(root.path, '${tmp.path}${Platform.pathSeparator}live2d-viewer');
      } finally {
        debugApplicationSupportOverride = previous;
        await tmp.delete(recursive: true);
      }
    },
  );
}
