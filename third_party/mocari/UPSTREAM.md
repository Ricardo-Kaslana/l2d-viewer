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
| `0001-asset-gated-test-fixtures` | `test_support.rs`, four test modules | vendor lib tests (9 passed, 8 ignored) | local-only (test hygiene) |
| `0002-build-metadata` | `Cargo.toml` (`[workspace]` + hand manifest) | `cargo check --lib` | local-only (packaging) |
| `0003-negative-mask-placeholders` | `moc3/drawable.rs`, `tests/moc3_art_meshes.rs` | `drops_negative_mask_indices_from_drawable_mesh`, `drops_all_negative_masks_leaving_drawable_unmasked` | local-only |
| `0004-texture-mip-chain` | `render/wgpu/{texture,pipeline}.rs` | `texture::tests` (four unit tests, `--features wgpu`) | local-only (quality) |
| `0005-out-of-range-tolerance` | `core/keyforms.rs`, `moc3/{keyform_bindings,parts}.rs`, `runtime.rs` | four `keyform_bindings::tests`, `parts::out_of_range_part_hides_its_drawables` | local-only; upstream-PR candidate |
| `0006-degenerate-glue-entries` | `moc3/glues.rs` | `glues::tests::degenerate_self_glue_entries_are_skipped` | local-only (reference-runtime parity) |
| `0007-motion-fade-saved-pose` | `animation.rs`, `motion.rs` | `animation::tests::a_looping_fade_blends_from_the_saved_pose_not_the_model_default`, `animation::tests::a_motion_change_keeps_channels_the_new_motion_does_not_drive` (asset-gated) | upstream-PR candidate |
| `0008-batched-vertex-uploads` | `render/wgpu/{buffers,draw}.rs`, `tests/wgpu_renderer.rs` | `buffers::tests::vertex_spans_are_contiguous_and_upload_aligned`, `buffers::tests::stage_vertex_update_reports_only_changed_bytes` | local-only (performance; upstream-issue candidate) |
| `0009-motion-meta-fade-times` | `json/motion3.rs`, `tests/motion3.rs` | `motion_fades_are_read_from_the_metadata_the_artist_authors` | upstream-PR candidate |
| `0010-serde-json-advisory` | `Cargo.toml`, `Cargo.lock` | `cargo deny check advisories` on the vendored manifest | upstream-PR candidate |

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

### Motion fades blend from the saved pose

`ModelAnimator::update` resets parameters and part opacities to the model
defaults before it applies motions, and `MotionPlayer::apply` interpolates each
fade weight against whatever value the runtime holds at that moment — the
defaults. A looping motion re-fades at every loop boundary
(`fade_start_time` returns the loop start), so an idle loop snapped the whole
model to its rest pose for one frame and eased back over the fade. Measured on
a local idle loop: `ParamAngleX` dropped from -3.47 to 0.00 at the boundary.
Models that hide a limb variant through `PartOpacity` curves or a pose group
showed the limb turning transparent and easing back in, which reads as a
playback defect that was not present before 0.4.2 began applying fades.

`0007` mirrors the reference runtime's `SaveParameters`/`LoadParameters` pair:
the animator keeps the parameter values, part opacities, and model opacity the
previous frame's motions produced, restores them after the reset, and saves
again right after `motions.apply`. Parameters come back wholesale, so a channel
the current motions leave alone keeps what the previous motion wrote instead of
snapping to the model default — the same reset used to pop a limb or the head
whenever a motion change moved to a file that animates fewer parameters. Part
opacities come back only for the parts an active motion drives
(`MotionManager::part_opacity_indices`), because pose groups own the rest and
re-evaluate them later in the update. The procedural controllers and physics
still start from the saved pose rather than from their own previous output, so
they cannot accumulate across frames.

Evidence: with the patch the same parameter stays continuous across the loop
boundary (-3.465 -> -3.465), and the part-opacity test holds inside 0.25..0.25
over two loop boundaries. Without it the same test ranges 0.25..1.0. For the
motion-change case a synthetic pair of motions, one driving only the first
parameter and the next only the second, keeps the first at its driven value with
the patch and reads the model default without it.

### Motion fade times follow the file metadata

`Motion3` resolved its fade times from a top-level `FadeInTime`/`FadeOutTime`
pair, but `motion3.json` v3 declares both inside `Meta`, so the top-level fields
were always absent and every motion fell back to the one-second default. Every
motion in a local 248-model corpus (6335 files) declares `0.0` for both, an
instant cut, so the viewer was blending motions the artist wrote as hard cuts —
and with a one-second crossfade the pose passes through values no motion keys.

The visible effect is a disappearing limb on models whose idle motions swap arm
variants through a parameter. On `feiteliedadi_4`, switching `idle2` (where
`ParamHandRREDisplay` holds 0.5) to `idle20` (0.0) hides the "redundant arm"
drawables at 0.5 and shows a different set at 0.0; the crossfade walked the
parameter through the interval where both sets are hidden, so the arm vanished
for 52 frames (0.87 s) and came back when the fade ended, in both directions.
Interrupting a motion lingered for a second for the same reason.

`0009` reads the fade pair from `Meta` (through `MotionMeta::fade_in_time` and
`MotionMeta::fade_out_time`), keeps the top-level pair as the fallback for older
files, and keeps the one-second default only for files that declare neither.
The same switch now swaps the arm at the switch frame: the hidden frame count
for the incoming variant drops from 52 to 0 at 60 fps.

### Batched vertex uploads

`WgpuMeshBuffers::update_drawables` issued one `Queue::write_buffer` per changed
drawable. An animated model changes several hundred drawables every frame, and
the submit overhead dwarfed the bytes: 502 writes cost 3.2 ms of CPU per frame
for an 878-drawable model at 1280x720, which raised the host frame cost from
~1.0 ms on the 0.4.0 renderer to 5.7 ms after adopting `WgpuModelRenderer`. A
2588-drawable model measured 12.0 ms/frame and visibly dropped frames.

`0008` packs every drawable into one model-wide vertex buffer, records the byte
span each drawable owns, keeps a shadow copy, encodes changed drawables into a
reused scratch buffer, skips the write when the bytes are unchanged, and issues
a single `write_buffer` covering the changed span per frame. Draws bind the
shared buffer through the drawable's slice. Frame cost after the patch: 3.6 ms
for 878 drawables and 3.6 ms for 2588 drawables (both 1280x720, headless).

This revives the byte-span idea of the retired `0004-renderer-buffer-uploads`
patch on top of 0.4.2's per-drawable revision gating; the two mechanisms
compose (gate first, batch second).

### serde_json advisory (RUSTSEC-2026-0659)

Upstream 0.4.2 pins `serde_json` 1.0.150. That release can build a non-UTF-8
error message when a JSON object is deserialized straight into a map with a bool
key type (`serde-rs/json#1364`), and `cargo deny check advisories` on the
vendored manifest fails on it. The application never uses that map shape, but
the release gate runs the check and a vendored tree should not carry a known
advisory. `0010` raises the manifest floor to 1.0.156, the first fixed release,
and re-resolves `Cargo.lock` to 1.0.157 — the version the workspace lock already
pins. No code changes; the runtime behavior is unchanged.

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
  `DrawableInfo::update`. That gate is kept; `0008` only batches the writes it
  lets through and drops the per-vertex byte scan, which measured slower than
  the upload it avoided.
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
  as the new `0004`. Local delta is 1085 inserted and 210 deleted lines across
  20 files, measured 2026-12-12 against the extracted crate over `src/`,
  `tests/`, `examples/`, and `Cargo.toml` — 595/145 across 13 files before
  `0007`, `0008`, and `0009` — down from 1688 inserted lines at 0.4.0.
- **After the port.** `0006-degenerate-glue-entries` was added on 2026-12-11
  from a corpus sweep finding, then `0007` (motion fades), `0008` (batched
  uploads), and `0009` (motion fade metadata) on 2026-12-12 from a playback and
  frame-rate report, and `0010` (serde_json advisory) on 2026-12-16 when the
  release gate ran the vendored deny check, so the tree carries ten patches; the
  table above is the current list, this record is history.
- **Gates.** `bash scripts/vendor-mocari.sh --verify`,
  `cargo test --manifest-path third_party/mocari/Cargo.toml --lib` (9 passed,
  8 ignored; 15 passed, 8 ignored with `--features wgpu`), the manifest guard,
  `cargo test --workspace`, `cargo fmt --all`, and
  `cargo clippy --workspace --all-targets -- -D warnings` are green.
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