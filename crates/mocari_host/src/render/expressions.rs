//! Loading Cubism `exp3.json` expressions declared by a `*.model3.json`.
//!
//! The runtime side of expressions (parsing, fade-in/out, blending, and the
//! per-frame manager) lives in the vendored Mocari crate. This module only
//! turns a model's `FileReferences.Expressions` list into cacheable
//! [`Expression3`] values, with the same "one bad entry never fails the
//! model" policy the motion groups use.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use mocari::expression::load_expression;
use mocari::json::{Expression3, Model3};

use crate::render::expression_import::ImportedExpression;
use crate::render::motion_import::normalize_group_name;

/// Upper bound on a single `exp3.json` file.
///
/// An expression is a flat parameter list; real files are a few kilobytes.
/// The cap keeps a hostile or corrupt model from turning a model load into a
/// large allocation before the parser ever sees the bytes.
pub const MAX_EXPRESSION_BYTES: u64 = 1024 * 1024;

/// Upper bound on the number of expressions loaded from one model.
///
/// A `model3.json` is small, but nothing stops a crafted package from listing
/// tens of thousands of entries (all pointing at one file) and turning a model
/// load into a long read/parse loop. Beyond the cap the remaining entries are
/// ignored with one warning.
pub const MAX_EXPRESSIONS: usize = 1024;

/// Where a loaded expression came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpressionSource {
    /// Declared by the model's own `model3.json`.
    Model,
    /// Supplied by the app-private expression library.
    Imported,
}

/// One `exp3.json` loaded from a model's own `Expressions` list or from the
/// imported expression library.
#[derive(Debug, Clone)]
pub struct LoadedExpression {
    name: String,
    expression: Expression3,
    source: ExpressionSource,
}

impl LoadedExpression {
    pub(crate) fn new(name: String, expression: Expression3, source: ExpressionSource) -> Self {
        Self {
            name,
            expression,
            source,
        }
    }

    /// Display name declared by `model3.json` or chosen at import time.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Parsed expression data, cloned when the manager starts a new player.
    pub fn expression(&self) -> &Expression3 {
        &self.expression
    }

    /// Whether the model itself declared this expression.
    pub fn source(&self) -> ExpressionSource {
        self.source
    }
}

/// Result of loading a model's expressions.
#[derive(Debug, Default)]
pub struct LoadedExpressions {
    /// Successfully parsed expressions, in `model3.json` order.
    pub expressions: Vec<LoadedExpression>,
    /// Human-readable reasons entries were skipped. Never fatal.
    pub warnings: Vec<String>,
}

/// Load every expression declared by `model`.
///
/// `base` is the directory of the `*.model3.json` file; expression paths are
/// resolved relative to it. Entries with empty names, duplicate names,
/// absolute or parent-directory paths, oversized files, or invalid JSON are
/// skipped and reported in [`LoadedExpressions::warnings`].
pub fn load_expressions(model: &Model3, base: &Path) -> LoadedExpressions {
    let mut loaded = LoadedExpressions::default();
    // Several names may point at one file; parse it once and clone the result.
    let mut parsed: std::collections::HashMap<PathBuf, Expression3> =
        std::collections::HashMap::new();
    for reference in model.expressions() {
        if loaded.expressions.len() >= MAX_EXPRESSIONS {
            loaded.warnings.push(format!(
                "model declares more than {MAX_EXPRESSIONS} expressions; the rest are ignored"
            ));
            break;
        }
        let name = reference.name().trim();
        if name.is_empty() {
            loaded.warnings.push(format!(
                "expression file `{}` has an empty name; skipped",
                reference.file()
            ));
            continue;
        }
        if loaded
            .expressions
            .iter()
            .any(|expression| expression.name == name)
        {
            loaded
                .warnings
                .push(format!("duplicate expression name `{name}`; skipped"));
            continue;
        }
        let Some(path) = expression_path(base, reference.file()) else {
            loaded.warnings.push(format!(
                "expression `{name}` has an unusable path `{}`; skipped",
                reference.file()
            ));
            continue;
        };
        match std::fs::metadata(&path) {
            Ok(metadata) if !metadata.is_file() => {
                loaded.warnings.push(format!(
                    "expression `{name}` is not a file: {}",
                    path.display()
                ));
                continue;
            }
            Ok(metadata) if metadata.len() > MAX_EXPRESSION_BYTES => {
                loaded.warnings.push(format!(
                    "expression `{name}` is {} bytes, over the {MAX_EXPRESSION_BYTES} byte cap; skipped",
                    metadata.len()
                ));
                continue;
            }
            Ok(_) => {}
            Err(error) => {
                loaded
                    .warnings
                    .push(format!("expression `{name}` is missing: {error}"));
                continue;
            }
        }
        match parsed.get(&path) {
            Some(expression) => loaded.expressions.push(LoadedExpression::new(
                name.to_string(),
                expression.clone(),
                ExpressionSource::Model,
            )),
            None => match load_expression(&path) {
                Ok(expression) => {
                    parsed.insert(path, expression.clone());
                    loaded.expressions.push(LoadedExpression::new(
                        name.to_string(),
                        expression,
                        ExpressionSource::Model,
                    ));
                }
                Err(error) => loaded
                    .warnings
                    .push(format!("expression `{name}` failed to parse: {error}")),
            },
        }
    }
    loaded
}

/// Merge the app-private expression library into the model's own expressions.
///
/// The model's expressions always win: an imported name that collides with a
/// native one (case-insensitively) is skipped, so importing can never rename
/// or hide what the artist declared. Every failure is a warning for the UI;
/// the model keeps loading and the surviving imported expressions stay usable.
///
/// The display-name rules are the same ones motion groups use
/// ([`normalize_group_name`]): trimmed, 1-64 characters, no separators or
/// control characters.
pub fn merge_imported_expressions(
    native: Vec<LoadedExpression>,
    imported: &[ImportedExpression],
    warnings: &mut Vec<String>,
) -> Vec<LoadedExpression> {
    let mut merged = native;
    let mut used: HashSet<String> = merged.iter().map(|item| item.name.to_lowercase()).collect();

    for entry in imported {
        if merged.len() >= MAX_EXPRESSIONS {
            warnings.push(format!(
                "model already has {MAX_EXPRESSIONS} expressions; remaining imported entries are ignored"
            ));
            break;
        }
        let Some(name) = normalize_group_name(&entry.name) else {
            warnings.push(format!(
                "ignored imported expression with invalid name {:?}",
                entry.name
            ));
            continue;
        };
        let key = name.to_lowercase();
        if used.contains(&key) {
            warnings.push(format!(
                "ignored imported expression '{name}': name already exists"
            ));
            continue;
        }
        let path = Path::new(&entry.file);
        match std::fs::metadata(path) {
            Ok(metadata) if !metadata.is_file() => {
                warnings.push(format!("ignored imported expression '{name}': not a file"));
                continue;
            }
            Ok(metadata) if metadata.len() > MAX_EXPRESSION_BYTES => {
                warnings.push(format!(
                    "ignored imported expression '{name}': larger than the {MAX_EXPRESSION_BYTES} byte cap"
                ));
                continue;
            }
            Ok(_) => {}
            Err(_) => {
                warnings.push(format!(
                    "ignored imported expression '{name}': file is missing"
                ));
                continue;
            }
        }
        match load_expression(path) {
            Ok(expression) => {
                used.insert(key);
                merged.push(LoadedExpression::new(
                    name,
                    expression,
                    ExpressionSource::Imported,
                ));
            }
            Err(error) => warnings.push(format!(
                "could not load imported expression '{name}': {error}"
            )),
        }
    }
    merged
}

/// Resolve a `model3.json` expression path against the model directory.
///
/// Only plain relative paths are accepted: an absolute path, a drive prefix,
/// a root, or any `..` component is rejected so a downloaded package cannot
/// point the loader outside its own model folder.
fn expression_path(base: &Path, file: &str) -> Option<PathBuf> {
    let relative = Path::new(file);
    if relative.as_os_str().is_empty() {
        return None;
    }
    if relative.is_absolute() {
        return None;
    }
    if relative.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return None;
    }
    Some(base.join(relative))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const EXPRESSION: &str = r#"{
        "Type": "Live2D Expression",
        "FadeInTime": 0.5,
        "FadeOutTime": 0.25,
        "Parameters": [
            { "Id": "ParamMouthForm", "Value": 1.0, "Blend": "Overwrite" }
        ]
    }"#;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mocari_host_expressions_{tag}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_expression(dir: &Path, relative: &str, contents: &str) -> PathBuf {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let mut file = std::fs::File::create(&path).unwrap();
        file.write_all(contents.as_bytes()).unwrap();
        path
    }

    fn model_with_expressions(entries: &[(&str, &str)]) -> Model3 {
        let entries = entries
            .iter()
            .map(|(name, file)| format!(r#"{{"Name": "{name}", "File": "{file}"}}"#))
            .collect::<Vec<_>>()
            .join(",");
        let json = format!(
            r#"{{
                "Version": 3,
                "FileReferences": {{
                    "Moc": "model.moc3",
                    "Textures": [],
                    "Expressions": [{entries}]
                }}
            }}"#
        );
        Model3::from_json_str(&json).unwrap()
    }

    #[test]
    fn loads_declared_expressions_in_model_order() {
        let dir = temp_dir("loads");
        write_expression(&dir, "expressions/smile.exp3.json", EXPRESSION);
        let model = model_with_expressions(&[("smile", "expressions/smile.exp3.json")]);

        let loaded = load_expressions(&model, &dir);

        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(loaded.expressions.len(), 1);
        assert_eq!(loaded.expressions[0].name(), "smile");
        assert_eq!(
            loaded.expressions[0].expression().parameters()[0].id(),
            "ParamMouthForm"
        );
    }

    #[test]
    fn rejects_paths_that_escape_the_model_directory() {
        let dir = temp_dir("escape");
        let outside = dir.parent().unwrap().join("outside.exp3.json");
        let absolute = outside.to_string_lossy().replace('\\', "/");
        let model = model_with_expressions(&[
            ("absolute", &absolute),
            ("parent", "expressions/../../outside.exp3.json"),
        ]);

        let loaded = load_expressions(&model, &dir);

        assert!(loaded.expressions.is_empty());
        assert_eq!(loaded.warnings.len(), 2);
        assert!(loaded.warnings[0].contains("unusable path"));
        assert!(loaded.warnings[1].contains("unusable path"));
    }

    #[test]
    fn skips_broken_entries_without_failing_the_rest() {
        let dir = temp_dir("broken");
        write_expression(&dir, "expressions/good.exp3.json", EXPRESSION);
        write_expression(&dir, "expressions/bad.exp3.json", "{ not json");
        let model = model_with_expressions(&[
            ("missing", "expressions/missing.exp3.json"),
            ("bad", "expressions/bad.exp3.json"),
            ("good", "expressions/good.exp3.json"),
            ("", "expressions/empty-name.exp3.json"),
        ]);

        let loaded = load_expressions(&model, &dir);

        assert_eq!(loaded.expressions.len(), 1);
        assert_eq!(loaded.expressions[0].name(), "good");
        assert_eq!(loaded.warnings.len(), 3);
        assert!(loaded.warnings[0].contains("missing"));
        assert!(loaded.warnings[1].contains("failed to parse"));
        assert!(loaded.warnings[2].contains("empty name"));
    }

    #[test]
    fn duplicate_names_keep_the_first_entry() {
        let dir = temp_dir("duplicates");
        write_expression(&dir, "expressions/first.exp3.json", EXPRESSION);
        write_expression(&dir, "expressions/second.exp3.json", EXPRESSION);
        let model = model_with_expressions(&[
            ("same", "expressions/first.exp3.json"),
            ("same", "expressions/second.exp3.json"),
        ]);

        let loaded = load_expressions(&model, &dir);

        assert_eq!(loaded.expressions.len(), 1);
        assert_eq!(loaded.warnings.len(), 1);
        assert!(loaded.warnings[0].contains("duplicate expression name `same`"));
    }

    #[test]
    fn caps_the_declared_expression_count() {
        let dir = temp_dir("count-cap");
        write_expression(&dir, "expressions/smile.exp3.json", EXPRESSION);
        let names: Vec<String> = (0..MAX_EXPRESSIONS + 7)
            .map(|index| format!("expression{index}"))
            .collect();
        let entries: Vec<(&str, &str)> = names
            .iter()
            .map(|name| (name.as_str(), "expressions/smile.exp3.json"))
            .collect();
        let model = model_with_expressions(&entries);

        let loaded = load_expressions(&model, &dir);

        assert_eq!(loaded.expressions.len(), MAX_EXPRESSIONS);
        assert_eq!(loaded.warnings.len(), 1);
        assert!(loaded.warnings[0].contains("more than"));
        // Every accepted entry parsed from the one shared file, so the cached
        // expression carries the file's parameters.
        assert_eq!(
            loaded.expressions.last().unwrap().expression().parameters()[0].id(),
            "ParamMouthForm"
        );
    }

    #[test]
    fn merges_imported_expressions_after_native_ones() {
        let dir = temp_dir("merge");
        write_expression(&dir, "expressions/smile.exp3.json", EXPRESSION);
        write_expression(&dir, "imported/wink.exp3.json", EXPRESSION);
        let model = model_with_expressions(&[("smile", "expressions/smile.exp3.json")]);
        let native = load_expressions(&model, &dir).expressions;
        let imported = vec![
            ImportedExpression {
                name: "Wink".to_string(),
                file: dir.join("imported/wink.exp3.json").display().to_string(),
            },
            ImportedExpression {
                name: "Smile".to_string(),
                file: dir.join("imported/wink.exp3.json").display().to_string(),
            },
            ImportedExpression {
                name: "  ".to_string(),
                file: dir.join("imported/wink.exp3.json").display().to_string(),
            },
        ];

        let mut warnings = Vec::new();
        let merged = merge_imported_expressions(native, &imported, &mut warnings);

        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].name(), "smile");
        assert_eq!(merged[0].source(), ExpressionSource::Model);
        assert_eq!(merged[1].name(), "Wink");
        assert_eq!(merged[1].source(), ExpressionSource::Imported);
        assert_eq!(warnings.len(), 2);
        assert!(warnings[0].contains("name already exists"));
        assert!(warnings[1].contains("invalid name"));
    }

    #[test]
    fn imported_expression_with_a_missing_file_is_skipped() {
        let dir = temp_dir("merge-missing");
        let model = model_with_expressions(&[]);
        let native = load_expressions(&model, &dir).expressions;
        let imported = vec![ImportedExpression {
            name: "Gone".to_string(),
            file: dir.join("imported/gone.exp3.json").display().to_string(),
        }];

        let mut warnings = Vec::new();
        let merged = merge_imported_expressions(native, &imported, &mut warnings);

        assert!(merged.is_empty());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("file is missing"));
    }

    #[test]
    fn rejects_oversized_expression_files_before_parsing() {
        let dir = temp_dir("oversized");
        let path = dir.join("expressions/huge.exp3.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = std::fs::File::create(&path).unwrap();
        file.write_all(&vec![b' '; MAX_EXPRESSION_BYTES as usize + 1])
            .unwrap();
        let model = model_with_expressions(&[("huge", "expressions/huge.exp3.json")]);

        let loaded = load_expressions(&model, &dir);

        assert!(loaded.expressions.is_empty());
        assert_eq!(loaded.warnings.len(), 1);
        assert!(loaded.warnings[0].contains("over the"));
    }
}
