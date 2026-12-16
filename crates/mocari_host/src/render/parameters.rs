//! Parameter inspection and manual overrides for the Viewer's parameter panel.
//!
//! Mocari evaluates parameters every frame in the Cubism order:
//! `reset_parameters` → queued motions → blink/breath/look-at → parameter
//! overrides → physics → pose → mesh rebuild (`ModelAnimator::update`). That
//! makes `apply_parameter_overrides` exactly the hook a manual control needs:
//! an override stored on the runtime survives the per-frame reset to model
//! defaults, wins over the procedural controllers, and still feeds physics as
//! input, so a pinned parameter does not freeze the rest of the model.
//!
//! The panel talks in normalized `0.0..=1.0` slider positions and Mocari maps
//! them to the model's native range, so models with different ranges
//! (degrees for `ParamAngleX`, unit offsets for `ParamEyeBallX`, …) need no
//! per-model UI logic. Reads come back in native units for display.

use mocari::ModelRuntime;

/// One model parameter as the parameter panel sees it.
///
/// `value` is what the runtime evaluated on the last frame (after motions,
/// controllers, overrides, and physics), `override_value` is the manual pin
/// the panel set, if any. Both are in the model's native range.
#[derive(Debug, Clone, PartialEq)]
pub struct ParameterSnapshot {
    /// Model-order index. Stable for the lifetime of the loaded model.
    pub index: u32,
    /// Cubism parameter id, such as `ParamAngleX`.
    pub id: String,
    pub minimum: f32,
    pub maximum: f32,
    pub default_value: f32,
    pub value: f32,
    /// `Some` when the panel pinned this parameter; the runtime applies it
    /// every frame until [`ModelRuntime::clear_parameter_overrides`].
    pub override_value: Option<f32>,
    /// Effective repeat flag: out-of-range values wrap around
    /// `[minimum, maximum]` instead of clamping. A model can override it
    /// model-wide (see [`Live2dRenderer::set_model_repeat_override`]).
    pub repeat: bool,
}

/// Snapshot of every parameter in model order.
///
/// Parameters whose metadata cannot be resolved are skipped rather than
/// guessed at; Mocari only omits entries for a malformed model, and the panel
/// must never show a slider the runtime cannot honor.
pub fn snapshot(runtime: &ModelRuntime) -> Vec<ParameterSnapshot> {
    (0..runtime.parameter_ids().len())
        .filter_map(|index| {
            let info = runtime.parameter_info_by_index(index)?;
            Some(ParameterSnapshot {
                index: index as u32,
                id: info.id().to_owned(),
                minimum: info.minimum(),
                maximum: info.maximum(),
                default_value: info.default(),
                value: info.value(),
                override_value: runtime.parameter_override_value_by_index(index),
                repeat: runtime.parameter_repeats_by_index(index).unwrap_or(false),
            })
        })
        .collect()
}
