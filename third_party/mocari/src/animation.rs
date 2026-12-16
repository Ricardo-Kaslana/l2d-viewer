//! Optional procedural controllers and a complete model update sequence.

use crate::{ExpressionManager, ModelRuntime, MotionManager};

#[derive(Debug, Clone)]
pub struct EyeBlink {
    elapsed: f32,
    interval: f32,
    closing: f32,
    closed: f32,
    opening: f32,
}

impl Default for EyeBlink {
    fn default() -> Self {
        Self::new(4.0, 0.1, 0.05, 0.15)
    }
}

impl EyeBlink {
    pub fn new(interval: f32, closing: f32, closed: f32, opening: f32) -> Self {
        Self {
            elapsed: 0.0,
            interval: positive(interval, 4.0),
            closing: positive(closing, 0.1),
            closed: positive(closed, 0.05),
            opening: positive(opening, 0.15),
        }
    }

    pub fn trigger(&mut self) {
        self.elapsed = self.interval;
    }

    pub fn update(&mut self, runtime: &mut ModelRuntime, motions: &MotionManager, delta: f32) {
        let duration = self.interval + self.closing + self.closed + self.opening;
        self.elapsed = (self.elapsed + valid_delta(delta)) % duration;
        let time = self.elapsed - self.interval;
        let value = if time <= 0.0 {
            1.0
        } else if time < self.closing {
            1.0 - time / self.closing
        } else if time < self.closing + self.closed {
            0.0
        } else {
            (time - self.closing - self.closed) / self.opening
        };
        for position in 0..runtime.parameter_group_indices("EyeBlink").len() {
            let index = runtime.parameter_group_indices("EyeBlink")[position];
            if !motions.affects_parameter(runtime, index) {
                runtime.set_parameter_by_index(index, value);
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct BreathParameter {
    id: String,
    offset: f32,
    amplitude: f32,
    period: f32,
    weight: f32,
}

impl BreathParameter {
    pub fn new(
        id: impl Into<String>,
        offset: f32,
        amplitude: f32,
        period: f32,
        weight: f32,
    ) -> Self {
        Self {
            id: id.into(),
            offset: finite(offset),
            amplitude: finite(amplitude),
            period: positive(period, 3.0),
            weight: finite(weight).clamp(0.0, 1.0),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Breath {
    elapsed: f64,
    parameters: Vec<BreathParameter>,
}

impl Default for Breath {
    fn default() -> Self {
        Self::new(vec![BreathParameter::new(
            "ParamBreath",
            0.5,
            0.5,
            3.0,
            1.0,
        )])
    }
}

impl Breath {
    pub fn new(parameters: Vec<BreathParameter>) -> Self {
        Self {
            elapsed: 0.0,
            parameters,
        }
    }

    pub fn update(&mut self, runtime: &mut ModelRuntime, delta: f32) {
        self.elapsed += f64::from(valid_delta(delta));
        for parameter in &self.parameters {
            let phase =
                (self.elapsed / f64::from(parameter.period)).fract() * std::f64::consts::TAU;
            let value = parameter.offset + parameter.amplitude * phase.sin() as f32;
            if let Some(current) = runtime.parameter_value(&parameter.id) {
                runtime.set_parameter(&parameter.id, current + value * parameter.weight);
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct LookAt {
    target: [f32; 2],
    position: [f32; 2],
    response: f32,
    bindings: Vec<(String, [f32; 2])>,
}

impl Default for LookAt {
    fn default() -> Self {
        Self {
            target: [0.0; 2],
            position: [0.0; 2],
            response: 12.0,
            bindings: vec![
                ("ParamAngleX".into(), [30.0, 0.0]),
                ("ParamAngleY".into(), [0.0, 30.0]),
                ("ParamEyeBallX".into(), [1.0, 0.0]),
                ("ParamEyeBallY".into(), [0.0, 1.0]),
            ],
        }
    }
}

impl LookAt {
    /// Supplies a normalized target, with positive Y pointing upward.
    pub fn set_target(&mut self, x: f32, y: f32) {
        if x.is_finite() && y.is_finite() {
            self.target = [x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0)];
        }
    }

    pub fn set_response(&mut self, response: f32) {
        self.response = positive(response, 12.0);
    }

    pub fn set_bindings(&mut self, bindings: Vec<(String, [f32; 2])>) {
        self.bindings = bindings
            .into_iter()
            .filter(|(_, scale)| scale.iter().all(|v| v.is_finite()))
            .collect();
    }

    pub fn update(&mut self, runtime: &mut ModelRuntime, delta: f32) {
        let amount = 1.0 - (-self.response * valid_delta(delta)).exp();
        for axis in 0..2 {
            self.position[axis] += (self.target[axis] - self.position[axis]) * amount;
        }
        for (id, scale) in &self.bindings {
            if let Some(current) = runtime.parameter_value(id) {
                runtime.set_parameter(
                    id,
                    current + self.position[0] * scale[0] + self.position[1] * scale[1],
                );
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct LipSync {
    level: f32,
}

impl LipSync {
    /// Accepts normalized amplitude from the application's audio input.
    pub fn set_level(&mut self, level: f32) {
        if level.is_finite() {
            self.level = level.clamp(0.0, 1.0);
        }
    }

    pub fn apply(&self, runtime: &mut ModelRuntime) {
        for position in 0..runtime.parameter_group_indices("LipSync").len() {
            let index = runtime.parameter_group_indices("LipSync")[position];
            runtime.set_parameter_by_index(index, runtime.parameter_values()[index] + self.level);
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ModelAnimator {
    pub motions: MotionManager,
    pub expressions: ExpressionManager,
    pub eye_blink: Option<EyeBlink>,
    pub breath: Option<Breath>,
    pub look_at: Option<LookAt>,
    pub lip_sync: Option<LipSync>,
    /// Parameter values produced by the previous frame's motions.
    ///
    /// The reference runtime loads the last saved pose before it ticks the
    /// motion manager (`LoadParameters`/`SaveParameters` in the Cubism samples),
    /// so a fade blends from what the viewer saw. Without it, a looping motion
    /// fades from the model defaults at every loop boundary: the whole model
    /// snaps to its rest pose for one frame and eases back over the fade.
    pub saved_parameters: Vec<f32>,
    /// Part opacities produced by the previous frame's motions.
    pub saved_part_opacities: Vec<f32>,
    /// Model opacity produced by the previous frame's motions.
    pub saved_opacity: Option<f32>,
}

impl ModelAnimator {
    pub fn is_active(&self) -> bool {
        !self.motions.is_empty()
            || !self.expressions.is_empty()
            || self.eye_blink.is_some()
            || self.breath.is_some()
            || self.look_at.is_some()
            || self.lip_sync.is_some()
    }
    /// Resets base values, evaluates animation/controllers, then updates physics, pose and meshes.
    /// Controllers are opt-in. Parameter overrides are applied before physics, matching the viewer.
    pub fn update(&mut self, runtime: &mut ModelRuntime, delta_seconds: f32) -> Option<()> {
        let delta = valid_delta(delta_seconds);
        runtime.reset_parameters();
        runtime.reset_part_opacities();
        runtime.set_opacity(1.0);
        // Blend from the pose the viewer saw rather than from the model
        // defaults the reset above just installed. Parameters come back
        // wholesale, like the reference runtime's `LoadParameters`, so a
        // channel the current motions do not drive keeps what the previous
        // motion left instead of snapping to the model default. Part opacities
        // only come back for parts an active motion drives; pose groups own the
        // rest and re-evaluate them below.
        self.restore_saved_pose(runtime);
        self.motions.tick(delta);
        self.motions.apply(runtime);
        self.save_pose(runtime);
        if let Some(blink) = &mut self.eye_blink {
            blink.update(runtime, &self.motions, delta);
        }
        self.expressions.tick(delta);
        self.expressions.apply(runtime);
        if let Some(breath) = &mut self.breath {
            breath.update(runtime, delta);
        }
        if let Some(look_at) = &mut self.look_at {
            look_at.update(runtime, delta);
        }
        if let Some(lip_sync) = &self.lip_sync {
            lip_sync.apply(runtime);
        }
        runtime.apply_parameter_overrides();
        runtime.apply_physics(delta);
        runtime.apply_pose(delta);
        runtime.update_meshes()
    }

    fn restore_saved_pose(&self, runtime: &mut ModelRuntime) {
        let parameter_count = runtime.parameter_values().len();
        if self.saved_parameters.len() == parameter_count {
            for (index, &value) in self.saved_parameters.iter().enumerate() {
                runtime.set_parameter_by_index(index, value);
            }
        }
        for index in self.motions.part_opacity_indices(runtime) {
            if let Some(&value) = self.saved_part_opacities.get(index) {
                runtime.set_part_opacity_by_index(index, value);
            }
        }
        if let Some(opacity) = self.saved_opacity {
            runtime.set_opacity(opacity);
        }
    }

    fn save_pose(&mut self, runtime: &ModelRuntime) {
        self.saved_parameters.clear();
        self.saved_parameters
            .extend_from_slice(runtime.parameter_values());
        self.saved_part_opacities.clear();
        self.saved_part_opacities.extend(
            (0..runtime.part_ids().len())
                .map(|index| runtime.part_opacity_by_index(index).unwrap_or(1.0)),
        );
        self.saved_opacity = Some(runtime.opacity());
    }
}

fn finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}
fn positive(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        fallback
    }
}
fn valid_delta(delta: f32) -> f32 {
    finite(delta).max(0.0)
}

#[cfg(test)]
mod tests {
    use crate::{
        assets::load_model_runtime,
        json::Motion3,
        motion::{MotionPlayer, MotionPriority},
        ModelAnimator,
    };

    /// A looping motion must cross its loop boundary without snapping the
    /// model back to its defaults.
    ///
    /// `update` resets parameters and part opacities to the model defaults
    /// before it applies motions, so a fade that reads those defaults blends
    /// from the rest pose instead of from the pose on screen. Every loop
    /// boundary then shows a one-frame reset followed by the fade, which the
    /// viewer reports as limbs turning transparent and easing back in. The
    /// animator keeps the pose produced by the previous frame's motions and
    /// restores it first, matching the reference runtime's `SaveParameters` /
    /// `LoadParameters` pair.
    #[test]
    #[ignore = "requires L2D_TEST_MODEL"]
    fn a_looping_fade_blends_from_the_saved_pose_not_the_model_default() {
        let Some(path) = crate::test_support::test_model_path() else {
            panic!("set L2D_TEST_MODEL to a valid .model3.json");
        };
        let loaded = load_model_runtime(&path).unwrap();
        let mut runtime = loaded.runtime().clone();
        runtime.clear_physics();

        let part = runtime.part_ids()[0].clone();
        let motion = Motion3::from_json_str(&format!(
            r#"{{"Version":3,"FadeInTime":1.0,"FadeOutTime":1.0,"Meta":{{"Duration":1.0,"Fps":30.0,"Loop":true}},"Curves":[{{"Target":"PartOpacity","Id":"{part}","Segments":[0.0,0.25,0,1.0,0.25]}}]}}"#
        ))
        .unwrap();

        let mut animator = ModelAnimator::default();
        animator
            .motions
            .play(MotionPlayer::new(motion), MotionPriority::Idle);

        let mut minimum = f32::MAX;
        let mut maximum = f32::MIN;
        for step in 0..90 {
            animator.update(&mut runtime, 1.0 / 30.0).unwrap();
            // Skip the initial fade-in; the assertion covers the loop
            // boundaries the run crosses afterwards.
            if step < 35 {
                continue;
            }
            let opacity = runtime.part_opacity_by_index(0).unwrap();
            minimum = minimum.min(opacity);
            maximum = maximum.max(opacity);
        }

        assert!(
            maximum < 0.3,
            "a looping fade must blend from the saved pose, not the model \
             default: opacity ranged {minimum}..{maximum}"
        );
    }

    /// A motion change must not snap channels the new motion does not drive.
    ///
    /// The reference runtime's `LoadParameters` restores every parameter from
    /// the pose saved after the previous frame's motions, so a channel the new
    /// motion leaves alone keeps what the viewer already sees. Restoring only
    /// the channels the active motions drive resets the rest to the model
    /// defaults instead, which snaps a limb or the head whenever two motions
    /// animate different parameter sets — the same class of pop the viewer
    /// reports as a part disappearing for a moment on a motion change.
    #[test]
    #[ignore = "requires L2D_TEST_MODEL"]
    fn a_motion_change_keeps_channels_the_new_motion_does_not_drive() {
        let Some(path) = crate::test_support::test_model_path() else {
            panic!("set L2D_TEST_MODEL to a valid .model3.json");
        };
        let loaded = load_model_runtime(&path).unwrap();
        let mut runtime = loaded.runtime().clone();
        runtime.clear_physics();

        let ids = runtime.parameter_ids().to_vec();
        assert!(ids.len() >= 2, "the model declares at least two parameters");
        let (first, second) = (ids[0].clone(), ids[1].clone());
        let default = runtime.parameter_value(&first).unwrap();
        let value = [10.0_f32, -10.0, 5.0, -5.0, 1.0, -1.0]
            .into_iter()
            .find(|candidate| {
                runtime.set_parameter(&first, *candidate);
                let applied = runtime.parameter_value(&first).unwrap();
                (applied - default).abs() > 0.001
            })
            .expect("a parameter accepts a value away from its default");
        runtime.set_parameter(&first, default);

        let motion_a = Motion3::from_json_str(&format!(
            r#"{{"Version":3,"Meta":{{"Duration":1.0,"Fps":30.0,"Loop":true,"FadeInTime":0.0,"FadeOutTime":0.0}},"Curves":[{{"Target":"Parameter","Id":"{first}","Segments":[0.0,{value},0,1.0,{value}]}}]}}"#
        ))
        .unwrap();
        let motion_b = Motion3::from_json_str(&format!(
            r#"{{"Version":3,"Meta":{{"Duration":1.0,"Fps":30.0,"Loop":true,"FadeInTime":0.0,"FadeOutTime":0.0}},"Curves":[{{"Target":"Parameter","Id":"{second}","Segments":[0.0,0.0,0,1.0,0.0]}}]}}"#
        ))
        .unwrap();

        let mut animator = ModelAnimator::default();
        animator
            .motions
            .play(MotionPlayer::new(motion_a), MotionPriority::Idle);
        for _ in 0..10 {
            animator.update(&mut runtime, 1.0 / 30.0).unwrap();
        }
        let driven = runtime.parameter_value(&first).unwrap();
        assert!(
            (driven - default).abs() > 0.001,
            "the first motion must move {first} away from its default"
        );

        animator
            .motions
            .play(MotionPlayer::new(motion_b), MotionPriority::Normal);
        animator.update(&mut runtime, 1.0 / 30.0).unwrap();
        let kept = runtime.parameter_value(&first).unwrap();
        assert!(
            (kept - driven).abs() < 0.001,
            "a channel the new motion does not drive must keep {driven}, got \
             {kept} (default {default})"
        );
    }
}
