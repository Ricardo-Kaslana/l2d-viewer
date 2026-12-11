import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../models/motion_library.dart';
import '../../providers/motion_library_provider.dart';
import '../../providers/renderer_provider.dart';
import '../../src/rust/frb_api.dart' show inspectMotion3;
import '../../util/log.dart';
import 'motion_import_dialog.dart';

/// Run the end-to-end motion import flow for the currently loaded model.
///
/// Returns true when at least one group was imported. Shared by the wide
/// desktop layout, the portrait motion sheet, and the landscape viewer.
Future<bool> runMotionImportFlow({
  required BuildContext context,
  required WidgetRef ref,
}) async {
  final renderer = ref.read(rendererProvider);
  final modelPath = renderer.currentModelPath;
  if (!renderer.isModelLoaded || modelPath == null) return false;

  FilePickerResult? picked;
  try {
    picked = await FilePicker.platform.pickFiles(
      dialogTitle: 'Import motions',
      allowMultiple: true,
      type: FileType.custom,
      allowedExtensions: const ['json'],
      withReadStream: true,
    );
  } catch (e) {
    debugLog('[motion-import] file picker failed: ${e.runtimeType}');
    if (context.mounted) {
      _showSnack(context, 'Could not open the file picker.');
    }
    return false;
  }
  if (picked == null || picked.files.isEmpty) return false;
  if (!context.mounted) return false;

  final candidates = <MotionImportCandidate>[];
  final errors = <String>[];
  for (final file in picked.files) {
    if (!file.name.toLowerCase().endsWith('.motion3.json')) {
      errors.add('${file.name}: not a .motion3.json file');
      continue;
    }
    if (file.size > maxMotionFileBytes) {
      errors.add(
        '${file.name}: too large (max ${maxMotionFileBytes ~/ (1024 * 1024)} MiB)',
      );
      continue;
    }
    try {
      final bytes = await _readPlatformFile(file);
      final info = await inspectMotion3(data: bytes);
      candidates.add(
        MotionImportCandidate(
          originalName: file.name,
          bytes: bytes,
          sha256: sha256.convert(bytes).toString(),
          info: info,
          groupName: '',
        ),
      );
    } catch (e) {
      errors.add('${file.name}: ${_friendlyMotionError(e)}');
    }
  }

  if (!context.mounted) return false;
  if (candidates.isEmpty) {
    await showDialog<void>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: const Text('No motions imported'),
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

  final selected = await showMotionImportDialog(
    context,
    candidates: candidates,
    existingGroupNames: renderer.motionGroups,
    errors: errors,
  );
  if (selected == null || !context.mounted) return false;

  final repo = ref.read(motionLibraryRepoProvider);
  final importedNames = <String>[];
  final importErrors = <String>[];
  for (final candidate in selected) {
    try {
      final group = await repo.addGroup(
        modelPath: modelPath,
        name: candidate.groupName,
        bytes: candidate.bytes,
        originalName: candidate.originalName,
      );
      importedNames.add(group.name);
    } catch (e) {
      importErrors.add('${candidate.originalName}: ${_friendlyMotionError(e)}');
    }
  }
  if (importedNames.isEmpty) {
    if (context.mounted) {
      _showSnack(
        context,
        importErrors.isEmpty ? 'No motions were imported.' : importErrors.first,
      );
    }
    return false;
  }
  // The page can be popped while the groups are being written. The repository
  // work above already succeeded, so report that instead of touching a
  // possibly-disposed ref.
  if (!context.mounted) return true;

  final reload = await ref
      .read(rendererProvider.notifier)
      .reloadImportedMotionGroups();
  if (reload?.warnings.isNotEmpty == true) {
    debugLog('[motion-import] reload warnings: ${reload!.warnings}');
  }
  if (!context.mounted) return true;
  final summary = importedNames.length == 1
      ? 'Imported "${importedNames.first}".'
      : 'Imported ${importedNames.length} motions.';
  _showSnack(
    context,
    importErrors.isEmpty ? summary : '$summary ${importErrors.first}',
  );
  // Auto-play the first newly imported group; if the user dislikes the
  // immediate switch they can select another group as usual.
  if (importedNames.isNotEmpty) {
    await ref
        .read(rendererProvider.notifier)
        .triggerMotion(importedNames.first);
  }
  return true;
}

/// Rename an imported motion group by its current display name.
Future<void> renameImportedMotionGroup({
  required BuildContext context,
  required WidgetRef ref,
  required String currentName,
}) async {
  final renderer = ref.read(rendererProvider);
  final modelPath = renderer.currentModelPath;
  if (!renderer.isModelLoaded || modelPath == null) return;
  final repo = ref.read(motionLibraryRepoProvider);
  final groups = await repo.groupsForModel(modelPath);
  if (!context.mounted) return;
  final group = _firstGroupNamed(groups, currentName);
  if (group == null) return;

  final controller = TextEditingController(text: group.name);
  final newName = await showDialog<String>(
    context: context,
    builder: (dialogContext) => AlertDialog(
      title: const Text('Rename motion'),
      content: TextField(
        controller: controller,
        autofocus: true,
        decoration: const InputDecoration(labelText: 'Group name'),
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

  final normalized = normalizeMotionGroupName(newName);
  if (normalized == null) {
    _showSnack(context, 'Invalid motion group name.');
    return;
  }
  final duplicate = renderer.motionGroups.any(
    (name) =>
        name != currentName && name.toLowerCase() == normalized.toLowerCase(),
  );
  if (duplicate) {
    _showSnack(context, 'Motion group "$normalized" already exists.');
    return;
  }
  try {
    await repo.renameGroup(
      modelPath: modelPath,
      groupId: group.id,
      newName: normalized,
    );
    // The rename already succeeded; a popped page has nothing left to refresh.
    if (!context.mounted) return;
    await ref.read(rendererProvider.notifier).reloadImportedMotionGroups();
    if (context.mounted) _showSnack(context, 'Renamed to "$normalized".');
  } catch (e) {
    if (context.mounted) _showSnack(context, _friendlyMotionError(e));
  }
}

/// Delete an imported motion group by its current display name.
Future<void> deleteImportedMotionGroup({
  required BuildContext context,
  required WidgetRef ref,
  required String currentName,
}) async {
  final renderer = ref.read(rendererProvider);
  final modelPath = renderer.currentModelPath;
  if (!renderer.isModelLoaded || modelPath == null) return;
  final repo = ref.read(motionLibraryRepoProvider);
  final groups = await repo.groupsForModel(modelPath);
  if (!context.mounted) return;
  final group = _firstGroupNamed(groups, currentName);
  if (group == null) return;

  final confirmed = await showDialog<bool>(
    context: context,
    builder: (dialogContext) => AlertDialog(
      title: const Text('Delete imported motion?'),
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
    await repo.deleteGroup(modelPath: modelPath, groupId: group.id);
    // The delete already succeeded; a popped page has nothing left to refresh.
    if (!context.mounted) return;
    await ref.read(rendererProvider.notifier).reloadImportedMotionGroups();
    if (context.mounted) _showSnack(context, 'Deleted "$currentName".');
  } catch (e) {
    if (context.mounted) _showSnack(context, _friendlyMotionError(e));
  }
}

Future<Uint8List> _readPlatformFile(PlatformFile file) async {
  final stream = file.readStream;
  if (stream != null) {
    final builder = BytesBuilder(copy: false);
    await for (final chunk in stream) {
      builder.add(chunk);
      if (builder.length > maxMotionFileBytes) {
        throw const _MotionFileTooLarge();
      }
    }
    return builder.takeBytes();
  }
  final bytes = file.bytes;
  if (bytes != null) return bytes;
  final path = file.path;
  if (path != null) return File(path).readAsBytes();
  throw const _MotionFileUnreadable();
}

MotionLibraryGroup? _firstGroupNamed(
  List<MotionLibraryGroup> groups,
  String name,
) {
  for (final group in groups) {
    if (group.name == name) return group;
  }
  return null;
}

String _friendlyMotionError(Object error) {
  final text = error.toString();
  if (text.startsWith('Exception: ')) {
    return text.substring('Exception: '.length);
  }
  return text;
}

void _showSnack(BuildContext context, String message) {
  ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(message)));
}

class _MotionFileTooLarge implements Exception {
  const _MotionFileTooLarge();
  @override
  String toString() =>
      'Motion file is too large (max ${maxMotionFileBytes ~/ (1024 * 1024)} MiB)';
}

class _MotionFileUnreadable implements Exception {
  const _MotionFileUnreadable();
  @override
  String toString() => 'Could not read the selected file';
}
