# Maintainer and Agent Notes

This file is the shared working agreement for maintainers and coding agents.
The current code, tests, and build configuration take priority over this file.

## Project shape

- Flutter app in `app/`; Rust host/runtime in `crates/mocari_host/`.
- Vendored, patched Mocari in `third_party/mocari/`. Read `docs/VENDORING.md`
  (policy, workflows, gates) and `third_party/mocari/UPSTREAM.md` (patch notes)
  before changing or upgrading it; a vendor edit must regenerate
  `third_party/mocari/VENDOR.lock` in the same change.
- No model assets are bundled. Model-gated tests are ignored by default and
  resolve a licensed model from a git-ignored `test-models.json` (copy
  `test-models.example.json`) or from `L2D_TEST_MODEL`.
- Public entry docs are English. Active postmortems are Chinese with English
  summaries.

## Commands

From the repository root:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p mocari_host --example render_poc
cargo test --manifest-path third_party/mocari/Cargo.toml --lib
bash scripts/vendor-mocari.sh --verify   # vendored tree still matches patches/series
```

From `app/`:

```bash
flutter pub get --enforce-lockfile
dart format --output=none --set-exit-if-changed lib test tool
flutter analyze
flutter test
```

With licensed local models (config file first; see `docs/MODELS.md`):

```bash
cp test-models.example.json test-models.json   # set "directory"
cargo run -q -p mocari_host --example test_models   # verify what resolved
cargo test --workspace -- --ignored
cargo run -p mocari_host --release --example sweep_models   # whole library

export L2D_TEST_MODEL=/path/to/model.model3.json    # explicit override
cargo test --workspace -- --ignored
```

Do not report GPU/device coverage from a model-less CI run. Record manual GPU
and Android checks explicitly.

## Rendering invariants

Read `docs/ARCHITECTURE.md` and the relevant postmortem before touching these
paths.

- Preserve acquire → model renderer passes → submit → present/copy → schedule.
- Masks run before the model and offscreens composite inside
  `WgpuModelRenderer`; preserve Mocari clipping, draw order, and the single
  copy into the shared texture.
- Never write the Windows shared texture from multiple draw calls. Render into
  the private target and copy once.
- Emit `FrameEvent.updated` only after that frame's GPU copy has retired.
- Keep `SharedOffscreenTexture.keep_device_alive` as the last field.
- Preflight textures before Mocari decoding.
- Do not let wgpu uncaptured errors use the default panic handler.
- Clear `stage`/`offscreen_texture` when replacing the wgpu device on Android.
- Keep frame-loop lifecycle operations on `_lifecycleChain`; use `_xxxInner`
  inside the chain.
- Keep the Windows raster-heartbeat watchdog: `ObtainDescriptor` samples and
  `mark_frame_available` liveness detect a permanently lost EGL context after a
  GPU driver reset. Ten silent seconds restart the process; keep the
  restart-loop guard and the `L2D_FAKE_RASTER_STALL` / `L2D_GPU_WATCHDOG_DEBUG`
  test hooks. See
  `docs/postmortem/2026-12-12-windows-gpu-tdr-egl-context-lost.md`.
- Do not reintroduce the removed `poc/render_loop.rs` or built-in model
  extraction.

## Models and assets

- Never commit an asset without documented redistribution rights.
- Do not add a proprietary game rip, paid sample, or copied model.
- Configure the local model folder in the git-ignored `test-models.json`;
  `L2D_TEST_MODEL` stays the explicit, per-run override.
- Never commit `test-models.json`, model files, or exported variables.
- Remote packages are untrusted. Keep SHA-256, length, traversal, and zip-bomb
  checks; use HTTPS in documentation and tests.
- Do not weaken `MANAGE_EXTERNAL_STORAGE` guidance or the on-demand permission
  flow without checking Android policy implications.

## Generated files

Do not hand-edit:

- `crates/mocari_host/src/frb_generated.rs`
- `app/lib/src/rust/**`

Regenerate with:

```bash
flutter_rust_bridge_codegen generate \
  -r "crate::frb_api" \
  -d "app/lib/src/rust" \
  --rust-root "crates/mocari_host" \
  --dart-root "app"
```

Commit generated diffs with API changes. `ci.yml` checks for drift.

## Build and release

- Rust 1.97.1, Flutter 3.35.5, Dart 3.9.2, JDK 17, NDK r27 (`27.0.12077973`).
- Android cross-compilation is driven by `scripts/build-android.sh` or
  `scripts/build-android.ps1`; both stage the `.so` with
  `app/tool/stage_android_libs.dart`.
- Release signing reads `app/android/key.properties`; never commit it or a
  keystore.
- Pushing a `v*` tag publishes a GitHub Release automatically once both builds
  pass. Without signing secrets the APK is debug-signed and the Windows ZIP is
  unsigned.
- Do not publish crates.io packages or push a public repository as part of a
  routine change.

## Change discipline

- Keep changes focused; separate mechanical formatting from behavior changes.
- Add regression tests at the lowest useful layer.
- Never change a vendored dependency without ledger and patch-notes updates;
  see `docs/VENDORING.md`. Treat `VENDOR.lock` diffs as part of the review.
- Update `docs/STATUS.md`, `CHANGELOG.md`, and user docs when behavior or
  compatibility changes.
- Check `git diff --check` and `git status --short` before committing.
- Run the public-tree check (`scripts/check-public-tree.sh`) before publishing.
