//! Real-model asset resolution for the local, ignored test suites.
//!
//! No model ships with this repository, so every test that needs a licensed
//! Cubism model is `#[ignore]`d and asks this module where the assets live.
//! Two sources are supported, in priority order:
//!
//! 1. **Environment variables** — `L2D_TEST_MODEL` (one `.model3.json`) and
//!    `L2D_STRESS_MODELS` (a `;`-separated list). They win over the file so a
//!    one-off run or a CI job stays explicit.
//! 2. **A local config file** — `test-models.json` at the repository root (or
//!    the path in `L2D_TEST_CONFIG`). It is git-ignored;
//!    `test-models.example.json` documents the keys. Point `directory` at a
//!    folder of models and every `*.model3.json` under it (bounded depth) is
//!    discovered, so a developer configures the asset location once instead of
//!    exporting variables in every shell.
//!
//! The vendored Mocari crate reads `L2D_TEST_MODEL` directly (upstream
//! contract, not patched), so `cargo run -p mocari_host --example test_models`
//! prints the resolved paths for shells that need to export them.
//!
//! Whole-corpus checks use [`try_sweep_model_paths`]: the same config, but
//! every model under `directory` instead of the narrowed test/stress
//! selection. [`try_sweep_selection`] also says whether the list came from a
//! `directory` scan or from the fallback keys. The `sweep_models` example
//! drives it and reports the resolver error as a usage failure instead of
//! panicking.
//!
//! Resolution is pure enough to test without a model or a GPU: [`resolve_with`]
//! takes the environment values and the directory to search as arguments.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// File name of the local, git-ignored config.
pub const CONFIG_FILE_NAME: &str = "test-models.json";

/// How many directory levels below `directory` are scanned for models.
///
/// A Live2D model usually sits one or two levels down
/// (`models/<model>/<model>.model3.json`); the bound keeps a mistyped config
/// from walking an entire drive.
const MAX_SCAN_DEPTH: usize = 4;

/// How many ancestor directories are searched for [`CONFIG_FILE_NAME`].
const MAX_CONFIG_SEARCH_DEPTH: usize = 5;

/// Environment inputs for [`resolve_with`].
///
/// Passed explicitly instead of read inside the resolver so tests can run in
/// parallel without mutating the process environment.
#[derive(Debug, Clone, Default)]
pub struct EnvSources {
    /// `L2D_TEST_CONFIG`: explicit config file path.
    pub config: Option<String>,
    /// `L2D_TEST_MODEL`: single model used by most gated tests.
    pub model: Option<String>,
    /// `L2D_STRESS_MODELS`: `;`-separated list for the reload stress test.
    pub stress: Option<String>,
}

impl EnvSources {
    /// Reads the three variables from the process environment.
    ///
    /// Empty or whitespace-only values are treated as unset, so
    /// `L2D_TEST_MODEL=""` falls back to the config file instead of failing.
    pub fn from_process() -> Self {
        let read = |name: &str| {
            std::env::var(name)
                .ok()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        Self {
            config: read("L2D_TEST_CONFIG"),
            model: read("L2D_TEST_MODEL"),
            stress: read("L2D_STRESS_MODELS"),
        }
    }
}

/// Paths resolved for the ignored test suites.
#[derive(Debug, Clone)]
pub struct TestModels {
    /// Config file that supplied the paths, when one was used.
    pub config: Option<PathBuf>,
    /// The single model used by most gated tests.
    pub model: PathBuf,
    /// Models for the reload stress test (always at least one).
    pub stress: Vec<PathBuf>,
}

/// Why the test-model resolution failed.
#[derive(Debug, thiserror::Error)]
pub enum TestModelError {
    #[error(
        "no test model configured: set L2D_TEST_MODEL, or add {CONFIG_FILE_NAME} \
         (copy test-models.example.json) with a \"directory\" or \"model\" entry"
    )]
    NotConfigured,
    #[error("cannot read test-model config {path}: {message}")]
    Config { path: PathBuf, message: String },
    #[error(
        "test-model config {path} lists no models: set \"directory\", \"model\", or \"stress\""
    )]
    EmptyConfig { path: PathBuf },
    #[error(
        "test-model config {path} points at {directory}, but no *.model3.json was found there"
    )]
    EmptyDirectory { path: PathBuf, directory: PathBuf },
    #[error("configured test model does not exist: {path}")]
    MissingModel { path: PathBuf },
}

/// Keys accepted by [`CONFIG_FILE_NAME`]. Unknown keys are rejected so a typo
/// (`directoy`) fails loudly instead of silently running without a model.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    /// Folder scanned for `*.model3.json` files.
    directory: Option<PathBuf>,
    /// Explicit single model.
    model: Option<PathBuf>,
    /// Explicit list for the stress test.
    stress: Option<Vec<PathBuf>>,
    /// Free-form note, ignored. Keeps `test-models.example.json` explaining
    /// itself without JSON comment syntax.
    #[serde(rename = "_comment", default)]
    #[allow(dead_code)]
    comment: Option<String>,
}

/// Resolves the configured test models from the process environment, searching
/// for [`CONFIG_FILE_NAME`] from the current directory upwards (normally the
/// repository root).
pub fn resolve() -> Result<TestModels, TestModelError> {
    resolve_with(&EnvSources::from_process(), &default_search_root())
}

/// Search root for the config file: the process's working directory.
///
/// Cargo runs tests and examples from the package directory, so walking up
/// still finds the repository root. A compile-time `CARGO_MANIFEST_DIR` would
/// instead name the machine that built the crate, which need not exist when the
/// binary runs elsewhere.
fn default_search_root() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Resolves the configured test models without touching the process
/// environment.
pub fn resolve_with(env: &EnvSources, search_root: &Path) -> Result<TestModels, TestModelError> {
    let (config_path, config) = load_config(env, search_root)?;
    // Paths inside the config are relative to the config file, not to whatever
    // directory the test runner happens to start in.
    let base = config_path.as_deref().and_then(Path::parent);

    let discovered = scan_config_directory(config.as_ref(), base);

    let model = env
        .model
        .as_deref()
        .map(PathBuf::from)
        .or_else(|| {
            config
                .as_ref()
                .and_then(|config| config.model.as_deref())
                .map(|path| anchor(base, path))
        })
        .or_else(|| discovered.first().cloned())
        .or_else(|| {
            config
                .as_ref()
                .and_then(|config| config.stress.as_deref())
                .and_then(|stress| stress.first())
                .map(|path| anchor(base, path))
        })
        .ok_or_else(|| match &config_path {
            Some(path) => {
                // Name the folder when the config did ask for one: a typo in
                // `directory` should not read as "you forgot every key".
                let directory = config
                    .as_ref()
                    .and_then(|config| config.directory.as_deref())
                    .map(|directory| anchor(base, directory));
                match directory {
                    Some(directory) => TestModelError::EmptyDirectory {
                        path: path.clone(),
                        directory,
                    },
                    None => TestModelError::EmptyConfig { path: path.clone() },
                }
            }
            None => TestModelError::NotConfigured,
        })?;

    let configured_stress: Vec<PathBuf> = config
        .as_ref()
        .and_then(|config| config.stress.as_deref())
        .map(|stress| {
            stress
                .iter()
                .map(|path| anchor(base, path))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    // The fallbacks are cheap value moves (the `discovered` clone is the only
    // real allocation), so build them eagerly instead of in lazy closures.
    let from_config = (!configured_stress.is_empty()).then_some(configured_stress);
    let from_scan = (!discovered.is_empty()).then_some(discovered.clone());
    let stress = env
        .stress
        .as_deref()
        .map(split_list)
        .filter(|list| !list.is_empty())
        .or(from_config)
        .or(from_scan)
        .unwrap_or_else(|| vec![model.clone()]);

    if !model.is_file() {
        return Err(TestModelError::MissingModel { path: model });
    }
    for path in &stress {
        if !path.is_file() {
            return Err(TestModelError::MissingModel { path: path.clone() });
        }
    }

    Ok(TestModels {
        config: config_path,
        model,
        stress,
    })
}

/// Path of the single test model, panicking with actionable guidance when
/// nothing is configured. Only for `#[ignore]`d tests, which fail either way.
pub fn test_model_path() -> PathBuf {
    match resolve() {
        Ok(models) => models.model,
        Err(error) => panic!("{error}"),
    }
}

/// Models for the reload stress test, panicking when nothing is configured.
pub fn stress_model_paths() -> Vec<PathBuf> {
    match resolve() {
        Ok(models) => models.stress,
        Err(error) => panic!("{error}"),
    }
}

/// Whole-corpus selection: the models to sweep and whether a `directory`
/// produced them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SweepSelection {
    /// Models to load, in sweep order.
    pub models: Vec<PathBuf>,
    /// `true` when no `directory` was configured and the other keys (the
    /// explicit model or stress list) stood in for the library scan.
    pub from_fallback: bool,
}

/// Every model discovered under the configured `directory`, for whole-corpus
/// sweeps (`crates/mocari_host/examples/sweep_models.rs`).
///
/// The explicit `model`/`stress` entries and the `L2D_TEST_MODEL` /
/// `L2D_STRESS_MODELS` overrides deliberately do not narrow the result: a sweep
/// answers "does the whole library load", not "does the selected test model
/// load".
///
/// Fallible on purpose: a sweep tool must report "nothing resolved" (and why)
/// instead of aborting through a panic, which a caller that silences panics
/// could turn into a silent failure.
pub fn try_sweep_model_paths() -> Result<Vec<PathBuf>, TestModelError> {
    try_sweep_selection().map(|selection| selection.models)
}

/// Same as [`try_sweep_model_paths`], but also reports whether the list came
/// from a real `directory` scan or from the fallback keys, so a tool can say
/// that it is sweeping a selection rather than a library.
pub fn try_sweep_selection() -> Result<SweepSelection, TestModelError> {
    sweep_selection_with(&EnvSources::from_process(), &default_search_root())
}

fn sweep_selection_with(
    env: &EnvSources,
    search_root: &Path,
) -> Result<SweepSelection, TestModelError> {
    let discovered = discover_models(env, search_root)?;
    if !discovered.is_empty() {
        return Ok(SweepSelection {
            models: discovered,
            from_fallback: false,
        });
    }
    Ok(SweepSelection {
        models: resolve_with(env, search_root)?.stress,
        from_fallback: true,
    })
}

/// Scans the config's `directory` only, so a corpus sweep covers the folder
/// rather than the entries the routine tests select.
fn discover_models(env: &EnvSources, search_root: &Path) -> Result<Vec<PathBuf>, TestModelError> {
    let (config_path, config) = load_config(env, search_root)?;
    let base = config_path.as_deref().and_then(Path::parent);
    Ok(scan_config_directory(config.as_ref(), base))
}

/// Models discovered under the config's `directory`, sorted; empty when the
/// config lists no directory.
fn scan_config_directory(config: Option<&ConfigFile>, base: Option<&Path>) -> Vec<PathBuf> {
    let Some(directory) = config.and_then(|config| config.directory.as_deref()) else {
        return Vec::new();
    };
    scan_directory(&anchor(base, directory))
}

/// Resolves a possibly-relative config path against the config file's folder.
fn anchor(base: Option<&Path>, path: &Path) -> PathBuf {
    match (base, path.is_absolute()) {
        (Some(base), false) => base.join(path),
        _ => path.to_path_buf(),
    }
}

/// Locates and parses the config file, if the search finds one.
fn load_config(
    env: &EnvSources,
    search_root: &Path,
) -> Result<(Option<PathBuf>, Option<ConfigFile>), TestModelError> {
    let config_path = locate_config(env, search_root)?;
    let config = match config_path.as_deref() {
        Some(path) => Some(read_config(path)?),
        None => None,
    };
    Ok((config_path, config))
}

/// Finds the config file: `L2D_TEST_CONFIG` when set, else the first
/// [`CONFIG_FILE_NAME`] walking up from `search_root`.
fn locate_config(env: &EnvSources, search_root: &Path) -> Result<Option<PathBuf>, TestModelError> {
    if let Some(explicit) = env.config.as_deref() {
        let path = PathBuf::from(explicit);
        if !path.is_file() {
            return Err(TestModelError::Config {
                path,
                message: "L2D_TEST_CONFIG does not point at a file".to_owned(),
            });
        }
        return Ok(Some(path));
    }
    let mut current = Some(search_root);
    for _ in 0..=MAX_CONFIG_SEARCH_DEPTH {
        let Some(directory) = current else {
            break;
        };
        let candidate = directory.join(CONFIG_FILE_NAME);
        if candidate.is_file() {
            return Ok(Some(candidate));
        }
        current = directory.parent();
    }
    Ok(None)
}

fn read_config(path: &Path) -> Result<ConfigFile, TestModelError> {
    let text = fs::read_to_string(path).map_err(|error| TestModelError::Config {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;
    serde_json::from_str(&text).map_err(|error| TestModelError::Config {
        path: path.to_path_buf(),
        message: error.to_string(),
    })
}

/// Collects `*.model3.json` files under `root`, sorted for determinism.
///
/// Unreadable entries are skipped: a config pointed at a folder with one
/// protected subfolder should still find the models next to it.
fn scan_directory(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![(root.to_path_buf(), 0usize)];
    while let Some((directory, depth)) = pending.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                if depth < MAX_SCAN_DEPTH {
                    pending.push((path, depth + 1));
                }
            } else if is_model3_json(&path) {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

fn is_model3_json(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.to_ascii_lowercase().ends_with(".model3.json"))
}

/// Splits a `;`-separated list, trimming blanks and dropping empty entries.
fn split_list(list: &str) -> Vec<PathBuf> {
    list.split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(PathBuf::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SCRATCH_ID: AtomicU32 = AtomicU32::new(0);

    /// Scratch directory that removes itself when the test ends.
    struct Scratch {
        path: PathBuf,
    }

    impl Scratch {
        fn new() -> Self {
            let id = SCRATCH_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "mocari-host-test-support-{}-{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create scratch directory");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }

        fn write(&self, relative: &str, contents: &str) -> PathBuf {
            let path = self.path.join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("create parent directory");
            }
            fs::write(&path, contents).expect("write scratch file");
            path
        }

        /// Writes the discovered config file.
        fn write_config(&self, body: &str) -> PathBuf {
            self.write(CONFIG_FILE_NAME, body)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    /// Turns a scratch path into a `/`-separated string so JSON needs no
    /// escapes on any platform.
    fn json_path(path: &Path) -> String {
        path.to_string_lossy().replace('\\', "/")
    }

    #[test]
    fn nothing_configured_reports_actionable_error() {
        let scratch = Scratch::new();
        let error = resolve_with(&EnvSources::default(), scratch.path()).unwrap_err();
        assert!(matches!(error, TestModelError::NotConfigured));
        let message = error.to_string();
        assert!(
            message.contains("L2D_TEST_MODEL") && message.contains(CONFIG_FILE_NAME),
            "the message must name both sources: {message}"
        );
    }

    #[test]
    fn directory_scan_discovers_sorted_models_and_feeds_the_stress_list() {
        let scratch = Scratch::new();
        scratch.write("models/zzz/zzz.model3.json", "{}");
        scratch.write("models/aaa/aaa.model3.json", "{}");
        // Non-model files inside the same tree are ignored.
        scratch.write("models/aaa/README.md", "not a model");
        scratch.write("models/aaa/aaa.moc3", "binary");
        scratch.write_config(&format!(
            "{{\"directory\": \"{}\"}}",
            json_path(&scratch.path().join("models"))
        ));

        let models = resolve_with(&EnvSources::default(), scratch.path()).unwrap();
        assert_eq!(
            models.model,
            scratch.path().join("models/aaa/aaa.model3.json"),
            "the first sorted model is the default single model"
        );
        assert_eq!(
            models.stress,
            vec![
                scratch.path().join("models/aaa/aaa.model3.json"),
                scratch.path().join("models/zzz/zzz.model3.json"),
            ]
        );
        assert_eq!(models.config, Some(scratch.path().join(CONFIG_FILE_NAME)));
    }

    #[test]
    fn a_single_model_entry_also_feeds_the_stress_list() {
        let scratch = Scratch::new();
        let model = scratch.write("models/one.model3.json", "{}");
        scratch.write_config(&format!("{{\"model\": \"{}\"}}", json_path(&model)));

        let models = resolve_with(&EnvSources::default(), scratch.path()).unwrap();
        assert_eq!(models.model, model);
        assert_eq!(models.stress, vec![model]);
    }

    #[test]
    fn explicit_stress_entries_override_the_directory_scan() {
        let scratch = Scratch::new();
        scratch.write("models/a/a.model3.json", "{}");
        let stress = scratch.write("models/b/b.model3.json", "{}");
        scratch.write_config(&format!(
            "{{\"directory\": \"{}\", \"stress\": [\"{}\"]}}",
            json_path(&scratch.path().join("models")),
            json_path(&stress)
        ));

        let models = resolve_with(&EnvSources::default(), scratch.path()).unwrap();
        assert_eq!(
            models.model,
            scratch.path().join("models/a/a.model3.json"),
            "the directory still decides the single model"
        );
        assert_eq!(models.stress, vec![stress]);
    }

    #[test]
    fn environment_variables_win_over_the_config_file() {
        let scratch = Scratch::new();
        scratch.write("models/a/a.model3.json", "{}");
        let override_model = scratch.write("override/o.model3.json", "{}");
        let override_stress_a = scratch.write("override/s1.model3.json", "{}");
        let override_stress_b = scratch.write("override/s2.model3.json", "{}");
        scratch.write_config(&format!(
            "{{\"directory\": \"{}\"}}",
            json_path(&scratch.path().join("models"))
        ));

        let env = EnvSources {
            config: None,
            model: Some(json_path(&override_model)),
            stress: Some(format!(
                " {} ;; {} ; ",
                json_path(&override_stress_a),
                json_path(&override_stress_b)
            )),
        };
        let models = resolve_with(&env, scratch.path()).unwrap();
        assert_eq!(models.model, override_model);
        assert_eq!(
            models.stress,
            vec![override_stress_a, override_stress_b],
            "blank entries in L2D_STRESS_MODELS are dropped"
        );
    }

    #[test]
    fn config_search_walks_up_from_a_nested_source_directory() {
        let scratch = Scratch::new();
        scratch.write("models/a/a.model3.json", "{}");
        scratch.write_config(&format!(
            "{{\"directory\": \"{}\"}}",
            json_path(&scratch.path().join("models"))
        ));

        // Mirrors cargo: the test binary runs from the crate directory, which sits
        // two levels below the repo root.
        let nested = scratch.path().join("crates/mocari_host");
        fs::create_dir_all(&nested).unwrap();
        let models = resolve_with(&EnvSources::default(), &nested).unwrap();
        assert_eq!(models.model, scratch.path().join("models/a/a.model3.json"));
    }

    #[test]
    fn relative_config_paths_resolve_against_the_config_file() {
        let scratch = Scratch::new();
        scratch.write("assets/a.model3.json", "{}");
        scratch.write_config("{\"model\": \"assets/a.model3.json\"}");

        let models = resolve_with(&EnvSources::default(), scratch.path()).unwrap();
        assert_eq!(models.model, scratch.path().join("assets/a.model3.json"));
    }

    #[test]
    fn an_explicit_config_path_is_honoured_and_must_exist() {
        let scratch = Scratch::new();
        let model = scratch.write("elsewhere/model.model3.json", "{}");
        let config = scratch.write(
            "custom-config.json",
            &format!("{{\"model\": \"{}\"}}", json_path(&model)),
        );

        let env = EnvSources {
            config: Some(json_path(&config)),
            ..EnvSources::default()
        };
        let models = resolve_with(&env, scratch.path()).unwrap();
        assert_eq!(models.config, Some(config));
        assert_eq!(models.model, model);

        let missing = EnvSources {
            config: Some(json_path(&scratch.path().join("nope.json"))),
            ..EnvSources::default()
        };
        assert!(matches!(
            resolve_with(&missing, scratch.path()),
            Err(TestModelError::Config { .. })
        ));
    }

    #[test]
    fn a_typo_in_the_config_is_rejected() {
        let scratch = Scratch::new();
        scratch.write_config("{\"directoy\": \"models\"}");
        let error = resolve_with(&EnvSources::default(), scratch.path()).unwrap_err();
        assert!(
            matches!(error, TestModelError::Config { .. }),
            "unknown keys must fail loudly, got {error:?}"
        );
    }

    #[test]
    fn an_empty_config_reports_what_to_add() {
        let scratch = Scratch::new();
        scratch.write_config("{}");
        let error = resolve_with(&EnvSources::default(), scratch.path()).unwrap_err();
        assert!(matches!(error, TestModelError::EmptyConfig { .. }));
        assert!(error.to_string().contains("directory"));
    }

    #[test]
    fn a_configured_model_that_is_missing_is_reported() {
        let scratch = Scratch::new();
        scratch.write_config("{\"model\": \"models/gone.model3.json\"}");
        let error = resolve_with(&EnvSources::default(), scratch.path()).unwrap_err();
        assert!(
            matches!(error, TestModelError::MissingModel { .. }),
            "got {error:?}"
        );
    }

    #[test]
    fn sweep_covers_the_whole_directory_even_when_the_routine_list_is_narrowed() {
        let scratch = Scratch::new();
        let first = scratch.write("models/a/a.model3.json", "{}");
        let narrowed = scratch.write("models/b/b.model3.json", "{}");
        scratch.write_config(&format!(
            "{{\"directory\": \"{}\", \"stress\": [\"{}\"]}}",
            json_path(&scratch.path().join("models")),
            json_path(&narrowed)
        ));
        // Neither the per-run override nor the config's explicit entries may
        // hide models from a corpus sweep.
        let env = EnvSources {
            model: Some(json_path(&narrowed)),
            stress: Some(json_path(&narrowed)),
            ..EnvSources::default()
        };

        assert_eq!(
            discover_models(&env, scratch.path()).unwrap(),
            vec![first, narrowed.clone()],
            "the sweep reports every discovered model, sorted"
        );
        assert_eq!(
            resolve_with(&env, scratch.path()).unwrap().stress,
            vec![narrowed],
            "routine resolution still honours the override"
        );
    }

    #[test]
    fn sweep_has_nothing_to_offer_without_a_directory() {
        let scratch = Scratch::new();
        scratch.write("models/a.model3.json", "{}");
        scratch.write_config("{\"model\": \"models/a.model3.json\"}");

        assert!(
            discover_models(&EnvSources::default(), scratch.path())
                .unwrap()
                .is_empty(),
            "a config without `directory` cannot describe a corpus"
        );
    }

    #[test]
    fn sweep_selection_falls_back_and_says_so_without_a_directory() {
        let scratch = Scratch::new();
        let model = scratch.write("models/one.model3.json", "{}");
        scratch.write_config(&format!("{{\"model\": \"{}\"}}", json_path(&model)));

        let selection = sweep_selection_with(&EnvSources::default(), scratch.path()).unwrap();
        assert_eq!(
            selection.models,
            vec![model],
            "without a directory the caller still gets a usable selection"
        );
        assert!(
            selection.from_fallback,
            "the caller must be able to say it is not sweeping a library"
        );
    }

    #[test]
    fn a_directory_selection_is_not_marked_as_a_fallback() {
        let scratch = Scratch::new();
        scratch.write("models/a/a.model3.json", "{}");
        scratch.write_config(&format!(
            "{{\"directory\": \"{}\"}}",
            json_path(&scratch.path().join("models"))
        ));

        let selection = sweep_selection_with(&EnvSources::default(), scratch.path()).unwrap();
        assert_eq!(
            selection.models,
            vec![scratch.path().join("models/a/a.model3.json")]
        );
        assert!(!selection.from_fallback);
    }

    #[test]
    fn sweep_selection_surfaces_a_broken_config_instead_of_panicking() {
        let scratch = Scratch::new();
        scratch.write_config("{\"directoy\": \"models\"}");

        assert!(
            matches!(
                sweep_selection_with(&EnvSources::default(), scratch.path()),
                Err(TestModelError::Config { .. })
            ),
            "the sweep example prints this error and exits 2"
        );
    }

    #[test]
    fn a_missing_directory_names_the_folder_instead_of_asking_for_keys() {
        let scratch = Scratch::new();
        scratch.write_config("{\"directory\": \"models\"}");

        let error = resolve_with(&EnvSources::default(), scratch.path()).unwrap_err();
        let message = error.to_string();
        assert!(
            matches!(error, TestModelError::EmptyDirectory { .. }),
            "a configured but empty directory is its own failure, got {error:?}"
        );
        assert!(
            message.contains("models"),
            "the error must name the folder the user configured: {message}"
        );
    }
}
