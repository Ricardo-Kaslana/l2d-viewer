# Vendored Mocari

This directory is a modified copy of the `mocari` crate.

Read `docs/VENDORING.md` before changing or upgrading it: that document is the
policy (attribution, ledger, workflows, gates), while this file keeps the
concrete patch notes.

- Upstream repository: <https://github.com/Eatgrapes/Mocari>
- Baseline: crates.io `mocari` 0.4.2, git
  `7146a333ed4926feff8a2da62da5eed7fc84c51e`, crate SHA-256
  `bbd5383908832a6d680f1c25d21055727cbd598d0b7b685ca767570b02535371`
- License: MIT, Copyright (c) 2026 Eatgrapes (`LICENSE` in this directory)
- Why vendored: the application needs behavior that is not present in the
  released 0.4.2 crate. The root `Cargo.toml` redirects the dependency with
  `[patch.crates-io]`.

0.4.2 absorbed most of what this tree used to carry locally (keyform slot
allocation, incremental mesh updates, the out-of-range disable mechanism,
deformer evaluation order, and renderer upload gating) and added offscreen
compositing, which the host now uses through `WgpuModelRenderer`. What remains
is small and listed below; the upgrade record at the end says what was dropped
on purpose.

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
committed at `upstream/mocari-0.4.2.crate`, so replay is hermetic; pass
`--crate <path>` to use another archive. Patches apply to the LF-normalized
crate because upstream ships a few CRLF files.

| Patch | Scope | Tests | Upstream |
| --- | --- | --- | --- |
| `0001-asset-gated-test-fixtures` | `test_support.rs`, four test modules | vendor lib tests (9 passed, 6 ignored) | local-only (test hygiene) |
| `0002-build-metadata` | `Cargo.toml` (`[workspace]` + hand manifest) | `cargo check --lib` | local-only (packaging) |
| `0003-negative-mask-placeholders` | `moc3/drawable.rs`, `tests/moc3_art_meshes.rs` | `drops_negative_mask_indices_from_drawable_mesh`, `drops_all_negative_masks_leaving_drawable_unmasked` | local-only |
| `0004-texture-mip-chain` | `render/wgpu/{texture,pipeline}.rs` | `texture::tests` (four unit tests, `--features wgpu`) | local-only (quality) |
| `0005-out-of-range-tolerance` | `core/keyforms.rs`, `moc3/{keyform_bindings,parts}.rs`, `runtime.rs` | four `keyform_bindings::tests`, `parts::out_of_range_part_hides_its_drawables` | local-only; upstream-PR candidate |
| `0006-degenerate-glue-entries` | `moc3/glues.rs` | `glues::tests::degenerate_self_glue_entries_are_skipped` | local-only (reference-runtime parity) |

Every patch is independently applicable and keeps `cargo check --lib` green;
no bundling exception is in force. The fixture patch is first so later stages
can keep `cargo test --lib` green without shipping model assets.

## Local modifications

### Cubism out-of-range: tolerance from parameter metadata

Upstream 0.4.2 implements the disable semantics itself: a keyform whose bound
parameter leaves the key range marks the art mesh or deformer inactive, and the
parent chain cascades. The remaining differences are:

- **Tolerance.** Upstream hard-codes `0.001`; the reference runtime derives it
  from the MOC3 parameter metadata as `10^-decimal_places`
  (`src/model.c:695`). `0005` reads section 55 (falling back to 3 when the
  section is absent) and passes the per-parameter epsilon into
  `compute_active_keyform_axis_interval` through `keyform_axis_in_range`.
- **Part level.** Upstream relies on the empty-slot list for art meshes and
  deformers, and deliberately does not apply part keyform opacity to rendering.
  A part whose own band is out of range therefore has no consumer upstream;
  `Moc3Parts::out_of_range` plus `ModelRuntime::part_drawable_opacity` supply
  the missing cascade, and `interpolate_opacity` returns 0 so pose selection
  agrees.
- **Boundary asymmetry.** Multi-key bands use a strict lower bound and an
  inclusive upper bound; single-key bands exclude both endpoints. Both the
  interval helper and `band_out_of_range` call the same predicate, so the
  comparison cannot drift between the mesh path and the part path. Do not
  "symmetrize" it; re-run the per-drawable differential instead.

Do not replace this with upstream behavior without re-running the per-drawable
ground-truth comparison described in
`docs/postmortem/2026-07-30-multi-variant-parts-visible.md`.

### Negative drawable-mask placeholders

Some exporters write `-1` in a drawable's mask list to mean "no mask".
`src/moc3/drawable.rs` drops negative indices before the renderer converts
them to drawable indices. Regression coverage lives in
`tests/moc3_art_meshes.rs`. See
`docs/postmortem/2026-08-01-invalid-mask-drawable-index.md`.

### Texture mip chain

`src/render/wgpu/texture.rs` builds a full mip chain at upload time with
straight-alpha weighted box filtering, and `pipeline.rs` samples trilinearly.
A plain average would bleed the color of fully transparent texels into edge
mips and produce dark fringes. Load-time only; no per-frame cost.

### Degenerate glue entries

Some exporters leave a glue entry whose two ends name the same drawable. The
entry has no effect and the reference runtime ignores it, but upstream rejects
the pair: `apply_glue_to_mesh_pair` returns `None` when `a == b`,
`ModelRuntime::new` propagates that through `update_meshes`, and
`load_model_runtime` reports the whole model as "failed to build drawable
meshes". `0006` skips such an entry before the intensity interpolation; the
private pair guard stays as its own contract check, and `connect_dependencies`
needs no change because a self-edge only makes a drawable depend on its own
update.

Evidence: in a local model corpus, 247 of 248 models loaded, and one model
failed only because glue index 3 names drawable 98 on both ends. With `0006` it
loads (motions=15, parameters=152) and the corpus is 248/248. The unit test
fails without the patch (`None` instead of `Some(())`); the corpus run is
asset-gated and local, driven by `crates/mocari_host/examples/sweep_models.rs`.

### Offscreen compositing (host integration, no vendor patch)

0.4.2 renders the model through `WgpuModelRenderer`: it owns mesh buffers,
clipping masks, nested offscreen layers, and the composite passes, and draws
everything into one target. `crates/mocari_host` now uses it instead of driving
the mask/model passes itself, so offscreen effects composite correctly and no
source drawable is drawn twice. The host still copies the private target into
the shared Windows texture once, preserving the ANGLE sampling invariant.

An earlier 0.4.2 revision of this tree carried a
`set_direct_drawable_rendering(true)` counter-patch that hid offscreen-owned
drawables; it was removed when the host adopted the compositing renderer.

### Behavior adopted from upstream 0.4.2 (do not re-patch)

- **Incremental mesh updates.** `Moc3MeshUpdateScratch` tracks parameter
  dependencies, part opacities, glue components, and a dirty flag per drawable;
  `tests/runtime.rs::incremental_glue_updates_match_fresh_instances_without_refreshing_every_mesh`
  is the equivalence test (asset-gated).
- **Deformer evaluation order** is computed at parse time
  (`parse::hierarchy_order`), replacing the local depth sort.
- **Renderer uploads** are gated by `Moc3DrawableMesh::vertex_revision` and
  `DrawableInfo::update`, replacing the local shared-vertex-buffer and
  byte-span diff design.
- **Keyform slots** are plain `Vec`s again. The local inline `SmallBuf` buffer
  was dropped with 0005: dirty tracking means slot evaluation no longer runs
  for every drawable every frame. Re-evaluate only if profiling shows a
  regression.

## Local test assets

The repository does not distribute model assets. Tests that need a real model
read `L2D_TEST_MODEL` (a path to a `.model3.json`) and are ignored when the
variable is absent. The historical tests that expected a tracked sample under
`crates/mocari_host/assets/` have been made model-agnostic or removed. Tests
that still reference local sample-model names require the upstream sample
assets to be placed in the gitignored `third_party/mocari/assets/` directory.

## Upgrade record: 0.4.0 → 0.4.2 (2026-12-11)

- **Rehearsal.** A throwaway three-way merge (0.4.0 as base, the old patched
  tree as ours, 0.4.2 as theirs) reported 9 conflicting files and 44 hunks.
  The number overstated the work: 0.4.2 already implements four of the
  mechanisms those patches carried — upload gating, the keyform slot rewrite,
  the out-of-range disable, and incremental mesh update — across three of the
  six patch files (`0004`, `0005`, `0006`), so a mechanical merge would have
  produced duplicate mechanisms rather than a port.
- **Method.** Curated re-application per patch on a scratch git history: the
  pristine 0.4.2 commit, then one commit per surviving patch, exported with
  `git diff` and replayed by `scripts/vendor-mocari.sh`. Conflicts never
  reached a non-building state; each stage keeps `cargo check --lib` green.
- **Result.** Six patches became five: two retired
  (`0004-renderer-buffer-uploads`, `0006-incremental-mesh-update`), one shrank
  to the tolerance and part-cascade delta (`0005`), and the mip chain survived
  as the new `0004`. Local delta is 595 inserted and 145 deleted lines across
  13 files, measured 2026-12-12 against the extracted crate over `src/`,
  `tests/`, `examples/`, and `Cargo.toml`, down from 1688 inserted lines at
  0.4.0.
- **After the port.** `0006-degenerate-glue-entries` was added on 2026-12-11
  from a corpus sweep finding, so the tree now carries six patches; the table
  above is the current list, this record is history.
- **Gates.** `bash scripts/vendor-mocari.sh --verify`,
  `cargo test --manifest-path third_party/mocari/Cargo.toml --lib` (9 passed,
  6 ignored), the manifest guard, `cargo test --workspace`, `cargo fmt --all`,
  and `cargo clippy --workspace --all-targets -- -D warnings` are green.
- **Not run here.** No licensed model was available, so the asset-gated
  vendor tests and the manual GPU/Android checks were not executed. See
  `docs/VENDORING.md` V8; record them before a release tag.

## Upstream releases reviewed

Rehearsal numbers come from a throwaway three-way merge (old crate as base,
this tree as ours, new crate as theirs) with line endings normalized.

| Release | Published | Git SHA | Rehearsal result | Decision |
| --- | --- | --- | --- | --- |
| 0.4.1 | 2026-11-13 | `29a4792f…` | folded into the 0.4.2 rehearsal | superseded by 0.4.2 |
| 0.4.2 | 2026-12-05 | `7146a333…` | 9 files, 44 conflict hunks; four mechanisms from three local patches absorbed | adopted 2026-12-11 |

Every 0.4.2 capability the Viewer needs is now in use: blend shapes are
evaluated inside the mesh build, offscreen compositing is driven through
`WgpuModelRenderer`, the motion manager and procedural controllers run through
`ModelAnimator`, and the host feeds `LookAt::set_target` with normalized pointer
positions (`crates/mocari_host/src/render/look_at.rs`). The parameter panel uses
`parameter_infos`, the normalized override API, and the repeat flags
(`set_parameter_repeat` / `set_model_repeat_override`). Lip sync and motion
events remain unexposed, and nothing here needs a vendor patch.

## Upgrading

Follow `docs/VENDORING.md` §11 (workflow B). The repository-specific steps are:

1. Rehearse first: download the target crate, diff it against the baseline, and
   run the three-way merge described above. Record conflicting files and hunk
   counts before opening a product branch.
2. Classify each surviving patch against the diff. If upstream absorbed a
   patch, delete it and record the absorbing commit or test here; do not keep a
   parallel implementation.
3. Port the rest into the series, never into the tree: edit the relevant
   `patches/NNNN-*.patch` (apply, edit, re-export with `git diff`, then refresh
   the patch header), run `scripts/vendor-mocari.sh`, and let the script
   rebuild `third_party/mocari`.
4. Re-apply or re-verify every modification above; do not silently take
   upstream clamping or mask handling.
5. Run `cargo test --manifest-path third_party/mocari/Cargo.toml --lib`.
6. With a real model supplied through `L2D_TEST_MODEL`, run the asset-gated
   tests, including
   `runtime::incremental_glue_updates_match_fresh_instances_without_refreshing_every_mesh`.
7. Re-run the per-drawable differential check against a Cubism-compatible
   reference viewer for any multi-variant model.
8. Regenerate `VENDOR.lock` (baseline version, git SHA, crate checksum, hashes)
   and update this file with the new upstream version and any new deviations.