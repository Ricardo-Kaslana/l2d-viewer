/// Schema marker for the app-private motion library index.
const motionLibrarySchema = 'live2d-viewer.motion-library/v1';

/// Maximum accepted size of one imported `motion3.json`.
const maxMotionFileBytes = 8 * 1024 * 1024;

/// Maximum number of imported motion groups per model.
const maxMotionGroupsPerModel = 200;

/// Maximum number of files accepted by one import action.
const maxMotionFilesPerImport = 20;

/// One content-addressed motion file inside an imported group.
class MotionLibraryFile {
  const MotionLibraryFile({
    required this.sha256,
    required this.originalName,
    required this.size,
    this.importedAt,
    this.absolutePath,
  });

  /// Lowercase SHA-256 of the file bytes. Also serves as the on-disk name.
  final String sha256;
  final String originalName;
  final int size;
  final DateTime? importedAt;

  /// Resolved app-private path, populated by
  /// [MotionLibraryRepo.groupsForModel]. Never persisted in the index.
  final String? absolutePath;

  MotionLibraryFile withAbsolutePath(String path) => MotionLibraryFile(
    sha256: sha256,
    originalName: originalName,
    size: size,
    importedAt: importedAt,
    absolutePath: path,
  );

  Map<String, dynamic> toJson() => {
    'sha256': sha256,
    'originalName': originalName,
    'size': size,
    if (importedAt != null) 'importedAt': importedAt!.toUtc().toIso8601String(),
  };

  static MotionLibraryFile? fromJson(Object? value) {
    if (value is! Map) return null;
    final sha = value['sha256'];
    final name = value['originalName'];
    final size = value['size'];
    if (sha is! String || name is! String || size is! int) return null;
    final shaLower = sha.toLowerCase();
    if (!RegExp(r'^[0-9a-f]{64}$').hasMatch(shaLower)) return null;
    final rawImportedAt = value['importedAt'];
    return MotionLibraryFile(
      sha256: shaLower,
      originalName: name,
      size: size,
      importedAt: rawImportedAt is String
          ? DateTime.tryParse(rawImportedAt)
          : null,
    );
  }
}

/// A named group of imported motion files.
class MotionLibraryGroup {
  const MotionLibraryGroup({
    required this.id,
    required this.name,
    required this.files,
  });

  /// Stable internal id; survives rename.
  final String id;
  final String name;
  final List<MotionLibraryFile> files;

  MotionLibraryGroup copyWith({String? name, List<MotionLibraryFile>? files}) {
    return MotionLibraryGroup(
      id: id,
      name: name ?? this.name,
      files: files ?? this.files,
    );
  }

  Map<String, dynamic> toJson() => {
    'id': id,
    'name': name,
    'files': files.map((f) => f.toJson()).toList(),
  };

  static MotionLibraryGroup? fromJson(Object? value) {
    if (value is! Map) return null;
    final id = value['id'];
    final name = value['name'];
    final rawFiles = value['files'];
    if (id is! String || id.isEmpty || name is! String || rawFiles is! List) {
      return null;
    }
    final files = rawFiles
        .map(MotionLibraryFile.fromJson)
        .whereType<MotionLibraryFile>()
        .toList();
    if (files.isEmpty) return null;
    return MotionLibraryGroup(id: id, name: name, files: files);
  }
}

/// Validate a user-visible group name.
///
/// Mirrors the Rust `normalize_group_name` rules: trimmed, 1-64 characters,
/// no control characters, no path separators, and no trailing dot/space
/// (Windows trims those silently).
String? normalizeMotionGroupName(String raw) {
  final trimmed = raw.trim();
  if (trimmed.isEmpty || trimmed.runes.length > 64) return null;
  for (final rune in trimmed.runes) {
    if (rune < 0x20 || rune == 0x7F) return null;
    if (rune == 0x2F || rune == 0x5C) return null; // '/' '\'
  }
  if (trimmed.endsWith('.') || trimmed.endsWith(' ')) return null;
  return trimmed;
}

/// Return a unique group name using `base`, `base (2)`, `base (3)`, …
///
/// Comparison is case-insensitive so a group cannot shadow another only by
/// casing (Rust matches group names exactly when triggering).
String uniqueMotionGroupName(String base, Iterable<String> existing) {
  final used = existing.map((name) => name.toLowerCase()).toSet();
  final normalized = normalizeMotionGroupName(base) ?? 'Imported motion';
  if (!used.contains(normalized.toLowerCase())) return normalized;
  for (var index = 2; index < 10000; index++) {
    final candidate = '$normalized ($index)';
    if (!used.contains(candidate.toLowerCase())) return candidate;
  }
  return '$normalized (${DateTime.now().microsecondsSinceEpoch})';
}

/// Derive a default group name from an original `.motion3.json` filename.
String defaultMotionGroupName(String originalName) {
  var name = originalName.split(RegExp(r'[/\\]')).last;
  const suffix = '.motion3.json';
  if (name.toLowerCase().endsWith(suffix)) {
    name = name.substring(0, name.length - suffix.length);
  } else if (name.toLowerCase().endsWith('.json')) {
    name = name.substring(0, name.length - '.json'.length);
  }
  if (name.isEmpty) name = 'Imported motion';
  return name;
}
