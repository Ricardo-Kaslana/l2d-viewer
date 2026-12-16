import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:live2d_viewer/data/motion_library_repo.dart';
import 'package:live2d_viewer/models/motion_library.dart';

void main() {
  test('defaultMotionGroupName strips the motion3 suffix', () {
    expect(defaultMotionGroupName('wave.motion3.json'), 'wave');
    expect(defaultMotionGroupName('folder/wave.MOTION3.JSON'), 'wave');
  });

  test('uniqueMotionGroupName is case-insensitive and suffixes collisions', () {
    expect(uniqueMotionGroupName('Wave', ['wave']), 'Wave (2)');
    expect(uniqueMotionGroupName('Wave', ['Idle']), 'Wave');
  });

  group('MotionLibraryRepo', () {
    late Directory root;
    late MotionLibraryRepo repo;
    const modelPath = r'C:\models\haru\haru.model3.json';

    setUp(() async {
      root = await Directory.systemTemp.createTemp('motion_library_test_');
      repo = MotionLibraryRepo(rootProvider: () async => root);
    });

    tearDown(() async {
      if (await root.exists()) await root.delete(recursive: true);
    });

    Uint8List bytes(String value) => Uint8List.fromList(utf8.encode(value));

    Future<Directory> modelDir() async {
      await for (final entry in root.list()) {
        if (entry is Directory) return entry;
      }
      fail('model directory was not created');
    }

    test('addGroup persists index and content-addressed file', () async {
      final group = await repo.addGroup(
        modelPath: modelPath,
        name: 'Wave',
        bytes: bytes('motion-a'),
        originalName: 'wave.motion3.json',
      );

      expect(group.name, 'Wave');
      final groups = await repo.groupsForModel(modelPath);
      expect(groups, hasLength(1));
      expect(groups.first.name, 'Wave');
      expect(groups.first.files.single.absolutePath, isNotNull);
      expect(
        File(groups.first.files.single.absolutePath!).existsSync(),
        isTrue,
      );

      final dir = await modelDir();
      final index = File('${dir.path}${Platform.pathSeparator}index.json');
      expect(index.existsSync(), isTrue);
      expect(index.readAsStringSync(), contains(motionLibrarySchema));
    });

    test('duplicate group names are rejected case-insensitively', () async {
      await repo.addGroup(
        modelPath: modelPath,
        name: 'Wave',
        bytes: bytes('one'),
        originalName: 'one.motion3.json',
      );
      await expectLater(
        repo.addGroup(
          modelPath: modelPath,
          name: 'wave',
          bytes: bytes('two'),
          originalName: 'two.motion3.json',
        ),
        throwsA(isA<MotionLibraryException>()),
      );
    });

    test('rename and delete update the index', () async {
      final group = await repo.addGroup(
        modelPath: modelPath,
        name: 'Wave',
        bytes: bytes('one'),
        originalName: 'one.motion3.json',
      );
      await repo.renameGroup(
        modelPath: modelPath,
        groupId: group.id,
        newName: 'Greeting',
      );
      var groups = await repo.groupsForModel(modelPath);
      expect(groups.single.name, 'Greeting');

      await repo.deleteGroup(modelPath: modelPath, groupId: group.id);
      groups = await repo.groupsForModel(modelPath);
      expect(groups, isEmpty);
      final dir = await modelDir();
      final files = Directory('${dir.path}${Platform.pathSeparator}files');
      expect(!files.existsSync() || files.listSync().isEmpty, isTrue);
    });

    test('missing files are filtered out on load', () async {
      await repo.addGroup(
        modelPath: modelPath,
        name: 'Wave',
        bytes: bytes('one'),
        originalName: 'one.motion3.json',
      );
      var groups = await repo.groupsForModel(modelPath);
      await File(groups.single.files.single.absolutePath!).delete();
      groups = await repo.groupsForModel(modelPath);
      expect(groups, isEmpty);
    });

    test('invalid names and oversized files are rejected', () async {
      await expectLater(
        repo.addGroup(
          modelPath: modelPath,
          name: 'a/b',
          bytes: bytes('one'),
          originalName: 'one.motion3.json',
        ),
        throwsA(isA<MotionLibraryException>()),
      );
      await expectLater(
        repo.addGroup(
          modelPath: modelPath,
          name: 'Large',
          bytes: Uint8List(maxMotionFileBytes + 1),
          originalName: 'large.motion3.json',
        ),
        throwsA(isA<MotionLibraryException>()),
      );
    });

    test('deleteForModel removes the whole motion library', () async {
      await repo.addGroup(
        modelPath: modelPath,
        name: 'Wave',
        bytes: bytes('one'),
        originalName: 'one.motion3.json',
      );
      final dir = await modelDir();
      await repo.deleteForModel(modelPath);
      expect(dir.existsSync(), isFalse);
    });
  });
}
