//! Guards the vendored Mocari tree against untracked edits.
//!
//! `third_party/mocari/VENDOR.lock` records the upstream baseline, the crate
//! checksum, and the SHA-256 of every vendored source file. A hand edit that
//! forgets to regenerate the lock fails this test, so every change to the
//! dependency is visible in review.
//!
//! Regenerate after an intentional change:
//!
//! ```text
//! UPDATE_VENDOR_MANIFEST=1 cargo test -p mocari_host --test vendor_manifest_test
//! ```
//!
//! See `docs/VENDORING.md` for the change and upgrade workflows.

use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Directories whose contents are part of the vendored dependency contract.
const HASHED_DIRS: [&str; 3] = ["src", "tests", "examples"];

/// Files at the vendor root that are also part of the contract.
///
/// `Cargo.lock` is included because a dependency bump inside the vendored crate
/// changes what CI compiles even when no source line moves.
const HASHED_ROOT_FILES: [&str; 2] = ["Cargo.toml", "Cargo.lock"];

/// Build output and VCS metadata may appear locally and are never hashed.
const SKIP_NAMES: [&str; 2] = ["target", ".git"];

/// Provenance keys the hand-maintained header must set.
const REQUIRED_HEADER_KEYS: [&str; 3] = ["baseline-version", "upstream-git-sha1", "crate-sha256"];

const MANIFEST_PATH: &str = "third_party/mocari/VENDOR.lock";
const REGENERATE_HINT: &str = "regenerate with `UPDATE_VENDOR_MANIFEST=1 cargo test \
     -p mocari_host --test vendor_manifest_test`, then review the VENDOR.lock diff";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn vendor_root() -> PathBuf {
    repo_root().join("third_party").join("mocari")
}

fn manifest_path() -> PathBuf {
    vendor_root().join("VENDOR.lock")
}

#[derive(Debug, Default)]
struct Manifest {
    /// Comment and blank lines that precede the hash entries, kept verbatim so
    /// the provenance block stays hand-maintained.
    header: Vec<String>,
    entries: BTreeMap<String, String>,
}

impl Manifest {
    fn parse(text: &str) -> Self {
        let mut manifest = Manifest::default();
        let mut in_header = true;
        for line in text.lines() {
            let trimmed = line.trim();
            if in_header && (trimmed.is_empty() || trimmed.starts_with('#')) {
                manifest.header.push(line.trim_end().to_string());
                continue;
            }
            in_header = false;
            if let Some(rest) = trimmed.strip_prefix("sha256 ") {
                let mut parts = rest.split_whitespace();
                if let (Some(hash), Some(path)) = (parts.next(), parts.next()) {
                    manifest.entries.insert(path.to_string(), hash.to_string());
                }
            }
        }
        // `render` adds the blank separator itself; keeping the file's trailing
        // blanks would grow the header by one line per regeneration.
        while manifest.header.last().is_some_and(String::is_empty) {
            manifest.header.pop();
        }
        manifest
    }

    fn header_value(&self, key: &str) -> Option<&str> {
        self.header.iter().find_map(|line| {
            let (name, value) = line.trim_start_matches('#').split_once('=')?;
            if name.trim() != key {
                return None;
            }
            Some(value.trim().trim_matches('"'))
        })
    }
}

fn collect_hashed_files(root: &Path) -> Vec<(String, PathBuf)> {
    let mut files = Vec::new();
    for dir in HASHED_DIRS {
        walk(&root.join(dir), dir, &mut files);
    }
    for name in HASHED_ROOT_FILES {
        files.push((name.to_string(), root.join(name)));
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));
    files
}

fn walk(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("read vendor directory {}: {error}", dir.display()))
        .map(|entry| entry.expect("read directory entry").path())
        .collect();
    entries.sort();

    for path in entries {
        let name = path
            .file_name()
            .expect("directory entry has a file name")
            .to_string_lossy()
            .into_owned();
        if SKIP_NAMES.contains(&name.as_str()) {
            continue;
        }
        let relative = format!("{prefix}/{name}");
        if path.is_dir() {
            walk(&path, &relative, out);
        } else if path.is_file() {
            out.push((relative, path));
        }
    }
}

fn sha256_hex(path: &Path) -> String {
    let bytes = fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    let digest = Sha256::digest(&bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn render(header: &[String], entries: &BTreeMap<String, String>) -> String {
    let mut text = String::new();
    let mut lines = header.iter().map(|line| line.as_str());
    for line in &mut lines {
        text.push_str(line);
        text.push('\n');
    }
    if !header.is_empty() {
        text.push('\n');
    }
    for (path, hash) in entries {
        text.push_str(&format!("sha256 {hash}  {path}\n"));
    }
    text
}

fn load_manifest() -> Manifest {
    let path = manifest_path();
    let text = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!("cannot read {}: {error}\n{REGENERATE_HINT}", path.display())
    });
    Manifest::parse(&text)
}

#[test]
fn vendor_provenance_header_is_complete() {
    let manifest = load_manifest();
    assert!(
        !manifest.entries.is_empty(),
        "{MANIFEST_PATH} has no sha256 entries; {REGENERATE_HINT}"
    );
    for key in REQUIRED_HEADER_KEYS {
        let value = manifest.header_value(key);
        assert!(
            value.is_some_and(|value| !value.is_empty()),
            "{MANIFEST_PATH} is missing provenance key `{key}` in its header comment"
        );
    }
}

#[test]
fn regenerating_the_manifest_keeps_the_header_stable() {
    let entries = BTreeMap::from([("src/lib.rs".to_string(), "00".repeat(32))]);
    // Files written by older versions carried one trailing blank per
    // regeneration; parsing must drop them instead of growing the header.
    let legacy = render(
        &[
            "# head".to_string(),
            String::new(),
            String::new(),
            String::new(),
        ],
        &entries,
    );

    let normalized = render(&Manifest::parse(&legacy).header, &entries);

    assert_eq!(normalized, render(&["# head".to_string()], &entries));
    assert_eq!(normalized.matches("\n\n").count(), 1);
}

#[test]
fn vendor_tree_matches_manifest() {
    let manifest = load_manifest();
    let actual: BTreeMap<String, String> = collect_hashed_files(&vendor_root())
        .into_iter()
        .map(|(relative, absolute)| (relative, sha256_hex(&absolute)))
        .collect();

    if std::env::var_os("UPDATE_VENDOR_MANIFEST").is_some() {
        fs::write(manifest_path(), render(&manifest.header, &actual)).expect("write VENDOR.lock");
        println!("wrote {} entries to {MANIFEST_PATH}", actual.len());
        return;
    }

    assert!(
        !manifest.entries.is_empty(),
        "{MANIFEST_PATH} has no sha256 entries; {REGENERATE_HINT}"
    );

    let modified: Vec<&String> = actual
        .iter()
        .filter(|(path, hash)| manifest.entries.get(*path) != Some(*hash))
        .map(|(path, _)| path)
        .collect();
    let added: Vec<&String> = actual
        .keys()
        .filter(|path| !manifest.entries.contains_key(*path))
        .collect();
    let removed: Vec<&String> = manifest
        .entries
        .keys()
        .filter(|path| !actual.contains_key(*path))
        .collect();

    if modified.is_empty() && added.is_empty() && removed.is_empty() {
        return;
    }

    let mut report = String::from("vendored Mocari tree drifted from VENDOR.lock:\n");
    for path in &modified {
        report.push_str(&format!("  modified: {path}\n"));
    }
    for path in &added {
        report.push_str(&format!("  added:    {path}\n"));
    }
    for path in &removed {
        report.push_str(&format!("  removed:  {path}\n"));
    }
    report.push_str(&format!(
        "\nIf the change is intentional, {REGENERATE_HINT}."
    ));
    panic!("{report}");
}
