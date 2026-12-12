import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:live2d_viewer/data/expression_library_repo.dart';
import 'package:live2d_viewer/models/expression_library.dart';

void main() {
  test('defaultExpressionName strips the exp3 suffix', () {
    expect(defaultExpressionName('smile.exp3.json'), 'smile');
    expect(defaultExpressionName('folder/Wink.EXP3.JSON'), 'Wink');
    expect(defaultExpressionName('plain.json'), 'plain');
    expect(defaultExpressionName('.json'), 'Imported expression');
  });

  test('uniqueExpressionName is case-insensitive and suffixes collisions', () {
    expect(uniqueExpressionName('Wink', ['wink']), 'Wink (2)');
    expect(uniqueExpressionName('Wink', ['Smile']), 'Wink');
  });

  test('normalizeExpressionName mirrors the Rust display-name rules', () {
    expect(normalizeExpressionName('  Wink  '), 'Wink');
    expect(normalizeExpressionName(''), isNull);
    expect(normalizeExpressionName('a/b'), isNull);
    expect(normalizeExpressionName('trailing.'), isNull);
    expect(normalizeExpressionName('x' * 65), isNull);
  });

  group('ExpressionLibraryRepo', () {
    late Directory root;
    late ExpressionLibraryRepo repo;
    const modelPath = r'C:\models\haru\haru.model3.json';

    setUp(() async {
      root = await Directory.systemTemp.createTemp('expression_library_test_');
      repo = ExpressionLibraryRepo(rootProvider: () async => root);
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

    test('addExpression persists index and content-addressed file', () async {
      final entry = await repo.addExpression(
        modelPath: modelPath,
        name: 'Wink',
        bytes: bytes('expression-a'),
        originalName: 'wink.exp3.json',
      );

      expect(entry.name, 'Wink');
      final entries = await repo.entriesForModel(modelPath);
      expect(entries, hasLength(1));
      expect(entries.first.name, 'Wink');
      expect(entries.first.file.absolutePath, isNotNull);
      expect(File(entries.first.file.absolutePath!).existsSync(), isTrue);

      final dir = await modelDir();
      final index = File('${dir.path}${Platform.pathSeparator}index.json');
      expect(index.existsSync(), isTrue);
      expect(index.readAsStringSync(), contains(expressionLibrarySchema));
    });

    test('duplicate names are rejected case-insensitively', () async {
      await repo.addExpression(
        modelPath: modelPath,
        name: 'Wink',
        bytes: bytes('one'),
        originalName: 'one.exp3.json',
      );
      await expectLater(
        repo.addExpression(
          modelPath: modelPath,
          name: 'wink',
          bytes: bytes('two'),
          originalName: 'two.exp3.json',
        ),
        throwsA(isA<ExpressionLibraryException>()),
      );
    });

    test('rename and delete update the index and clean files', () async {
      final entry = await repo.addExpression(
        modelPath: modelPath,
        name: 'Wink',
        bytes: bytes('one'),
        originalName: 'one.exp3.json',
      );
      await repo.renameExpression(
        modelPath: modelPath,
        entryId: entry.id,
        newName: 'Greeting',
      );
      var entries = await repo.entriesForModel(modelPath);
      expect(entries.single.name, 'Greeting');

      await repo.deleteExpression(modelPath: modelPath, entryId: entry.id);
      entries = await repo.entriesForModel(modelPath);
      expect(entries, isEmpty);
      final dir = await modelDir();
      final files = Directory('${dir.path}${Platform.pathSeparator}files');
      expect(!files.existsSync() || files.listSync().isEmpty, isTrue);
    });

    test('missing files are filtered out on load', () async {
      await repo.addExpression(
        modelPath: modelPath,
        name: 'Wink',
        bytes: bytes('one'),
        originalName: 'one.exp3.json',
      );
      var entries = await repo.entriesForModel(modelPath);
      await File(entries.single.file.absolutePath!).delete();
      entries = await repo.entriesForModel(modelPath);
      expect(entries, isEmpty);
    });

    test('invalid names and oversized files are rejected', () async {
      await expectLater(
        repo.addExpression(
          modelPath: modelPath,
          name: 'a/b',
          bytes: bytes('one'),
          originalName: 'one.exp3.json',
        ),
        throwsA(isA<ExpressionLibraryException>()),
      );
      await expectLater(
        repo.addExpression(
          modelPath: modelPath,
          name: 'Large',
          bytes: Uint8List(maxExpressionFileBytes + 1),
          originalName: 'large.exp3.json',
        ),
        throwsA(isA<ExpressionLibraryException>()),
      );
    });

    test('deleteForModel removes the whole expression library', () async {
      await repo.addExpression(
        modelPath: modelPath,
        name: 'Wink',
        bytes: bytes('one'),
        originalName: 'one.exp3.json',
      );
      final dir = await modelDir();
      await repo.deleteForModel(modelPath);
      expect(dir.existsSync(), isFalse);
    });
  });
}
