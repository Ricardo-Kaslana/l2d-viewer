//! Sweep every model under the configured test directory and report failures.
//!
//! ```text
//! cargo run -p mocari_host --release --example sweep_models [--frames N]
//! ```
//!
//! The model list comes from the `directory` entry in the git-ignored
//! `test-models.json` (or `L2D_TEST_CONFIG`, or `L2D_TEST_MODEL` for a single
//! file); see `docs/MODELS.md`. Each model is loaded, briefly rendered, and
//! queried for its parameter and motion counts, so a compatibly broken file
//! fails here instead of in the viewer. `--frames N` renders `N` frames per
//! model instead of one, which also exercises the incremental mesh, glue, and
//! animator update path.
//!
//! Exit codes: `0` every model loaded, `1` at least one failed, `2` no GPU, no
//! models configured, or an unreadable/incomplete test-model config (the
//! resolver's message is printed). That makes the command usable as a corpus
//! gate, for example after adding a new library folder.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::time::Instant;

use mocari_host::frb_api::RendererHandle;
use mocari_host::render::renderer::Live2dRenderer;

/// Models above this load time are listed again in the summary: a slow outlier
/// is usually a heavier rig rather than a bug, but it is worth knowing.
const SLOW_MODEL_MS: u128 = 1500;

fn main() {
    let frames = frames_from_args();
    // Resolve before silencing panics: a bad config is a usage error that must
    // be printed, while a panic from an individual model is reported at the
    // call site below.
    let selection = match mocari_host::test_support::try_sweep_selection() {
        Ok(selection) => selection,
        Err(error) => {
            eprintln!("cannot resolve test models: {error}");
            std::process::exit(2);
        }
    };
    if selection.models.is_empty() {
        eprintln!("no models resolved: set \"directory\" in test-models.json");
        std::process::exit(2);
    }
    if selection.from_fallback {
        // Without a `directory` the sweep would otherwise look like a library
        // check while it only walks the explicitly configured models.
        println!(
            "no \"directory\" configured; sweeping the {} model(s) the other keys select",
            selection.models.len()
        );
    }
    let models = selection.models;
    println!("sweeping {} model(s), {frames} frame(s) each", models.len());

    // A failing model is one line in the report plus one entry in the summary.
    // The default hook would print a panic message and a backtrace per model
    // instead; the caught payload is reprinted below, so nothing is hidden.
    std::panic::set_hook(Box::new(|_| {}));

    let Some(mut handle) = new_handle() else {
        eprintln!("no GPU adapter available for the offscreen renderer");
        std::process::exit(2);
    };

    let started = Instant::now();
    let total = models.len();
    let mut loaded = 0usize;
    let mut failures: Vec<(String, String)> = Vec::new();
    let mut slow: Vec<(String, u128)> = Vec::new();

    for (index, path) in models.iter().enumerate() {
        let label = model_label(path);
        let started_model = Instant::now();
        match probe(&mut handle, path, frames) {
            Ok((version, motion_groups, parameters)) => {
                loaded += 1;
                let millis = started_model.elapsed().as_millis();
                println!(
                    "[{}/{}] ok   {label} v{version} motions={motion_groups} \
                     parameters={parameters} {millis}ms",
                    index + 1,
                    total
                );
                if millis >= SLOW_MODEL_MS {
                    slow.push((label, millis));
                }
            }
            Err(reason) => {
                println!("[{}/{}] FAIL {label}: {reason}", index + 1, total);
                failures.push((label.clone(), reason));
                // A failed load can leave the renderer lock poisoned or its
                // stage half rebuilt. Start over so one model cannot fail the
                // rest of the sweep.
                match new_handle() {
                    Some(replacement) => handle = replacement,
                    None => {
                        eprintln!("lost the GPU adapter after {label}; stopping");
                        std::process::exit(2);
                    }
                }
            }
        }
    }

    println!(
        "\n{} of {total} model(s) loaded in {:.1}s",
        loaded,
        started.elapsed().as_secs_f64()
    );
    for (label, reason) in &failures {
        println!("  failed: {label}: {reason}");
    }
    for (label, millis) in &slow {
        println!("  slow:   {label}: {millis}ms");
    }

    if !failures.is_empty() {
        std::process::exit(1);
    }
}

/// Loads one model, renders `frames` frames, and reports what the manifest
/// declared.
fn probe(
    handle: &mut RendererHandle,
    path: &Path,
    frames: u32,
) -> Result<(u32, usize, usize), String> {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let info = handle.load_model(path.to_string_lossy().to_string(), Vec::new(), Vec::new())?;
        let groups = handle
            .get_motion_groups()
            .map_err(|error| error.to_string())?;
        let parameters = handle.get_parameters().map_err(|error| error.to_string())?;
        // Repeated frames advance the animator and run the incremental mesh,
        // glue, and part-opacity update path, which a single frame after load
        // can skip.
        for _ in 0..frames {
            handle
                .render_to_texture()
                .map_err(|error| error.to_string())?;
        }
        Ok::<_, String>((info.version, groups.len(), parameters.len()))
    }));

    match result {
        Ok(outcome) => outcome,
        // `catch_unwind` returns the payload; a panic during load is a failure
        // of that model, not of the sweep.
        Err(payload) => Err(panic_message(payload.as_ref())),
    }
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        return (*message).to_owned();
    }
    if let Some(message) = payload.downcast_ref::<String>() {
        return message.clone();
    }
    "panicked".to_owned()
}

/// Reads `--frames <n>` (default 1); anything else is a usage error so a typo
/// cannot silently sweep with the default.
fn frames_from_args() -> u32 {
    let mut args = std::env::args().skip(1);
    let mut frames = 1;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--frames" => match args.next().and_then(|value| value.parse::<u32>().ok()) {
                Some(value) if value > 0 => frames = value,
                _ => {
                    eprintln!("--frames needs a positive integer");
                    std::process::exit(2);
                }
            },
            _ => {
                eprintln!("unknown argument: {arg}\nusage: sweep_models [--frames <n>]");
                std::process::exit(2);
            }
        }
    }
    frames
}

/// Human-readable name for a model: the containing folder, which is how Live2D
/// libraries are laid out, else the file name, else the whole path.
fn model_label(path: &Path) -> String {
    path.parent()
        .and_then(Path::file_name)
        .or_else(|| path.file_name())
        .map_or_else(
            || path.to_string_lossy().into_owned(),
            |name| name.to_string_lossy().into_owned(),
        )
}

fn new_handle() -> Option<RendererHandle> {
    let renderer = pollster::block_on(Live2dRenderer::new_headless()).ok()?;
    let handle = RendererHandle::new(renderer);
    // A typical viewer window; the sweep only needs a valid offscreen target.
    let _ = handle.set_window_size(512, 512);
    Some(handle)
}
