import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';

import '../models/motion_library.dart';
import '../util/app_paths.dart';
import '../util/log.dart';

/// User-facing error from the app-private motion library.
class MotionLibraryException implements Exception {
  MotionLibraryException(this.message);
  final String message;

  @override
  String toString() => message;
}

/// Storage contract used by the renderer/UI. Tests inject an in-memory
/// implementation so widget tests never perform real file I/O under
/// Flutter's fake-async clock.
abstract class MotionLibraryRepository {
  Future<List<MotionLibraryGroup>> groupsForModel(String modelPath);

  Future<MotionLibraryGroup> addGroup({
    required String modelPath,
    required String name,
    required Uint8List bytes,
    required String originalName,
  });

  Future<void> renameGroup({
    required String modelPath,
    required String groupId,
    required String newName,
  });

  Future<void> deleteGroup({
    required String modelPath,
    required String groupId,
  });

  Future<void> deleteForModel(String modelPath);
}

/// Persists imported `motion3.json` files under:
///
///   `<app-data>/motion-library/v1/<model-key>/index.json`
///   `<app-data>/motion-library/v1/<model-key>/files/<sha256>.motion3.json`
///
/// Files are copied into app-private storage; the original file path is
/// never stored or reused. The model directory is never modified.
class MotionLibraryRepo implements MotionLibraryRepository {
  MotionLibraryRepo({Future<Directory> Function()? rootProvider})
    : _rootProvider = rootProvider ?? _defaultRoot;

  final Future<Directory> Function() _rootProvider;

  /// Serialize mutations so two rapid imports cannot interleave read/modify/
  /// write cycles on the same index.
  Future<void> _serial = Future<void>.value();

  static Future<Directory> _defaultRoot() =>
      appDataDirectory('motion-library/v1');

  Future<T> _serialized<T>(Future<T> Function() action) {
    final result = _serial.then((_) => action());
    _serial = result.then<void>((_) {}, onError: (Object _, StackTrace __) {});
    return result;
  }

  /// Read the imported groups for [modelPath]. Missing/corrupt indexes are
  /// treated as empty for model-load purposes: a bad motion library must not
  /// prevent the model itself from loading.
  @override
  Future<List<MotionLibraryGroup>> groupsForModel(String modelPath) async {
    try {
      final root = await _rootProvider();
      final modelDir = _modelDirectory(root, _modelKey(modelPath));
      final index = await _readIndex(modelDir, modelPath, allowMissing: true);
      if (index == null) return const [];

      final existing = <MotionLibraryGroup>[];
      for (final group in index.groups) {
        final files = <MotionLibraryFile>[];
        for (final file in group.files) {
          final path = _filePath(modelDir, file.sha256);
          if (await File(path).exists()) files.add(file.withAbsolutePath(path));
        }
        if (files.isNotEmpty) existing.add(group.copyWith(files: files));
      }
      return existing;
    } catch (e) {
      debugLog('[motion-library] groupsForModel failed: ${e.runtimeType}');
      return const [];
    }
  }

  /// Copy [bytes] into the library and create a new group.
  @override
  Future<MotionLibraryGroup> addGroup({
    required String modelPath,
    required String name,
    required Uint8List bytes,
    required String originalName,
  }) {
    return _serialized(() async {
      if (bytes.length > maxMotionFileBytes) {
        throw MotionLibraryException(
          'Motion file is too large (max ${maxMotionFileBytes ~/ (1024 * 1024)} MiB)',
        );
      }
      final normalizedName = normalizeMotionGroupName(name);
      if (normalizedName == null) {
        throw MotionLibraryException('Invalid motion group name');
      }

      final root = await _rootProvider();
      final modelDir = _modelDirectory(root, _modelKey(modelPath));
      final index =
          await _readIndex(modelDir, modelPath, allowMissing: true) ??
          _MotionLibraryIndex(modelPath: modelPath, groups: []);
      if (index.groups.length >= maxMotionGroupsPerModel) {
        throw MotionLibraryException(
          'Too many imported motion groups for this model '
          '(max $maxMotionGroupsPerModel)',
        );
      }
      if (index.groups.any(
        (group) => group.name.toLowerCase() == normalizedName.toLowerCase(),
      )) {
        throw MotionLibraryException(
          'Motion group "$normalizedName" already exists',
        );
      }

      final sha = sha256.convert(bytes).toString();
      final file = File(_filePath(modelDir, sha));
      if (!await file.exists()) {
        await file.parent.create(recursive: true);
        await _atomicWrite(file, bytes);
      }

      final group = MotionLibraryGroup(
        id: _newGroupId(),
        name: normalizedName,
        files: [
          MotionLibraryFile(
            sha256: sha,
            originalName: originalName,
            size: bytes.length,
            importedAt: DateTime.now().toUtc(),
          ),
        ],
      );
      index.groups.add(group);
      await _writeIndex(modelDir, index);
      return group;
    });
  }

  @override
  Future<void> renameGroup({
    required String modelPath,
    required String groupId,
    required String newName,
  }) {
    return _serialized(() async {
      final normalizedName = normalizeMotionGroupName(newName);
      if (normalizedName == null) {
        throw MotionLibraryException('Invalid motion group name');
      }
      final root = await _rootProvider();
      final modelDir = _modelDirectory(root, _modelKey(modelPath));
      final index = await _readIndex(modelDir, modelPath, allowMissing: false);
      if (index == null) {
        throw MotionLibraryException('Motion library not found');
      }

      final groupIndex = index.groups.indexWhere(
        (group) => group.id == groupId,
      );
      if (groupIndex < 0) {
        throw MotionLibraryException('Motion group not found');
      }
      if (index.groups.any(
        (group) =>
            group.id != groupId &&
            group.name.toLowerCase() == normalizedName.toLowerCase(),
      )) {
        throw MotionLibraryException(
          'Motion group "$normalizedName" already exists',
        );
      }
      index.groups[groupIndex] = index.groups[groupIndex].copyWith(
        name: normalizedName,
      );
      await _writeIndex(modelDir, index);
    });
  }

  @override
  Future<void> deleteGroup({
    required String modelPath,
    required String groupId,
  }) {
    return _serialized(() async {
      final root = await _rootProvider();
      final modelDir = _modelDirectory(root, _modelKey(modelPath));
      final index = await _readIndex(modelDir, modelPath, allowMissing: false);
      if (index == null) return;
      final before = index.groups.length;
      index.groups.removeWhere((group) => group.id == groupId);
      if (index.groups.length == before) return;
      await _writeIndex(modelDir, index);
      await _deleteUnreferencedFiles(modelDir, index);
    });
  }

  /// Remove all imported motions associated with a model. Used when a model
  /// is deleted. The model key is a hex hash, so the path is safe.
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
      throw MotionLibraryException('Invalid motion file id');
    }
    return '${modelDir.path}${Platform.pathSeparator}files'
        '${Platform.pathSeparator}$normalized.motion3.json';
  }

  Future<_MotionLibraryIndex?> _readIndex(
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
      throw MotionLibraryException('Motion library index is corrupt');
    }
    if (decoded['schema'] != motionLibrarySchema) {
      throw MotionLibraryException('Unsupported motion library schema');
    }
    final rawGroups = decoded['groups'];
    if (rawGroups is! List) {
      throw MotionLibraryException('Motion library index is corrupt');
    }
    final groups = rawGroups
        .map(MotionLibraryGroup.fromJson)
        .whereType<MotionLibraryGroup>()
        .toList();
    final modelFile = decoded['modelFile'];
    return _MotionLibraryIndex(
      modelPath: modelFile is String ? modelFile : modelPath,
      groups: groups,
    );
  }

  Future<void> _writeIndex(
    Directory modelDir,
    _MotionLibraryIndex index,
  ) async {
    await modelDir.create(recursive: true);
    final file = File('${modelDir.path}${Platform.pathSeparator}index.json');
    final bytes = utf8.encode(
      jsonEncode({
        'schema': motionLibrarySchema,
        'modelFile': index.modelPath,
        'groups': index.groups.map((group) => group.toJson()).toList(),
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
    _MotionLibraryIndex index,
  ) async {
    final filesDir = Directory(
      '${modelDir.path}${Platform.pathSeparator}files',
    );
    if (!await filesDir.exists()) return;
    final referenced = <String>{
      for (final group in index.groups)
        for (final file in group.files) file.sha256,
    };
    try {
      await for (final entry in filesDir.list()) {
        if (entry is! File) continue;
        final name = entry.path.split(RegExp(r'[/\\]')).last;
        if (!name.endsWith('.motion3.json')) continue;
        final hash = name.substring(0, name.length - '.motion3.json'.length);
        if (!referenced.contains(hash)) {
          await entry.delete();
        }
      }
    } catch (e) {
      debugLog('[motion-library] file cleanup failed: ${e.runtimeType}');
    }
  }

  String _newGroupId() {
    final random = Random.secure();
    final bytes = List<int>.generate(16, (_) => random.nextInt(256));
    return sha256.convert(bytes).toString().substring(0, 24);
  }
}

class _MotionLibraryIndex {
  _MotionLibraryIndex({required this.modelPath, required this.groups});

  final String modelPath;
  final List<MotionLibraryGroup> groups;
}
