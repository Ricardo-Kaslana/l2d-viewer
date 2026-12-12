import 'package:flutter/material.dart';

/// Collapsible list of the loaded model's `exp3.json` expressions.
///
/// Rows are full-width tap targets, matching [MotionPanel]'s layout so the
/// two lists read as one family. One row per expression; the active row is
/// highlighted and the header offers a clear action that fades the expression
/// out and returns the model to its motion pose.
class ExpressionPanel extends StatefulWidget {
  const ExpressionPanel({
    super.key,
    required this.expressions,
    required this.onSelect,
    this.active,
    this.onClear,
    this.emptyMessage = 'This model has no expressions.',
    this.scrollable = false,
    this.expand = false,
    this.maxHeight = 220,
    this.initialExpanded = true,
    this.onExpandToggle,
  });

  /// Expression names declared by the model, in `model3.json` order.
  final List<String> expressions;

  /// Called with the tapped expression name.
  final void Function(String name) onSelect;

  /// Name of the expression last started by the user, if any.
  final String? active;

  /// Fades out every active expression. Null hides the clear action.
  final VoidCallback? onClear;

  /// Shown when [expressions] is empty (no expressions, or no model loaded).
  final String emptyMessage;

  /// Render the rows inside a height-bounded vertical [ListView] instead of
  /// an unbounded column. Required wherever the parent does not bound height.
  final bool scrollable;

  /// When `true` (with [scrollable]), the list fills all remaining height
  /// instead of being capped at [maxHeight]. The widget must sit inside a
  /// [Flex] parent (for example via [Expanded]).
  final bool expand;

  /// Maximum visible height of the scrollable list, in logical pixels.
  final double maxHeight;

  /// Initial expanded state. The panel owns transient state, so callers that
  /// want the choice to survive rebuilds mirror it through [onExpandToggle].
  final bool initialExpanded;

  /// Called with the new state after the expand/collapse chevron is tapped.
  final ValueChanged<bool>? onExpandToggle;

  @override
  State<ExpressionPanel> createState() => ExpressionPanelState();
}

class ExpressionPanelState extends State<ExpressionPanel> {
  late bool _expanded = widget.initialExpanded;

  /// Whether the expression list is currently expanded.
  bool get expanded => _expanded;

  /// Programmatically toggle the expanded state. Useful for tests.
  void setExpanded(bool value) {
    if (!mounted) {
      _expanded = value;
      return;
    }
    setState(() => _expanded = value);
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final rows = widget.expressions
        .map((name) => _buildRow(context, name))
        .toList(growable: false);
    final isEmpty = widget.expressions.isEmpty;

    final collapsedStub = Padding(
      padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
      child: Row(
        children: [
          Icon(
            Icons.sentiment_satisfied_alt,
            size: 18,
            color: theme.colorScheme.primary,
          ),
          const SizedBox(width: 6),
          Text(
            'Expressions (${widget.expressions.length})',
            style: theme.textTheme.bodySmall,
          ),
          const Spacer(),
          Text(
            'Tap to expand',
            style: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
        ],
      ),
    );

    final emptyBody = Padding(
      padding: const EdgeInsets.fromLTRB(16, 8, 16, 20),
      child: Text(
        widget.emptyMessage,
        style: theme.textTheme.bodySmall?.copyWith(
          color: theme.colorScheme.onSurfaceVariant,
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
              child: isEmpty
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
            child: isEmpty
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
            child: isEmpty
                ? emptyBody
                : Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: rows,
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

  Widget _buildRow(BuildContext context, String name) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final selected = widget.active == name;

    return Padding(
      padding: const EdgeInsets.only(bottom: 6),
      child: SizedBox(
        width: double.infinity,
        child: Material(
          color: selected ? scheme.primaryContainer : scheme.secondaryContainer,
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
          child: InkWell(
            borderRadius: BorderRadius.circular(8),
            onTap: () => widget.onSelect(name),
            child: Container(
              alignment: Alignment.center,
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      name,
                      textAlign: TextAlign.center,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.labelLarge?.copyWith(
                        color: selected
                            ? scheme.onPrimaryContainer
                            : scheme.onSecondaryContainer,
                      ),
                    ),
                  ),
                  if (selected)
                    Icon(
                      Icons.check,
                      size: 18,
                      color: scheme.onPrimaryContainer,
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildHeader(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 16, 12, 4),
      child: Row(
        children: [
          const Icon(Icons.sentiment_satisfied_alt, size: 18),
          const SizedBox(width: 6),
          Text(
            'Expressions (${widget.expressions.length})',
            style: theme.textTheme.labelLarge,
          ),
          const Spacer(),
          if (widget.onClear != null)
            IconButton(
              tooltip: 'Clear expression',
              icon: const Icon(Icons.layers_clear, size: 20),
              onPressed: widget.active == null ? null : widget.onClear,
            ),
          IconButton(
            tooltip: _expanded
                ? 'Collapse expression list'
                : 'Expand expression list',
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
