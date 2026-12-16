# Project Status

- **Snapshot:** 2026-12-16, version 0.3.0+6
- **Basis:** current source tree and tests. Historical plans are not treated as
  evidence of completion.
- **Stage:** MVP with working Windows and Android rendering and a
  corpus-verified model runtime; not a store-ready release.

## Capability matrix

| Area | Status | Evidence and boundaries |
| --- | --- | --- |
| Windows render path | Working | Rust/wgpu renders to a D3D12 shared texture and Flutter displays it via `Texture`. Manually verified on a discrete NVIDIA GPU. |
| GPU-reset recovery (Windows) | Working | Flutter 3.35.5 cannot recreate a lost ANGLE EGL context after a GPU driver reset (TDR). The runner samples `ObtainDescriptor` as a raster heartbeat and restarts the app after 10 silent seconds while frames are marked; a second loss within 3 minutes prompts instead of looping. Restart path verified with the `L2D_FAKE_RASTER_STALL` hook; a real TDR was not forced. See `docs/postmortem/2026-12-12-windows-gpu-tdr-egl-context-lost.md`. |
| Android render path | Working | wgpu Vulkan renders to a Flutter `SurfaceTexture` via `ANativeWindow`. Manually verified on a Mali GPU / Android 10 device. |
| Rust model runtime | Working | Cubism-compatible parsing, motions, physics, clipping masks, and pose handling use the vendored Mocari 0.4.2 patch set (nine patches). The asset-gated gate ran on 2026-12-11 against a 248-model library: eight ignored host tests pass and every model loads. The upgrade itself was verified model-less, and manual GPU/Android checks remain pending. |
| Render pipeline | Working | Mask pass runs before the model; offscreen layers composite inside Mocari's `WgpuModelRenderer`; drawable vertices upload once per frame through one batched buffer write; one copy into the shared texture preserves the ANGLE sampling invariant. |
| Zoom / pan / reset | Working | Viewer gestures and `render_poc` share fit/gesture math. Wheel zoom, drag pan, reset, keyboard shortcuts. |
| Pointer-driven gaze | Working | Hovering or dragging on the render surface aims the head and eyes through `LookAt::set_target`, eased and clamped to Mocari's look-at space (`[-1, 1]`, mapped by the default binding to ±30° head angles and ±1 eye-ball offsets). Coordinates are normalized against the surface, so resize, zoom, and pan do not skew the target; leaving the surface or losing focus recentres it, and touch keeps the last gaze after release. |
| Viewer shortcuts | Working (desktop) | Reset, zoom, arrow pan, tap, motion groups 1-9, expressions 1-9 (Shift+digit), FPS, no-UI, fullscreen, and an F1 help dialog. Hardware keyboards on Android are not a tested target. |
| Motion selection | Working | Motion groups are exposed through FRB; the Viewer lists and triggers groups. Playback uses Mocari's `MotionManager` (priority + per-motion fade) and the idle group resumes after a triggered motion finishes. Each motion is played with the fade times its file declares (`Meta.FadeInTime`/`Meta.FadeOutTime`, vendored patch `0009`), so a motion authored as an instant cut is not dissolved through poses the artist never keyed; fades blend from the pose on screen and a motion change keeps the channels the incoming motion does not drive (vendored patch `0007`). |
| Idle animation | Working | Mocari's `ModelAnimator` runs eye-blink, breathing, look-at, and physics every frame; lip sync has no audio input yet. |
| Expressions | Working (visual confirmation pending) | The host loads every `FileReferences.Expressions` entry when a model loads, caps each file at 1 MiB, rejects absolute and parent-directory paths, and skips missing/malformed entries with a warning instead of failing the model (`render::expressions`). The Viewer lists them in the control sheet's **Expressions** tab (desktop sidebar list below the motion list, phone **Faces** button, landscape rail button) and triggers expression 1-9 with Shift+digit. A started expression stays applied over the motion pose, re-evaluated every frame, until another one replaces it or **Clear expression** fades it out; manual parameter pins still win because overrides apply after the expression. The selection is not persisted and a model reload clears it. Parsing, loading, blend, manager, import, and merge behavior are unit-tested; the rendered crossfade still needs a human pass on a licensed model. |
| Expression import | Working | User-supplied `*.exp3.json` files are validated (UTF-8, at most 1 MiB, at most 1024 parameter operations, non-empty ids, finite values), copied into the app-private expression library, persisted across restarts, and hot-merged into the loaded model without rebuilding GPU resources (`replace_imported_expressions`). Native expressions always win a name collision (case-insensitive), so an import cannot shadow or rename what the model declares. Imported entries can be renamed or deleted; a delete/rename of the playing entry stops it and clears the selection. The import dialog shows parameter count and fade times before anything is written. |
| Parameter panel | Working (visual confirmation pending) | The control sheet lists every parameter with its model range, current value, and effective repeat flag. Sliders pin a parameter through Mocari's override hook, which survives the animator's per-frame reset (overrides apply after the controllers and before physics). The row menu sets a per-parameter repeat override or returns it to the model default; pins, repeat overrides, and the model-wide repeat mode are released by "reset all", and rows are disabled while that clear is in flight. The override round trip runs against a licensed model in the ignored suite; confirming the visual result under blink, gaze, and physics is still manual. |
| Model compatibility | Working (local corpus) | 248 of 248 models in a local model library load and render offscreen frames (`cargo run -p mocari_host --release --example sweep_models`, 2026-12-11). The single gap, a degenerate glue entry, is fixed by vendored patch `0006`. Other libraries and paid samples are untested. |
| Local real-model testing | Working | Ignored tests resolve a licensed model from a git-ignored `test-models.json` (`directory`, optional `model`/`stress`) or from `L2D_TEST_MODEL` / `L2D_STRESS_MODELS`. `--example test_models` prints the resolved paths and `--example sweep_models` checks a whole library. |
| Motion import | Working | User-supplied `*.motion3.json` files are validated (v3, size/curve limits), copied into the app-private motion library, persisted across restarts, and hot-merged into the loaded model without rebuilding GPU resources. Imported groups can be renamed/deleted. |
| Fullscreen | Working (Windows) | Immersive fullscreen channel, F11/Esc, overlay panel, and a no-UI mode that hides the shell and cursor. Android immersive mode exists; stress testing remains manual. |
| FPS cap and overlay | Working | Persisted 30/60/120/unlimited cap; optional live FPS overlay. |
| Desktop CJK text | Working | The Windows theme pins Microsoft YaHei instead of Segoe UI plus a system CJK fallback. `app/test/app_theme_test.dart` covers plain text and Material components that replace `DefaultTextStyle`. |
| Local / custom models | Working | Async directory scan, manifest or `model3.json` fallback, custom paths. |
| Remote model catalogs | Working | `pkg-index/v1`, SHA-256, size limits, traversal/zip-bomb rejection, atomic install, delete flow. |
| Storage permission | Optional | Broad Android storage access is requested only for custom external paths. |
| Audio | Not implemented | No audio dependency or playback path, and therefore no lip-sync input. |
| Motion events | Not implemented | Mocari exposes motion start/finish and user-data events; the host does not consume them yet. |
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
bash scripts/vendor-mocari.sh --verify
cd app && flutter analyze && flutter test
```

Asset-dependent tests are explicitly ignored and require a licensed model,
configured through the git-ignored `test-models.json` or `L2D_TEST_MODEL`. A
green automated run must not be described as GPU or real-model coverage; the
corpus sweep renders offscreen and is not a device check either.

```bash
cargo test --workspace -- --ignored
cargo run -p mocari_host --release --example sweep_models
```

## Known gaps

- Flutter 3.35.5 has no EGL context-loss recovery or notification; the Windows
  runner restarts the app instead. Revisit when upgrading Flutter
  (flutter/flutter#190383, flutter/flutter#198127).
- No automated Windows 60fps long-run, resize cycle, or hover-flicker check.
- No automated Android rotation/pause-resume stress or release-signing check.
- No bundled model or redistributable sample model, so GPU, real-model, and
  device coverage stays manual.
- The parameter panel and the pointer-driven gaze still need a human visual
  pass in the app (pins under blink, gaze, and physics; gaze feel).
- Expression playback and the expression-to-motion crossfade were verified at
  the unit and widget level only; a human visual pass on a licensed model under
  blink, gaze, and physics is still pending. Imported expressions are merged
  with the model's own list only for the model they were imported from;
  Shift+1-9 needs a hardware keyboard, which Android has not been tested with.
- Pointer gaze is normalized against the render surface, matching Mocari's
  example, not the fitted model rectangle: when zoomed in, the model edge
  saturates before the surface edge. Revisit if that aiming model feels wrong.
- Vendored patch `0006` was verified by an offscreen corpus sweep, not in the
  Windows viewer or on Android; record both before a release tag.
- Vendored patches `0005`, `0006`, and `0008` are `local-only`, and `0007` plus
  `0009` are upstream-PR candidates; open the issues or keep the audited series
  (`docs/VENDORING.md`).
- Vendored patch `0007` (motion fade source) was verified headless against a
  local model and by two asset-gated unit tests; the loop-restart and
  motion-change transitions still need a human visual pass on Windows and
  Android.
- Vendored patch `0009` (motion fade metadata) was verified headless on
  `feiteliedadi_4` (`idle2` to `idle20` and back: the arm variant no longer
  disappears for 0.9 s) and by a unit test; the same human visual pass applies,
  and the `model3.json` group-level fade overrides are still ignored by the
  host.
- Vendored patch `0008` (batched vertex uploads) was measured headless at
  1280×720 on a local corpus; real-window frame pacing on Windows and Android
  is still manual.
- Lip sync and motion events are unexposed, which also leaves motion sound cues
  and motion user data unused.
- Motion import only covers `motion3.json`; `motion3.json` user data and audio
  cues are ignored.
- No hit-area integration: taps do not open hit areas or trigger mapped motions.
- No Google Play submission; the all-files storage permission is a policy risk.
- Remote downloads are unauthenticated beyond HTTPS and the index SHA-256.
- The vendored Mocari patch must be re-validated on every upstream upgrade; it is
  now a replayable nine-patch series (`scripts/vendor-mocari.sh --verify`, CI job
  `vendor-replay`). Policy, ledger, and gates: `docs/VENDORING.md`.

## Next milestones

1. Human verification pass with a licensed model on Windows (D3D12) and Android
   (Vulkan): parameter pins, pointer gaze, expressions and their crossfade,
   offscreen compositing, resize and frame pacing. Record it before the next
   tag.
2. Lip sync and motion events: feed audio amplitude and consume start/finish and
   user-data cues.
3. Upstream the Mocari behavior fixes (`0005`, `0006`) or keep the audited patch
   series as the long-term record.
4. Hit-area input and motion mapping.
5. Real-device Android lifecycle stress, Windows 60fps/resize regression, and an
   optional signed release pipeline with documented keystore ownership.