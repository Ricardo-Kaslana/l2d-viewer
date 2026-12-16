#[derive(Debug, Copy, Clone, PartialEq)]
pub struct KeyformAxisInterval {
    left_index: usize,
    t: f32,
}

impl KeyformAxisInterval {
    pub fn left_index(&self) -> usize {
        self.left_index
    }

    pub fn t(&self) -> f32 {
        self.t
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct KeyformAxis {
    left_index: usize,
    t: f32,
    stride: usize,
}

impl KeyformAxis {
    pub fn new(left_index: usize, t: f32, stride: usize) -> Self {
        Self {
            left_index,
            t,
            stride,
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct KeyformRuntimeSlot {
    flat_index: usize,
    weight: f32,
}

impl KeyformRuntimeSlot {
    pub fn flat_index(&self) -> usize {
        self.flat_index
    }

    pub fn weight(&self) -> f32 {
        self.weight
    }
}

pub fn compute_keyform_axis_interval(keys: &[f32], value: f32) -> Option<KeyformAxisInterval> {
    let first = *keys.first()?;
    if value <= first {
        return Some(KeyformAxisInterval {
            left_index: 0,
            t: 0.0,
        });
    }

    let last_index = keys.len() - 1;
    if value >= keys[last_index] {
        return Some(KeyformAxisInterval {
            left_index: last_index,
            t: 0.0,
        });
    }

    for index in 0..last_index {
        let left = keys[index];
        let right = keys[index + 1];
        if left <= value && value <= right {
            return Some(KeyformAxisInterval {
                left_index: index,
                t: (value - left) / (right - left),
            });
        }
    }

    Some(KeyformAxisInterval {
        left_index: last_index,
        t: 0.0,
    })
}

/// Returns `false` when `value` leaves the key range plus the tolerance, which
/// makes the bound element inactive.
///
/// The reference runtime derives the tolerance from the MOC3 parameter
/// metadata (`10^-decimal_places`, `src/model.c:695`); callers pass it in.
/// The boundary asymmetry is deliberate and validated against a reference
/// viewer: a multi-key band uses a strict lower bound and an inclusive upper
/// bound, while a single-key band excludes both endpoints. See
/// `docs/postmortem/2026-07-30-multi-variant-parts-visible.md`; do not
/// "symmetrize" these comparisons.
pub(crate) fn keyform_axis_in_range(keys: &[f32], value: f32, tolerance: f32) -> bool {
    let (Some(&first), Some(&last)) = (keys.first(), keys.last()) else {
        return true;
    };
    !(value < first - tolerance
        || (keys.len() == 1 && value == first - tolerance)
        || value >= last + tolerance)
}

pub(crate) fn compute_active_keyform_axis_interval(
    keys: &[f32],
    value: f32,
    tolerance: f32,
) -> Option<KeyformAxisInterval> {
    const MIN_KEY_SPACING: f32 = 0.0015;

    let first = *keys.first()?;
    if !keyform_axis_in_range(keys, value, tolerance) {
        return None;
    }
    if value < first + tolerance {
        return Some(KeyformAxisInterval {
            left_index: 0,
            t: 0.0,
        });
    }
    for (index, pair) in keys.windows(2).enumerate() {
        let [left, right] = [pair[0], pair[1]];
        if value < right + tolerance {
            return Some(
                if value > right - tolerance || right - left < MIN_KEY_SPACING {
                    KeyformAxisInterval {
                        left_index: index + 1,
                        t: 0.0,
                    }
                } else {
                    KeyformAxisInterval {
                        left_index: index,
                        t: (value - left) / (right - left),
                    }
                },
            );
        }
    }
    None
}

pub fn expand_keyform_runtime_slots(axes: &[KeyformAxis]) -> Vec<KeyformRuntimeSlot> {
    let active_count = axes.iter().filter(|axis| axis.t != 0.0).count();
    let slot_count = 1usize << active_count;
    let mut slots = Vec::with_capacity(slot_count);

    for mask in 0..slot_count {
        let mut flat_index = 0usize;
        let mut weight = 1.0f32;
        let mut bit = 0usize;

        for axis in axes {
            if axis.t == 0.0 {
                flat_index += axis.left_index * axis.stride;
                continue;
            }

            let use_right = ((mask >> bit) & 1) != 0;
            bit += 1;

            if use_right {
                flat_index += (axis.left_index + 1) * axis.stride;
                weight *= axis.t;
            } else {
                flat_index += axis.left_index * axis.stride;
                weight *= 1.0 - axis.t;
            }
        }

        slots.push(KeyformRuntimeSlot { flat_index, weight });
    }

    slots
}
