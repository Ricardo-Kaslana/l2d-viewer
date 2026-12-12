# Vendored Dependency Policy

- **Status:** active
- **Applies to:** `third_party/mocari/` (vendored Mocari runtime) and any future
  vendored crate
- **Owner:** maintainers (`AGENTS.md`)
- **Review:** every upstream release, and at least once a quarter
- **Related:** `third_party/mocari/UPSTREAM.md` (concrete patch notes),
  `docs/ARCHITECTURE.md` (dependency boundaries), `docs/MODELS.md`,
  `docs/STATUS.md`, `AGENTS.md`

## 1. Why this exists

Mocari implements Cubism-compatible runtime semantics, so its behavior is part
of our product, not an implementation detail. Upstream ships often (19 crate
versions between June and December 2026) and does not publish a changelog, so
every upgrade is a code review by diff. At the same time, several local
modifications encode incident findings that upstream does not implement.

Without a written process, an upgrade degenerates into archaeology: someone
diffs a hand-edited tree against a downloaded tarball, guesses which lines are
local, and hopes the tests catch the rest. This document replaces that with
attribution, a repeatable workflow, and automated drift detection.

## 2. Scope and non-goals

In scope: the vendored tree, its provenance record, local modifications, and
upgrades against upstream releases.

Out of scope: ordinary crates.io dependencies (`wgpu`, `serde`, `flutter_rust_bridge`,
…), which keep normal caret ranges and lockfile discipline. Also out of scope:
shipping model assets, which `docs/MODELS.md` governs.

## 3. Vocabulary

| Term | Meaning |
| --- | --- |
| **Baseline** | A pristine upstream release: exact version, git SHA, crate SHA-256. |
| **Vendored tree** | `third_party/mocari/` as committed: baseline plus local modifications. |
| **Local modification** | Any deliberate delta against the baseline. |
| **Patch set** | The ordered, replayable representation of local modifications (stage 1). |
| **Drift** | The vendored tree differing from baseline plus declared modifications. |
| **Ledger** | `third_party/mocari/VENDOR.lock` plus the patch notes in `UPSTREAM.md`. |
| **Rehearsal** | A throwaway three-way merge that measures upgrade cost before committing to it. |

## 4. Invariants

Rules are numbered so reviews and postmortems can cite them.

- **V1 — Upstream is the default.** A local modification is allowed only when
  the solution cannot live in `crates/mocari_host/` and upstream does not
  already provide the behavior. Every modification ships with a test that
  fails without it.
- **V2 — Every line is attributable.** The tree is either reproducible from
  baseline plus patch set (stage 1), or matches the ledger exactly (stage 0).
  There is no third state.
- **V3 — The ledger never lags the tree.** A vendor edit, its tests, the
  `VENDOR.lock` regeneration, and the `UPSTREAM.md` row land in one commit or
  one reviewable series.
- **V4 — No silent upstream inheritance.** On every upgrade, each previously
  patched site is re-verified against the Cubism reference behavior. "Upstream
  changed it" is not a resolution by itself.
- **V5 — Provenance is pinned.** Version plus git SHA plus crate checksum. No
  branch refs, no floating git dependencies, no lockfile churn taken on trust.
- **V6 — Business logic stays in the host.** The vendored crate carries model
  and rendering semantics only. App behavior (fitting, gestures, frame
  lifecycle, platform surfaces) belongs to `crates/mocari_host/`.
- **V7 — Compliance holds.** `LICENSE` and copyright notices stay intact,
  nothing is published to crates.io, and the public-tree check passes. Its
  allowlist covers only documented placeholder paths and the local index ignore
  entry (section 13).
- **V8 — Evidence matches the layer.** A model-less CI run is not evidence of
  GPU or real-model coverage; those gates are recorded manually.

## 5. Maturity stages

| Stage | Delta representation | Upgrade cost | Status |
| --- | --- | --- | --- |
| **S0** | Inline hand-edited tree, pinned by `VENDOR.lock`, described in `UPSTREAM.md` | High: the delta has no identity, conflicts cannot be attributed | superseded 2026-12-11 |
| **S1** | `third_party/mocari/patches/NNNN-*.patch` + `series`, tree rebuilt by `scripts/vendor-mocari.*` | Medium: conflicts land on a named patch | **current** |
| **S2** | Same as S1, with every local patch having an upstream issue or PR, and ≤ 2 remaining | Low | long-term |
| **S3** | Dedicated fork with allocated maintenance budget | Highest, explicit decision | escape hatch |

The project is at **S1**: nine patches on the 0.4.2 baseline, replay verified
byte for byte against the constructed tree. Section 17 records the migration,
the 0.4.2 upgrade, and the remaining gaps.

## 6. Source of truth and layout

```
third_party/mocari/
  src/ tests/ examples/    # rebuilt from baseline + patches  (hashed)
  Cargo.toml Cargo.lock    # rebuilt from baseline + patches  (hashed)
  patches/series           # ordered patch list               (not hashed)
  patches/NNNN-*.patch     # one logical change per file      (not hashed)
  upstream/mocari-<v>.crate# pinned pristine archive          (not hashed)
  UPSTREAM.md              # patch rationale + upgrade notes  (hand-written)
  VENDOR.lock              # provenance + file hashes         (generated body)
  LICENSE README.md        # upstream docs                    (not hashed)
```

Hashed scope is deliberate: `src/`, `tests/`, `examples/`, `Cargo.toml`, and
`Cargo.lock`. Documentation edits must not churn the ledger; code and
dependency edits must.

The hashed paths are build products: edit `patches/`, then rebuild with
`scripts/vendor-mocari.sh` (or `.ps1`). `--verify` reconstructs into a temporary
directory and compares, which is what CI runs. Because the pristine crate is
committed under `upstream/`, replay needs no network.

## 7. The provenance ledger

`third_party/mocari/VENDOR.lock` has two parts:

- a hand-maintained header with `baseline-version`, `upstream-git-sha1`,
  `crate-sha256`, the patch-set stage, and the hashed scope;
- generated `sha256 <hash>  <path>` lines for every hashed file.

With stage 1 the `patch-set` header names `patches/series`; the hash body stays
as a second line of defense against edits made outside the rebuild script.

Regenerate after an intentional change:

```bash
UPDATE_VENDOR_MANIFEST=1 cargo test -p mocari_host --test vendor_manifest_test
```

Check mode runs in `cargo test --workspace` with no extra CI wiring:
`crates/mocari_host/tests/vendor_manifest_test.rs` verifies the header keys and
every file hash, and fails with `modified` / `added` / `removed` paths when the
tree drifts.

Review rule: a pull request that touches hashed vendor paths without a
`VENDOR.lock` diff is incomplete, and a `VENDOR.lock` diff without a matching
code change is suspicious. Reviewers read the lock diff as the change manifest.

`UPSTREAM.md` remains the human-readable companion: why each modification
exists, which files it touches, and which test proves it.

## 8. Decision table

| Need | Wrong move | Right move |
| --- | --- | --- |
| Host-specific behavior (fit, gestures, frame loop) | Patching the crate | Implement in `crates/mocari_host/` (V6) |
| A value or mapping that upstream hardcodes | Forking the parser | Adapt in the host, or request a knob upstream |
| Cubism semantics upstream gets wrong | Living with it | Patch + upstream issue (V1, V4) |
| Exporters that violate the spec in a recoverable way | Rejecting the model | Patch + regression test |
| Performance in the dependency's hot path | "It looks faster" | Patch only with a measurement and an equivalence test |
| API surface upstream does not expose | Copying its internals into the host | Thin adapter in the host, or upstream PR |
| Roadmap divergence | Silent drift | Stage S3 decision with a budget (section 15) |

Two worked examples from this repository:

- Cubism hides art meshes when a bound parameter leaves the keyform range;
  upstream clamps to the nearest keyform. The behavior lives inside mesh
  generation, so it cannot be adapted in the host — it is patched, and it is the
  first candidate for an upstream PR.
- Some exporters write `-1` as a "no mask" placeholder. Upstream rejects the
  index; a four-line filter plus a regression test is cheaper than a fork-wide
  convention.

## 9. Patch-set conventions (stage 1 target)

- **Naming:** `NNNN-kebab-case-title.patch`, four digits, ordered by dependency.
  `patches/series` lists the order.
- **Granularity:** one logical change per patch. Formatting and line-ending
  normalization happen in a separate, dedicated patch — never mixed into a
  behavior patch.
- **Standalone requirement:** each patch applies cleanly on its predecessor and
  keeps `cargo test --manifest-path third_party/mocari/Cargo.toml --lib` green.
  If a patch cannot stand alone, merge it with the patch it depends on instead
  of committing a broken intermediate. Patches that repair the test harness go
  first for the same reason: upstream excludes its sample assets, so fixture
  work must precede any patch that claims a green suite.
- **Tests:** every patch carries a test that fails without it. Asset-dependent
  coverage (`L2D_TEST_MODEL`) is acceptable when the behavior is model-driven,
  but then the test is named in the patch header.
- **Header:** see Appendix C. Required fields: problem, change, why it cannot
  live upstream or in the host, tests, upstream status.
- **Upstream status enum:** `local-only`, `upstream-issue`, `upstream-pr`,
  `upstream-merged`. A patch sitting at `local-only` for more than two upstream
  releases triggers section 15.
- **Size:** above ~400 changed lines, justify it in the header or split it.
- **Bundling:** if a split would require a non-building intermediate, merge the
  halves and say why in the header. No patch uses this exception today: the
  previous `0005-mesh-slot-evaluation` bundle retired with 0.4.2, which
  implemented the slot rewrite upstream and left a tolerance-only patch.

## 10. Workflow A — changing the vendored dependency

1. **Reproduce** the defect or gap with a failing test at the lowest
   responsible layer. If a host test can express it, the change probably
   belongs in the host (V6).
2. **Classify** the fix with the table in section 8. Record the decision in the
   commit message or the patch header.
3. **Patch minimally** — add or edit the patch in `patches/`, then rebuild the
   tree with `scripts/vendor-mocari.sh`. Do not hand-edit `src/`; the replay
   check will treat it as drift.
4. **Add tests**: unit test in the vendor crate, plus a behavioral test when
   the change affects rendering or model evaluation.
5. **Regenerate the ledger** (section 7) and confirm the `VENDOR.lock` diff
   matches the files you meant to touch.
6. **Update `UPSTREAM.md`**: amend the relevant section now, or its ledger row
   once stage 1 lands; link the postmortem if the change came from an incident,
   and set the upstream status.
7. **Run the gates** in section 12 for the touched layer.
8. **Review**: the reviewer checks that the test fails without the patch, that
   the lock diff matches the intent, and that no business logic slipped in.

## 11. Workflow B — upgrading to a new upstream release

**B1 — Detect.** The weekly upstream watch (section 13) or a manual check finds
a release newer than `baseline-version`. Record version, date, git SHA, and
crate checksum in `UPSTREAM.md`.

**B2 — Triage (rehearsal, no product branch yet).**

```bash
# pristine baseline and candidate, side by side
curl -fsSL -o base.crate https://static.crates.io/crates/mocari/mocari-<old>.crate
curl -fsSL -o next.crate https://static.crates.io/crates/mocari/mocari-<new>.crate
# extract both, then diff directory trees to size the release
```

Classify every changed upstream file against the ledger:

| Upstream change | Action |
| --- | --- |
| Untouched local patch | Take upstream as-is |
| Touched local patch file | Port deliberately (V4) |
| Touched file that is local-only | Decide whether upstream now covers it |
| New module or API | Note it as an opportunity, not a requirement |

Then run a throwaway three-way merge to get a number, not a feeling: base =
old crate, ours = vendored tree, theirs = new crate. Record conflicting files
and hunk counts in the upgrade PR. For 0.4.0 → 0.4.2 that measured 9 files and
44 hunks, but 0.4.2 already implemented four of the mechanisms the six old
patches carried — upload gating, the keyform slot rewrite, the out-of-range
disable, and incremental mesh update — spread over three patch files (`0004`,
`0005`, `0006`), so the merge over-counted the port. Read each conflict against
the patch table before estimating effort: absorbed patches are deleted, not
merged.

**B3 — Rebase or port.**
- `git rebase --onto upstream/<new> upstream/<old>` on the patch branch, or
  apply the patches to the new crate and re-export them; either way the
  resolved conflict belongs to a named patch, and each resolution gets one line
  of rationale in the patch header.
- Then rebuild with `scripts/vendor-mocari.sh` and run `-Verify`; never hand-fix
  the generated tree, or the next replay will not match.

Do not start the port before B2's go decision; a rehearsal that exceeds the
fork budget (section 15) means escalation, not heroics.

**B4 — Gates.** Section 12, including a model-backed run and the manual GPU
checks. Pay particular attention to previously patched files: they are exactly
where V4 failures hide.

**B5 — Record.**
- `UPSTREAM.md`: new baseline, SHA, checksum, date, decision rationale, any
  patch that became obsolete or newly necessary.
- `VENDOR.lock`: regenerate; the header's baseline and SHA fields change.
- `docs/STATUS.md`: only when a user-visible capability changed.
- `CHANGELOG.md`: only when behavior or compatibility changed.
- Tag the vendor state (`<version>+mocari.<a.b.c>`) so rollback is one checkout.

**Rollback:** revert the upgrade commit; the ledger and tree return together.
Never leave a half-upgraded tree on a shared branch.

## 12. Verification gates

| Gate | Command | Covers | Required |
| --- | --- | --- | --- |
| Format | `cargo fmt --all -- --check` | style | every change |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` | correctness smells | every change |
| Workspace tests | `cargo test --workspace` (includes the vendor manifest guard) | attribution, host behavior | every change |
| Vendor unit tests | `cargo test --manifest-path third_party/mocari/Cargo.toml --lib` | parser, deformers, mesh build | every vendor change |
| Render PoC | `cargo test -p mocari_host --example render_poc` | render-loop wiring | render changes |
| Model-backed | `cargo test --workspace -- --ignored` with `test-models.json` or `L2D_TEST_MODEL` | real model evaluation | mesh/deformer/part changes |
| Differential | per-drawable comparison against a Cubism-compatible viewer | Cubism parity | any change to mesh, deformer, part, or mask semantics |
| Manual GPU | Windows D3D12 shared texture; Android Vulkan device | platform path | release, and any render change |

A green run of the first five rows says nothing about the model-backed,
differential, and manual rows (V8). Record manual checks in the PR description.

## 13. Automation

Wired today:

- `crates/mocari_host/tests/vendor_manifest_test.rs` — provenance header check
  and per-file drift detection, executed by `cargo test --workspace` on every
  CI job that runs workspace tests.
- `scripts/check-public-tree.sh` — asset/secret/license hygiene.
- `scripts/vendor-mocari.sh` / `.ps1` — rebuild the tree from the pinned crate
  and the patch series; `--verify` compares without writing. Run by the
  `vendor-replay` CI job on every push and pull request.

The check passes on the current tree. Its pattern still flags private paths,
proprietary asset names, and internal tooling directories; the only exemptions
are the documented Windows placeholders (`C:\Users\<user>` and the
`C:\Users\alice` test fixture) and the `.codegraph/` ignore entry, which is
local tooling config. Do not widen that allowlist to silence a real finding.

Recommended next steps, each a small, isolated commit:

1. **Upstream watch** (scheduled, weekly). Read `baseline-version` from
   `VENDOR.lock`, compare with the latest crates.io release, and fail the job
   when a newer release exists so maintainers notice without polling.

   ```yaml
   name: mocari-upstream-watch
   on:
     schedule: [{ cron: "0 3 * * 1" }]
     workflow_dispatch:
   jobs:
     check:
       runs-on: ubuntu-latest
       steps:
         - uses: actions/checkout@v4
         - name: Compare vendored baseline with crates.io
           run: |
             baseline=$(sed -n 's/^# baseline-version *= *"\(.*\)"/\1/p' third_party/mocari/VENDOR.lock)
             latest=$(curl -fsSL https://crates.io/api/v1/crates/mocari | jq -r '.crate.max_stable_version')
             echo "vendored=$baseline latest=$latest"
             test "$baseline" = "$latest" || {
               echo "::warning::mocari $latest is newer than vendored $baseline"
               exit 1
             }
   ```

2. **PR rule**: touching hashed vendor paths without a `VENDOR.lock` change
   fails review, and can be automated with a path filter once the workflow is
   agreed.

## 14. Reviews and responsibilities

**Author**

- Keeps the change attributable (V2, V3) and minimal (V1).
- Runs the gates for the touched layer and states which ones they ran.
- Updates the ledger and `UPSTREAM.md` in the same change.
- Names the upstream status honestly; does not mark `upstream-issue` without a
  link.

**Reviewer**

- Reads the `VENDOR.lock` diff as the change manifest.
- Confirms at least one test fails without the patch.
- Checks that no business logic entered the crate (V6).
- Rejects style-only vendor edits, line-ending churn, and silent upstream
  inheritance during upgrades (V4).

## 15. Exit criteria and fork budget

Escalate the maintenance model when any of these holds:

- more than 8 active patches;
- a patch that stays `local-only` across two upstream releases without an
  upstream issue;
- a rehearsal or rebase exceeding one person-day;
- upstream silent on a correctness fix for two releases, or unresponsive for
  six months;
- the patch set blocks a feature the product needs.

Escalation options, in order: open or escalate an upstream PR; drop or replace
the behavior depending on the incident; move to S3 with an explicit budget and
a named owner. "Keep carrying it privately" is not an option on this list.

The reverse rule matters too: when upstream merges a local behavior, delete the
patch within one release and record it in `UPSTREAM.md`. Carrying dead patches
is how a fork rots.

## 16. Anti-patterns

- Hand-editing the vendored tree without regenerating `VENDOR.lock` (now a test
  failure, but the habit is the problem).
- Putting application logic in the vendored crate "because it was easier there".
- Upgrading by copying the new tree over the old one and fixing what breaks.
- Patches without tests, or tests that pass without the patch.
- Accepting an upstream behavior change silently because the tests happened to
  still pass on the sample model.
- Marking a patch `upstream-issue` in the table without an actual link.
- Publishing the fork, or renaming it as if it were upstream.

## 17. Migration record

**S0 → S1 completed 2026-12-11.**
**0.4.0 → 0.4.2 upgrade completed 2026-12-11.**

- Nine patches under `third_party/mocari/patches/`, ordered by `series`, on the
  0.4.2 baseline. `0006` (degenerate glue entries) came from a corpus sweep on
  2026-12-11, and `0007` (motion fades), `0008` (batched vertex uploads), and
  `0009` (motion fade metadata) on 2026-12-12, after the port below.
- `scripts/vendor-mocari.sh` and `.ps1` rebuild the tree and support
  `--verify`; the pinned `mocari-0.4.2.crate` is committed under `upstream/`
  so replay is hermetic. The bash loop keeps a final series entry that lacks a
  trailing newline instead of silently skipping it.
- CI job `vendor-replay` runs the comparison on every push and pull request.
- Acceptance held: the series applies to the pristine crate, reconstructs the
  tree byte for byte (78 files compared), and every stage keeps
  `cargo check --lib` green. The reconstructed tree passes
  `cargo test --manifest-path third_party/mocari/Cargo.toml --lib`
  (9 passed, 8 ignored), and `--features wgpu` adds the four texture tests and
  two buffer tests (15 passed, 8 ignored).
- The 0.4.2 port dropped `0004-renderer-buffer-uploads` (except its mip chain,
  now patch `0004`) and `0006-incremental-mesh-update`, and shrank the old
  `0005-mesh-slot-evaluation` to the tolerance and part-cascade delta. The host
  adopted Mocari's `WgpuModelRenderer` for offscreen compositing instead of
  carrying a vendor counter-patch. Local delta fell from 1688 inserted lines at
  0.4.0 to 1085 inserted and 210 deleted across 20 files now (same measurement:
  `src/`, `tests/`, `examples/`, `Cargo.toml` against the extracted crate);
  `UPSTREAM.md` lists what upstream absorbed and what the host must not
  regress. `0008` revives the retired upload patch's byte-span idea on top of
  upstream's revision gating: the gate decides what changed, the shared
  buffer batches the write. `0009` reads the fade times from the file
  metadata, so a motion that declares an instant cut is played as one instead
  of dissolving through poses the artist never keyed.
- The out-of-range tolerance keeps model-free coverage: four unit tests pin the
  single/multi-key boundary asymmetry and the snap epsilon, and one parts test
  pins the part-hide cascade. Appendix B is updated.

Remaining work, in order:

1. Open the upstream issue or PR for the parameter-derived tolerance, link it
   from the `0005` header and `UPSTREAM.md`, and move that patch from
   `local-only` to `upstream-issue`. The saved-pose fades (`0007`) and the
   metadata fade times (`0009`) are upstream-PR candidates on the same list.
2. Record the manual GPU (Windows D3D12 viewer) and Android checks before a
   release tag (V8). The asset-gated gate has now run against a local corpus:
   on 2026-12-11 the eight host `#[ignore]`d tests passed and a 248-model sweep
   loaded 248/248 with `0006`. The 0.4.2 port itself was verified model-less.
3. Wire the remaining 0.4.2 capabilities: lip sync and motion events (sound
   cues). Offscreen compositing, blend shapes, the motion manager, the
   animator's blink/breath/look-at controllers, pointer-driven gaze, the
   parameter panel, and the parameter repeat flags are integrated.

## Appendix A — Mocari facts

| Item | Value |
| --- | --- |
| Upstream | <https://github.com/Eatgrapes/Mocari>, crates.io `mocari` |
| License | MIT, Copyright (c) 2026 Eatgrapes |
| Vendored baseline | 0.4.2, published 2026-12-05 |
| Baseline git SHA | `7146a333ed4926feff8a2da62da5eed7fc84c51e` |
| Baseline crate SHA-256 | `bbd5383908832a6d680f1c25d21055727cbd598d0b7b685ca767570b02535371` |
| Older upstream releases | 0.4.0 (2026-07-13, `0a5f396…`), 0.4.1 (2026-11-13, `29a4792…`) |
| Dependency contract | edition 2024, `wgpu` 30.0.0, optional `wgpu` feature |
| Integration point | root `Cargo.toml` `[patch.crates-io]` → `third_party/mocari` |
| Pinned archive | `third_party/mocari/upstream/mocari-0.4.2.crate` (checksum above) |
| Patch set | `third_party/mocari/patches/series`, nine patches |

Upstream publishes no CHANGELOG, so release notes are derived from crate
diffs; record what was reviewed in `UPSTREAM.md` rather than trusting memory.

## Appendix B — Behavior that must not be silently dropped

| Behavior | Where | Proof |
| --- | --- | --- |
| Cubism out-of-range disable semantics: hide mesh/part/deformer when a bound parameter leaves the key range (± tolerance), cascading through parents | upstream 0.4.2 mechanism (`keyform_bindings`, `mesh_build`, `deformers`); local tolerance and part cascade in `0005` | `keyform_bindings::tests` (single/multi-key boundaries, snap epsilon, empty band), `parts::tests::out_of_range_part_hides_its_drawables`, per-drawable differential |
| Parameter-derived out-of-range tolerance (`10^-decimal_places`, not a fixed 0.001) | `keyform_bindings` (`snap_epsilon`), `core/keyforms` (`keyform_axis_in_range`) | `keyform_bindings::tests::snap_epsilon_matches_parameter_decimal_places` and the boundary tests |
| Negative drawable-mask placeholders (`-1` = no mask) are dropped rather than rejected | `moc3/drawable.rs` | `tests/moc3_art_meshes.rs`, `docs/postmortem/2026-08-01-invalid-mask-drawable-index.md` |
| Degenerate glue entries (both ends name the same drawable) are skipped instead of failing the whole load | `moc3/glues.rs`, `0006` | `glues::tests::degenerate_self_glue_entries_are_skipped`; corpus sweep loads 248/248 |
| Full mip chain with alpha-weighted filtering, trilinear minification | `render/wgpu/{texture,pipeline}.rs`, `0004` | `texture::tests`, `MipmapFilterMode::Linear` in `pipeline.rs` |
| Incremental mesh update equals a full rebuild | upstream 0.4.2 (`moc3/mesh_build.rs`, `runtime.rs`) | `tests/runtime.rs::incremental_glue_updates_match_fresh_instances_without_refreshing_every_mesh` (asset-gated) |
| Motion fades blend from the pose on screen, so a loop boundary does not reset the model to its defaults, and a motion change keeps the channels the incoming motion does not drive | `animation.rs`, `motion.rs`, `0007` | `animation::tests::a_looping_fade_blends_from_the_saved_pose_not_the_model_default`, `animation::tests::a_motion_change_keeps_channels_the_new_motion_does_not_drive` (asset-gated) |
| Motion fade times come from `Meta.FadeInTime`/`Meta.FadeOutTime`, so a motion that declares an instant cut is played as one | `json/motion3.rs`, `tests/motion3.rs`, `0009` | `motion_fades_are_read_from_the_metadata_the_artist_authors` |
| Drawable vertices upload once per frame through one shared buffer, not once per drawable | `render/wgpu/{buffers,draw}.rs`, `0008` | `buffers::tests::vertex_spans_are_contiguous_and_upload_aligned`, `buffers::tests::stage_vertex_update_reports_only_changed_bytes`; headless frame-cost measurement in `UPSTREAM.md` |
| Draw order and clipping preserved: mask passes, offscreen group compositing, then the model pass, all inside `WgpuModelRenderer` | `crates/mocari_host/src/render/`, Mocari `render/wgpu` | `docs/ARCHITECTURE.md` rendering invariants |
| No bundled model assets; no extraction | vendor crate and app | `AGENTS.md`, `scripts/check-public-tree.sh` |

An upgrade that changes any row here without a matching test change is a
release blocker, not a review comment.

## Appendix C — Templates

**Patch header**

```text
[mocari] <one-line summary>

Problem: <observable behavior and why it is wrong>
Change:  <what the patch does, file by file>
Why here: <why this cannot live in crates/mocari_host or upstream today>
Tests:   <test names; note asset-gated ones>
Upstream: <local-only | upstream-issue <url> | upstream-pr <url> | upstream-merged>
Refs:    <postmortem or issue links>
```

**`UPSTREAM.md` ledger row**

```text
| <patch or change id> | <files> | <behavior> | <test> | <upstream status> |
```

**Upgrade pull request checklist**

```text
[ ] Rehearsal recorded: conflicting files, hunk count, decision
[ ] Every local patch re-verified (V4); list any that upstream absorbed
[ ] VENDOR.lock regenerated, header baseline/SHA/checksum updated
[ ] UPSTREAM.md updated (baseline, date, rationale, patch status)
[ ] Automatic gates green; manual GPU and model checks recorded below
[ ] Tag <version>+mocari.<baseline> created; rollback commit identified
```