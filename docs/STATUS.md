# Project Status

- **Snapshot:** 2026-11-02, version 0.2.1
- **Basis:** current source tree and tests. Historical plans are not treated as
  evidence of completion.
- **Stage:** MVP with working Windows and Android rendering; not a store-ready
  release.

## Capability matrix

| Area | Status | Evidence and boundaries |
| --- | --- | --- |
| Windows render path | Working | Rust/wgpu renders to a D3D12 shared texture and Flutter displays it via `Texture`. Manually verified on a discrete NVIDIA GPU. |
| Android render path | Working | wgpu Vulkan renders to a Flutter `SurfaceTexture` via `ANativeWindow`. Manually verified on a Mali GPU / Android 10 device. |
| Rust model runtime | Working | Cubism-compatible parsing, motions, physics, clipping masks, and pose handling use the vendored Mocari 0.4.2 patch set (six patches). The asset-gated gate ran on 2026-12-11 against a 248-model library: eight ignored host tests pass and every model loads. The upgrade itself was verified model-less, and manual GPU/Android checks remain pending. |
| Two-pass rendering | Working | Mask pass before model pass; clipping semantics preserved by Mocari. |
| Zoom / pan / reset | Working | Viewer gestures and `render_poc` share fit/gesture math. Wheel zoom, drag pan, reset, keyboard shortcuts. |
| Viewer shortcuts | Working (desktop) | Reset, zoom, arrow pan, tap, motion groups 1-9, FPS, no-UI, fullscreen, and an F1 help dialog. Hardware keyboards on Android are not a tested target. |
| Motion selection | Working | Motion groups are exposed through FRB; the Viewer lists and triggers groups. Playback uses Mocari's `MotionManager` (priority + crossfade) and the idle group resumes after a triggered motion finishes. |
| Idle animation | Working | Mocari's `ModelAnimator` runs eye-blink and breathing every frame, and the gaze follows the pointer (hover, or touch drag). Leaving the surface recentres it. No lip-sync input from the app yet. |
| Parameter panel | Working (manual verification pending) | The control sheet lists every parameter with its model range, current value, and effective repeat flag. Sliders pin a parameter through Mocari's override hook, which survives the animator's per-frame reset (overrides apply after the controllers and before physics). Pins, repeat overrides, and the model-wide repeat mode are released by "reset all". Needs a licensed model to confirm the visual result. |
| Motion import | Working | User-supplied `*.motion3.json` files are validated (v3, size/curve limits), copied into the app-private motion library, persisted across restarts, and hot-merged into the loaded model without rebuilding GPU resources. Imported groups can be renamed/deleted. |
| Fullscreen | Working (Windows) | Immersive fullscreen channel, F11/Esc, overlay panel, and a no-UI mode that hides the shell and cursor. Android immersive mode exists; stress testing remains manual. |
| FPS cap and overlay | Working | Persisted 30/60/120/unlimited cap; optional live FPS overlay. |
| Desktop CJK text | Working | The Windows theme pins Microsoft YaHei instead of Segoe UI plus a system CJK fallback. `app/test/app_theme_test.dart` covers plain text and Material components that replace `DefaultTextStyle`. |
| Local / custom models | Working | Async directory scan, manifest or `model3.json` fallback, custom paths. |
| Model compatibility | Working (local corpus) | 248 of 248 models in a local AzurLane library load and render one offscreen frame (`cargo run -p mocari_host --release --example sweep_models`, 2026-12-11). The single gap, a degenerate glue entry, is fixed by vendored patch `0006`. Other libraries and paid samples are untested. |
| Remote model catalogs | Working | `pkg-index/v1`, SHA-256, size limits, traversal/zip-bomb rejection, atomic install, delete flow. |
| Storage permission | Optional | Broad Android storage access is requested only for custom external paths. |
| Audio | Not implemented | No audio dependency or playback path. |
| Hit-area input | Partial | Rust hit-test helper exists; Flutter does not map taps to model hit areas. |
| Release signing | Optional | `app/android/key.properties` enables release signing; otherwise builds remain debug-signed. |
| GPU/device automation | Not covered | GitHub-hosted runners have no GPU; long-run and real-device checks are manual. |

## Verification snapshot

Automated local checks that pass without a model or GPU:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p mocari_host --example render_poc
cargo test --manifest-path third_party/mocari/Cargo.toml --lib
cd app && flutter analyze && flutter test
```

Asset-dependent tests are explicitly ignored and require a licensed model,
configured through the git-ignored `test-models.json` or `L2D_TEST_MODEL`.
A green automated run must not be described as GPU or real-model coverage.

## Known gaps

- No automated Windows 60fps long-run, resize cycle, or hover-flicker check.
- No automated Android rotation/pause-resume stress or release-signing check.
- No bundled model or redistributable sample model.
- Motion import only covers `motion3.json`; motion user data and audio cues are
  ignored.
- No audio or hit-area integration.
- No Google Play submission; the all-files storage permission is a policy risk.
- Remote downloads are unauthenticated beyond HTTPS and the index SHA-256.
- The vendored Mocari patch must be re-validated on every upstream upgrade; it is
  now a replayable six-patch series (`scripts/vendor-mocari.sh --verify`, CI job
  `vendor-replay`). Policy, ledger, and gates: `docs/VENDORING.md`.

## Next milestones

1. Real-device Android lifecycle stress and Windows 60fps/resize regression.
2. Hit-area input and motion mapping.
3. Audio playback.
4. Optional signed release pipeline with documented keystore ownership.
5. Upstream the Mocari behavior fixes or maintain an auditable patch set.
