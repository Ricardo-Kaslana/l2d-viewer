/// Schema marker for the app-private expression library index.
const expressionLibrarySchema = 'live2d-viewer.expression-library/v1';

/// Maximum accepted size of one imported `exp3.json` (1 MiB).
const maxExpressionFileBytes = 1024 * 1024;

/// Maximum number of imported expressions per model.
const maxExpressionsPerModel = 500;

/// Maximum number of files accepted by one import action.
const maxExpressionFilesPerImport = 20;

/// One content-addressed `exp3.json` file in the app-private library.
class ExpressionLibraryFile {
  const ExpressionLibraryFile({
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
  /// [ExpressionLibraryRepo.entriesForModel]. Never persisted in the index.
  final String? absolutePath;

  ExpressionLibraryFile withAbsolutePath(String path) => ExpressionLibraryFile(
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

  static ExpressionLibraryFile? fromJson(Object? value) {
    if (value is! Map) return null;
    final sha = value['sha256'];
    final name = value['originalName'];
    final size = value['size'];
    if (sha is! String || name is! String || size is! int) return null;
    final shaLower = sha.toLowerCase();
    if (!RegExp(r'^[0-9a-f]{64}$').hasMatch(shaLower)) return null;
    final rawImportedAt = value['importedAt'];
    return ExpressionLibraryFile(
      sha256: shaLower,
      originalName: name,
      size: size,
      importedAt: rawImportedAt is String
          ? DateTime.tryParse(rawImportedAt)
          : null,
    );
  }
}

/// One imported expression: a display name plus the content-addressed file.
class ExpressionLibraryEntry {
  const ExpressionLibraryEntry({
    required this.id,
    required this.name,
    required this.file,
  });

  /// Stable internal id; survives rename.
  final String id;
  final String name;
  final ExpressionLibraryFile file;

  ExpressionLibraryEntry copyWith({String? name, ExpressionLibraryFile? file}) {
    return ExpressionLibraryEntry(
      id: id,
      name: name ?? this.name,
      file: file ?? this.file,
    );
  }

  Map<String, dynamic> toJson() => {
    'id': id,
    'name': name,
    'file': file.toJson(),
  };

  static ExpressionLibraryEntry? fromJson(Object? value) {
    if (value is! Map) return null;
    final id = value['id'];
    final name = value['name'];
    if (id is! String || id.isEmpty || name is! String) return null;
    final file = ExpressionLibraryFile.fromJson(value['file']);
    if (file == null) return null;
    return ExpressionLibraryEntry(id: id, name: name, file: file);
  }
}

/// Validate a user-visible expression name.
///
/// Mirrors the Rust rules (the same display-key rules motion groups use):
/// trimmed, 1-64 characters, no control characters, no path separators, and no
/// trailing dot/space (Windows trims those silently).
String? normalizeExpressionName(String raw) {
  final trimmed = raw.trim();
  if (trimmed.isEmpty || trimmed.runes.length > 64) return null;
  for (final rune in trimmed.runes) {
    if (rune < 0x20 || rune == 0x7F) return null;
    if (rune == 0x2F || rune == 0x5C) return null; // '/' '\'
  }
  if (trimmed.endsWith('.') || trimmed.endsWith(' ')) return null;
  return trimmed;
}

/// Return a unique expression name using `base`, `base (2)`, `base (3)`, …
///
/// Comparison is case-insensitive so an import cannot shadow a model-native
/// expression only by casing.
String uniqueExpressionName(String base, Iterable<String> existing) {
  final used = existing.map((name) => name.toLowerCase()).toSet();
  final normalized = normalizeExpressionName(base) ?? 'Imported expression';
  if (!used.contains(normalized.toLowerCase())) return normalized;
  for (var index = 2; index < 10000; index++) {
    final candidate = '$normalized ($index)';
    if (!used.contains(candidate.toLowerCase())) return candidate;
  }
  return '$normalized (${DateTime.now().microsecondsSinceEpoch})';
}

/// Derive a default expression name from an original `.exp3.json` filename.
String defaultExpressionName(String originalName) {
  var name = originalName.split(RegExp(r'[/\\]')).last;
  const suffix = '.exp3.json';
  if (name.toLowerCase().endsWith(suffix)) {
    name = name.substring(0, name.length - suffix.length);
  } else if (name.toLowerCase().endsWith('.json')) {
    name = name.substring(0, name.length - '.json'.length);
  }
  if (name.isEmpty) name = 'Imported expression';
  return name;
}
