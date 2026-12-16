import 'package:flutter/material.dart';

import '../../src/rust/render/parameters.dart';
import 'parameter_controls.dart';

/// Per-parameter repeat state shown in the row menu.
enum _RepeatChoice { model, wrap, clamp }

/// Manual parameter controls for the loaded model.
///
/// A pin set here survives the animator's per-frame reset to model defaults:
/// Mocari applies parameter overrides after the motion/procedural controllers
/// and before physics, so the pinned value wins for that frame while the rest
/// of the model keeps breathing, blinking, and following the pointer.
///
/// [parameters] is a snapshot, not a live binding: the runtime re-evaluates
/// parameters every frame, and streaming that to Flutter would rebuild the
/// Viewer at the display refresh rate. The panel keeps its own view of the
/// rows the user touched in this session; a fresh snapshot replaces it.
class ParameterPanel extends StatefulWidget {
  const ParameterPanel({
    super.key,
    required this.parameters,
    this.modelRepeatOverride,
    this.loading = false,
    this.error,
    this.busy = false,
    this.onOverrideChanged,
    this.onOverrideCleared,
    this.onRepeatChanged,
    this.onModelRepeatChanged,
    this.onResetAll,
    this.onRetry,
  });

  /// Snapshot of the model's parameters, in model order.
  final List<ParameterSnapshot> parameters;

  /// Model-wide repeat override: `null` means the model's authored flags,
  /// `true` wraps out-of-range values, `false` clamps them.
  final bool? modelRepeatOverride;

  /// Whether a snapshot is being fetched (first open, or after a reset).
  final bool loading;

  /// Whether a parameter operation (currently "reset all") is in flight.
  ///
  /// The rows are disabled for that window: the provider drops slider samples
  /// while it clears the runtime, so accepting input would show an edit that
  /// never reaches the model.
  final bool busy;

  /// Why the last snapshot fetch failed, or `null` when it succeeded.
  ///
  /// Shown instead of an endless spinner: the model keeps rendering, so the
  /// panel offers a retry rather than taking the renderer down with it.
  final String? error;

  /// Pin a parameter at a normalized `0.0..=1.0` slider position.
  final void Function(ParameterSnapshot parameter, double normalized)?
  onOverrideChanged;

  /// Release one parameter's pin.
  final void Function(ParameterSnapshot parameter)? onOverrideCleared;

  /// Override one parameter's repeat flag (`null` restores the model's).
  ///
  /// Returns whether the runtime accepted it; `false` reverts the menu choice
  /// so the row never claims a mode the runtime rejected.
  final Future<bool> Function(ParameterSnapshot parameter, bool? repeat)?
  onRepeatChanged;

  /// Override the repeat flag for every parameter (`null` restores the
  /// model's authored flags).
  final void Function(bool? repeat)? onModelRepeatChanged;

  /// Release every manual parameter setting.
  final VoidCallback? onResetAll;

  /// Retry the snapshot fetch after [error].
  final VoidCallback? onRetry;

  @override
  State<ParameterPanel> createState() => _ParameterPanelState();
}

class _ParameterPanelState extends State<ParameterPanel>
    with AutomaticKeepAliveClientMixin {
  final TextEditingController _filter = TextEditingController();

  /// The control sheet keeps this panel in a `TabBarView`, and a `PageView`
  /// disposes the offscreen page. Without keep-alive, switching to Motions and
  /// back drops every session-local pin/clear/repeat toggle while the runtime
  /// still holds the override, so the panel shows "0 pinned" and offers no way
  /// to release it. Retaining the State keeps the UI aligned with the runtime.
  @override
  bool get wantKeepAlive => true;

  /// Slider positions moved in this session (`index -> 0.0..=1.0`).
  final Map<int, double> _localValues = {};

  /// Pins released in this session, so the row stops looking pinned even
  /// though the snapshot still carries the old override.
  final Set<int> _localClears = {};

  /// Repeat modes chosen in this session (`index -> override`). An absent index
  /// follows the model-wide override and then the authored flag.
  final Map<int, _RepeatChoice> _localRepeats = {};

  @override
  void didUpdateWidget(ParameterPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.parameters, widget.parameters)) {
      // A fresh snapshot is authoritative: drop everything applied locally.
      _localValues.clear();
      _localClears.clear();
      _localRepeats.clear();
    }
  }

  @override
  void dispose() {
    _filter.dispose();
    super.dispose();
  }

  /// Whether this row currently holds a manual pin.
  bool _isPinned(ParameterSnapshot parameter) {
    if (_localClears.contains(parameter.index)) return false;
    return _localValues.containsKey(parameter.index) ||
        parameterIsPinned(parameter);
  }

  /// Repeat mode the row currently shows.
  _RepeatChoice _repeatChoiceFor(ParameterSnapshot parameter) {
    return _localRepeats[parameter.index] ??
        (_effectiveRepeat(parameter)
            ? _RepeatChoice.wrap
            : _RepeatChoice.clamp);
  }

  /// Name shown in the row's repeat menu and tooltip.
  String _repeatChoiceLabel(_RepeatChoice choice) => switch (choice) {
    _RepeatChoice.model => 'Inherit',
    _RepeatChoice.wrap => 'Wrap',
    _RepeatChoice.clamp => 'Clamp',
  };

  /// Effective repeat flag: a per-parameter override wins over the model-wide
  /// one, which wins over the flag the model authored.
  bool _effectiveRepeat(ParameterSnapshot parameter) {
    return switch (_localRepeats[parameter.index]) {
      _RepeatChoice.wrap => true,
      _RepeatChoice.clamp => false,
      _RepeatChoice.model ||
      null => widget.modelRepeatOverride ?? parameter.repeat,
    };
  }

  /// Slider position: the value the user dragged to, else the pending pin,
  /// else what the runtime evaluated on the snapshot frame.
  double _sliderValue(ParameterSnapshot parameter) {
    final local = _localValues[parameter.index];
    if (local != null) return local;
    if (_localClears.contains(parameter.index)) {
      return parameterNormalizedValue(parameter, parameter.value);
    }
    final override = parameter.overrideValue;
    return parameterNormalizedValue(parameter, override ?? parameter.value);
  }

  /// Native value shown in the row readout, matching [_sliderValue].
  double _displayValue(ParameterSnapshot parameter) {
    final local = _localValues[parameter.index];
    if (local != null) return parameterValueAt(parameter, local);
    if (_localClears.contains(parameter.index)) return parameter.value;
    return parameter.overrideValue ?? parameter.value;
  }

  void _handleSlider(ParameterSnapshot parameter, double normalized) {
    setState(() {
      _localValues[parameter.index] = normalized;
      _localClears.remove(parameter.index);
    });
    widget.onOverrideChanged?.call(parameter, normalized);
  }

  void _handleClear(ParameterSnapshot parameter) {
    setState(() {
      _localValues.remove(parameter.index);
      _localClears.add(parameter.index);
    });
    widget.onOverrideCleared?.call(parameter);
  }

  Future<void> _handleRepeatChoice(
    ParameterSnapshot parameter,
    _RepeatChoice choice,
  ) async {
    if (widget.busy) return;
    final previous = _localRepeats[parameter.index];
    setState(() {
      _localRepeats[parameter.index] = choice;
    });
    final repeat = switch (choice) {
      _RepeatChoice.model => null,
      _RepeatChoice.wrap => true,
      _RepeatChoice.clamp => false,
    };
    final accepted =
        await widget.onRepeatChanged?.call(parameter, repeat) ?? true;
    if (!accepted && mounted) {
      setState(() {
        if (previous == null) {
          _localRepeats.remove(parameter.index);
        } else {
          _localRepeats[parameter.index] = previous;
        }
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final theme = Theme.of(context);
    final query = _filter.text.trim().toLowerCase();
    final visible = query.isEmpty
        ? widget.parameters
        : widget.parameters
              .where((parameter) => parameter.id.toLowerCase().contains(query))
              .toList(growable: false);

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _header(theme),
        const Divider(height: 1),
        Expanded(
          child:
              widget.loading &&
                  widget.parameters.isEmpty &&
                  widget.error == null
              ? const Center(child: CircularProgressIndicator())
              : widget.error != null && widget.parameters.isEmpty
              ? _errorState(theme)
              : visible.isEmpty
              ? _emptyState(theme, query)
              : ListView.builder(
                  padding: const EdgeInsets.only(bottom: 12),
                  itemCount: visible.length,
                  itemBuilder: (context, index) => _row(theme, visible[index]),
                ),
        ),
      ],
    );
  }

  Widget _header(ThemeData theme) {
    final pinned = widget.parameters.where(_isPinned).length;
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 0, 8, 8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Text('Parameters', style: theme.textTheme.titleMedium),
              const SizedBox(width: 8),
              // Flexible so a large model (100+ pinned parameters) or a wide
              // text scale truncates the count instead of overflowing the
              // row; the reset action keeps its intrinsic width.
              Expanded(
                child: Text(
                  widget.parameters.isEmpty
                      ? ''
                      : '$pinned pinned / ${widget.parameters.length}',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.bodySmall,
                ),
              ),
              TextButton(
                onPressed: widget.busy ? null : widget.onResetAll,
                style: TextButton.styleFrom(
                  visualDensity: VisualDensity.compact,
                ),
                child: const Text('Reset all'),
              ),
            ],
          ),
          // Wrap, not Row: three chips plus the label overflow a narrow phone
          // at large text scales.
          Wrap(
            spacing: 6,
            runSpacing: 4,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Text('Repeat', style: theme.textTheme.labelMedium),
              _repeatChip('Model', null),
              _repeatChip('Wrap', true),
              _repeatChip('Clamp', false),
            ],
          ),
          const SizedBox(height: 8),
          Padding(
            padding: const EdgeInsets.only(right: 8),
            child: TextField(
              controller: _filter,
              onChanged: (_) => setState(() {}),
              textInputAction: TextInputAction.search,
              decoration: const InputDecoration(
                isDense: true,
                hintText: 'Filter parameters',
                prefixIcon: Icon(Icons.search, size: 18),
                border: OutlineInputBorder(),
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _repeatChip(String label, bool? value) {
    return ChoiceChip(
      label: Text(label),
      selected: widget.modelRepeatOverride == value,
      showCheckmark: false,
      visualDensity: VisualDensity.compact,
      onSelected: widget.busy
          ? null
          : (_) => widget.onModelRepeatChanged?.call(value),
    );
  }

  Widget _emptyState(ThemeData theme, String query) {
    final message = widget.parameters.isEmpty
        ? 'Load a model to inspect and pin its parameters.'
        : 'No parameter matches "$query".';
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(24),
        child: Text(
          message,
          textAlign: TextAlign.center,
          style: theme.textTheme.bodyMedium,
        ),
      ),
    );
  }

  Widget _errorState(ThemeData theme) {
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(24),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(Icons.error_outline, color: theme.colorScheme.error, size: 28),
            const SizedBox(height: 8),
            Text(
              'Could not read parameters',
              textAlign: TextAlign.center,
              style: theme.textTheme.titleSmall,
            ),
            const SizedBox(height: 4),
            Text(
              widget.error!,
              textAlign: TextAlign.center,
              style: theme.textTheme.bodySmall,
            ),
            const SizedBox(height: 12),
            FilledButton.tonal(
              onPressed: widget.onRetry,
              child: const Text('Retry'),
            ),
          ],
        ),
      ),
    );
  }

  Widget _row(ThemeData theme, ParameterSnapshot parameter) {
    final adjustable = parameterIsAdjustable(parameter);
    final pinned = _isPinned(parameter);
    final repeat = _effectiveRepeat(parameter);
    return Container(
      color: pinned
          ? theme.colorScheme.primary.withValues(alpha: 0.06)
          : Colors.transparent,
      padding: const EdgeInsets.fromLTRB(16, 6, 8, 0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  parameter.id,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.bodySmall,
                ),
              ),
              const SizedBox(width: 8),
              Tooltip(
                message:
                    'Default ${formatParameterValue(parameter.defaultValue, minimum: parameter.minimum, maximum: parameter.maximum)}'
                    ' · range ${formatParameterValue(parameter.minimum, minimum: parameter.minimum, maximum: parameter.maximum)}'
                    '..${formatParameterValue(parameter.maximum, minimum: parameter.minimum, maximum: parameter.maximum)}',
                child: Text(
                  formatParameterValue(
                    _displayValue(parameter),
                    minimum: parameter.minimum,
                    maximum: parameter.maximum,
                  ),
                  style: theme.textTheme.bodySmall?.copyWith(
                    fontFeatures: const [FontFeature.tabularFigures()],
                    fontWeight: pinned ? FontWeight.w600 : FontWeight.w400,
                  ),
                ),
              ),
              SizedBox(
                width: 32,
                height: 32,
                child: IconButton(
                  padding: EdgeInsets.zero,
                  iconSize: 16,
                  tooltip: pinned ? 'Release pin' : 'Not pinned',
                  icon: Icon(
                    pinned ? Icons.push_pin : Icons.push_pin_outlined,
                    color: pinned ? theme.colorScheme.primary : null,
                  ),
                  onPressed: pinned && !widget.busy
                      ? () => _handleClear(parameter)
                      : null,
                ),
              ),
              SizedBox(
                width: 32,
                height: 32,
                child: PopupMenuButton<_RepeatChoice>(
                  enabled: !widget.busy,
                  padding: EdgeInsets.zero,
                  iconSize: 16,
                  tooltip:
                      'Repeat: ${_repeatChoiceLabel(_repeatChoiceFor(parameter))}',
                  icon: Icon(
                    Icons.repeat,
                    color: repeat
                        ? theme.colorScheme.primary
                        : theme.disabledColor,
                  ),
                  onSelected: (choice) =>
                      _handleRepeatChoice(parameter, choice),
                  itemBuilder: (context) => [
                    for (final choice in _RepeatChoice.values)
                      CheckedPopupMenuItem(
                        key: ValueKey('repeat-menu-${choice.name}'),
                        value: choice,
                        checked: _repeatChoiceFor(parameter) == choice,
                        child: Text(_repeatChoiceLabel(choice)),
                      ),
                  ],
                ),
              ),
            ],
          ),
          SliderTheme(
            data: SliderTheme.of(context).copyWith(
              trackHeight: 2,
              thumbShape: const RoundSliderThumbShape(enabledThumbRadius: 7),
              overlayShape: const RoundSliderOverlayShape(overlayRadius: 14),
            ),
            child: Slider(
              value: _sliderValue(parameter),
              activeColor: pinned ? theme.colorScheme.primary : null,
              onChanged: adjustable && !widget.busy
                  ? (value) => _handleSlider(parameter, value)
                  : null,
            ),
          ),
        ],
      ),
    );
  }
}
