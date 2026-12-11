import 'package:flutter/material.dart';

/// Motion list with truly equal-width rows and a collapse / expand toggle.
///
/// Each row is rendered as a custom full-width tap target (not an
/// [ActionChip], which sizes to its label and leaves blank space on the
/// right). All rows fill the full available width inside the panel,
/// regardless of the label's text length, so columns line up vertically
/// and the visible row count equals the number of groups (one row per
/// group — matching the old per-chip layout).
///
/// Imported groups can additionally expose rename/delete actions. When
/// [onImport] is provided the panel stays visible even with zero groups so
/// users can import a motion into a model that has none.
class MotionPanel extends StatefulWidget {
  const MotionPanel({
    super.key,
    required this.groups,
    required this.onTap,
    this.importedGroups = const {},
    this.onImport,
    this.onRename,
    this.onDelete,
    this.isImporting = false,
    this.scrollable = false,
    this.expand = false,
    this.maxHeight = 220,
    this.initialExpanded = true,
    this.onExpandToggle,
  });

  final List<String> groups;
  final void Function(String groupId) onTap;

  /// Group names that came from the app-private motion library.
  final Set<String> importedGroups;

  /// Opens the motion import flow. Null disables the import button.
  final VoidCallback? onImport;

  /// Rename/delete actions are shown only for imported groups when set.
  final ValueChanged<String>? onRename;
  final ValueChanged<String>? onDelete;

  /// Shows a spinner in place of the import icon while a picker/import is
  /// active.
  final bool isImporting;

  /// When `true`, the rows render inside a height-bounded vertical
  /// [ListView]. When `false`, the rows wrap horizontally.
  final bool scrollable;

  /// When `true` (and [scrollable] is also `true`), the list fills all
  /// available vertical space instead of being capped at [maxHeight].
  /// The widget must be placed inside a [Flex] parent (e.g. via
  /// [Expanded]) so the [ListView] can claim the remaining height.
  final bool expand;

  /// Maximum visible height of the scrollable motion list, in logical
  /// pixels. The list internally scrolls once rows would exceed this
  /// height; the surrounding layout stays fixed.
  final double maxHeight;

  /// Initial expanded state. Controlled externally by callers via
  /// [onExpandToggle] so the choice survives viewer rebuilds if the
  /// host decides to persist it.
  final bool initialExpanded;

  /// Called when the user taps the expand/collapse chevron. Hosts can
  /// pass the new state to a parent controller to keep the choice
  /// across widget rebuilds; the panel itself owns transient state.
  final ValueChanged<bool>? onExpandToggle;

  @override
  State<MotionPanel> createState() => MotionPanelState();
}

class MotionPanelState extends State<MotionPanel> {
  late bool _expanded = widget.initialExpanded;

  /// Whether the motion list is currently expanded.
  bool get expanded => _expanded;

  /// Programmatically toggle the expanded state. Useful for tests.
  void setExpanded(bool value) {
    if (!mounted) {
      _expanded = value;
      return;
    }
    setState(() => _expanded = value);
  }

  /// Build a single equally-sized motion row.
  ///
  /// Built-in groups keep the centered label. Imported groups get a compact
  /// badge and an overflow menu with Rename/Delete so the model's own
  /// motion list stays untouched and simple.
  Widget _buildRow(BuildContext context, String label) {
    final scheme = Theme.of(context).colorScheme;
    final imported = widget.importedGroups.contains(label);
    final hasMenu =
        imported && (widget.onRename != null || widget.onDelete != null);

    return Padding(
      padding: const EdgeInsets.only(bottom: 6),
      child: SizedBox(
        width: double.infinity,
        child: Material(
          color: scheme.secondaryContainer,
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
          child: InkWell(
            borderRadius: BorderRadius.circular(8),
            onTap: () => widget.onTap(label),
            child: Container(
              alignment: imported ? Alignment.centerLeft : Alignment.center,
              padding: EdgeInsets.fromLTRB(16, 4, hasMenu ? 4 : 16, 4),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      label,
                      textAlign: imported ? TextAlign.start : TextAlign.center,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Theme.of(context).textTheme.labelLarge?.copyWith(
                        color: scheme.onSecondaryContainer,
                      ),
                    ),
                  ),
                  if (imported) ...[
                    const SizedBox(width: 8),
                    Text(
                      'imported',
                      style: Theme.of(context).textTheme.labelSmall?.copyWith(
                        color: scheme.onSecondaryContainer.withValues(
                          alpha: 0.65,
                        ),
                      ),
                    ),
                  ],
                  if (hasMenu)
                    PopupMenuButton<String>(
                      tooltip: 'Imported motion actions',
                      icon: const Icon(Icons.more_vert, size: 20),
                      onSelected: (value) {
                        if (value == 'rename') {
                          widget.onRename?.call(label);
                        } else if (value == 'delete') {
                          widget.onDelete?.call(label);
                        }
                      },
                      itemBuilder: (context) => [
                        if (widget.onRename != null)
                          const PopupMenuItem(
                            value: 'rename',
                            child: Text('Rename'),
                          ),
                        if (widget.onDelete != null)
                          const PopupMenuItem(
                            value: 'delete',
                            child: Text('Delete'),
                          ),
                      ],
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    if (widget.groups.isEmpty && widget.onImport == null) {
      return const SizedBox.shrink();
    }

    final rows = widget.groups.map((g) => _buildRow(context, g)).toList();

    final collapsedStub = Padding(
      padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
      child: Row(
        children: [
          Icon(
            Icons.play_circle_outline,
            size: 18,
            color: Theme.of(context).colorScheme.primary,
          ),
          const SizedBox(width: 6),
          Text(
            'Motions (${widget.groups.length})',
            style: Theme.of(context).textTheme.bodySmall,
          ),
          const Spacer(),
          Text(
            'Tap to expand',
            style: Theme.of(context).textTheme.bodySmall?.copyWith(
              color: Theme.of(context).colorScheme.onSurfaceVariant,
            ),
          ),
        ],
      ),
    );

    final emptyBody = Padding(
      padding: const EdgeInsets.fromLTRB(16, 8, 16, 20),
      child: Text(
        'No motions yet. Import a .motion3.json file to add one.',
        style: Theme.of(context).textTheme.bodySmall?.copyWith(
          color: Theme.of(context).colorScheme.onSurfaceVariant,
        ),
      ),
    );

    if (widget.expand && widget.scrollable) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _buildHeader(context),
          if (_expanded)
            Expanded(
              child: widget.groups.isEmpty
                  ? emptyBody
                  : Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 16),
                      child: ListView(
                        physics: const ClampingScrollPhysics(),
                        padding: EdgeInsets.zero,
                        children: rows,
                      ),
                    ),
            )
          else
            collapsedStub,
        ],
      );
    }

    final expandedBody = widget.scrollable
        ? Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: widget.groups.isEmpty
                ? emptyBody
                : ConstrainedBox(
                    constraints: BoxConstraints(maxHeight: widget.maxHeight),
                    child: ListView(
                      shrinkWrap: true,
                      physics: const ClampingScrollPhysics(),
                      padding: EdgeInsets.zero,
                      children: rows,
                    ),
                  ),
          )
        : Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: widget.groups.isEmpty
                ? emptyBody
                : Wrap(
                    spacing: 8,
                    runSpacing: 4,
                    children: [
                      for (final r in rows)
                        SizedBox(width: double.infinity, child: r),
                    ],
                  ),
          );

    return AnimatedSize(
      duration: const Duration(milliseconds: 180),
      curve: Curves.easeOutCubic,
      alignment: Alignment.topCenter,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _buildHeader(context),
          if (_expanded) expandedBody else collapsedStub,
        ],
      ),
    );
  }

  Widget _buildHeader(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 16, 12, 4),
      child: Row(
        children: [
          const Icon(Icons.play_circle_outline, size: 18),
          const SizedBox(width: 6),
          Text(
            'Motions (${widget.groups.length})',
            style: theme.textTheme.labelLarge,
          ),
          const Spacer(),
          if (widget.onImport != null) ...[
            const SizedBox(width: 4),
            IconButton(
              tooltip: 'Import motions',
              icon: widget.isImporting
                  ? const SizedBox(
                      width: 18,
                      height: 18,
                      child: CircularProgressIndicator(strokeWidth: 2),
                    )
                  : const Icon(Icons.file_upload_outlined, size: 20),
              onPressed: widget.isImporting ? null : widget.onImport,
            ),
          ],
          IconButton(
            tooltip: _expanded ? 'Collapse motion list' : 'Expand motion list',
            icon: AnimatedRotation(
              turns: _expanded ? 0 : -0.25,
              duration: const Duration(milliseconds: 180),
              child: const Icon(Icons.keyboard_arrow_down, size: 22),
            ),
            onPressed: () {
              setState(() => _expanded = !_expanded);
              widget.onExpandToggle?.call(_expanded);
            },
          ),
        ],
      ),
    );
  }
}
