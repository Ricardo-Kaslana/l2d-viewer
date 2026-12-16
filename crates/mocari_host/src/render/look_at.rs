//! Pointer-driven look-at target shared between the FRB control surface and
//! the frame loop.
//!
//! Mocari's `LookAt` controller (`mocari::animation::LookAt`) expects a
//! normalized target in `[-1, 1]` with positive Y up, and blends towards it
//! with an exponential response (12/s by default) before adding the result to
//! `ParamAngleX/Y` and `ParamEyeBallX/Y`. Flutter supplies raw widget-local
//! pointer positions, so the conversion lives here: one pure helper plus one
//! slot, shared by every platform and matching the convention Mocari's own
//! `examples/show_model.rs` uses for its cursor.
//!
//! The target lives in its own `Arc<Mutex<LookAtSlot>>` instead of on
//! `Live2dRenderer`: pointer moves arrive at the hover rate (up to ~120Hz),
//! and locking the renderer mutex for each one would queue them behind the
//! 60Hz `render_to_texture` hold — the same stall `GestureSlot` was extracted
//! to fix. The frame loop copies the target out of the slot once per frame.
//! Nothing here touches wgpu or winit types, so the math stays testable
//! without a window or a GPU.

/// Maps a pointer position inside a `surface_width` x `surface_height` region
/// to Mocari's look-at space.
///
/// The region centre is `(0, 0)` and its edges are `±1`. Screen Y grows
/// downward while look-at Y grows upward, so the vertical axis is flipped.
/// Positions outside the region are not clamped here — [`LookAtSlot::set`]
/// clamps once on the way in, so callers can forward raw pointer coordinates
/// (a drag that leaves the widget still aims at the edge).
///
/// Returns `None` when the region has no area or a coordinate is not finite;
/// callers should then keep the previous target, because a zero-sized layout
/// pass says nothing about where the pointer is pointing.
pub fn pointer_to_look_at(
    x: f32,
    y: f32,
    surface_width: u32,
    surface_height: u32,
) -> Option<(f32, f32)> {
    if surface_width == 0 || surface_height == 0 || !x.is_finite() || !y.is_finite() {
        return None;
    }
    let width = surface_width as f32;
    let height = surface_height as f32;
    Some(((x / width) * 2.0 - 1.0, 1.0 - (y / height) * 2.0))
}

/// Latest look-at target requested through the control surface.
///
/// The stored value is clamped to `[-1, 1]` on the way in, so a stale sample
/// or a pointer that left the surface can never push the model past its gaze
/// limit. `LookAt::set_target` clamps again; doing it here as well keeps the
/// slot's own value meaningful for callers (and tests) that inspect it.
#[derive(Debug, Clone)]
pub struct LookAtSlot {
    target: [f32; 2],
}

impl Default for LookAtSlot {
    fn default() -> Self {
        Self::new()
    }
}

impl LookAtSlot {
    /// Centred gaze: the state a freshly loaded model starts in, and what the
    /// control surface restores when the pointer leaves the render surface.
    pub fn new() -> Self {
        Self { target: [0.0, 0.0] }
    }

    /// Current target as `(x, y)` in look-at space, `[-1, 1]` on both axes.
    pub fn target(&self) -> [f32; 2] {
        self.target
    }

    /// Stores an already-normalized target, clamping to `[-1, 1]`.
    ///
    /// Non-finite samples are dropped rather than clamped: `f32::clamp`
    /// panics on a NaN bound and propagates NaN values, and `LookAt` would
    /// keep re-applying whatever garbage the slot held on every frame.
    pub fn set(&mut self, x: f32, y: f32) {
        if x.is_finite() && y.is_finite() {
            self.target = [x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0)];
        }
    }

    /// Normalizes a pointer position with [`pointer_to_look_at`] and stores
    /// it. Returns whether the sample was accepted.
    pub fn set_pointer(&mut self, x: f32, y: f32, surface_width: u32, surface_height: u32) -> bool {
        match pointer_to_look_at(x, y, surface_width, surface_height) {
            Some((normalized_x, normalized_y)) => {
                self.set(normalized_x, normalized_y);
                true
            }
            None => false,
        }
    }

    /// Returns the gaze to the centre (pointer left the surface, or a new
    /// model was loaded).
    pub fn reset(&mut self) {
        self.target = [0.0, 0.0];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The surface centre is the neutral gaze: no head turn, no eyeball
    /// offset. This is the frame a freshly loaded model renders before any
    /// pointer sample arrives.
    #[test]
    fn surface_centre_maps_to_neutral() {
        let (x, y) = pointer_to_look_at(400.0, 300.0, 800, 600).unwrap();
        assert!(x.abs() < 1e-6, "x={x}");
        assert!(y.abs() < 1e-6, "y={y}");
    }

    /// Screen Y grows downward but look-at Y grows upward, so the top-left
    /// corner must be `(-1, +1)` and the bottom-right `(+1, -1)`. Getting the
    /// flip wrong makes the model look away from the cursor.
    #[test]
    fn corners_map_to_look_at_signs() {
        let (left, top) = pointer_to_look_at(0.0, 0.0, 800, 600).unwrap();
        assert!((left + 1.0).abs() < 1e-6, "left={left}");
        assert!((top - 1.0).abs() < 1e-6, "top={top}");

        let (right, bottom) = pointer_to_look_at(800.0, 600.0, 800, 600).unwrap();
        assert!((right - 1.0).abs() < 1e-6, "right={right}");
        assert!((bottom + 1.0).abs() < 1e-6, "bottom={bottom}");
    }

    /// The conversion is a ratio: the same relative position in any surface
    /// size (logical vs physical pixels, window resized) must produce the same
    /// target. The widget forwards logical coordinates and sizes, the Rust
    /// side never sees `devicePixelRatio`, and this test locks that contract.
    #[test]
    fn normalization_is_scale_invariant() {
        let small = pointer_to_look_at(150.0, 50.0, 400, 200).unwrap();
        let large = pointer_to_look_at(900.0, 300.0, 2400, 1200).unwrap();
        assert!((small.0 - large.0).abs() < 1e-6, "{small:?} vs {large:?}");
        assert!((small.1 - large.1).abs() < 1e-6, "{small:?} vs {large:?}");
    }

    /// A pointer outside the surface is clamped by `set`, not by the helper,
    /// so dragging past the edge keeps the gaze pinned at the limit instead of
    /// wrapping or overshooting.
    #[test]
    fn set_clamps_out_of_range_samples() {
        let mut slot = LookAtSlot::new();
        assert!(slot.set_pointer(-500.0, 5000.0, 800, 600));
        assert_eq!(slot.target(), [-1.0, -1.0]);

        slot.set(3.5, -2.0);
        assert_eq!(slot.target(), [1.0, -1.0]);
    }

    /// A zero-sized surface (first layout pass, or a collapsed pane) must not
    /// produce a division-by-zero target, and must not wipe the previous one:
    /// the model keeps looking where it was until a real sample arrives.
    #[test]
    fn zero_sized_surface_keeps_previous_target() {
        let mut slot = LookAtSlot::new();
        assert!(slot.set_pointer(600.0, 150.0, 800, 600));

        assert!(!slot.set_pointer(10.0, 10.0, 0, 0));
        assert_eq!(slot.target(), [0.5, 0.5]);
        assert!(pointer_to_look_at(1.0, 1.0, 0, 600).is_none());
        assert!(pointer_to_look_at(1.0, 1.0, 800, 0).is_none());
    }

    /// Non-finite pointer samples are dropped: a NaN would otherwise reach
    /// `LookAt`, survive its own guard, and re-render the same garbage every
    /// frame.
    #[test]
    fn non_finite_samples_are_ignored() {
        let mut slot = LookAtSlot::new();
        slot.set(0.25, -0.5);

        assert!(!slot.set_pointer(f32::NAN, 0.0, 800, 600));
        assert!(!slot.set_pointer(0.0, f32::INFINITY, 800, 600));
        slot.set(f32::NAN, 0.0);
        slot.set(0.0, f32::NEG_INFINITY);

        assert_eq!(slot.target(), [0.25, -0.5]);
    }

    /// `reset` is what a pointer-leave and a model load use: centred gaze,
    /// regardless of the previous target.
    #[test]
    fn reset_centres_the_gaze() {
        let mut slot = LookAtSlot::default();
        slot.set_pointer(0.0, 0.0, 100, 100);
        assert_eq!(slot.target(), [-1.0, 1.0]);

        slot.reset();
        assert_eq!(slot.target(), [0.0, 0.0]);
    }
}
