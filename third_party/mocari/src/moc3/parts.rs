use crate::Result;

use super::{
    Moc3CountInfo, Moc3Header, Moc3KeyformBindings, Moc3SectionOffsets,
    parse::{read_f32_section, read_i32_section, to_usize},
};

const PART_KEYFORM_BINDING_BAND_INDICES_SLOT: usize = 4;
const PART_KEYFORM_BEGIN_INDICES_SLOT: usize = 5;
const PART_KEYFORM_COUNTS_SLOT: usize = 6;
const PART_PARENT_PART_INDICES_SLOT: usize = 9;
const PART_KEYFORM_DRAW_ORDERS_SLOT: usize = 58;
const PART_KEYFORM_OPACITIES_SLOT: usize = 59;

#[derive(Debug, Clone, PartialEq)]
pub struct Moc3Parts {
    parent_part_indices: Vec<i32>,
    keyform_binding_band_indices: Vec<i32>,
    keyform_begin_indices: Vec<i32>,
    keyform_counts: Vec<i32>,
    keyform_draw_orders: Vec<f32>,
    keyform_opacities: Vec<f32>,
}

impl Moc3Parts {
    #[cfg(test)]
    pub(crate) fn from_parts(
        parent_part_indices: Vec<i32>,
        keyform_binding_band_indices: Vec<i32>,
        keyform_begin_indices: Vec<i32>,
        keyform_counts: Vec<i32>,
        keyform_draw_orders: Vec<f32>,
        keyform_opacities: Vec<f32>,
    ) -> Self {
        Self {
            parent_part_indices,
            keyform_binding_band_indices,
            keyform_begin_indices,
            keyform_counts,
            keyform_draw_orders,
            keyform_opacities,
        }
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let header = Moc3Header::parse(bytes)?;
        let offsets = Moc3SectionOffsets::parse(bytes)?;
        let counts = Moc3CountInfo::parse(bytes)?;
        let endianness = header.endianness();
        let part_count = to_usize(counts.parts(), "part count")?;
        let part_keyform_count = to_usize(counts.part_keyforms(), "part keyform count")?;

        Ok(Self {
            parent_part_indices: read_i32_section(
                bytes,
                &offsets,
                PART_PARENT_PART_INDICES_SLOT,
                part_count,
                endianness,
            )?,
            keyform_binding_band_indices: read_i32_section(
                bytes,
                &offsets,
                PART_KEYFORM_BINDING_BAND_INDICES_SLOT,
                part_count,
                endianness,
            )?,
            keyform_begin_indices: read_i32_section(
                bytes,
                &offsets,
                PART_KEYFORM_BEGIN_INDICES_SLOT,
                part_count,
                endianness,
            )?,
            keyform_counts: read_i32_section(
                bytes,
                &offsets,
                PART_KEYFORM_COUNTS_SLOT,
                part_count,
                endianness,
            )?,
            keyform_draw_orders: read_f32_section(
                bytes,
                &offsets,
                PART_KEYFORM_DRAW_ORDERS_SLOT,
                part_keyform_count,
                endianness,
            )?,
            keyform_opacities: read_f32_section(
                bytes,
                &offsets,
                PART_KEYFORM_OPACITIES_SLOT,
                part_keyform_count,
                endianness,
            )?,
        })
    }

    pub fn part_count(&self) -> usize {
        self.parent_part_indices.len()
    }

    pub fn parent_part_index(&self, part_index: usize) -> Option<i32> {
        self.parent_part_indices.get(part_index).copied()
    }

    pub(crate) fn hierarchy_order(&self) -> Option<Vec<usize>> {
        super::parse::hierarchy_order(&self.parent_part_indices)
    }

    pub(super) fn keyform_weights(
        &self,
        part: usize,
        bindings: &Moc3KeyformBindings,
        values: &[f32],
    ) -> Option<Vec<(usize, f32)>> {
        let count = usize::try_from(*self.keyform_counts.get(part)?).ok()?;
        if count == 0 {
            return Some(Vec::new());
        }
        let begin = usize::try_from(*self.keyform_begin_indices.get(part)?).ok()?;
        bindings
            .keyform_slots(*self.keyform_binding_band_indices.get(part)?, count, values)?
            .into_iter()
            .map(|slot| Some((begin.checked_add(slot.local_index)?, slot.weight)))
            .collect()
    }

    /// Reference-runtime semantics: a part whose keyform band is out of range is
    /// disabled, which hides every drawable it owns. The released runtime does
    /// not apply part keyform opacity to rendering, so this check is the only
    /// part-level visibility signal (see
    /// `docs/postmortem/2026-07-30-multi-variant-parts-visible.md`).
    pub fn out_of_range(
        &self,
        part_index: usize,
        bindings: &Moc3KeyformBindings,
        parameter_values: &[f32],
    ) -> Option<bool> {
        let band_index = *self.keyform_binding_band_indices.get(part_index)?;
        bindings.band_out_of_range(band_index, parameter_values)
    }

    pub fn interpolate_opacity(
        &self,
        part_index: usize,
        bindings: &Moc3KeyformBindings,
        parameter_values: &[f32],
    ) -> Option<f32> {
        let keyform_count = usize::try_from(*self.keyform_counts.get(part_index)?).ok()?;
        if keyform_count == 0 {
            return Some(1.0);
        }
        let band_index = *self.keyform_binding_band_indices.get(part_index)?;
        let begin = usize::try_from(*self.keyform_begin_indices.get(part_index)?).ok()?;
        let slots = bindings.keyform_slots(band_index, keyform_count, parameter_values)?;

        let mut opacity = 0.0f32;
        for slot in slots {
            let keyform_index = begin.checked_add(slot.local_index)?;
            opacity += *self.keyform_opacities.get(keyform_index)? * slot.weight;
        }
        Some(opacity)
    }

    pub fn interpolate_draw_order(
        &self,
        part_index: usize,
        bindings: &Moc3KeyformBindings,
        parameter_values: &[f32],
    ) -> Option<f32> {
        let keyform_count = usize::try_from(*self.keyform_counts.get(part_index)?).ok()?;
        if keyform_count == 0 {
            return None;
        }
        let begin = usize::try_from(*self.keyform_begin_indices.get(part_index)?).ok()?;
        let slots = bindings.keyform_slots(
            *self.keyform_binding_band_indices.get(part_index)?,
            keyform_count,
            parameter_values,
        )?;

        let mut draw_order = 0.0f32;
        for slot in slots {
            let keyform_index = begin.checked_add(slot.local_index)?;
            draw_order += *self.keyform_draw_orders.get(keyform_index)? * slot.weight;
        }
        Some(draw_order)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires local Hiyori sample assets"]
    fn parses_hiyori_parts_with_default_opacity() {
        // Local-only asset (gitignored); the constants below are
        // Hiyori-specific.
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/models/Hiyori/Hiyori.moc3"
        );
        let bytes = std::fs::read(path)
            .expect("requires local Hiyori sample assets in third_party/mocari/assets");
        let parts = Moc3Parts::parse(&bytes).unwrap();
        let bindings = Moc3KeyformBindings::parse(&bytes).unwrap();
        let parameters = bindings.parameter_default_values();

        assert_eq!(parts.part_count(), 24);
        for part_index in 0..parts.part_count() {
            let opacity = parts
                .interpolate_opacity(part_index, &bindings, parameters)
                .unwrap();
            assert!((opacity - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    #[ignore = "requires L2D_TEST_MODEL"]
    fn parses_external_model_parts_with_sane_default_opacities() {
        // The model is supplied by the caller. Multi-variant rigs do not
        // necessarily default every part to opacity 1.0, so assert range
        // invariants only.
        let Some(path) = crate::test_support::test_moc3_path() else {
            panic!("set L2D_TEST_MODEL to a valid .model3.json");
        };
        let bytes = std::fs::read(path).unwrap();
        let parts = Moc3Parts::parse(&bytes).unwrap();
        let bindings = Moc3KeyformBindings::parse(&bytes).unwrap();
        let parameters = bindings.parameter_default_values();

        assert!(parts.part_count() > 0);
        for part_index in 0..parts.part_count() {
            if let Some(opacity) = parts.interpolate_opacity(part_index, &bindings, parameters) {
                assert!(
                    opacity.is_finite() && (-1e-6..=1.0 + 1e-6).contains(&opacity),
                    "part {part_index} default opacity out of range: {opacity}"
                );
            }
        }
    }

    #[test]
    fn out_of_range_part_hides_its_drawables() {
        let bindings = Moc3KeyformBindings::from_single_binding(&[1.0], 0.25);
        let parts =
            Moc3Parts::from_parts(vec![-1], vec![0], vec![0], vec![1], vec![0.0], vec![1.0]);

        assert_eq!(parts.out_of_range(0, &bindings, &[1.0]), Some(false));
        assert_eq!(parts.interpolate_opacity(0, &bindings, &[1.0]), Some(1.0));

        // Parameter outside the key range plus tolerance: the part is disabled
        // and contributes zero opacity to every drawable it owns.
        assert_eq!(parts.out_of_range(0, &bindings, &[1.25]), Some(true));
        assert_eq!(parts.interpolate_opacity(0, &bindings, &[1.25]), Some(0.0));
    }
}
