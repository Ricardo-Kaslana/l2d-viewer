//! Validation of user-supplied `exp3.json` files before they enter the
//! app-private expression library.
//!
//! The importer never trusts the picker: the same caps and sanity checks the
//! model loader applies to a model's own expressions are enforced again here,
//! on the raw bytes, so a bad file is rejected in the import dialog instead of
//! being copied into storage and skipped later.

use mocari::json::{Expression3, ExpressionBlend};

/// Maximum accepted size of one imported `exp3.json` (1 MiB).
pub const MAX_EXPRESSION_FILE_BYTES: usize = 1024 * 1024;

/// Maximum number of parameter operations accepted in one expression.
pub const MAX_EXPRESSION_PARAMETERS: usize = 1024;

/// One imported expression as the Viewer hands it back to the renderer.
///
/// `file` is the absolute path of the copy inside the app-private expression
/// library; `name` is the user-visible display name chosen at import time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedExpression {
    pub name: String,
    pub file: String,
}

/// Lightweight metadata returned by [`inspect_expression3`] for the import
/// dialog.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpressionFileInfo {
    /// `Type` field from the file (`Live2D Expression` in practice).
    pub kind: String,
    pub parameter_count: u32,
    pub fade_in_seconds: f64,
    pub fade_out_seconds: f64,
    pub additive_count: u32,
    pub multiply_count: u32,
    pub overwrite_count: u32,
}

/// Parse and validate an `exp3.json` byte payload without touching the
/// filesystem.
///
/// The returned error string is user-facing. The function never panics on
/// malformed input.
pub fn inspect_expression3(data: &[u8]) -> Result<ExpressionFileInfo, String> {
    if data.len() > MAX_EXPRESSION_FILE_BYTES {
        return Err(format!(
            "expression file is too large (max {} MiB)",
            MAX_EXPRESSION_FILE_BYTES / (1024 * 1024)
        ));
    }

    // Some editors write a UTF-8 BOM; serde_json rejects it. Strip it before
    // decoding so a BOM does not produce a confusing parse error.
    let data = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(data);
    let source =
        std::str::from_utf8(data).map_err(|_| "expression file is not valid UTF-8".to_string())?;
    let expression =
        Expression3::from_json_str(source).map_err(|error| format!("invalid exp3: {error}"))?;

    if expression.parameters().is_empty() {
        return Err("expression has no parameters".to_string());
    }
    if expression.parameters().len() > MAX_EXPRESSION_PARAMETERS {
        return Err(format!(
            "expression has too many parameters (max {MAX_EXPRESSION_PARAMETERS})"
        ));
    }

    let mut additive_count = 0u32;
    let mut multiply_count = 0u32;
    let mut overwrite_count = 0u32;
    for parameter in expression.parameters() {
        if parameter.id().trim().is_empty() {
            return Err("expression contains a parameter with an empty id".to_string());
        }
        if !parameter.value().is_finite() {
            return Err("expression contains a non-finite parameter value".to_string());
        }
        match parameter.blend() {
            ExpressionBlend::Add => additive_count = additive_count.saturating_add(1),
            ExpressionBlend::Multiply => multiply_count = multiply_count.saturating_add(1),
            ExpressionBlend::Overwrite => overwrite_count = overwrite_count.saturating_add(1),
        }
    }

    Ok(ExpressionFileInfo {
        kind: expression.kind().to_string(),
        parameter_count: expression.parameters().len() as u32,
        fade_in_seconds: f64::from(expression.resolved_fade_in_time()),
        fade_out_seconds: f64::from(expression.resolved_fade_out_time()),
        additive_count,
        multiply_count,
        overwrite_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = r#"{
        "Type": "Live2D Expression",
        "FadeInTime": 0.5,
        "FadeOutTime": 0.25,
        "Parameters": [
            { "Id": "ParamMouthForm", "Value": 1.0, "Blend": "Overwrite" },
            { "Id": "ParamEyeLOpen", "Value": 0.5, "Blend": "Multiply" },
            { "Id": "ParamCheek", "Value": 0.2, "Blend": "Add" }
        ]
    }"#;

    #[test]
    fn accepts_a_valid_expression_and_reports_metadata() {
        let info = inspect_expression3(VALID.as_bytes()).unwrap();

        assert_eq!(info.kind, "Live2D Expression");
        assert_eq!(info.parameter_count, 3);
        assert_eq!(info.fade_in_seconds, 0.5);
        assert_eq!(info.fade_out_seconds, 0.25);
        assert_eq!(info.additive_count, 1);
        assert_eq!(info.multiply_count, 1);
        assert_eq!(info.overwrite_count, 1);
    }

    #[test]
    fn applies_default_fade_times_like_the_runtime() {
        let info = inspect_expression3(
            r#"{"Type":"Live2D Expression","Parameters":[{"Id":"ParamA","Value":1.0}]}"#.as_bytes(),
        )
        .unwrap();

        assert_eq!(info.fade_in_seconds, 1.0);
        assert_eq!(info.fade_out_seconds, 1.0);
        assert_eq!(info.additive_count, 1);
    }

    #[test]
    fn strips_a_utf8_bom() {
        let mut data = vec![0xEF, 0xBB, 0xBF];
        data.extend_from_slice(VALID.as_bytes());
        assert!(inspect_expression3(&data).is_ok());
    }

    #[test]
    fn rejects_invalid_json_and_empty_parameters() {
        assert!(inspect_expression3(b"{ not json").is_err());

        let no_parameters = br#"{"Type":"Live2D Expression","Parameters":[]}"#;
        let error = inspect_expression3(no_parameters).unwrap_err();
        assert!(error.contains("no parameters"));
    }

    #[test]
    fn rejects_non_finite_values_and_empty_ids() {
        let non_finite =
            br#"{"Type":"Live2D Expression","Parameters":[{"Id":"ParamA","Value":1e999}]}"#;
        assert!(inspect_expression3(non_finite).is_err());

        let empty_id = br#"{"Type":"Live2D Expression","Parameters":[{"Id":"  ","Value":1.0}]}"#;
        let error = inspect_expression3(empty_id).unwrap_err();
        assert!(error.contains("empty id"));
    }

    #[test]
    fn rejects_oversized_input_before_parsing() {
        let data = vec![b' '; MAX_EXPRESSION_FILE_BYTES + 1];
        let error = inspect_expression3(&data).unwrap_err();
        assert!(error.contains("too large"));
    }

    #[test]
    fn rejects_too_many_parameters() {
        let parameters = (0..MAX_EXPRESSION_PARAMETERS + 1)
            .map(|index| format!(r#"{{"Id":"Param{index}","Value":1.0}}"#))
            .collect::<Vec<_>>()
            .join(",");
        let data = format!(r#"{{"Type":"Live2D Expression","Parameters":[{parameters}]}}"#);

        let error = inspect_expression3(data.as_bytes()).unwrap_err();
        assert!(error.contains("too many parameters"));
    }
}
