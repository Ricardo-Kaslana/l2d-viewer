# Architecture

Live2D Viewer is an MVP with two native rendering paths behind one Flutter UI.
The architecture is deliberately boring: Flutter owns navigation and user
state, Rust owns model evaluation and GPU rendering, and a thin generated
bridge moves control calls and frame events across the boundary.

## Components

| Layer | Location | Responsibility |
| --- | --- | --- |
| Flutter shell | `app/lib/` | Pages, Riverpod state, settings, model discovery, remote downloads |
| FRB bridge | `app/lib/src/rust/`, `crates/mocari_host/src/frb_api.rs` | Generated Dart bindings and `RendererHandle` control surface |
| Host runtime | `crates/mocari_host/src/` | Model loading, gestures, fitting, frame loop, platform surfaces |
| Model runtime | `third_party/mocari/` | Cubism-compatible parsing, motion/physics evaluation, mesh generation |
| GPU renderer | `crates/mocari_host/src/render/`, Mocari's wgpu backend | `WgpuModelRenderer`: mask passes, nested offscreen compositing, model pass |
| Remote catalog | `server/` | Generates `pkg-index/v1` and serves ZIP packages |

## Data flow

1. `LocalModelRepo` scans the app-managed directory and custom paths for
   `manifest.json` or `*.model3.json`.
2. `ModelNotifier` exposes the list to the Library. Selecting a model stores
   its path and the Viewer calls `RendererHandle.loadModel`.
3. Rust validates textures before handing the model to Mocari, builds GPU
   resources, and starts the platform frame loop.
4. Each tick runs Mocari's `ModelAnimator` (reset to defaults, motions,
   blink, expressions, breath/look-at, overrides, physics, pose, mesh rebuild),
   draws the model (masks, offscreen layers, and the model pass are encoded by
   Mocari's model renderer), then presents or copies the frame.
5. Flutter receives a `FrameEvent.updated` with a texture id/handle and paints
   it with `Texture`.

## Pointer input

Two independent consumers read pointer events from the same render surface
(`_TextureLeaf` in `app/lib/pages/viewer_page.dart`):

- **Gesture** (pan, zoom, reset, tap) accumulates into `GestureSlot` and is
  composed with the fit matrix; see `crates/mocari_host/src/render/gesture.rs`.
- **Gaze** forwards widget-local positions to `RendererHandle::set_look_at`.
  The position is normalized against the surface (centre origin, positive Y
  up) so window size, zoom, and pan never enter the math; Mocari's `LookAt`
  then offsets `ParamAngleX/Y` and `ParamEyeBallX/Y` from their defaults and
  eases towards the target at 12/s. Pointer leave recentres the gaze, and
  loading a model resets it. See `crates/mocari_host/src/render/look_at.rs`.

Both paths stay off the renderer mutex, so input never queues behind a frame.
Gaze samples are coalesced latest-wins in `RendererNotifier` (hover fires at up
to ~120Hz and only the newest sample matters); pan deltas accumulate instead.

## Manual parameter overrides

The parameter panel (`app/lib/features/viewer/parameter_panel.dart`) edits the
model through Mocari's override hook, not by writing parameter values:

- `RendererHandle::get_parameters` snapshots ids, ranges, defaults, the last
  evaluated value, the pending override, and the effective repeat flag. It is
  fetched on demand — the runtime re-evaluates parameters every frame, so a
  live binding would flood the bridge and rebuild the Viewer at the display
  refresh rate.
- `set_parameter_override` takes a normalized `0.0..=1.0` slider position;
  Mocari maps it onto the model's declared range and stores it as an override.
- `ModelAnimator::update` resets parameters to model defaults, runs motions and
  the procedural controllers, then applies overrides before physics. That order
  is why a pinned parameter holds across frames while the rest of the model
  keeps blinking, breathing, and following the pointer, and why physics still
  sees the pinned value as input.
- Expressions follow the same pipeline: `render::expressions` loads every
  `FileReferences.Expressions` entry at model load (1 MiB cap, relative paths
  only, bad entries skipped with a warning), then merges the app-private
  expression library on top (native names always win, case-insensitively).
  `RendererHandle.play_expression` hands the parsed data to Mocari's
  `ExpressionManager`, and the animator ticks and applies it after blink and
  before breath/look-at. Each frame re-evaluates the active expression over the
  motion pose, so a manual parameter pin still wins; the manager fades a
  replaced expression out over the `FadeOutTime` its file declares. Importing,
  renaming, or deleting an entry calls `replace_imported_expressions`, which
  rebuilds only the imported part of the cache, keeps GPU resources intact, and
  stops playback if the entry that was playing disappeared. Model load replaces
  the whole cache, so the selection resets.
- Each motion plays with the fade times its own file declares
  (`Meta.FadeInTime`/`Meta.FadeOutTime`, vendored patch `0009`); only a file that
  declares neither falls back to Mocari's one-second default. Azur Lane motions
  declare `0.0`, an instant cut, and dissolving them instead walks the pose
  through values the artist never keyed — on `feiteliedadi_4` that hides the arm
  for almost a second on every motion change.
- A motion fade never blends from those reset defaults: the animator keeps the
  parameters, part opacities, and model opacity the previous frame's motions
  produced and restores them before the fade is applied (vendored patch `0007`).
  Parameters are restored wholesale, like the reference runtime's
  `LoadParameters`, so a channel the incoming motion does not drive keeps the
  pose on screen; part opacities are restored only for parts an active motion
  drives, because pose groups own the rest. Without it every loop boundary would
  show a one-frame reset to the rest pose, which reads as limbs turning
  transparent and easing back in.
- Repeat flags follow the precedence Mocari defines: a per-parameter override
  beats the model-wide override, which beats the flag the model authored. The
  row menu sets Wrap or Clamp, or returns the parameter to inherit (the
  model-wide override, then the authored flag); "Reset all" clears all three
  layers in one call and disables the panel rows until the runtime acknowledges
  the clear.

Slider writes are coalesced per parameter in `RendererNotifier`; releases are
serialized after pending writes so the last drag cannot stick as a pin. A batch
is also tied to the runtime it was queued for: a model load drops the queue and
stops the running batch at its next write, and "Reset all" refuses new samples
until the clear returns, so a pin cannot land on the next model or after the
reset. Each fetch publishes a fresh snapshot list, which the panel reads as
"the runtime is authoritative again, drop the pins applied locally".

## Windows path

- Flutter's Windows runner registers a GPU surface texture through
  `app/windows/texture_handler.cpp`.
- Rust creates a D3D12 shared texture with
  `HEAP_FLAG_SHARED | ALLOW_SIMULTANEOUS_ACCESS` in
  `crates/mocari_host/src/render/shared_offscreen.rs`.
- Mocari's mask, offscreen, and model passes write into a **private** texture.
  A single `copy_texture_to_texture` copies the result into the shared resource.
- The runner hands the NT handle to Flutter as a `DxgiSharedHandle`.
- On resize, Rust creates a new shared resource. Flutter must swap the NT
  handle through the texture channel's `update` method while keeping the same
  Flutter texture id. Do **not** unregister/register during a resize.
- The producer closes the previous generation's NT handle as soon as it
  reallocates, so a rapid resize can outrun the asynchronous `update`. The
  runner classifies `DuplicateHandle(ERROR_INVALID_HANDLE)` as a stale handle:
  `update` keeps the current texture and returns its id, `register` returns
  `-2` (retry), and Dart retries on the next `Updated` event instead of
  clearing the texture id or surfacing an error.
- The runner treats `ObtainDescriptor` (raster thread) as a heartbeat while
  Dart keeps marking frames. Flutter 3.35.5 never recovers from a lost ANGLE
  EGL context after a GPU driver reset; ten silent seconds restart the process
  instead of leaving a frozen window. See
  `docs/postmortem/2026-12-12-windows-gpu-tdr-egl-context-lost.md`.

## Android path

- `MainActivity.kt` creates a Flutter `SurfaceTexture`, converts its `Surface`
  to an `ANativeWindow*` through JNI, and passes the pointer to Rust.
- Rust creates a wgpu Vulkan surface from the native window and renders
  directly to it.
- `_createAndroidSurface`, `startFrameLoop`, `stopFrameLoop`, and
  `reattachAndroidSurface` are serialized through `_lifecycleChain` in
  `app/lib/providers/renderer_provider.dart`.
- Replacing the wgpu device during `install_android_surface` requires clearing
  `stage` and `offscreen_texture` before the swap; the caller must reload the
  model immediately afterwards.
- Android render buffers cap their long edge at 1600px before being handed to
  Kotlin and Rust. Gesture deltas still use unscaled surface coordinates.

## Frame loop invariants

These invariants are non-negotiable; they were established by the postmortems
in `docs/postmortem/`.

1. Acquire a frame, encode the model passes, submit, then present (or copy)
   and schedule the next tick.
2. Mocari's `WgpuModelRenderer` draws the mask passes before the model and
   composites nested offscreen groups; do not split or reorder those passes.
   Drawable vertices live in one shared buffer and upload with a single
   `write_buffer` per frame (vendored patch `0008`); keep the shadow copy and
   the per-drawable spans in sync instead of reintroducing per-drawable buffers.
3. The shared Windows texture is never written by multiple draw calls
   directly. Render to the private target and copy atomically.
4. `FrameEvent.updated` may only be emitted after the GPU copy fence for that
   frame has retired. The production loop may wait outside the renderer lock,
   but never emits `Updated` before the wait succeeds.
5. `SharedOffscreenTexture` keeps a `wgpu::Device` clone in its **last** field
   so the manually-created D3D12 resource cannot outlive the device.
6. `load_model` runs texture preflight before Mocari decoding: PNG signature,
   dimensions, and decoded-memory budget.
7. wgpu uncaptured errors are logged, not panicked. Device creation goes
   through `RenderContext::request_device`.
8. Android device swaps clear the old stage/offscreen resources before any
   frame loop can render with them.
9. Frame-loop lifecycle operations are serialized. Use the `_xxxInner`
   variants inside the chain to avoid self-deadlock.

## Bridge and generated files

`crates/mocari_host/src/frb_api.rs` is the public control surface.
`crates/mocari_host/src/frb_generated.rs` and `app/lib/src/rust/**` are
generated by flutter_rust_bridge 2.9.0. Change the API, regenerate, and commit
the generated diff; do not hand-edit generated files.

`RendererHandle` is wrapped in `Arc<Mutex<Live2dRenderer>>`. Gesture state has
its own `GestureSlot` and the gaze target has its own `LookAtSlot`, so
high-frequency pointer calls do not queue behind a frame render; both slots are
`Arc<Mutex<_>>` clones of the renderer's own. Parameter reads and writes do take
the renderer mutex — they are deliberate, low-rate panel actions. The frame loop
and one-shot render methods share the same renderer but differ in where they
wait for GPU completion.

## Settings and model sources

- App data lives under `C:\Users\<user>\.l2d-viewer\` on Windows and under
  the app-private support directory on Android (`app_paths.dart`). Settings are
  written with a temp-file rename; writes are debounced, and callers that need
  durability should await `save()`/`flush()` and handle errors.
- The app-managed model root is `<app-data>/models/`.
- Imported motions live in `<app-data>/motion-library/v1/<model-key>/` and are
  passed into `Live2dRenderer::load_model_with_motions`; the model directory is
  never modified.
- Remote installs write `live2d-viewer.install-meta/v1` into the extracted
  directory **before** the atomic rename.
- Custom paths are scanned asynchronously because Android's FUSE storage does
  not reliably support synchronous directory scans.

## Renderer and dependency boundaries

- Keep platform-specific code behind `cfg(target_os = ...)`.
- Keep the vendored Mocari patch intact and attributable. Patch notes are in
  `third_party/mocari/UPSTREAM.md`; the change and upgrade policy is
  `docs/VENDORING.md`. A vendor edit must regenerate
  `third_party/mocari/VENDOR.lock` in the same change.
- Do not reintroduce the removed built-in model extraction or a fake bundled
  sample. Test models come from the git-ignored `test-models.json`, or from
  `L2D_TEST_MODEL` / `L2D_STRESS_MODELS` for a one-off run.

## Related documents

- `docs/MODELS.md` — asset licensing, test models, remote catalogs.
- `docs/VENDORING.md` — vendored dependency policy, provenance ledger, and
  upgrade workflow.
- `docs/DEBUGGING.md` — build/run and platform smoke checks.
- `docs/postmortem/` — the incidents behind the invariants above.
- `AGENTS.md` — concise maintainer/AI working agreement.
