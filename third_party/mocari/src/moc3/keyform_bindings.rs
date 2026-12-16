use crate::{
    Result,
    core::{
        KeyformAxis, compute_active_keyform_axis_interval, expand_keyform_runtime_slots,
        keyform_axis_in_range,
    },
};

use super::{
    Moc3CountInfo, Moc3Header, Moc3SectionOffsets,
    blend_shapes::{BlendShapeScratch, EvaluatedBlendShapes, Moc3BlendShapes},
    parse::{
        invalid_moc3, read_f32_section, read_i32_section, read_i32_section_or_default, to_usize,
    },
};

const PARAMETER_MAX_VALUES_SLOT: usize = 51;
const PARAMETER_MIN_VALUES_SLOT: usize = 52;
const PARAMETER_DEFAULT_VALUES_SLOT: usize = 53;
const PARAMETER_REPEATS_SLOT: usize = 54;
const PARAMETER_DECIMAL_PLACES_SLOT: usize = 55;
const PARAMETER_BINDING_BEGIN_INDICES_SLOT: usize = 56;
const KEYFORM_BINDING_INDICES_SLOT: usize = 72;
const KEYFORM_BINDING_BAND_BEGIN_INDICES_SLOT: usize = 73;
const KEYFORM_BINDING_BAND_COUNTS_SLOT: usize = 74;
const KEYFORM_BINDING_KEYS_BEGIN_INDICES_SLOT: usize = 75;
const KEYFORM_BINDING_KEYS_COUNTS_SLOT: usize = 76;
const KEY_VALUES_SLOT: usize = 77;

#[derive(Debug, Clone, PartialEq)]
pub struct Moc3KeyformBindings {
    parameter_min_values: Vec<f32>,
    parameter_max_values: Vec<f32>,
    parameter_default_values: Vec<f32>,
    parameter_repeats: Vec<i32>,
    /// Per-parameter key-range tolerance, `10^-decimal_places`.
    parameter_snap_eps: Vec<f32>,
    binding_parameter_indices: Vec<usize>,
    keyform_binding_indices: Vec<i32>,
    band_begin_indices: Vec<i32>,
    band_counts: Vec<i32>,
    keys_begin_indices: Vec<i32>,
    keys_counts: Vec<i32>,
    key_values: Vec<f32>,
    blend_shapes: Moc3BlendShapes,
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Moc3KeyformSlot {
    pub(super) local_index: usize,
    pub(super) weight: f32,
}

impl Moc3KeyformBindings {
    /// Reference-runtime key-range tolerance: `10^-decimal_places`.
    ///
    /// The section is optional in older MOC3 revisions; the fallback (decimal
    /// places 3) matches the fixed tolerance the released runtime uses.
    fn snap_epsilon(decimal_places: i32) -> f32 {
        0.1f32.powi(decimal_places)
    }

    /// Test-only constructor: one parameter driven by one binding whose key
    /// list is `keys`, with `epsilon` as the parameter's snap tolerance.
    #[cfg(test)]
    pub(crate) fn from_single_binding(keys: &[f32], epsilon: f32) -> Self {
        let keys_count = i32::try_from(keys.len()).expect("key count fits in i32");
        Self {
            parameter_min_values: vec![0.0],
            parameter_max_values: vec![1.0],
            parameter_default_values: vec![keys.first().copied().unwrap_or(0.0)],
            parameter_repeats: vec![0],
            parameter_snap_eps: vec![epsilon],
            binding_parameter_indices: vec![0],
            keyform_binding_indices: vec![0],
            band_begin_indices: vec![0],
            band_counts: vec![1],
            keys_begin_indices: vec![0],
            keys_counts: vec![keys_count],
            key_values: keys.to_vec(),
            blend_shapes: Moc3BlendShapes::default(),
        }
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let header = Moc3Header::parse(bytes)?;
        let offsets = Moc3SectionOffsets::parse(bytes)?;
        let counts = Moc3CountInfo::parse(bytes)?;
        let endianness = header.endianness();
        let parameter_count = to_usize(counts.parameters(), "parameter count")?;
        let parameter_binding_count =
            to_usize(counts.parameter_bindings(), "parameter binding count")?;

        let parameter_binding_begin_indices = read_i32_section(
            bytes,
            &offsets,
            PARAMETER_BINDING_BEGIN_INDICES_SLOT,
            parameter_count,
            endianness,
        )?;
        let binding_parameter_indices = expand_binding_parameter_indices(
            &parameter_binding_begin_indices,
            parameter_binding_count,
        )
        .ok_or_else(|| invalid_moc3("invalid parameter binding begin indices"))?;

        let key_values = read_f32_section(
            bytes,
            &offsets,
            KEY_VALUES_SLOT,
            to_usize(counts.keys(), "key count")?,
            endianness,
        )?;
        let blend_shapes = Moc3BlendShapes::parse(bytes, header, &offsets, &counts, &key_values)?;

        Ok(Self {
            binding_parameter_indices,
            parameter_repeats: read_i32_section_or_default(
                bytes,
                &offsets,
                PARAMETER_REPEATS_SLOT,
                parameter_count,
                endianness,
                0,
            )?,
            parameter_snap_eps: read_i32_section_or_default(
                bytes,
                &offsets,
                PARAMETER_DECIMAL_PLACES_SLOT,
                parameter_count,
                endianness,
                3,
            )?
            .into_iter()
            .map(Self::snap_epsilon)
            .collect(),
            parameter_min_values: read_f32_section(
                bytes,
                &offsets,
                PARAMETER_MIN_VALUES_SLOT,
                parameter_count,
                endianness,
            )?,
            parameter_max_values: read_f32_section(
                bytes,
                &offsets,
                PARAMETER_MAX_VALUES_SLOT,
                parameter_count,
                endianness,
            )?,
            parameter_default_values: read_f32_section(
                bytes,
                &offsets,
                PARAMETER_DEFAULT_VALUES_SLOT,
                parameter_count,
                endianness,
            )?,
            keyform_binding_indices: read_i32_section(
                bytes,
                &offsets,
                KEYFORM_BINDING_INDICES_SLOT,
                to_usize(
                    counts.parameter_binding_indices(),
                    "keyform binding index count",
                )?,
                endianness,
            )?,
            band_begin_indices: read_i32_section(
                bytes,
                &offsets,
                KEYFORM_BINDING_BAND_BEGIN_INDICES_SLOT,
                to_usize(counts.keyform_bindings(), "keyform binding band count")?,
                endianness,
            )?,
            band_counts: read_i32_section(
                bytes,
                &offsets,
                KEYFORM_BINDING_BAND_COUNTS_SLOT,
                to_usize(counts.keyform_bindings(), "keyform binding band count")?,
                endianness,
            )?,
            keys_begin_indices: read_i32_section(
                bytes,
                &offsets,
                KEYFORM_BINDING_KEYS_BEGIN_INDICES_SLOT,
                to_usize(counts.parameter_bindings(), "keyform binding count")?,
                endianness,
            )?,
            keys_counts: read_i32_section(
                bytes,
                &offsets,
                KEYFORM_BINDING_KEYS_COUNTS_SLOT,
                to_usize(counts.parameter_bindings(), "keyform binding count")?,
                endianness,
            )?,
            key_values,
            blend_shapes,
        })
    }

    pub fn parameter_default_values(&self) -> &[f32] {
        &self.parameter_default_values
    }

    pub fn parameter_min_values(&self) -> &[f32] {
        &self.parameter_min_values
    }

    pub fn parameter_max_values(&self) -> &[f32] {
        &self.parameter_max_values
    }

    /// Returns the repeat flags authored in the model, in parameter order.
    pub fn parameter_repeats(&self) -> &[i32] {
        &self.parameter_repeats
    }

    pub(super) fn evaluate_blend_shapes<'a>(
        &'a self,
        parameter_values: &[f32],
        scratch: &'a mut BlendShapeScratch,
    ) -> Option<EvaluatedBlendShapes<'a>> {
        self.blend_shapes
            .evaluate(&self.key_values, parameter_values, scratch)
    }

    pub(super) fn add_band_parameters(&self, band: i32, parameters: &mut Vec<usize>) {
        if let Some(bindings) = self.band_keyform_bindings(band) {
            parameters.extend(bindings.iter().filter_map(|&binding| {
                usize::try_from(binding)
                    .ok()
                    .and_then(|index| self.binding_parameter_indices.get(index).copied())
            }));
        }
    }

    pub(super) fn blend_shape_parameters(&self) -> impl Iterator<Item = usize> + '_ {
        self.blend_shapes.parameter_indices()
    }

    pub fn default_keyform_index(&self, band_index: i32, keyform_count: usize) -> Option<usize> {
        self.keyform_slots(band_index, keyform_count, &self.parameter_default_values)?
            .into_iter()
            .max_by(|left, right| left.weight.total_cmp(&right.weight))
            .map(|slot| slot.local_index)
    }

    pub(super) fn keyform_slots(
        &self,
        band_index: i32,
        keyform_count: usize,
        parameter_values: &[f32],
    ) -> Option<Vec<Moc3KeyformSlot>> {
        if keyform_count == 0 {
            return None;
        }

        if band_index < 0 {
            return Some(vec![Moc3KeyformSlot {
                local_index: 0,
                weight: 1.0,
            }]);
        }

        let bindings = match self.band_keyform_bindings(band_index) {
            Some(bindings) => bindings,
            None if keyform_count == 1 => &[],
            None => return None,
        };
        if bindings.is_empty() {
            return Some(vec![Moc3KeyformSlot {
                local_index: 0,
                weight: 1.0,
            }]);
        }

        let mut axes = Vec::with_capacity(bindings.len());
        let mut stride = 1usize;
        for &binding_index in bindings {
            let binding_index = usize::try_from(binding_index).ok()?;
            let keys = self.binding_keys(binding_index)?;
            let parameter_index = *self.binding_parameter_indices.get(binding_index)?;
            let parameter_value = parameter_values
                .get(parameter_index)
                .copied()
                .unwrap_or(0.0);
            let tolerance = self
                .parameter_snap_eps
                .get(parameter_index)
                .copied()
                .unwrap_or(0.001);
            let Some(interval) =
                compute_active_keyform_axis_interval(keys, parameter_value, tolerance)
            else {
                return Some(Vec::new());
            };
            let active_index = interval.left_index() + usize::from(interval.t() != 0.0);
            if active_index >= keys.len() {
                return None;
            }
            axes.push(KeyformAxis::new(
                interval.left_index(),
                interval.t(),
                stride,
            ));
            stride = stride.checked_mul(keys.len())?;
        }

        let slots = expand_keyform_runtime_slots(&axes)
            .into_iter()
            .map(|slot| {
                (slot.flat_index() < keyform_count).then_some(Moc3KeyformSlot {
                    local_index: slot.flat_index(),
                    weight: slot.weight(),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(slots)
    }

    /// Reference-runtime semantics: a keyform band is out of range when any
    /// parameter binding driving it has a value outside its key range plus the
    /// parameter's snap tolerance. Consumers disable the band's art mesh, part,
    /// or deformer instead of clamping to the nearest keyform.
    pub(super) fn band_out_of_range(
        &self,
        band_index: i32,
        parameter_values: &[f32],
    ) -> Option<bool> {
        if band_index < 0 {
            return Some(false);
        }
        let bindings = self.band_keyform_bindings(band_index)?;
        for &binding_index in bindings {
            let binding_index = usize::try_from(binding_index).ok()?;
            let keys = self.binding_keys(binding_index)?;
            let parameter_index = *self.binding_parameter_indices.get(binding_index)?;
            let value = parameter_values
                .get(parameter_index)
                .copied()
                .unwrap_or(0.0);
            let tolerance = self
                .parameter_snap_eps
                .get(parameter_index)
                .copied()
                .unwrap_or(0.001);
            if !keyform_axis_in_range(keys, value, tolerance) {
                return Some(true);
            }
        }
        Some(false)
    }

    fn band_keyform_bindings(&self, band_index: i32) -> Option<&[i32]> {
        let band_index = usize::try_from(band_index).ok()?;
        let begin = usize::try_from(*self.band_begin_indices.get(band_index)?).ok()?;
        let len = usize::try_from(*self.band_counts.get(band_index)?).ok()?;
        self.keyform_binding_indices
            .get(begin..begin.checked_add(len)?)
    }

    fn binding_keys(&self, binding_index: usize) -> Option<&[f32]> {
        let begin = usize::try_from(*self.keys_begin_indices.get(binding_index)?).ok()?;
        let len = usize::try_from(*self.keys_counts.get(binding_index)?).ok()?;
        self.key_values.get(begin..begin.checked_add(len)?)
    }
}

/// Maps each parameter binding to the parameter that drives it.
///
/// `begin_indices` holds, per parameter, the index of its first parameter
/// binding. Parameters without a binding repeat the previous begin index (a
/// sentinel), so a parameter owns the bindings from its begin index up to the
/// next strictly greater begin index, and the first parameter to claim a
/// binding keeps it.
fn expand_binding_parameter_indices(
    begin_indices: &[i32],
    binding_count: usize,
) -> Option<Vec<usize>> {
    let mut sources = vec![None; binding_count];
    for (parameter_index, &begin) in begin_indices.iter().enumerate() {
        let Ok(begin) = usize::try_from(begin) else {
            continue;
        };
        let end = begin_indices[parameter_index + 1..]
            .iter()
            .filter_map(|&next| usize::try_from(next).ok())
            .find(|&next| next > begin)
            .unwrap_or(binding_count);
        for slot in sources.get_mut(begin..end)? {
            slot.get_or_insert(parameter_index);
        }
    }
    sources.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_each_parameter_binding_range_to_its_parameter() {
        // Parameter 0 owns bindings [0,1); parameter 1 owns [1,3); parameter 2
        // owns [3,4). Bindings 1 and 2 both belong to parameter 1.
        let begin = [0, 1, 3];
        let sources = expand_binding_parameter_indices(&begin, 4).unwrap();
        assert_eq!(sources, vec![0, 1, 1, 2]);
    }

    #[test]
    fn parameters_without_a_binding_repeat_the_previous_begin() {
        // Parameters 2 and 3 have no binding: their begin repeats an earlier
        // value already claimed, so they own nothing and parameter 4 owns the
        // last binding.
        let begin = [0, 1, 0, 0, 2];
        let sources = expand_binding_parameter_indices(&begin, 3).unwrap();
        assert_eq!(sources, vec![0, 1, 4]);
    }

    #[test]
    #[ignore = "requires local Hiyori sample assets"]
    fn hiyori_binding_parameter_map_matches_layout() {
        // Local-only asset (gitignored); layout constants below are
        // Hiyori-specific.
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/models/Hiyori/Hiyori.moc3"
        );
        let bytes = std::fs::read(path)
            .expect("requires local Hiyori sample assets in third_party/mocari/assets");
        let bindings = Moc3KeyformBindings::parse(&bytes).unwrap();

        // 70 parameters, 72 bindings: parameters 30 and 31 each own two bindings,
        // so the map diverges from the identity after binding 30.
        assert_eq!(bindings.binding_parameter_indices.len(), 72);
        assert_eq!(
            &bindings.binding_parameter_indices[30..36],
            &[30, 30, 31, 31, 32, 33]
        );
        // Bindings past the parameter count resolve to real parameters.
        assert_eq!(bindings.binding_parameter_indices[70], 68);
        assert_eq!(bindings.binding_parameter_indices[71], 69);
    }

    #[test]
    #[ignore = "requires L2D_TEST_MODEL"]
    fn external_model_binding_parameter_map_is_valid() {
        let Some(path) = crate::test_support::test_moc3_path() else {
            panic!("set L2D_TEST_MODEL to a valid .model3.json");
        };
        let bytes = std::fs::read(path).unwrap();
        let bindings = Moc3KeyformBindings::parse(&bytes).unwrap();

        let parameter_count = bindings.parameter_default_values().len();
        assert!(parameter_count > 0);
        assert!(!bindings.binding_parameter_indices.is_empty());
        for &parameter in &bindings.binding_parameter_indices {
            assert!(
                (parameter as usize) < parameter_count,
                "binding maps to out-of-range parameter {parameter} (count {parameter_count})"
            );
        }
    }

    #[test]
    fn snap_epsilon_matches_parameter_decimal_places() {
        assert_eq!(Moc3KeyformBindings::snap_epsilon(0), 1.0);
        assert!((Moc3KeyformBindings::snap_epsilon(1) - 0.1).abs() < 1e-6);
        assert!((Moc3KeyformBindings::snap_epsilon(2) - 0.01).abs() < 1e-6);
        assert!((Moc3KeyformBindings::snap_epsilon(3) - 0.001).abs() < 1e-6);
        assert!((Moc3KeyformBindings::snap_epsilon(4) - 0.0001).abs() < 1e-8);
    }

    #[test]
    fn single_key_binding_disables_outside_snap_tolerance() {
        // Reference runtime: a one-key band excludes both endpoints once the
        // tolerance is applied.
        let bindings = Moc3KeyformBindings::from_single_binding(&[1.0], 0.25);

        assert_eq!(bindings.band_out_of_range(0, &[1.0]), Some(false));
        assert_eq!(bindings.band_out_of_range(0, &[0.7501]), Some(false));
        assert_eq!(bindings.band_out_of_range(0, &[1.2499]), Some(false));

        assert_eq!(bindings.band_out_of_range(0, &[0.75]), Some(true));
        assert_eq!(bindings.band_out_of_range(0, &[1.25]), Some(true));
        assert_eq!(bindings.band_out_of_range(0, &[0.0]), Some(true));

        // Out-of-range bands evaluate to no active keyform, which is what the
        // mesh and deformer paths use to disable the element.
        assert_eq!(bindings.keyform_slots(0, 1, &[1.25]).unwrap(), []);
    }

    #[test]
    fn multi_key_binding_keeps_reference_boundary_asymmetry() {
        // The reference runtime uses a strict lower bound (`<`) but an
        // inclusive upper bound (`>=`). "Symmetrizing" these comparisons
        // changes which multi-variant parts are visible; see
        // docs/postmortem/2026-07-30-multi-variant-parts-visible.md.
        let bindings = Moc3KeyformBindings::from_single_binding(&[0.5, 1.0, 1.5], 0.25);

        assert_eq!(bindings.band_out_of_range(0, &[0.25]), Some(false));
        assert_eq!(bindings.band_out_of_range(0, &[0.2499]), Some(true));
        assert_eq!(bindings.band_out_of_range(0, &[1.0]), Some(false));
        assert_eq!(bindings.band_out_of_range(0, &[1.7499]), Some(false));
        assert_eq!(bindings.band_out_of_range(0, &[1.75]), Some(true));
    }

    #[test]
    fn empty_or_unbound_band_is_never_out_of_range() {
        let empty = Moc3KeyformBindings::from_single_binding(&[], 0.25);
        assert_eq!(empty.band_out_of_range(0, &[99.0]), Some(false));
        // Negative bands mean "no binding" for the reference runtime.
        assert_eq!(empty.band_out_of_range(-1, &[99.0]), Some(false));
        // A band index past the band table cannot be evaluated.
        assert_eq!(empty.band_out_of_range(7, &[99.0]), None);
    }
}
