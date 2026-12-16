import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../models/expression_library.dart';
import '../../providers/expression_library_provider.dart';
import '../../providers/renderer_provider.dart';
import '../../src/rust/frb_api.dart' show inspectExpression3;
import '../../util/log.dart';
import 'expression_import_dialog.dart';

/// Run the end-to-end expression import flow for the currently loaded model.
///
/// Returns true when at least one expression was imported. Shared by the
/// control sheet opened from the wide desktop layout, the phone bar, and the
/// landscape viewer.
Future<bool> runExpressionImportFlow({
  required BuildContext context,
  required WidgetRef ref,
}) async {
  final renderer = ref.read(rendererProvider);
  final modelPath = renderer.currentModelPath;
  if (!renderer.isModelLoaded || modelPath == null) return false;

  FilePickerResult? picked;
  try {
    picked = await FilePicker.platform.pickFiles(
      dialogTitle: 'Import expressions',
      allowMultiple: true,
      type: FileType.custom,
      allowedExtensions: const ['json'],
      withReadStream: true,
    );
  } catch (e) {
    debugLog('[expression-import] file picker failed: ${e.runtimeType}');
    if (context.mounted) {
      _showSnack(context, 'Could not open the file picker.');
    }
    return false;
  }
  if (picked == null || picked.files.isEmpty) return false;
  if (!context.mounted) return false;

  final candidates = <ExpressionImportCandidate>[];
  final errors = <String>[];
  for (final file in picked.files) {
    if (!file.name.toLowerCase().endsWith('.exp3.json')) {
      errors.add('${file.name}: not a .exp3.json file');
      continue;
    }
    if (file.size > maxExpressionFileBytes) {
      errors.add(
        '${file.name}: too large (max ${maxExpressionFileBytes ~/ (1024 * 1024)} MiB)',
      );
      continue;
    }
    try {
      final bytes = await _readPlatformFile(file);
      final info = await inspectExpression3(data: bytes);
      candidates.add(
        ExpressionImportCandidate(
          originalName: file.name,
          bytes: bytes,
          sha256: sha256.convert(bytes).toString(),
          info: info,
          name: '',
        ),
      );
    } catch (e) {
      errors.add('${file.name}: ${_friendlyExpressionError(e)}');
    }
  }

  if (!context.mounted) return false;
  if (candidates.isEmpty) {
    await showDialog<void>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: const Text('No expressions imported'),
        content: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 480),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              for (final error in errors)
                Padding(
                  padding: const EdgeInsets.only(bottom: 6),
                  child: Text(error),
                ),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: const Text('Close'),
          ),
        ],
      ),
    );
    return false;
  }

  final selected = await showExpressionImportDialog(
    context,
    candidates: candidates,
    existingNames: renderer.expressions,
    errors: errors,
  );
  if (selected == null || !context.mounted) return false;

  final repo = ref.read(expressionLibraryRepoProvider);
  final importedNames = <String>[];
  final importErrors = <String>[];
  for (final candidate in selected) {
    try {
      final entry = await repo.addExpression(
        modelPath: modelPath,
        name: candidate.name,
        bytes: candidate.bytes,
        originalName: candidate.originalName,
      );
      importedNames.add(entry.name);
    } catch (e) {
      importErrors.add(
        '${candidate.originalName}: ${_friendlyExpressionError(e)}',
      );
    }
  }
  if (importedNames.isEmpty) {
    if (context.mounted) {
      _showSnack(
        context,
        importErrors.isEmpty
            ? 'No expressions were imported.'
            : importErrors.first,
      );
    }
    return false;
  }
  // The page can be popped while the entries are being written. The
  // repository work above already succeeded, so report that instead of
  // touching a possibly-disposed ref.
  if (!context.mounted) return true;

  final reload = await ref
      .read(rendererProvider.notifier)
      .reloadImportedExpressions();
  if (reload?.warnings.isNotEmpty == true) {
    debugLog('[expression-import] reload warnings: ${reload!.warnings}');
  }
  if (!context.mounted) return true;
  // The host refuses names that collide with a model-declared expression even
  // if the dialog could not know about it; do not advertise or auto-play an
  // entry the runtime dropped.
  final applied = reload?.importedExpressions.toSet() ?? const <String>{};
  final skipped = importedNames
      .where((name) => !applied.contains(name))
      .toList();
  if (skipped.isNotEmpty) {
    debugLog('[expression-import] not applied: $skipped');
  }
  final summary = importedNames.length == 1
      ? 'Imported "${importedNames.first}".'
      : 'Imported ${importedNames.length} expressions.';
  _showSnack(
    context,
    importErrors.isEmpty
        ? (skipped.isEmpty
              ? summary
              : '$summary Some entries were skipped (name conflict).')
        : '$summary ${importErrors.first}',
  );
  // Show the first new expression immediately; the picker is the user's
  // confirmation, so an imported face should be visible without another tap.
  final first = importedNames.first;
  if (applied.contains(first)) {
    await ref.read(rendererProvider.notifier).playExpression(first);
  }
  return true;
}

/// Rename an imported expression by its current display name.
Future<void> renameImportedExpression({
  required BuildContext context,
  required WidgetRef ref,
  required String currentName,
}) async {
  final renderer = ref.read(rendererProvider);
  final modelPath = renderer.currentModelPath;
  if (!renderer.isModelLoaded || modelPath == null) return;
  final repo = ref.read(expressionLibraryRepoProvider);
  final entries = await repo.entriesForModel(modelPath);
  if (!context.mounted) return;
  final entry = _firstEntryNamed(entries, currentName);
  if (entry == null) return;

  final controller = TextEditingController(text: entry.name);
  final newName = await showDialog<String>(
    context: context,
    builder: (dialogContext) => AlertDialog(
      title: const Text('Rename expression'),
      content: TextField(
        controller: controller,
        autofocus: true,
        decoration: const InputDecoration(labelText: 'Expression name'),
        onSubmitted: (value) => Navigator.of(dialogContext).pop(value),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(dialogContext).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: () => Navigator.of(dialogContext).pop(controller.text),
          child: const Text('Rename'),
        ),
      ],
    ),
  );
  controller.dispose();
  if (newName == null || !context.mounted) return;

  final normalized = normalizeExpressionName(newName);
  if (normalized == null) {
    _showSnack(context, 'Invalid expression name.');
    return;
  }
  final duplicate = renderer.expressions.any(
    (name) =>
        name != currentName && name.toLowerCase() == normalized.toLowerCase(),
  );
  if (duplicate) {
    _showSnack(context, 'Expression "$normalized" already exists.');
    return;
  }
  try {
    await repo.renameExpression(
      modelPath: modelPath,
      entryId: entry.id,
      newName: normalized,
    );
    // The rename already succeeded; a popped page has nothing left to refresh.
    if (!context.mounted) return;
    await ref.read(rendererProvider.notifier).reloadImportedExpressions();
    if (context.mounted) _showSnack(context, 'Renamed to "$normalized".');
  } catch (e) {
    if (context.mounted) _showSnack(context, _friendlyExpressionError(e));
  }
}

/// Delete an imported expression by its current display name.
Future<void> deleteImportedExpression({
  required BuildContext context,
  required WidgetRef ref,
  required String currentName,
}) async {
  final renderer = ref.read(rendererProvider);
  final modelPath = renderer.currentModelPath;
  if (!renderer.isModelLoaded || modelPath == null) return;
  final repo = ref.read(expressionLibraryRepoProvider);
  final entries = await repo.entriesForModel(modelPath);
  if (!context.mounted) return;
  final entry = _firstEntryNamed(entries, currentName);
  if (entry == null) return;

  final confirmed = await showDialog<bool>(
    context: context,
    builder: (dialogContext) => AlertDialog(
      title: const Text('Delete imported expression?'),
      content: Text('"$currentName" will be removed from this model.'),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(dialogContext).pop(false),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: () => Navigator.of(dialogContext).pop(true),
          child: const Text('Delete'),
        ),
      ],
    ),
  );
  if (confirmed != true || !context.mounted) return;

  try {
    await repo.deleteExpression(modelPath: modelPath, entryId: entry.id);
    // The delete already succeeded; a popped page has nothing left to refresh.
    if (!context.mounted) return;
    await ref.read(rendererProvider.notifier).reloadImportedExpressions();
    if (context.mounted) _showSnack(context, 'Deleted "$currentName".');
  } catch (e) {
    if (context.mounted) _showSnack(context, _friendlyExpressionError(e));
  }
}

Future<Uint8List> _readPlatformFile(PlatformFile file) async {
  final stream = file.readStream;
  if (stream != null) {
    final builder = BytesBuilder(copy: false);
    await for (final chunk in stream) {
      builder.add(chunk);
      if (builder.length > maxExpressionFileBytes) {
        throw const _ExpressionFileTooLarge();
      }
    }
    return builder.takeBytes();
  }
  final bytes = file.bytes;
  if (bytes != null) return bytes;
  final path = file.path;
  if (path != null) return File(path).readAsBytes();
  throw const _ExpressionFileUnreadable();
}

ExpressionLibraryEntry? _firstEntryNamed(
  List<ExpressionLibraryEntry> entries,
  String name,
) {
  for (final entry in entries) {
    if (entry.name == name) return entry;
  }
  return null;
}

String _friendlyExpressionError(Object error) {
  final text = error.toString();
  if (text.startsWith('Exception: ')) {
    return text.substring('Exception: '.length);
  }
  return text;
}

void _showSnack(BuildContext context, String message) {
  ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(message)));
}

class _ExpressionFileTooLarge implements Exception {
  const _ExpressionFileTooLarge();
  @override
  String toString() =>
      'Expression file is too large (max ${maxExpressionFileBytes ~/ (1024 * 1024)} MiB)';
}

class _ExpressionFileUnreadable implements Exception {
  const _ExpressionFileUnreadable();
  @override
  String toString() => 'Could not read the selected file';
}
