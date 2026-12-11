//! Prints the model paths resolved for the ignored test suites.
//!
//! Most model-gated tests go through `mocari_host::test_support`, which reads
//! the git-ignored `test-models.json` as well as the environment variables. The
//! *vendored* Mocari crate cannot be changed (it reads `L2D_TEST_MODEL` itself,
//! upstream contract), so this example exists to feed that variable from the
//! same config:
//!
//! ```text
//! # bash
//! export L2D_TEST_MODEL="$(cargo run -q -p mocari_host --example test_models -- --model)"
//! cargo test --manifest-path third_party/mocari/Cargo.toml --lib -- --ignored --skip hiyori
//!
//! # PowerShell
//! $env:L2D_TEST_MODEL = (cargo run -q -p mocari_host --example test_models -- --model)
//! cargo test --manifest-path third_party/mocari/Cargo.toml --lib -- --ignored --skip hiyori
//! ```
//!
//! `--skip hiyori` is needed unless the upstream Hiyori sample assets are
//! placed under the git-ignored `third_party/mocari/assets/`; those two tests
//! read the files directly and ignore `L2D_TEST_MODEL`.
//!
//! Flags: `--model` (single path), `--stress` (`;`-joined list for
//! `L2D_STRESS_MODELS`), `--summary` (default). Exits 1 with the resolver's
//! message when nothing is configured.

use std::process::ExitCode;

use mocari_host::test_support::{self, TestModels};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mode = std::env::args().nth(1);
    let models = test_support::resolve().map_err(|error| error.to_string())?;
    match mode.as_deref() {
        None | Some("--summary") => print_summary(&models),
        Some("--model") => println!("{}", models.model.display()),
        Some("--stress") => println!("{}", join(&models.stress)),
        Some(other) => {
            return Err(format!(
                "unknown flag {other}: use --model, --stress, or --summary"
            ));
        }
    }
    Ok(())
}

fn print_summary(models: &TestModels) {
    match &models.config {
        Some(path) => println!("config: {}", path.display()),
        None => println!("config: none (environment variables only)"),
    }
    println!("model:  {}", models.model.display());
    println!("stress: {} model(s)", models.stress.len());
    for path in &models.stress {
        println!("  {}", path.display());
    }
}

fn join(paths: &[std::path::PathBuf]) -> String {
    paths
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(";")
}
