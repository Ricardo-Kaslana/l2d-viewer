import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';

import '../models/expression_library.dart';
import '../util/app_paths.dart';
import '../util/log.dart';

/// User-facing error from the app-private expression library.
class ExpressionLibraryException implements Exception {
  ExpressionLibraryException(this.message);
  final String message;

  @override
  String toString() => message;
}

/// Storage contract used by the renderer/UI. Tests inject an in-memory
/// implementation so widget tests never perform real file I/O under
/// Flutter's fake-async clock.
abstract class ExpressionLibraryRepository {
  Future<List<ExpressionLibraryEntry>> entriesForModel(String modelPath);

  Future<ExpressionLibraryEntry> addExpression({
    required String modelPath,
    required String name,
    required Uint8List bytes,
    required String originalName,
  });

  Future<void> renameExpression({
    required String modelPath,
    required String entryId,
    required String newName,
  });

  Future<void> deleteExpression({
    required String modelPath,
    required String entryId,
  });

  Future<void> deleteForModel(String modelPath);
}

/// Persists imported `exp3.json` files under:
///
///   `<app-data>/expression-library/v1/<model-key>/index.json`
///   `<app-data>/expression-library/v1/<model-key>/files/<sha256>.exp3.json`
///
/// Files are copied into app-private storage; the original file path is never
/// stored or reused. The model directory is never modified.
class ExpressionLibraryRepo implements ExpressionLibraryRepository {
  ExpressionLibraryRepo({Future<Directory> Function()? rootProvider})
    : _rootProvider = rootProvider ?? _defaultRoot;

  final Future<Directory> Function() _rootProvider;

  /// Serialize mutations so two rapid imports cannot interleave read/modify/
  /// write cycles on the same index.
  Future<void> _serial = Future<void>.value();

  static Future<Directory> _defaultRoot() =>
      appDataDirectory('expression-library/v1');

  Future<T> _serialized<T>(Future<T> Function() action) {
    final result = _serial.then((_) => action());
    _serial = result.then<void>((_) {}, onError: (Object _, StackTrace __) {});
    return result;
  }

  /// Read the imported expressions for [modelPath]. Missing/corrupt indexes
  /// are treated as empty for model-load purposes: a bad expression library
  /// must not prevent the model itself from loading.
  @override
  Future<List<ExpressionLibraryEntry>> entriesForModel(String modelPath) async {
    try {
      final root = await _rootProvider();
      final modelDir = _modelDirectory(root, _modelKey(modelPath));
      final index = await _readIndex(modelDir, modelPath, allowMissing: true);
      if (index == null) return const [];

      final existing = <ExpressionLibraryEntry>[];
      for (final entry in index.entries) {
        final path = _filePath(modelDir, entry.file.sha256);
        if (await File(path).exists()) {
          existing.add(entry.copyWith(file: entry.file.withAbsolutePath(path)));
        }
      }
      return existing;
    } catch (e) {
      debugLog('[expression-library] entriesForModel failed: ${e.runtimeType}');
      return const [];
    }
  }

  /// Copy [bytes] into the library and create a new entry.
  @override
  Future<ExpressionLibraryEntry> addExpression({
    required String modelPath,
    required String name,
    required Uint8List bytes,
    required String originalName,
  }) {
    return _serialized(() async {
      if (bytes.length > maxExpressionFileBytes) {
        throw ExpressionLibraryException(
          'Expression file is too large (max ${maxExpressionFileBytes ~/ (1024 * 1024)} MiB)',
        );
      }
      final normalizedName = normalizeExpressionName(name);
      if (normalizedName == null) {
        throw ExpressionLibraryException('Invalid expression name');
      }

      final root = await _rootProvider();
      final modelDir = _modelDirectory(root, _modelKey(modelPath));
      final index =
          await _readIndex(modelDir, modelPath, allowMissing: true) ??
          _ExpressionLibraryIndex(modelPath: modelPath, entries: []);
      if (index.entries.length >= maxExpressionsPerModel) {
        throw ExpressionLibraryException(
          'Too many imported expressions for this model '
          '(max $maxExpressionsPerModel)',
        );
      }
      if (index.entries.any(
        (entry) => entry.name.toLowerCase() == normalizedName.toLowerCase(),
      )) {
        throw ExpressionLibraryException(
          'Expression "$normalizedName" already exists',
        );
      }

      final sha = sha256.convert(bytes).toString();
      final file = File(_filePath(modelDir, sha));
      if (!await file.exists()) {
        await file.parent.create(recursive: true);
        await _atomicWrite(file, bytes);
      }

      final entry = ExpressionLibraryEntry(
        id: _newEntryId(),
        name: normalizedName,
        file: ExpressionLibraryFile(
          sha256: sha,
          originalName: originalName,
          size: bytes.length,
          importedAt: DateTime.now().toUtc(),
        ),
      );
      index.entries.add(entry);
      await _writeIndex(modelDir, index);
      return entry;
    });
  }

  @override
  Future<void> renameExpression({
    required String modelPath,
    required String entryId,
    required String newName,
  }) {
    return _serialized(() async {
      final normalizedName = normalizeExpressionName(newName);
      if (normalizedName == null) {
        throw ExpressionLibraryException('Invalid expression name');
      }
      final root = await _rootProvider();
      final modelDir = _modelDirectory(root, _modelKey(modelPath));
      final index = await _readIndex(modelDir, modelPath, allowMissing: false);
      if (index == null) {
        throw ExpressionLibraryException('Expression library not found');
      }

      final entryIndex = index.entries.indexWhere(
        (entry) => entry.id == entryId,
      );
      if (entryIndex < 0) {
        throw ExpressionLibraryException('Expression not found');
      }
      if (index.entries.any(
        (entry) =>
            entry.id != entryId &&
            entry.name.toLowerCase() == normalizedName.toLowerCase(),
      )) {
        throw ExpressionLibraryException(
          'Expression "$normalizedName" already exists',
        );
      }
      index.entries[entryIndex] = index.entries[entryIndex].copyWith(
        name: normalizedName,
      );
      await _writeIndex(modelDir, index);
    });
  }

  @override
  Future<void> deleteExpression({
    required String modelPath,
    required String entryId,
  }) {
    return _serialized(() async {
      final root = await _rootProvider();
      final modelDir = _modelDirectory(root, _modelKey(modelPath));
      final index = await _readIndex(modelDir, modelPath, allowMissing: false);
      if (index == null) return;
      final before = index.entries.length;
      index.entries.removeWhere((entry) => entry.id == entryId);
      if (index.entries.length == before) return;
      await _writeIndex(modelDir, index);
      await _deleteUnreferencedFiles(modelDir, index);
    });
  }

  /// Remove all imported expressions associated with a model. Used when a
  /// model is deleted. The model key is a hex hash, so the path is safe.
  @override
  Future<void> deleteForModel(String modelPath) {
    return _serialized(() async {
      final root = await _rootProvider();
      final modelDir = _modelDirectory(root, _modelKey(modelPath));
      if (await modelDir.exists()) {
        await modelDir.delete(recursive: true);
      }
    });
  }

  String _modelKey(String modelPath) {
    var normalized = File(modelPath).absolute.path.replaceAll('\\', '/');
    while (normalized.length > 1 && normalized.endsWith('/')) {
      normalized = normalized.substring(0, normalized.length - 1);
    }
    if (Platform.isWindows || Platform.isMacOS) {
      normalized = normalized.toLowerCase();
    }
    return sha256.convert(utf8.encode(normalized)).toString();
  }

  Directory _modelDirectory(Directory root, String modelKey) =>
      Directory('${root.path}${Platform.pathSeparator}$modelKey');

  String _filePath(Directory modelDir, String sha256Hex) {
    final normalized = sha256Hex.toLowerCase();
    if (!RegExp(r'^[0-9a-f]{64}$').hasMatch(normalized)) {
      throw ExpressionLibraryException('Invalid expression file id');
    }
    return '${modelDir.path}${Platform.pathSeparator}files'
        '${Platform.pathSeparator}$normalized.exp3.json';
  }

  Future<_ExpressionLibraryIndex?> _readIndex(
    Directory modelDir,
    String modelPath, {
    required bool allowMissing,
  }) async {
    final file = File('${modelDir.path}${Platform.pathSeparator}index.json');
    if (!await file.exists()) {
      if (allowMissing) return null;
      return null;
    }
    final raw = await file.readAsString();
    final decoded = jsonDecode(raw);
    if (decoded is! Map<String, dynamic>) {
      throw ExpressionLibraryException('Expression library index is corrupt');
    }
    if (decoded['schema'] != expressionLibrarySchema) {
      throw ExpressionLibraryException('Unsupported expression library schema');
    }
    final rawEntries = decoded['entries'];
    if (rawEntries is! List) {
      throw ExpressionLibraryException('Expression library index is corrupt');
    }
    final entries = rawEntries
        .map(ExpressionLibraryEntry.fromJson)
        .whereType<ExpressionLibraryEntry>()
        .toList();
    final modelFile = decoded['modelFile'];
    return _ExpressionLibraryIndex(
      modelPath: modelFile is String ? modelFile : modelPath,
      entries: entries,
    );
  }

  Future<void> _writeIndex(
    Directory modelDir,
    _ExpressionLibraryIndex index,
  ) async {
    await modelDir.create(recursive: true);
    final file = File('${modelDir.path}${Platform.pathSeparator}index.json');
    final bytes = utf8.encode(
      jsonEncode({
        'schema': expressionLibrarySchema,
        'modelFile': index.modelPath,
        'entries': index.entries.map((entry) => entry.toJson()).toList(),
      }),
    );
    await _atomicWrite(file, bytes);
  }

  Future<void> _atomicWrite(File file, List<int> bytes) async {
    final tmp = File(
      '${file.path}.tmp-${DateTime.now().microsecondsSinceEpoch}',
    );
    await tmp.writeAsBytes(bytes, flush: true);
    await tmp.rename(file.path);
  }

  Future<void> _deleteUnreferencedFiles(
    Directory modelDir,
    _ExpressionLibraryIndex index,
  ) async {
    final filesDir = Directory(
      '${modelDir.path}${Platform.pathSeparator}files',
    );
    if (!await filesDir.exists()) return;
    final referenced = <String>{
      for (final entry in index.entries) entry.file.sha256,
    };
    try {
      await for (final item in filesDir.list()) {
        if (item is! File) continue;
        final name = item.path.split(RegExp(r'[/\\]')).last;
        if (!name.endsWith('.exp3.json')) continue;
        final hash = name.substring(0, name.length - '.exp3.json'.length);
        if (!referenced.contains(hash)) {
          await item.delete();
        }
      }
    } catch (e) {
      debugLog('[expression-library] file cleanup failed: ${e.runtimeType}');
    }
  }

  String _newEntryId() {
    final random = Random.secure();
    final bytes = List<int>.generate(16, (_) => random.nextInt(256));
    return sha256.convert(bytes).toString().substring(0, 24);
  }
}

class _ExpressionLibraryIndex {
  _ExpressionLibraryIndex({required this.modelPath, required this.entries});

  final String modelPath;
  final List<ExpressionLibraryEntry> entries;
}
