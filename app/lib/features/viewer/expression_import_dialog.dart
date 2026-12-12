import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../../models/expression_library.dart';
import '../../src/rust/render/expression_import.dart';

/// One valid `exp3.json` selected by the user, ready to be written to the
/// expression library.
class ExpressionImportCandidate {
  ExpressionImportCandidate({
    required this.originalName,
    required this.bytes,
    required this.sha256,
    required this.info,
    required this.name,
  });

  final String originalName;
  final Uint8List bytes;
  final String sha256;
  final ExpressionFileInfo info;
  String name;
}

/// Short metadata line for one expression file.
String expressionFileSummary(ExpressionFileInfo info) {
  final parameters = info.parameterCount == 1
      ? '1 parameter'
      : '${info.parameterCount} parameters';
  final fadeIn = info.fadeInSeconds.toStringAsFixed(2);
  final fadeOut = info.fadeOutSeconds.toStringAsFixed(2);
  return '$parameters · fade in $fadeIn s / out $fadeOut s';
}

/// Show the import confirmation dialog. Returns the candidates with final
/// expression names, or null when cancelled.
Future<List<ExpressionImportCandidate>?> showExpressionImportDialog(
  BuildContext context, {
  required List<ExpressionImportCandidate> candidates,
  required List<String> existingNames,
  required List<String> errors,
}) {
  return showDialog<List<ExpressionImportCandidate>>(
    context: context,
    builder: (dialogContext) => _ExpressionImportDialog(
      candidates: candidates,
      existingNames: existingNames,
      errors: errors,
    ),
  );
}

class _ExpressionImportDialog extends StatefulWidget {
  const _ExpressionImportDialog({
    required this.candidates,
    required this.existingNames,
    required this.errors,
  });

  final List<ExpressionImportCandidate> candidates;
  final List<String> existingNames;
  final List<String> errors;

  @override
  State<_ExpressionImportDialog> createState() =>
      _ExpressionImportDialogState();
}

class _ExpressionImportDialogState extends State<_ExpressionImportDialog> {
  late final List<TextEditingController> _controllers;
  String? _error;

  @override
  void initState() {
    super.initState();
    final used = <String>[...widget.existingNames];
    _controllers = [];
    for (final candidate in widget.candidates) {
      final suggested = uniqueExpressionName(
        defaultExpressionName(candidate.originalName),
        used,
      );
      candidate.name = suggested;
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
      final normalized = normalizeExpressionName(_controllers[i].text);
      if (normalized == null) {
        setState(
          () => _error =
              'Expression names must be 1-64 characters and '
              'cannot contain path separators or control characters.',
        );
        return;
      }
      final key = normalized.toLowerCase();
      if (names.contains(key) ||
          widget.existingNames.any((name) => name.toLowerCase() == key)) {
        setState(
          () => _error = 'Expression name "$normalized" is already in use.',
        );
        return;
      }
      names.add(key);
      widget.candidates[i].name = normalized;
    }
    Navigator.of(
      context,
    ).pop(List<ExpressionImportCandidate>.of(widget.candidates));
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final maxHeight = MediaQuery.sizeOf(context).height * 0.7;
    return AlertDialog(
      title: const Text('Import expressions'),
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
                  expressionFileSummary(widget.candidates[i].info),
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.onSurfaceVariant,
                  ),
                ),
                const SizedBox(height: 8),
                TextField(
                  controller: _controllers[i],
                  decoration: const InputDecoration(
                    labelText: 'Expression name',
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
