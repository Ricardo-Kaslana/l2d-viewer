import 'dart:typed_data';

import 'package:live2d_viewer/data/motion_library_repo.dart';
import 'package:live2d_viewer/models/motion_library.dart';

/// In-memory no-op motion library for widget tests.
///
/// Widget tests run under Flutter's fake-async clock, where real file I/O
/// futures do not complete unless wrapped in `tester.runAsync`. Returning
/// completed futures keeps model loading synchronous with the test pump.
class EmptyMotionLibraryRepository implements MotionLibraryRepository {
  @override
  Future<List<MotionLibraryGroup>> groupsForModel(String modelPath) async =>
      const [];

  @override
  Future<MotionLibraryGroup> addGroup({
    required String modelPath,
    required String name,
    required Uint8List bytes,
    required String originalName,
  }) async {
    throw UnsupportedError('not used by widget tests');
  }

  @override
  Future<void> renameGroup({
    required String modelPath,
    required String groupId,
    required String newName,
  }) async {}

  @override
  Future<void> deleteGroup({
    required String modelPath,
    required String groupId,
  }) async {}

  @override
  Future<void> deleteForModel(String modelPath) async {}
}
