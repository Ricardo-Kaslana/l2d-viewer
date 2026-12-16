//! Validation and loading helpers for user-imported Cubism motion files.
//!
//! Imported motions are not written into the model directory. The Flutter
//! shell keeps a private motion library and passes the resolved absolute file
//! paths to the renderer at load time. This module owns the untrusted-data
//! checks (size, UTF-8, `motion3.json` version, curve limits) so both the
//! import preview and the renderer use the same parser.

use std::path::Path;

use mocari::{json::Motion3, motion::load_motion};

/// Maximum accepted `motion3.json` size. Real motions are normally a few
/// hundred KiB; this cap protects the UI/bridge from unbounded allocations.
pub const MAX_MOTION_BYTES: usize = 8 * 1024 * 1024;

/// Maximum number of curves accepted after parsing. `CurveCount` in the file
/// metadata is advisory; the actual parsed vector is what matters.
pub const MAX_MOTION_CURVES: usize = 20_000;

/// Maximum total number of segments across all curves.
pub const MAX_MOTION_SEGMENTS: usize = 1_000_000;

/// One group of imported motions supplied by the Flutter motion library.
///
/// `files` contains absolute paths to app-private copies of the original
/// `*.motion3.json` files. A group normally contains one file; the type
/// deliberately supports multiple files so the storage schema can grow
/// without changing the bridge API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedMotionGroup {
    pub name: String,
    pub files: Vec<String>,
}

/// Lightweight metadata returned by [`inspect_motion3`].
#[derive(Debug, Clone, PartialEq)]
pub struct MotionFileInfo {
    pub duration_seconds: f64,
    pub fps: f64,
    pub looping: bool,
    pub curve_count: u32,
    pub parameter_curve_count: u32,
    pub part_opacity_curve_count: u32,
}

/// Parse and validate a `motion3.json` byte payload without touching the
/// filesystem.
///
/// The returned error string is user-facing, matching `load_model`'s bridge
/// contract. The function never panics on malformed input.
pub fn inspect_motion3(data: &[u8]) -> Result<MotionFileInfo, String> {
    if data.len() > MAX_MOTION_BYTES {
        return Err(format!(
            "motion file is too large (max {} MiB)",
            MAX_MOTION_BYTES / (1024 * 1024)
        ));
    }

    // Some editors write a UTF-8 BOM; serde_json rejects it. Strip it before
    // decoding so a BOM does not produce a confusing parse error.
    let data = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(data);
    let source =
        std::str::from_utf8(data).map_err(|_| "motion file is not valid UTF-8".to_string())?;
    let motion = Motion3::from_json_str(source).map_err(|e| format!("invalid motion3: {e}"))?;

    validate_parsed_motion(&motion)?;

    let mut parameter_curve_count = 0u32;
    let mut part_opacity_curve_count = 0u32;
    let mut total_segments = 0usize;
    for curve in motion.curves() {
        total_segments = total_segments.saturating_add(curve.segments().len());
        match curve.target() {
            "Parameter" => parameter_curve_count = parameter_curve_count.saturating_add(1),
            "PartOpacity" => part_opacity_curve_count = part_opacity_curve_count.saturating_add(1),
            _ => {}
        }
    }

    if total_segments > MAX_MOTION_SEGMENTS {
        return Err(format!(
            "motion has too many curve segments (max {MAX_MOTION_SEGMENTS})"
        ));
    }

    Ok(MotionFileInfo {
        duration_seconds: f64::from(motion.meta().duration()),
        fps: f64::from(motion.meta().fps()),
        looping: motion.meta().is_looping(),
        curve_count: motion.curves().len() as u32,
        parameter_curve_count,
        part_opacity_curve_count,
    })
}

fn validate_parsed_motion(motion: &Motion3) -> Result<(), String> {
    let duration = motion.meta().duration();
    if !duration.is_finite() || duration <= 0.0 {
        return Err("motion duration must be a finite value greater than zero".to_string());
    }
    let fps = motion.meta().fps();
    if !fps.is_finite() || fps < 0.0 {
        return Err("motion fps must be a finite non-negative value".to_string());
    }
    if motion.curves().len() > MAX_MOTION_CURVES {
        return Err(format!(
            "motion has too many curves (max {MAX_MOTION_CURVES})"
        ));
    }
    if motion.curves().is_empty() {
        return Err("motion has no curves".to_string());
    }
    for curve in motion.curves() {
        let first = curve.first_point();
        if !first.time.is_finite() || !first.value.is_finite() {
            return Err("motion contains a non-finite curve point".to_string());
        }
        for segment in curve.segments() {
            let end = segment.end();
            if !end.time.is_finite() || !end.value.is_finite() {
                return Err("motion contains a non-finite curve point".to_string());
            }
        }
    }
    Ok(())
}

/// Validate a group name supplied by the UI. Returns the trimmed name on
/// success. Names are display keys, so reject path separators and control
/// characters that would make logs/UI ambiguous.
pub fn normalize_group_name(name: &str) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 64 {
        return None;
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || matches!(ch, '/' | '\\'))
    {
        return None;
    }
    // Reject trailing dots/spaces: Windows silently trims them, which would
    // make two visually distinct names compare equal on disk/UI.
    if trimmed.ends_with('.') || trimmed.ends_with(' ') {
        return None;
    }
    Some(trimmed.to_string())
}

/// Load every motion file in a group. Returns the parsed motions in input
/// order; unreadable files are reported as warnings so one stale entry does
/// not hide the rest of the group.
pub fn load_group_motions(files: &[String], warnings: &mut Vec<String>) -> Vec<Motion3> {
    let mut motions = Vec::new();
    for file in files {
        match load_motion(file) {
            Ok(motion) => motions.push(motion),
            Err(error) => {
                let name = Path::new(file)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("<motion>");
                warnings.push(format!("could not load imported motion {name}: {error}"));
            }
        }
    }
    motions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_motion(loop_motion: bool, duration: f32, curve_count: usize) -> String {
        let mut curves = String::new();
        for index in 0..curve_count {
            if index > 0 {
                curves.push(',');
            }
            curves.push_str(&format!(
                r#"{{"Target":"Parameter","Id":"Param{index}","Segments":[0,0,0,{duration},1]}}"#
            ));
        }
        format!(
            r#"{{"Version":3,"Meta":{{"Duration":{duration},"Fps":30,"Loop":{loop_motion},"CurveCount":{curve_count},"TotalSegmentCount":{curve_count},"TotalPointCount":0,"UserDataCount":0,"TotalUserDataSize":0}},"Curves":[{curves}]}}"#
        )
    }

    #[test]
    fn accepts_a_minimal_motion() {
        let source = minimal_motion(true, 1.0, 1);
        let info = inspect_motion3(source.as_bytes()).unwrap();
        assert_eq!(info.duration_seconds, 1.0);
        assert_eq!(info.fps, 30.0);
        assert!(info.looping);
        assert_eq!(info.curve_count, 1);
        assert_eq!(info.parameter_curve_count, 1);
        assert_eq!(info.part_opacity_curve_count, 0);
    }

    #[test]
    fn strips_utf8_bom() {
        let source = minimal_motion(false, 2.0, 1);
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(source.as_bytes());
        let info = inspect_motion3(&bytes).unwrap();
        assert!(!info.looping);
        assert_eq!(info.duration_seconds, 2.0);
    }

    #[test]
    fn rejects_invalid_json_and_version() {
        assert!(inspect_motion3(b"not json").is_err());
        let v2 = minimal_motion(true, 1.0, 1).replace("\"Version\":3", "\"Version\":2");
        assert!(inspect_motion3(v2.as_bytes()).is_err());
    }

    #[test]
    fn rejects_zero_duration_and_empty_curves() {
        let zero = minimal_motion(true, 0.0, 1);
        assert!(inspect_motion3(zero.as_bytes()).is_err());
        let empty = minimal_motion(true, 1.0, 0);
        assert!(inspect_motion3(empty.as_bytes()).is_err());
    }

    #[test]
    fn rejects_oversized_input_before_parsing() {
        let bytes = vec![b' '; MAX_MOTION_BYTES + 1];
        let error = inspect_motion3(&bytes).unwrap_err();
        assert!(error.contains("too large"));
    }

    #[test]
    fn normalizes_group_names() {
        assert_eq!(normalize_group_name("  Wave  "), Some("Wave".to_string()));
        assert_eq!(normalize_group_name(""), None);
        assert_eq!(normalize_group_name("a/b"), None);
        assert_eq!(normalize_group_name("a\\b"), None);
        assert_eq!(normalize_group_name("a\nb"), None);
        assert_eq!(normalize_group_name("name."), None);
        assert_eq!(normalize_group_name(&"x".repeat(65)), None);
    }
}
