import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../../models/motion_library.dart';
import '../../src/rust/render/motion_import.dart';

/// One valid file selected by the user, ready to be written to the motion
/// library.
class MotionImportCandidate {
  MotionImportCandidate({
    required this.originalName,
    required this.bytes,
    required this.sha256,
    required this.info,
    required this.groupName,
  });

  final String originalName;
  final Uint8List bytes;
  final String sha256;
  final MotionFileInfo info;
  String groupName;
}

String motionFileSummary(MotionFileInfo info) {
  final duration = info.durationSeconds.toStringAsFixed(2);
  final loop = info.looping ? 'Loop' : 'Once';
  final curves = info.curveCount == 1 ? '1 curve' : '${info.curveCount} curves';
  return '$duration s · $loop · $curves';
}

/// Show the import confirmation dialog. Returns the candidates with final
/// group names, or null when cancelled.
Future<List<MotionImportCandidate>?> showMotionImportDialog(
  BuildContext context, {
  required List<MotionImportCandidate> candidates,
  required List<String> existingGroupNames,
  required List<String> errors,
}) {
  return showDialog<List<MotionImportCandidate>>(
    context: context,
    builder: (dialogContext) => _MotionImportDialog(
      candidates: candidates,
      existingGroupNames: existingGroupNames,
      errors: errors,
    ),
  );
}

class _MotionImportDialog extends StatefulWidget {
  const _MotionImportDialog({
    required this.candidates,
    required this.existingGroupNames,
    required this.errors,
  });

  final List<MotionImportCandidate> candidates;
  final List<String> existingGroupNames;
  final List<String> errors;

  @override
  State<_MotionImportDialog> createState() => _MotionImportDialogState();
}

class _MotionImportDialogState extends State<_MotionImportDialog> {
  late final List<TextEditingController> _controllers;
  String? _error;

  @override
  void initState() {
    super.initState();
    final used = <String>[...widget.existingGroupNames];
    _controllers = [];
    for (final candidate in widget.candidates) {
      final suggested = uniqueMotionGroupName(
        defaultMotionGroupName(candidate.originalName),
        used,
      );
      candidate.groupName = suggested;
      used.add(suggested);
      _controllers.add(TextEditingController(text: suggested));
    }
  }

  @override
  void dispose() {
    for (final controller in _controllers) {
      controller.dispose();
    }
    super.dispose();
  }

  void _submit() {
    final names = <String>{};
    for (var i = 0; i < widget.candidates.length; i++) {
      final normalized = normalizeMotionGroupName(_controllers[i].text);
      if (normalized == null) {
        setState(
          () => _error =
              'Group names must be 1-64 characters and '
              'cannot contain path separators or control characters.',
        );
        return;
      }
      final key = normalized.toLowerCase();
      if (names.contains(key) ||
          widget.existingGroupNames.any((name) => name.toLowerCase() == key)) {
        setState(() => _error = 'Group name "$normalized" is already in use.');
        return;
      }
      names.add(key);
      widget.candidates[i].groupName = normalized;
    }
    Navigator.of(
      context,
    ).pop(List<MotionImportCandidate>.of(widget.candidates));
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final maxHeight = MediaQuery.sizeOf(context).height * 0.7;
    return AlertDialog(
      title: const Text('Import motions'),
      content: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: 480, maxHeight: maxHeight),
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (widget.errors.isNotEmpty) ...[
                Text(
                  'Some files were skipped:',
                  style: theme.textTheme.labelLarge?.copyWith(
                    color: theme.colorScheme.error,
                  ),
                ),
                const SizedBox(height: 4),
                for (final error in widget.errors)
                  Text(
                    error,
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: theme.colorScheme.error,
                    ),
                  ),
                const SizedBox(height: 12),
              ],
              for (var i = 0; i < widget.candidates.length; i++) ...[
                if (i > 0) const Divider(height: 20),
                Text(
                  widget.candidates[i].originalName,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.labelLarge,
                ),
                const SizedBox(height: 2),
                Text(
                  motionFileSummary(widget.candidates[i].info),
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.onSurfaceVariant,
                  ),
                ),
                const SizedBox(height: 8),
                TextField(
                  controller: _controllers[i],
                  decoration: const InputDecoration(
                    labelText: 'Group name',
                    isDense: true,
                    border: OutlineInputBorder(),
                  ),
                  onChanged: (_) {
                    if (_error != null) setState(() => _error = null);
                  },
                ),
              ],
              if (_error != null) ...[
                const SizedBox(height: 12),
                Text(
                  _error!,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.error,
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: _submit,
          child: Text(
            widget.candidates.length == 1
                ? 'Import'
                : 'Import ${widget.candidates.length}',
          ),
        ),
      ],
    );
  }
}
