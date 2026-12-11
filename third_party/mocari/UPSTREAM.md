# Vendored Mocari

This directory is a modified copy of the `mocari` crate.

Read `docs/VENDORING.md` before changing or upgrading it: that document is the
policy (attribution, ledger, workflows, gates), while this file keeps the
concrete patch notes.

- Upstream repository: <https://github.com/Eatgrapes/Mocari>
- Baseline: crates.io `mocari` 0.4.0, git
  `0a5f39647c9ea8c299d6c284d5f26e824bf76716`, crate SHA-256
  `bbcaf6c7d9f1c750fd4f4d591912dc512f993ea7dc555afa4080d3767ee14173`
- License: MIT, Copyright (c) 2026 Eatgrapes (`LICENSE` in this directory)
- Why vendored: the application needs behavior that is not present in the
  released 0.4.0 crate. The root `Cargo.toml` redirects the dependency with
  `[patch.crates-io]`.

## Provenance ledger

`VENDOR.lock` in this directory records the baseline and the SHA-256 of every
hashed file. `crates/mocari_host/tests/vendor_manifest_test.rs` fails when the
tree no longer matches. After an intentional change:

```bash
UPDATE_VENDOR_MANIFEST=1 cargo test -p mocari_host --test vendor_manifest_test
```

Regenerate the lock in the same change as the code edit, and record the intent
here when it changes behavior.

## Patch set

Stage 1: the tree is a build product of the pinned crate plus `patches/series`.

```bash
bash scripts/vendor-mocari.sh --verify   # compare the committed tree with the series
bash scripts/vendor-mocari.sh            # rebuild the tree in place
```

`scripts/vendor-mocari.ps1` is the PowerShell equivalent. The pristine crate is
committed at `upstream/mocari-0.4.0.crate`, so replay is hermetic; pass
`--crate <path>` to use another archive. Patches apply to the LF-normalized
crate because upstream ships a few CRLF files.

| Patch | Scope | Tests | Upstream |
| --- | --- | --- | --- |
| `0001-asset-gated-test-fixtures` | `test_support.rs`, test modules | vendor lib tests | local-only (test hygiene) |
| `0002-build-metadata` | `Cargo.toml`, `Cargo.lock` | `cargo check --lib` | local-only (packaging) |
| `0003-negative-mask-placeholders` | `moc3/drawable.rs` | `tests/moc3_art_meshes.rs` | local-only |
| `0004-renderer-buffer-uploads` | `render/**` | vendor lib tests; host renderer | local-only (performance) |
| `0005-mesh-slot-evaluation` | `core/**`, `moc3/{keyform_bindings,deformers,parts,glues,mesh_build}.rs`, `runtime.rs` | model-free unit tests for the band boundary asymmetry, snap epsilon, and part-hide cascade; plus per-drawable differential | local-only; the out-of-range half is the first upstream-PR candidate |
| `0006-incremental-mesh-update` | `moc3/dependency.rs`, `runtime.rs`, `glues`, `mesh_build`, `moc3/mod.rs` | `tests/incremental_update.rs` (`L2D_TEST_MODEL`) | local-only |

The fixture patch is first on purpose: upstream's own unit tests reference a
sample model the crate does not ship, so it has to land before every later
patch can keep `cargo test --lib` green.

Patch 0005 bundles the slot rewrite with the Cubism out-of-range semantics:
both rewrite the same evaluation functions, and a split would require a
non-building intermediate. The rationale is repeated in the patch header.

## Local modifications

### Cubism out-of-range disable semantics

The released runtime clamps a binding parameter to the nearest keyform when it
falls outside the keyform's key range. Cubism instead hides the affected art
mesh, part, or deformer (and cascades through the parent chain) when a bound
parameter is outside the key range plus/minus the decimal-place tolerance.
The local changes are concentrated in:

- `src/moc3/keyform_bindings.rs` (`snap_eps`, `band_out_of_range`)
- `src/moc3/mesh_build.rs`
- `src/moc3/parts.rs`
- `src/moc3/deformers.rs`
- `src/runtime.rs` (`part_drawable_opacity` must not use part keyform opacity)

Do not replace this with upstream behavior without re-running the per-drawable
ground-truth comparison described in
`docs/postmortem/2026-07-30-multi-variant-parts-visible.md`.

### Negative drawable-mask placeholders

Some exporters write `-1` in a drawable's mask list to mean "no mask".
`src/moc3/drawable.rs` drops negative indices before the renderer converts
them to drawable indices. Regression coverage lives in
`tests/moc3_art_meshes.rs`. See
`docs/postmortem/2026-08-01-invalid-mask-drawable-index.md`.

### Rendering and update performance

Behavior-preserving changes reduce per-frame allocations and uploads:

- `keyform_slots` returns a small inline buffer; `compose()` evaluates one
  slot set per deformer; warp grids accumulate from raw slices; deformer depth
  order is cached at parse time.
- `src/render/wgpu/buffers.rs` uses one shared vertex buffer and one
  `write_buffer` per dirty byte span; drawable metadata is updated in place.
- Model textures build a full mip chain with straight-alpha-weighted box
  filtering; samplers use trilinear minification.
- `src/runtime.rs`, `src/moc3/dependency.rs`, `src/moc3/mesh_build.rs`, and
  `src/moc3/glues.rs` implement dirty-flag incremental mesh updates with a
  full-update fallback. `tests/incremental_update.rs` is the ground-truth
  equivalence test.

### Local test assets

The repository does not distribute model assets. Tests that need a real model
read `L2D_TEST_MODEL` (a path to a `.model3.json`) and are ignored when the
variable is absent. The historical tests that expected a tracked sample under
`crates/mocari_host/assets/` have been made model-agnostic or removed. Tests
that still reference local sample-model names require the upstream sample
assets to be placed in the gitignored `third_party/mocari/assets/` directory.

## Upstream releases reviewed

Rehearsal numbers come from a throwaway three-way merge (old crate as base,
this tree as ours, new crate as theirs) with line endings normalized.

| Release | Published | Git SHA | Rehearsal result | Decision |
| --- | --- | --- | --- | --- |
| 0.4.1 | 2026-11-13 | `29a4792f…` | not rehearsed separately | folded into the 0.4.2 rehearsal |
| 0.4.2 | 2026-12-05 | `7146a333…` | 9 files, 44 conflict hunks | deferred; see `docs/STATUS.md` |

## Upgrading

Follow `docs/VENDORING.md` §11 (workflow B). The repository-specific steps are:

1. Rehearse first: download the target crate, diff it against the baseline, and
   run the three-way merge described above. Record conflicting files and hunk
   counts before opening a product branch.
2. Port changes into the series, never into the tree: edit the relevant
   `patches/NNNN-*.patch` (apply, edit, re-export with `git diff`, then refresh
   the patch header), run `scripts/vendor-mocari.sh`, and let the script
   rebuild `third_party/mocari`.
3. Re-apply or re-verify every modification above; do not silently take
   upstream clamping or mask handling.
4. Run `cargo test --manifest-path third_party/mocari/Cargo.toml --lib`.
5. With a real model supplied through `L2D_TEST_MODEL`, run
   `cargo test --manifest-path third_party/mocari/Cargo.toml --test incremental_update -- --ignored`.
6. Re-run the per-drawable differential check against a Cubism-compatible
   reference viewer for any multi-variant model.
7. Regenerate `VENDOR.lock` (baseline version, git SHA, crate checksum, hashes)
   and update this file with the new upstream version and any new deviations.
