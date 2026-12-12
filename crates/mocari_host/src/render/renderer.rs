//! Live2D production renderer extracted from the render PoC.
//!
//! `Live2dRenderer` owns the wgpu device, the Mocari wgpu renderer, an optional
//! surface, and an optional `Stage` (loaded model).  Gesture state is kept
//! separately so pan / zoom / reset work regardless of whether a model is
//! loaded.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use mocari::{
    assets::load_model_runtime,
    core::Matrix44,
    motion::load_motion,
    render::wgpu::{WgpuLive2dRenderer, WgpuModelRenderer, WgpuTexture},
    ModelAnimator, MotionPlayer, MotionPriority,
};

use crate::error::{HostError, LoadErrorKind, RenderErrorKind};
use crate::render::device::{RenderContext, DEFAULT_FORMAT};
use crate::render::expression_import::ImportedExpression;
use crate::render::expressions::{
    load_expressions, merge_imported_expressions, ExpressionSource, LoadedExpression,
};
use crate::render::fit::{fit_model_matrix, fit_model_scales, model_bounds};
use crate::render::gesture::GestureSlot;
use crate::render::look_at::LookAtSlot;
use crate::render::motion_import::{load_group_motions, normalize_group_name, ImportedMotionGroup};
use crate::render::parameters::{self, ParameterSnapshot};
use crate::render::shared_offscreen::SharedOffscreenTexture;

/// Upper bound on the per-frame `dt` passed to `update_frame`.
///
/// Guards against pause/resume jumps (Android backgrounding, debugger
/// break) where `Instant::now().duration_since(last_frame_time)` could
/// be many seconds and break physics integration / motion blending.
/// `0.1s` is ≈6× the 60Hz target frame interval — large enough to
/// recover smoothly after a real stall, small enough to keep physics
/// stable.
const MAX_FRAME_DT: f32 = 0.1;

pub struct Live2dRenderer {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    /// Retained for Android surface creation (`attach_surface`).
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) instance: wgpu::Instance,
    /// Retained for `Surface::get_capabilities` in `attach_surface`.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) adapter: wgpu::Adapter,
    pub(crate) surface: Option<wgpu::Surface<'static>>,
    pub(crate) surface_config: Option<wgpu::SurfaceConfiguration>,
    pub(crate) renderer: WgpuLive2dRenderer,
    pub(crate) stage: Option<Stage>,
    /// Gesture state + cached fit scalars, shared via `Arc<Mutex<...>>`
    /// with the FRB control surface (`RendererHandle`). The frame loop
    /// only locks this briefly inside `update_composite_transform`; the
    /// handle locks it for `pan_delta`/`zoom`/`reset`. This decouples
    /// gesture updates from the full `render_to_texture` mutex hold that
    /// caused drag input to stall behind every render frame.
    pub(crate) gesture: Arc<Mutex<GestureSlot>>,
    /// Latest pointer-driven gaze target, shared with the FRB control
    /// surface through the same `Arc<Mutex<..>>`. Pointer samples arrive at
    /// the hover rate, so they must not queue behind the 60Hz renderer
    /// mutex; `update_frame` copies the target out once per frame. See
    /// `render::look_at`.
    pub(crate) look_at: Arc<Mutex<LookAtSlot>>,
    pub(crate) offscreen_texture: Option<SharedOffscreenTexture>,
    /// Explicit offscreen size used by `render_to_texture` when there
    /// is no surface (headless). When `Some`, it takes precedence over
    /// `surface_config`; when `None`, `render_to_texture` falls back to
    /// `surface_config` and finally to `(512, 512)`. Updated by
    /// `resize`/`set_window_size` so callers driving the offscreen path
    /// can control the shared texture dimensions.
    pub(crate) offscreen_size: Option<(u32, u32)>,
    pub(crate) last_frame_time: Option<Instant>,
    /// Background clear color for the model render pass.
    pub(crate) clear_color: wgpu::Color,
    /// Throttle counter for the per-frame `update_meshes` failure warn
    /// in `update_frame` — an abnormal state would otherwise spam the
    /// log at 60Hz.
    update_mesh_warn_count: u32,
    /// Throttle counter for failed model-renderer resizes. A failed resize is
    /// retried on the next frame, so without the counter a persistent failure
    /// would log at 60Hz.
    model_resize_warn_count: u32,
}

pub struct Stage {
    pub runtime: mocari::ModelRuntime,
    pub textures: Vec<WgpuTexture>,
    /// Mocari's model renderer: owns mesh buffers, clipping masks, and the
    /// offscreen compositor, and draws the whole model into a target view.
    pub model: WgpuModelRenderer,
    /// Target size the model renderer was last sized for. `sync_model_size`
    /// re-sizes it when the shared texture or surface size changes.
    pub model_size: (u32, u32),
    /// `fit * gesture`, composed analytically on the CPU and uploaded by the
    /// model renderer each frame.
    pub fit_matrix: Matrix44,
    /// Mocari's animation pipeline: motion manager, procedural controllers,
    /// expression manager, and the ordered runtime update.
    pub animator: ModelAnimator,
    /// Native group index the idle animation resumes from after a triggered
    /// motion ends. `None` when the model ships no motions.
    pub idle_group_index: Option<usize>,
    /// Expressions declared by the model's `model3.json` and loaded once at
    /// model load, followed by the entries of the app-private expression
    /// library. Playing one clones its parsed data into the animator's
    /// expression manager, which owns the fade and blend state.
    pub expressions: Vec<LoadedExpression>,
    /// Name of the expression most recently started through
    /// [`Live2dRenderer::play_expression`]. Used to decide whether a library
    /// refresh removed the playing expression.
    pub active_expression: Option<String>,
    pub motion_groups: Vec<MotionGroupCache>,
    pub motion_group_index: usize,
    pub fit_scale_x: f32,
    pub fit_scale_y: f32,
    pub fit_tx: f32,
    pub fit_ty: f32,
    pub fit_center: Option<(f32, f32)>,
    /// Rest-pose model bounds `(width, height, center_x, center_y)`,
    /// cached at load time. `recompute_fit` derives the resize fit from
    /// this instead of re-scanning (and cloning) the current — possibly
    /// deformed — meshes, which makes the fit deterministic across
    /// resizes and removes a full mesh copy from the resize path.
    pub rest_bounds: Option<(f32, f32, f32, f32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionGroupSource {
    /// Declared by the model's own `model3.json`.
    Model,
    /// Supplied by the app-private motion library.
    Imported,
}

pub struct MotionGroupCache {
    pub name: String,
    pub motions: Vec<mocari::json::Motion3>,
    pub file_index: usize,
    pub source: MotionGroupSource,
}

pub struct ModelInfo {
    pub version: u32,
    pub motion_groups: Vec<String>,
    /// Expression names declared by the model's `model3.json` and the
    /// app-private expression library, in load order.
    pub expressions: Vec<String>,
    /// Subset of `expressions` supplied by the app-private expression library.
    pub imported_expressions: Vec<String>,
    /// Subset of `motion_groups` that came from the app-private motion
    /// library. The Viewer uses this to decorate imported rows and offer
    /// rename/delete actions.
    pub imported_motion_groups: Vec<String>,
}

/// Result of replacing the imported motion groups on a loaded model.
pub struct MotionGroupsSnapshot {
    pub motion_groups: Vec<String>,
    pub imported_motion_groups: Vec<String>,
    pub warnings: Vec<String>,
}

/// Result of replacing the imported expressions on a loaded model.
pub struct ExpressionSnapshot {
    pub expressions: Vec<String>,
    pub imported_expressions: Vec<String>,
    /// Name still playing after the refresh, if any. `None` when the refresh
    /// removed the expression that was playing.
    pub active_expression: Option<String>,
    pub warnings: Vec<String>,
}

impl Live2dRenderer {
    /// Create a headless renderer (no surface).  Suitable for off-screen
    /// rendering or for contexts where the surface will be attached later.
    pub async fn new_headless() -> Result<Self, HostError> {
        let ctx = RenderContext::new_headless().await?;
        let renderer = WgpuLive2dRenderer::new(&ctx.device, DEFAULT_FORMAT);
        Ok(Self {
            device: ctx.device,
            queue: ctx.queue,
            instance: ctx.instance,
            adapter: ctx.adapter,
            surface: None,
            surface_config: None,
            renderer,
            stage: None,
            gesture: Arc::new(Mutex::new(GestureSlot::new())),
            look_at: Arc::new(Mutex::new(LookAtSlot::new())),
            offscreen_texture: None,
            offscreen_size: None,
            last_frame_time: None,
            clear_color: wgpu::Color {
                r: 0.35,
                g: 0.40,
                b: 0.50,
                a: 1.0,
            },
            update_mesh_warn_count: 0,
            model_resize_warn_count: 0,
        })
    }

    /// Load a Cubism `*.model3.json` and build the GPU resources for it.
    ///
    /// The fit matrix uses the same three-level size fallback as
    /// `render_to_texture` (offscreen size → surface config → 512×512),
    /// so a headless renderer sized via `set_offscreen_size` gets a
    /// correct fit on first load instead of a degenerate 1×1.
    pub fn load_model(&mut self, path: &Path) -> Result<ModelInfo, HostError> {
        self.load_model_with_imports(path, &[], &[])
    }

    /// Load a model and merge the supplied app-private motion groups with the
    /// model's own `model3.json` groups. Import failures are non-fatal: the
    /// model still loads and the failing entries are logged.
    pub fn load_model_with_motions(
        &mut self,
        path: &Path,
        imported_motions: &[ImportedMotionGroup],
    ) -> Result<ModelInfo, HostError> {
        self.load_model_with_imports(path, imported_motions, &[])
    }

    /// Load a model and merge both app-private libraries with what the model
    /// declares. Imported expressions can never shadow a native expression
    /// name; imported motions cannot shadow a native motion group.
    pub fn load_model_with_imports(
        &mut self,
        path: &Path,
        imported_motions: &[ImportedMotionGroup],
        imported_expressions: &[ImportedExpression],
    ) -> Result<ModelInfo, HostError> {
        log::info!("[live2d] renderer.load_model: path={}", path.display());
        let (win_w, win_h) = self
            .offscreen_size
            .or_else(|| self.surface_config.as_ref().map(|c| (c.width, c.height)))
            .unwrap_or((512, 512));

        // Guard mocari's parallel texture decode: a corrupt PNG claiming
        // huge IHDR dimensions (or too many 8K textures) would abort the
        // process on allocation failure — catch_unwind cannot intercept
        // that. Validate existence + dimensions before decoding.
        crate::render::preflight::validate_model3_textures(path)?;

        let loaded = load_model_runtime(path).map_err(|e| {
            log::error!("[live2d] load_model_runtime failed: {e}");
            HostError::Load(LoadErrorKind::InvalidManifest(format!(
                "load_model_runtime: {e}"
            )))
        })?;
        log::info!("[live2d] model loaded, creating textures...");
        let rt = loaded.runtime().clone();
        let model_dir = loaded.model_dir().map(|p| p.to_path_buf());

        let textures: Vec<_> = loaded
            .textures()
            .iter()
            .map(|d| {
                log::debug!("[live2d] creating texture {}x{}", d.width(), d.height());
                self.renderer.create_rgba8_texture(
                    &self.device,
                    &self.queue,
                    d.width(),
                    d.height(),
                    d.rgba(),
                )
            })
            .collect::<Result<_, _>>()
            .map_err(|e| {
                log::error!("[live2d] texture creation failed: {e}");
                HostError::Render(RenderErrorKind::Wgpu(format!("texture: {e}")))
            })?;

        log::info!("[live2d] creating model renderer (meshes, masks, offscreens)...");
        // The offscreen path always renders into a `DEFAULT_FORMAT` shared
        // texture; a surface (Android) renders with the configured swapchain
        // format. They match unless the adapter rejected `DEFAULT_FORMAT`.
        let target_format = self
            .surface_config
            .as_ref()
            .map(|config| config.format)
            .unwrap_or(DEFAULT_FORMAT);
        let model = WgpuModelRenderer::new(&self.device, &rt, target_format, win_w, win_h)
            .map_err(|e| {
                log::error!("[live2d] model renderer creation failed: {e}");
                HostError::Render(RenderErrorKind::Wgpu(format!("model renderer: {e}")))
            })?;

        log::info!("[live2d] computing fit matrix...");
        let fit = fit_model_matrix(rt.meshes(), win_w, win_h);
        let rest_bounds = model_bounds(rt.meshes());
        let fit_center = rest_bounds.map(|(_, _, cx, cy)| (cx, cy));

        let base = model_dir
            .as_deref()
            .unwrap_or_else(|| std::path::Path::new("."));
        let mut motion_groups = Vec::new();
        for (name, motions) in rt.model().motions().iter() {
            let mut files = Vec::new();
            for f in motions {
                let mp = base.join(f.file());
                if let Ok(md) = load_motion(&mp) {
                    files.push(md);
                }
            }
            if !files.is_empty() {
                motion_groups.push(MotionGroupCache {
                    name: name.clone(),
                    motions: files,
                    file_index: 0,
                    source: MotionGroupSource::Model,
                });
            }
        }

        // Default playback only considers model-native groups: imported
        // motions should never silently steal the initial idle animation.
        let native_group_count = motion_groups.len();
        let mut import_warnings = Vec::new();
        append_imported_motion_groups(&mut motion_groups, imported_motions, &mut import_warnings);
        for warning in &import_warnings {
            log::warn!("[live2d] load_model: {warning}");
        }

        // Expressions come from the model's own `model3.json`, then from the
        // app-private expression library. Broken entries on either side are
        // skipped with a warning, so one bad file cannot fail an otherwise
        // loadable model (same policy as the motion groups).
        let loaded_expressions = load_expressions(rt.model(), base);
        for warning in &loaded_expressions.warnings {
            log::warn!("[live2d] load_model: {warning}");
        }
        let mut expression_warnings = Vec::new();
        let expressions = merge_imported_expressions(
            loaded_expressions.expressions,
            imported_expressions,
            &mut expression_warnings,
        );
        for warning in &expression_warnings {
            log::warn!("[live2d] load_model: {warning}");
        }
        let expression_names = expressions
            .iter()
            .map(|expression| expression.name().to_string())
            .collect();
        let imported_expression_names = expressions
            .iter()
            .filter(|expression| expression.source() == ExpressionSource::Imported)
            .map(|expression| expression.name().to_string())
            .collect();

        let motion_group_index = motion_groups[..native_group_count]
            .iter()
            .position(|g| g.name == "idle")
            .unwrap_or(0);
        let idle_group_index = (native_group_count > 0).then_some(motion_group_index);
        // The procedural controllers match Mocari's own example and the Cubism
        // viewer: blink and breath are always on, look-at stays centred until
        // the host feeds it a pointer target. Each controller is a no-op when
        // the model has no matching parameter group.
        let mut animator = ModelAnimator {
            eye_blink: Some(mocari::EyeBlink::default()),
            breath: Some(mocari::Breath::default()),
            look_at: Some(mocari::LookAt::default()),
            ..Default::default()
        };
        if let Some(index) = idle_group_index {
            if let Some(motion) = motion_groups.get(index).and_then(|g| g.motions.first()) {
                animator
                    .motions
                    .play(MotionPlayer::new(motion.clone()), MotionPriority::Idle);
            }
        }

        let version = rt.model().version();
        let motion_group_names = motion_groups.iter().map(|g| g.name.clone()).collect();
        let imported_group_names = motion_groups
            .iter()
            .filter(|g| g.source == MotionGroupSource::Imported)
            .map(|g| g.name.clone())
            .collect();

        self.stage = Some(Stage {
            runtime: rt,
            textures,
            model,
            model_size: (win_w, win_h),
            fit_matrix: fit,
            animator,
            idle_group_index,
            expressions,
            active_expression: None,
            motion_groups,
            motion_group_index,
            fit_scale_x: fit.scale_x(),
            fit_scale_y: fit.scale_y(),
            fit_tx: fit.as_slice()[12],
            fit_ty: fit.as_slice()[13],
            fit_center,
            rest_bounds,
        });

        // Refresh the shared gesture slot's fit scalars so pan/zoom issued
        // through the FRB handle (which does NOT lock this renderer) see
        // the new model's fit. The lock is held only for the field writes.
        if let Some(ref stage) = self.stage {
            if let Ok(mut g) = self.gesture.lock() {
                g.update_fit(stage.fit_scale_x, stage.fit_scale_y, stage.fit_center);
            }
        }
        // A new model starts with a centred gaze: the previous model's target
        // says nothing about this one, and no pointer sample is guaranteed
        // until the next hover.
        if let Ok(mut target) = self.look_at.lock() {
            target.reset();
        }

        Ok(ModelInfo {
            version,
            motion_groups: motion_group_names,
            expressions: expression_names,
            imported_expressions: imported_expression_names,
            imported_motion_groups: imported_group_names,
        })
    }

    /// Replace the imported groups on the currently loaded model without
    /// rebuilding textures/meshes/clipping resources. Used after an import,
    /// rename, or delete. Model-native groups are never touched.
    pub fn replace_imported_motions(
        &mut self,
        imported_motions: &[ImportedMotionGroup],
    ) -> MotionGroupsSnapshot {
        let Some(stage) = self.stage.as_mut() else {
            return MotionGroupsSnapshot {
                motion_groups: Vec::new(),
                imported_motion_groups: Vec::new(),
                warnings: vec!["no model loaded".to_string()],
            };
        };

        let active_name = stage
            .motion_groups
            .get(stage.motion_group_index)
            .map(|g| g.name.clone());
        stage
            .motion_groups
            .retain(|g| g.source == MotionGroupSource::Model);

        let mut warnings = Vec::new();
        append_imported_motion_groups(&mut stage.motion_groups, imported_motions, &mut warnings);
        for warning in &warnings {
            log::warn!("[live2d] replace_imported_motions: {warning}");
        }

        let active_index = active_name
            .as_deref()
            .and_then(|name| stage.motion_groups.iter().position(|g| g.name == name));
        match active_index {
            Some(index) => stage.motion_group_index = index,
            None => {
                // The active imported group disappeared (or no group was
                // active). Fall back to the model's idle group; if the model
                // has no motions at all, stay at index 0 and clear the
                // player rather than leaving a dangling player for a deleted
                // group.
                let fallback = stage
                    .motion_groups
                    .iter()
                    .position(|g| g.name == "idle")
                    .unwrap_or(0);
                stage.motion_group_index = fallback;
                stage.animator.motions.stop_all();
                let motion = stage
                    .motion_groups
                    .get(fallback)
                    .filter(|g| g.source == MotionGroupSource::Model)
                    .and_then(|g| g.motions.first().cloned());
                if let Some(motion) = motion {
                    stage
                        .animator
                        .motions
                        .play(MotionPlayer::new(motion), MotionPriority::Idle);
                }
            }
        }

        MotionGroupsSnapshot {
            motion_groups: stage.motion_groups.iter().map(|g| g.name.clone()).collect(),
            imported_motion_groups: stage
                .motion_groups
                .iter()
                .filter(|g| g.source == MotionGroupSource::Imported)
                .map(|g| g.name.clone())
                .collect(),
            warnings,
        }
    }

    /// Return the names of every loaded motion group.
    pub fn get_motion_groups(&self) -> Vec<String> {
        self.stage
            .as_ref()
            .map(|s| s.motion_groups.iter().map(|g| g.name.clone()).collect())
            .unwrap_or_default()
    }

    /// Replace the imported expressions on the loaded model without rebuilding
    /// textures, meshes, or clipping resources. Native expressions are never
    /// touched.
    ///
    /// If the playing expression came from the library and the refresh removed
    /// it (a delete, or a rename that changed its name), playback is stopped so
    /// the runtime cannot keep applying an expression the UI no longer offers.
    pub fn replace_imported_expressions(
        &mut self,
        imported_expressions: &[ImportedExpression],
    ) -> ExpressionSnapshot {
        let Some(stage) = self.stage.as_mut() else {
            return ExpressionSnapshot {
                expressions: Vec::new(),
                imported_expressions: Vec::new(),
                active_expression: None,
                warnings: vec!["no model loaded".to_string()],
            };
        };

        let native: Vec<LoadedExpression> = stage
            .expressions
            .iter()
            .filter(|expression| expression.source() == ExpressionSource::Model)
            .cloned()
            .collect();
        let mut warnings = Vec::new();
        stage.expressions = merge_imported_expressions(native, imported_expressions, &mut warnings);
        for warning in &warnings {
            log::warn!("[live2d] replace_imported_expressions: {warning}");
        }

        if let Some(active) = stage.active_expression.clone() {
            let still_present = stage
                .expressions
                .iter()
                .any(|expression| expression.name() == active);
            if !still_present {
                stage.animator.expressions.stop_all();
                stage.active_expression = None;
            }
        }

        ExpressionSnapshot {
            expressions: stage
                .expressions
                .iter()
                .map(|expression| expression.name().to_string())
                .collect(),
            imported_expressions: stage
                .expressions
                .iter()
                .filter(|expression| expression.source() == ExpressionSource::Imported)
                .map(|expression| expression.name().to_string())
                .collect(),
            active_expression: stage.active_expression.clone(),
            warnings,
        }
    }

    /// Start playing the first motion in the named group, if it exists.
    pub fn trigger_motion(&mut self, group: &str) {
        let Some(stage) = self.stage.as_mut() else {
            return;
        };
        let Some(idx) = stage.motion_groups.iter().position(|g| g.name == group) else {
            return;
        };
        stage.motion_group_index = idx;
        let motion = stage.motion_groups[idx].motions.first().cloned();
        if let Some(motion) = motion {
            stage
                .animator
                .motions
                .play(MotionPlayer::new(motion), MotionPriority::Normal);
        }
    }

    /// Start the named expression.
    ///
    /// Unknown names are ignored with a warning: a caller can hold a stale
    /// selection across a model reload, and that must not fail the request.
    /// The expression manager fades out whatever is active and blends the new
    /// one in over the fade times its file declares.
    pub fn play_expression(&mut self, name: &str) {
        let Some(stage) = self.stage.as_mut() else {
            return;
        };
        let found = stage
            .expressions
            .iter()
            .find(|expression| expression.name() == name)
            .map(|expression| {
                (
                    expression.name().to_string(),
                    expression.expression().clone(),
                )
            });
        let Some((name, expression)) = found else {
            log::warn!("[live2d] play_expression: unknown expression `{name}`");
            return;
        };
        stage.animator.expressions.play(expression);
        stage.active_expression = Some(name);
    }

    /// Fade out every active expression.
    pub fn clear_expressions(&mut self) {
        let Some(stage) = self.stage.as_mut() else {
            return;
        };
        stage.animator.expressions.stop_all();
        stage.active_expression = None;
    }

    /// Cycle to the next motion file / group, exactly like a left-click in the
    /// PoC window.
    pub fn tap(&mut self) {
        let Some(stage) = self.stage.as_mut() else {
            return;
        };
        if stage.motion_groups.is_empty() {
            return;
        }
        let (group_index, file_index) =
            advance_motion_cursor(&mut stage.motion_groups, stage.motion_group_index);
        stage.motion_group_index = group_index;
        let motion = stage.motion_groups[group_index].motions[file_index].clone();
        stage
            .animator
            .motions
            .play(MotionPlayer::new(motion), MotionPriority::Normal);
    }

    // ------------------------------------------------------------------
    // Parameter panel (manual overrides + repeat flags)
    // ------------------------------------------------------------------

    /// Snapshot of the loaded model's parameters, in model order.
    ///
    /// Empty before a model is loaded. Values are read between frames, so
    /// they reflect the last evaluated frame, not a half-updated state.
    pub fn parameters(&self) -> Vec<ParameterSnapshot> {
        match self.stage.as_ref() {
            Some(stage) => parameters::snapshot(&stage.runtime),
            None => Vec::new(),
        }
    }

    /// Pin a parameter to a normalized slider position (`0.0..=1.0`).
    ///
    /// Mocari maps the position onto the model's declared range (and honors
    /// the parameter's repeat flag) before storing the override, so the panel
    /// never has to know the model's units. Returns `false` when no model is
    /// loaded or the index/position is invalid.
    pub fn set_parameter_override(&mut self, index: u32, normalized: f32) -> bool {
        let Some(stage) = self.stage.as_mut() else {
            return false;
        };
        stage
            .runtime
            .set_parameter_override_normalized_by_index(index as usize, normalized)
    }

    /// Release one parameter's pin. The next frame evaluates it normally.
    pub fn clear_parameter_override(&mut self, index: u32) {
        if let Some(stage) = self.stage.as_mut() {
            stage
                .runtime
                .clear_parameter_override_by_index(index as usize);
        }
    }

    /// Release every parameter pin (the panel's "reset all").
    pub fn clear_parameter_overrides(&mut self) {
        if let Some(stage) = self.stage.as_mut() {
            stage.runtime.clear_parameter_overrides();
        }
    }

    /// Override one parameter's repeat flag: `Some(true)` wraps out-of-range
    /// values around its range, `Some(false)` clamps, `None` restores the
    /// model's authored flag.
    pub fn set_parameter_repeat(&mut self, index: u32, repeat: Option<bool>) -> bool {
        let Some(stage) = self.stage.as_mut() else {
            return false;
        };
        // Mocari addresses repeat by id; the panel works in model-order
        // indices so it does not have to guess which ids are present.
        let Some(id) = stage.runtime.parameter_ids().get(index as usize).cloned() else {
            return false;
        };
        stage.runtime.set_parameter_repeat(&id, repeat)
    }

    /// Override the repeat flag for every parameter at once, or restore the
    /// model's authored flags with `None`.
    pub fn set_model_repeat_override(&mut self, repeat: Option<bool>) {
        if let Some(stage) = self.stage.as_mut() {
            stage.runtime.set_model_repeat_override(repeat);
        }
    }

    /// Release every manual parameter setting: pins, per-parameter repeat
    /// overrides, and the model-wide repeat override (the panel's "reset
    /// all").
    ///
    /// Mocari has no bulk "clear repeat overrides" call, so this walks the id
    /// list once. The clone keeps the runtime borrow in a single mutable
    /// scope; the panel only calls this on an explicit reset, never per frame.
    pub fn clear_parameter_settings(&mut self) {
        let Some(stage) = self.stage.as_mut() else {
            return;
        };
        stage.runtime.clear_parameter_overrides();
        stage.runtime.set_model_repeat_override(None);
        let ids = stage.runtime.parameter_ids().to_vec();
        for id in &ids {
            stage.runtime.set_parameter_repeat(id, None);
        }
    }

    // ------------------------------------------------------------------
    // Internal helpers used by a future render loop
    // ------------------------------------------------------------------

    /// Recompute the fit matrix from the rest-pose bounds. Call this after a
    /// surface resize or when attaching a new surface.
    ///
    /// Uses the bounds cached at load time instead of scanning the current
    /// (possibly deformed) meshes, so the fit is deterministic for a given
    /// surface size regardless of the animation pose at resize time. The model
    /// renderer uploads `fit_matrix` when it draws.
    pub(crate) fn recompute_fit(&mut self, width: u32, height: u32) {
        self.sync_model_size(width, height);
        let Some(stage) = self.stage.as_mut() else {
            return;
        };
        let m = match stage.rest_bounds {
            Some((bw, bh, cx, cy)) => {
                let (sx, sy) = fit_model_scales(bw, bh, width, height);
                let mut m = Matrix44::identity();
                m.scale(sx, sy);
                m.translate(-cx * sx, -cy * sy);
                m
            }
            // Degenerate model bounds: same identity fallback as
            // `fit_model_matrix` on collapsed geometry.
            None => Matrix44::identity(),
        };
        stage.fit_center = stage.rest_bounds.map(|(_, _, cx, cy)| (cx, cy));
        stage.fit_scale_x = m.scale_x();
        stage.fit_scale_y = m.scale_y();
        stage.fit_tx = m.as_slice()[12];
        stage.fit_ty = m.as_slice()[13];
        stage.fit_matrix = m;
        // Keep the shared gesture slot in sync with the new fit so
        // pan/zoom from the FRB handle use the post-resize scalars.
        if let Ok(mut g) = self.gesture.lock() {
            g.update_fit(stage.fit_scale_x, stage.fit_scale_y, stage.fit_center);
        }
    }

    /// Compose `M_fit * gesture` analytically into `Stage::fit_matrix`, which the
    /// model renderer uploads when it draws. Call this each frame before
    /// drawing.
    pub(crate) fn update_composite_transform(&mut self) {
        let Some(stage) = self.stage.as_mut() else {
            return;
        };
        // Snapshot the gesture scalars under the short-lived gesture lock.
        // The lock is uncontended in practice (the FRB handle only holds it
        // for the duration of a pan/zoom math call), so this no longer
        // blocks input behind the full render_to_texture mutex.
        let (g_scale_x, g_scale_y, g_translate_x, g_translate_y) = match self.gesture.lock() {
            Ok(g) => (
                g.state.scale_x,
                g.state.scale_y,
                g.state.translate_x,
                g.state.translate_y,
            ),
            Err(_) => return,
        };
        let sx = stage.fit_scale_x * g_scale_x;
        let sy = stage.fit_scale_y * g_scale_y;
        let tx = stage.fit_scale_x * g_translate_x + stage.fit_tx;
        let ty = stage.fit_scale_y * g_translate_y + stage.fit_ty;
        let mut m = Matrix44::identity();
        m.scale(sx, sy);
        m.translate(tx, ty);
        stage.fit_matrix = m;
    }

    // ------------------------------------------------------------------
    // Frame update + render helpers
    // ------------------------------------------------------------------

    /// Advance motions, controllers, physics, pose, and the deformable meshes
    /// for one frame. The model renderer writes the GPU buffers when it draws.
    fn update_frame(&mut self, dt: f32) -> Result<(), HostError> {
        // Copy the pointer target out of the shared slot before borrowing the
        // stage. The control surface only holds this lock for a scalar write,
        // so this never waits on a frame; the reverse direction (pointer input
        // waiting on the renderer mutex) is what `render::look_at` avoids.
        let look_at_target = self
            .look_at
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .target();
        let stage = self
            .stage
            .as_mut()
            .ok_or(HostError::Render(RenderErrorKind::NoModel))?;

        // Feed the gaze before the animator runs so this frame uses the
        // freshest pointer sample. Models without the standard angle/eyeball
        // parameter groups have no `LookAt` controller and ignore it.
        if let Some(look_at) = stage.animator.look_at.as_mut() {
            look_at.set_target(look_at_target[0], look_at_target[1]);
        }

        // Mocari's animator owns the ordered update sequence: reset to model
        // defaults, apply queued motions, run the procedural controllers (eye
        // blink, breath, look-at), apply overrides, physics, pose, and finally
        // rebuild the meshes. Do not hand-sequence runtime calls here again.
        let animator_failed = stage.animator.update(&mut stage.runtime, dt).is_none();
        if stage.animator.motions.is_empty() {
            // Resume the idle loop once a triggered motion has finished.
            play_idle_motion(
                &mut stage.animator,
                &stage.motion_groups,
                stage.idle_group_index,
            );
        }
        if animator_failed {
            self.update_mesh_warn_count += 1;
            if self.update_mesh_warn_count == 1 || self.update_mesh_warn_count.is_multiple_of(300) {
                log::warn!(
                    "[live2d] update_frame: model runtime failed to evaluate meshes \
                     ({} occurrences so far)",
                    self.update_mesh_warn_count
                );
            }
        }

        // Compose fit * gesture. The model renderer uploads the vertex
        // buffers, recomputes clipping bounds, and composites offscreens when
        // it draws.
        self.update_composite_transform();

        Ok(())
    }

    /// Draw the model into `target_view`.
    ///
    /// Mocari's `WgpuModelRenderer` owns mesh buffers, clipping masks, and the
    /// offscreen compositor. It draws the mask passes before the model and
    /// composites nested offscreen groups into the target, so the host no
    /// longer drives individual passes. The single copy into the shared
    /// texture stays in `render_to_texture_submit`.
    ///
    /// An associated function rather than a method so callers can hold a
    /// borrow of another `Live2dRenderer` field (the shared texture view)
    /// while the stage is borrowed mutably.
    fn render_stage(
        stage: &mut Stage,
        queue: &wgpu::Queue,
        clear: wgpu::Color,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
    ) -> Result<(), HostError> {
        stage
            .model
            .render(
                queue,
                encoder,
                &stage.runtime,
                &stage.textures,
                &stage.fit_matrix,
                target_view,
                Some(clear),
            )
            .map_err(|e| HostError::Render(RenderErrorKind::Wgpu(format!("model render: {e}"))))
    }

    /// Keeps the model renderer's offscreen layers and pipelines sized for the
    /// current target. Cheap when the size is unchanged.
    fn sync_model_size(&mut self, width: u32, height: u32) {
        let Some(stage) = self.stage.as_mut() else {
            return;
        };
        if stage.model_size == (width, height) {
            return;
        }
        match stage.model.resize(&self.device, width, height) {
            Ok(()) => {
                stage.model_size = (width, height);
                self.model_resize_warn_count = 0;
            }
            // Keep the old size so the next frame retries instead of drawing
            // into targets the renderer was never resized for.
            Err(e) => {
                self.model_resize_warn_count += 1;
                if self.model_resize_warn_count == 1
                    || self.model_resize_warn_count.is_multiple_of(300)
                {
                    log::warn!(
                        "[live2d] model renderer resize to {width}x{height} failed \
                         ({} attempts so far): {e}",
                        self.model_resize_warn_count
                    );
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Public render API
    // ------------------------------------------------------------------

    /// Render the current frame to an off-screen texture.
    ///
    /// The texture is stored in `self.offscreen_texture` (a
    /// `SharedOffscreenTexture`) and can be exported as a
    /// `SharedTextureHandle` for the D3D11 side after this call
    /// returns successfully.
    ///
    /// Blocks until the GPU work (render passes + copy_to_shared) has
    /// retired. One-shot callers and `FrameDriver` use this; the
    /// production frame loop uses [`Self::render_to_texture_submit`]
    /// and performs the equivalent wait outside the renderer mutex
    /// (see the frame-loop red line in AGENTS.md).
    pub fn render_to_texture(&mut self) -> Result<(), HostError> {
        let idx = self.render_to_texture_submit()?;
        // Block until this frame's GPU work completes before returning.
        //
        // The shared D3D12 texture is sampled by Flutter's ANGLE
        // backend at arbitrary times (button hover triggers extra
        // compositor frames). Waiting on this submission ensures the
        // copy_to_shared above has retired before `FrameEvent::Updated`
        // is emitted and Dart calls `markFrameAvailable`, so the shared
        // texture is never observed in a partially-written state.
        //
        // Bounded for the same reason as the frame loop's out-of-lock
        // wait: a lost GPU (driver TDR) must not hang the caller —
        // 2s is ~120 frame budgets. A timeout/error must propagate:
        // returning Ok would let `FrameEvent::Updated` through with the
        // copy possibly not retired (hover-flicker red line).
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(idx),
                timeout: Some(std::time::Duration::from_secs(2)),
            })
            .map_err(|e| {
                HostError::Render(RenderErrorKind::Wgpu(format!("gpu wait failed: {e:?}")))
            })?;
        Ok(())
    }

    /// Render the current frame to the off-screen texture and submit the
    /// GPU work, **without** waiting for it to retire.
    ///
    /// Returns the `SubmissionIndex` of the submitted work. The caller
    /// MUST `device.poll(PollType::Wait { submission_index, .. })` on
    /// that index (Device is Clone, so this can happen after releasing
    /// the renderer mutex) **before** signalling Dart that the frame is
    /// ready — otherwise ANGLE can sample a partially-copied shared
    /// texture (see docs/postmortem/2026-07-21-viewer-hover-flicker.md).
    pub(crate) fn render_to_texture_submit(&mut self) -> Result<wgpu::SubmissionIndex, HostError> {
        let now = Instant::now();
        let dt = self
            .last_frame_time
            .map(|t| now.duration_since(t).as_secs_f32())
            .unwrap_or(0.0)
            .clamp(0.0, MAX_FRAME_DT);
        self.last_frame_time = Some(now);

        self.update_frame(dt)?;

        let (width, height) = self
            .offscreen_size
            .or_else(|| self.surface_config.as_ref().map(|c| (c.width, c.height)))
            .unwrap_or((512, 512));
        self.sync_model_size(width, height);

        // (Re)create the shared D3D12 offscreen texture when its size
        // changes. `SharedOffscreenTexture::new` allocates a D3D12
        // resource with `ALLOW_SHARED` set, exports an NT handle, and
        // wraps the memory as a `wgpu::Texture` for use as a render
        // target. The format is constrained to BGRA8 for cross-device
        // compatibility with the D3D11 TextureHandler.
        let needs_new = self
            .offscreen_texture
            .as_ref()
            .map(|t| t.width() != width || t.height() != height)
            .unwrap_or(true);
        if needs_new {
            let texture = SharedOffscreenTexture::new(&self.device, width, height, DEFAULT_FORMAT)?;
            self.offscreen_texture = Some(texture);
        }

        // We always know `offscreen_texture` exists here because we
        // either returned an error above or installed one.
        let shared = self
            .offscreen_texture
            .as_ref()
            .ok_or(HostError::Render(RenderErrorKind::SurfaceInvalid))?;
        // Render to the private (non-shared) texture. The shared D3D12
        // resource is only touched by the copy below, so ANGLE never
        // samples a partially-rendered frame.
        let view = shared.render_target_view();

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("render_to_texture"),
            });
        let clear = self.clear_color;
        let stage = self
            .stage
            .as_mut()
            .ok_or(HostError::Render(RenderErrorKind::NoModel))?;
        Self::render_stage(stage, &self.queue, clear, &mut encoder, view)?;
        // Single GPU copy: private → shared. This is the only write to
        // the shared D3D12 resource, so ANGLE either sees the previous
        // complete frame or the new one — never a mask-only or
        // partially-drawn frame.
        shared.copy_to_shared(&mut encoder);
        let idx = self.queue.submit(Some(encoder.finish()));

        Ok(idx)
    }

    /// Render the current frame to the configured surface.
    ///
    /// This also presents the frame and handles surface loss/outdated states
    /// by reconfiguring the surface.
    ///
    /// Error semantics:
    ///   * `SurfaceInvalid` — surface is detached (app backgrounded,
    ///     mid-swap) or `get_current_texture` returned `Lost`/`Outdated`/
    ///     `Timeout`/`Occluded`/`Validation`. The frame loop treats this as
    ///     "skip a tick"; the caller is expected to reattach or resize on
    ///     its own schedule. Surface loss reconfigures the surface before
    ///     returning.
    ///   * `NoModel` — surface is configured but no `Stage` is loaded.
    ///     After `install_android_surface` (Android device swap) or a
    ///     successful `detach_surface` followed by a reload race, the
    ///     frame loop worker may tick before Dart's `loadModel` lands.
    ///     Distinguish this from `SurfaceInvalid` so the loop can skip a
    ///     frame without spamming `Failed` events to Dart.
    pub fn render_to_surface(&mut self) -> Result<(), HostError> {
        let surface = self
            .surface
            .as_ref()
            .ok_or(HostError::Render(RenderErrorKind::SurfaceInvalid))?;

        // Pre-acquire guard: if the Stage is gone (Android device-swap or
        // mid-reload), skip before doing any GPU work. Without this guard
        // we hit `update_frame`'s `SurfaceInvalid` return, which the loop
        // already maps to `FrameEvent::Failed` — spamming the Dart side
        // at 60Hz with `Failed` for what is really just "no model yet".
        if self.stage.is_none() {
            return Err(HostError::Render(RenderErrorKind::NoModel));
        }

        let st = surface.get_current_texture();
        let out = match st {
            wgpu::CurrentSurfaceTexture::Success(t) => t,
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                if let Some(ref config) = self.surface_config {
                    let width = config.width;
                    let height = config.height;
                    self.resize(width, height);
                }
                return Err(HostError::Render(RenderErrorKind::SurfaceInvalid));
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => {
                return Err(HostError::Render(RenderErrorKind::SurfaceInvalid));
            }
        };

        let now = Instant::now();
        let dt = self
            .last_frame_time
            .map(|t| now.duration_since(t).as_secs_f32())
            .unwrap_or(0.0)
            .clamp(0.0, MAX_FRAME_DT);
        self.last_frame_time = Some(now);

        self.update_frame(dt)?;
        if let Some((width, height)) = self
            .surface_config
            .as_ref()
            .map(|config| (config.width, config.height))
        {
            self.sync_model_size(width, height);
        }

        let view = out
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("render_to_surface"),
            });
        let clear = self.clear_color;
        let stage = self
            .stage
            .as_mut()
            .ok_or(HostError::Render(RenderErrorKind::NoModel))?;
        Self::render_stage(stage, &self.queue, clear, &mut encoder, &view)?;
        self.queue.submit(Some(encoder.finish()));
        self.queue.present(out);

        Ok(())
    }

    /// Resize the surface and recompute the fit matrix.
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        if let Some(ref mut config) = self.surface_config {
            config.width = width;
            config.height = height;
        }
        if let Some(ref surface) = self.surface {
            if let Some(ref config) = self.surface_config {
                surface.configure(&self.device, config);
            }
        }
        // Track the requested dimensions so the headless offscreen
        // path (`render_to_texture` without a surface) sees the same
        // size the caller asked for, instead of falling back to 512.
        self.offscreen_size = Some((width, height));
        self.recompute_fit(width, height);
    }

    /// Set the model bounds center used as the zoom anchor.
    pub fn set_fit_center(&mut self, center: Option<(f32, f32)>) {
        if let Some(ref mut stage) = self.stage {
            stage.fit_center = center;
        }
        // Propagate to the shared gesture slot so zoom ops issued through
        // the FRB handle anchor on the new center without a renderer lock.
        if let Ok(mut g) = self.gesture.lock() {
            g.fit_center = center;
        }
    }

    /// Set the logical window size and recompute the fit matrix.
    ///
    /// Use this when rendering to texture (no surface) to keep the model
    /// fit consistent with the intended output dimensions. When a surface
    /// is attached (Android), also reconfigures the swapchain. Alias of
    /// [`Self::resize`], kept because both names are part of the FRB
    /// public API.
    pub fn set_window_size(&mut self, width: u32, height: u32) {
        self.resize(width, height);
    }

    /// Set the background clear color for the model render pass.
    pub fn set_clear_color(&mut self, r: f64, g: f64, b: f64, a: f64) {
        self.clear_color = wgpu::Color { r, g, b, a };
    }

    /// Attach an Android surface from a raw ANativeWindow pointer.
    ///
    /// Creates a wgpu Vulkan surface, configures it at the given
    /// Install a freshly-built Android surface bundle into the renderer.
    ///
    /// This is the synchronous tail of `RendererHandle::attach_surface`.
    /// All async work (instance + adapter + device + surface creation)
    /// happens outside the renderer lock in
    /// `RenderContext::new_with_android_window`, because
    /// `std::sync::MutexGuard` is not `Send` and cannot cross an `.await`.
    /// This method takes ownership of the bundle and installs it in one
    /// brief locked section.
    ///
    /// Safe to call before any model is loaded — no GPU resources exist
    /// to invalidate when we swap device/queue/renderer.
    #[cfg(target_os = "android")]
    pub fn install_android_surface(
        &mut self,
        ctx: RenderContext,
        surface: wgpu::Surface<'static>,
        config: wgpu::SurfaceConfiguration,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) {
        log::info!("[live2d] install_android_surface: {width}x{height} format={format:?}");
        // The new device invalidates every GPU resource created on the
        // previous (headless) device: textures, mesh buffers, clipping
        // resources, mask render target, and the transform uniform. If we
        // leave the old `Stage` in place the frame loop worker — which may
        // already be ticking by the time the Dart side awaits `loadModel` —
        // calls `render_to_surface` with resources bound to a freed device,
        // and Vulkan silently produces no output (the "Android 模型无法渲染"
        // symptom). Drop the stage here; the caller MUST reload the model
        // immediately afterwards to rebuild resources on the new device.
        self.stage = None;
        // The offscreen texture (if any) is also bound to the old device.
        self.offscreen_texture = None;
        self.instance = ctx.instance;
        self.adapter = ctx.adapter;
        self.device = ctx.device;
        self.queue = ctx.queue;
        self.renderer = WgpuLive2dRenderer::new(&self.device, format);
        surface.configure(&self.device, &config);
        self.surface = Some(surface);
        self.surface_config = Some(config);
        self.offscreen_size = Some((width, height));
        self.recompute_fit(width, height);
        log::info!("[live2d] install_android_surface: done, stage cleared");
    }

    /// Detach the current surface (app backgrounded, surface destroyed).
    ///
    /// Drops both the `wgpu::Surface` and its `SurfaceConfiguration`. The
    /// underlying `ANativeWindow` is not released here — the caller owns
    /// it. After detach, the frame loop worker continues to tick but every
    /// `render_to_surface` call will return `SurfaceInvalid` (no surface)
    /// or `NoModel` (Stage was already cleared by `install_android_surface`).
    /// The Dart side is expected to call this from the platform channel's
    /// pause handler before the `SurfaceTexture` is destroyed; re-attach
    /// on resume triggers a fresh `install_android_surface` cycle.
    #[cfg(target_os = "android")]
    pub fn detach_surface(&mut self) {
        log::info!("[live2d] detach_surface: clearing surface + config");
        self.surface = None;
        self.surface_config = None;
    }
}

/// Starts the model's idle motion when nothing else is playing.
fn play_idle_motion(
    animator: &mut ModelAnimator,
    groups: &[MotionGroupCache],
    idle_group_index: Option<usize>,
) {
    let Some(group) = idle_group_index.and_then(|index| groups.get(index)) else {
        return;
    };
    let Some(motion) = group.motions.first() else {
        return;
    };
    animator
        .motions
        .play(MotionPlayer::new(motion.clone()), MotionPriority::Idle);
}

/// Advances the motion cursor by one file and returns the group/file to play,
/// wrapping to the next group from its first file.
///
/// Groups are never empty — the loaders drop empty ones — so the returned
/// indexes always address a real motion.
fn advance_motion_cursor(groups: &mut [MotionGroupCache], index: usize) -> (usize, usize) {
    let group = &mut groups[index];
    group.file_index += 1;
    if group.file_index < group.motions.len() {
        return (index, group.file_index);
    }
    group.file_index = 0;
    let next = (index + 1) % groups.len();
    // Start the new group at its first file. Its stored cursor is a leftover
    // from an earlier visit; leaving it there made the next tap resume
    // mid-group and skip files.
    groups[next].file_index = 0;
    (next, 0)
}

/// Appends imported groups to `target`, skipping invalid/duplicate names and
/// groups whose files all fail to parse. Warnings are user-adjacent strings
/// without full filesystem paths.
fn append_imported_motion_groups(
    target: &mut Vec<MotionGroupCache>,
    imported: &[ImportedMotionGroup],
    warnings: &mut Vec<String>,
) {
    let mut used_names: HashSet<String> = target.iter().map(|g| g.name.to_lowercase()).collect();

    for group in imported {
        let Some(name) = normalize_group_name(&group.name) else {
            warnings.push(format!(
                "ignored imported motion group with invalid name {:?}",
                group.name
            ));
            continue;
        };
        let key = name.to_lowercase();
        if used_names.contains(&key) {
            warnings.push(format!(
                "ignored imported motion group '{name}': name already exists"
            ));
            continue;
        }
        if group.files.is_empty() {
            warnings.push(format!("ignored imported motion group '{name}': no files"));
            continue;
        }

        let motions = load_group_motions(&group.files, warnings);
        if motions.is_empty() {
            continue;
        }
        used_names.insert(key);
        target.push(MotionGroupCache {
            name,
            motions,
            file_index: 0,
            source: MotionGroupSource::Imported,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one_motion() -> mocari::json::Motion3 {
        mocari::json::Motion3::from_json_str(
            r#"{"Version":3,"Meta":{"Duration":1.0,"Fps":30,"Loop":true,"CurveCount":1,"TotalSegmentCount":1,"TotalPointCount":0,"UserDataCount":0,"TotalUserDataSize":0},"Curves":[{"Target":"Parameter","Id":"ParamAngleX","Segments":[0,0,0,1,1]}]}"#,
        )
        .expect("motion parses")
    }

    fn motion_group(name: &str, motions: usize) -> MotionGroupCache {
        MotionGroupCache {
            name: name.to_string(),
            motions: (0..motions).map(|_| one_motion()).collect(),
            file_index: 0,
            source: MotionGroupSource::Model,
        }
    }

    #[test]
    fn idle_helper_starts_the_idle_motion_only_when_configured() {
        let motion = one_motion();
        let groups = vec![MotionGroupCache {
            name: "idle".to_string(),
            motions: vec![motion],
            file_index: 0,
            source: MotionGroupSource::Model,
        }];

        let mut animator = ModelAnimator::default();
        play_idle_motion(&mut animator, &groups, Some(0));
        assert!(!animator.motions.is_empty());

        let mut unconfigured = ModelAnimator::default();
        play_idle_motion(&mut unconfigured, &groups, None);
        assert!(unconfigured.motions.is_empty());
    }

    /// Cycling past a group's last file must start the next group at its first
    /// file, even when that group's stored cursor came from an earlier visit.
    #[test]
    fn a_group_wrap_starts_the_next_group_at_its_first_file() {
        let mut groups = vec![motion_group("idle", 2), motion_group("wave", 3)];
        groups[0].file_index = 1;
        groups[1].file_index = 2; // leftover cursor from an earlier visit

        assert_eq!(advance_motion_cursor(&mut groups, 0), (1, 0));
        assert_eq!(
            groups[1].file_index, 0,
            "the wrapped-to group must start at its first file"
        );
        assert_eq!(advance_motion_cursor(&mut groups, 1), (1, 1));
    }

    #[test]
    fn append_imported_groups_rejects_duplicates_and_keeps_valid_files() {
        let dir = std::env::temp_dir().join(format!(
            "mocari_motion_import_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let motion_path = dir.join("wave.motion3.json");
        std::fs::write(
            &motion_path,
            r#"{"Version":3,"Meta":{"Duration":1.0,"Fps":30,"Loop":true,"CurveCount":1,"TotalSegmentCount":1,"TotalPointCount":0,"UserDataCount":0,"TotalUserDataSize":0},"Curves":[{"Target":"Parameter","Id":"ParamAngleX","Segments":[0,0,0,1,1]}]}"#,
        )
        .unwrap();

        let mut target = vec![MotionGroupCache {
            name: "Idle".to_string(),
            motions: Vec::new(),
            file_index: 0,
            source: MotionGroupSource::Model,
        }];
        let imported = vec![
            ImportedMotionGroup {
                name: "Idle".to_string(),
                files: vec![motion_path.display().to_string()],
            },
            ImportedMotionGroup {
                name: "Wave".to_string(),
                files: vec![motion_path.display().to_string()],
            },
        ];
        let mut warnings = Vec::new();
        append_imported_motion_groups(&mut target, &imported, &mut warnings);

        let names: Vec<_> = target.iter().map(|group| group.name.as_str()).collect();
        assert_eq!(names, ["Idle", "Wave"]);
        assert_eq!(target[1].source, MotionGroupSource::Imported);
        assert!(warnings
            .iter()
            .any(|warning| warning.contains("already exists")));

        std::fs::remove_dir_all(&dir).ok();
    }

    /// The Windows offscreen path must report "no Stage loaded" as
    /// `NoModel`, not `SurfaceInvalid` — the frame loop maps `NoModel`
    /// to a silent skipped tick (`FrameEvent::Idle`) while anything
    /// else becomes a 60Hz `Failed` spam and a Dart error banner
    /// during the normal "frame loop started, model still loading"
    /// window.
    #[test]
    fn render_to_texture_submit_without_model_returns_no_model() {
        let Ok(mut renderer) = pollster::block_on(Live2dRenderer::new_headless()) else {
            eprintln!("skip: no GPU available for headless renderer");
            return;
        };
        let err = renderer
            .render_to_texture_submit()
            .expect_err("submit without a loaded model must fail");
        assert!(
            matches!(err, HostError::Render(RenderErrorKind::NoModel)),
            "expected NoModel, got {err:?}"
        );
    }

    /// B3 regression: `recompute_fit` derives the resize fit from the
    /// cached rest-pose bounds. For a freshly loaded (undeformed) model
    /// this must produce exactly the same fit scalars as running
    /// `fit_model_matrix` over the initial meshes at the new size —
    /// proving the clone-free path is equivalent to the old one.
    #[test]
    #[ignore = "requires a GPU and a licensed test model (test-models.json or L2D_TEST_MODEL)"]
    fn recompute_fit_matches_fit_model_matrix_on_rest_pose() {
        let mut renderer = pollster::block_on(Live2dRenderer::new_headless())
            .expect("this test needs a GPU adapter");
        let model_path = crate::test_support::test_model_path();
        renderer.load_model(&model_path).expect("load_model");

        let initial_meshes = renderer
            .stage
            .as_ref()
            .expect("stage after load")
            .runtime
            .meshes()
            .to_vec();

        for (w, h) in [(1024u32, 768u32), (1920, 1080), (600, 1200)] {
            renderer.recompute_fit(w, h);
            let expected = fit_model_matrix(&initial_meshes, w, h);
            let stage = renderer.stage.as_ref().unwrap();
            assert!(
                (stage.fit_scale_x - expected.scale_x()).abs() < 1e-5,
                "{w}x{h} scale_x: {} vs {}",
                stage.fit_scale_x,
                expected.scale_x()
            );
            assert!(
                (stage.fit_scale_y - expected.scale_y()).abs() < 1e-5,
                "{w}x{h} scale_y: {} vs {}",
                stage.fit_scale_y,
                expected.scale_y()
            );
            assert!(
                (stage.fit_tx - expected.as_slice()[12]).abs() < 1e-5,
                "{w}x{h} tx: {} vs {}",
                stage.fit_tx,
                expected.as_slice()[12]
            );
            assert!(
                (stage.fit_ty - expected.as_slice()[13]).abs() < 1e-5,
                "{w}x{h} ty: {} vs {}",
                stage.fit_ty,
                expected.as_slice()[13]
            );
        }
    }
}
