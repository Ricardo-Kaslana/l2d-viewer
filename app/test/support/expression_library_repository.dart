import 'dart:typed_data';

import 'package:live2d_viewer/data/expression_library_repo.dart';
import 'package:live2d_viewer/models/expression_library.dart';

/// In-memory expression library for provider/widget tests.
///
/// Widget tests run under Flutter's fake-async clock where real file I/O
/// futures do not complete unless wrapped in `tester.runAsync`. Returning
/// completed futures keeps model loading synchronous with the test pump.
class InMemoryExpressionLibraryRepository
    implements ExpressionLibraryRepository {
  InMemoryExpressionLibraryRepository([List<ExpressionLibraryEntry>? entries])
    : entries = [...?entries];

  final List<ExpressionLibraryEntry> entries;
  int addCalls = 0;
  int deleteCalls = 0;
  int deleteForModelCalls = 0;
  Object? throwOnAdd;

  @override
  Future<List<ExpressionLibraryEntry>> entriesForModel(String modelPath) async {
    return [...entries];
  }

  @override
  Future<ExpressionLibraryEntry> addExpression({
    required String modelPath,
    required String name,
    required Uint8List bytes,
    required String originalName,
  }) async {
    addCalls++;
    final error = throwOnAdd;
    if (error != null) throw error;
    final entry = expressionEntry(name: name, originalName: originalName);
    entries.add(entry);
    return entry;
  }

  @override
  Future<void> renameExpression({
    required String modelPath,
    required String entryId,
    required String newName,
  }) async {
    final index = entries.indexWhere((entry) => entry.id == entryId);
    if (index >= 0) entries[index] = entries[index].copyWith(name: newName);
  }

  @override
  Future<void> deleteExpression({
    required String modelPath,
    required String entryId,
  }) async {
    deleteCalls++;
    entries.removeWhere((entry) => entry.id == entryId);
  }

  @override
  Future<void> deleteForModel(String modelPath) async {
    deleteForModelCalls++;
    entries.clear();
  }
}

/// Build a library entry without touching the filesystem.
ExpressionLibraryEntry expressionEntry({
  required String name,
  String id = 'entry-id',
  String originalName = 'wink.exp3.json',
  String? filePath,
}) {
  return ExpressionLibraryEntry(
    id: id,
    name: name,
    file: ExpressionLibraryFile(
      sha256: 'a' * 64,
      originalName: originalName,
      size: 32,
      absolutePath: filePath ?? '/library/$name.exp3.json',
    ),
  );
}
