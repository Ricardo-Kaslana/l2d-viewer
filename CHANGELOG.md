# Changelog

All notable changes to Live2D Viewer are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
The project intends to use semantic versioning for tagged releases.

## [Unreleased]

## [0.3.0] - 2026-12-16

### Added

- Expressions can now be imported like motions. The **Expressions** tab gains
  an import action that accepts local `*.exp3.json` files, validates them
  (UTF-8, 1 MiB per file, at most 1024 parameter operations), shows parameter
  and fade metadata, and copies them into an app-private expression library
  that persists across restarts. Imported expressions are hot-merged into the
  loaded model without rebuilding GPU resources, get an **imported** badge with
  rename/delete actions, and can never shadow a model-declared expression name.
  Deleting or renaming the expression that is playing stops it and clears the
  selection; the first imported expression is played immediately.
- The Viewer now plays the model's own expressions. Every
  `FileReferences.Expressions` entry in the `*.model3.json` is loaded with the
  model and listed in a new **Expressions** tab (desktop also gets an
  **Expressions** button; the phone control bar a **Faces** button). Starting
  one keeps it applied over the motion pose until another expression replaces
  it or **Clear expression** fades it out, and **Shift+1..9** triggers
  expressions 1-9 by index. Missing, malformed, oversized, or out-of-directory
  expression files are skipped with a log warning instead of failing the model.
  Manual parameter pins still win over an expression.
- The Viewer can import user-supplied `*.motion3.json` files into a
  per-model, app-private motion library. Imported motions are validated,
  stored outside the model directory, persist across restarts, and can be
  renamed or deleted from the motion panel. Windows app data now lives under
  `C:\Users\<user>\.l2d-viewer\`; Android keeps using app-private support
  storage.
- Viewer keyboard shortcuts now cover reset, zoom, arrow-key panning,
  tap, motion groups 1-9, the FPS overlay, fullscreen no-UI mode, and
  fullscreen. Press F1 or the keyboard icon for the in-app shortcut list.
  One-shot actions ignore key repeat, and gesture shortcuts require a
  loaded model.
- The Windows fullscreen viewer now has a no-UI mode: choose **Hide UI** in
  the hover sidebar to hide the navigation rail, viewer header, badges, hover
  hot zone, and mouse cursor so only the model remains. Press Esc or click the
  model to restore the UI; Esc again leaves fullscreen.
- The model's gaze now follows the pointer. Hovering the render surface (or
  dragging a finger across it) aims the model's head and eyes at that position;
  the movement is eased, clamped to Mocari's look-at space (±30° head angles
  and ±1 eye-ball offsets with the default bindings), and recentres when the
  pointer leaves the surface. Positions are normalized against the surface,
  so window resizing, zoom, and pan do not skew the target.
- Local real-model testing is now configured once in a git-ignored
  `test-models.json` (documented by `test-models.example.json`). Point
  `directory` at a folder of licensed models and every ignored Rust test
  discovers them; optional `model` and `stress` entries override the scan, and
  relative paths resolve against the config file. `L2D_TEST_MODEL` /
  `L2D_STRESS_MODELS` still work and win over the file. A new
  `cargo run -p mocari_host --example test_models` prints the resolved paths so
  the vendored crate's tests can use the same configuration.
- The Viewer gained a parameter panel. The Motions sheet now has a
  **Parameters** tab (and the desktop overlay a **Parameters** button) listing
  every model parameter with a slider, its native range/value, its repeat flag,
  and a per-parameter **Inherit / Wrap / Clamp** menu. Sliders pin a parameter
  to a manual value that survives the animator's per-frame reset; pins can be
  released per parameter or all at once. A model-wide **Model / Wrap / Clamp**
  selector overrides the repeat flags the model authored.
- `cargo run -p mocari_host --release --example sweep_models` now checks a whole
  model library: it loads every model under the configured `directory`, renders
  frames, prints each model's motion/parameter counts and load time, lists
  failures with their reason, and exits non-zero so the command can gate a
  corpus check. `--frames N` renders several frames per model to exercise the
  incremental update path. It found the glue defect fixed below.

### Fixed

- Rapidly resizing the Windows window no longer surfaces
  `texture register returned invalid id: -1`. A resize can reallocate the
  D3D12 shared texture and close its NT handle before the runner duplicates
  it; the runner now treats that `ERROR_INVALID_HANDLE` as a stale handle,
  keeps the current texture registered, and Dart retries with the next frame
  instead of clearing the texture id or leaving a permanent error banner. See
  `docs/postmortem/2026-12-12-windows-rapid-resize-stale-nt-handle.md`.
- A Windows GPU driver reset (TDR) no longer leaves the Viewer permanently
  frozen. Flutter 3.35.5 cannot recreate a lost ANGLE EGL context, so after the
  driver reset every frame failed `eglMakeCurrent` while Dart and the message
  loop kept running. The Windows runner now watches the external-texture raster
  heartbeat: ten seconds without a sample while frames are still being marked
  restarts the app (the model selection is persisted), and a second loss within
  three minutes of that restart shows a native message instead of looping.
  Minimized, cloaked, and sleep-resumed windows reset the watchdog so they do
  not false-trigger. See
  `docs/postmortem/2026-12-12-windows-gpu-tdr-egl-context-lost.md`.
- Changing motions no longer makes a limb vanish for a moment. Mocari resolved a
  motion's fade times from a top-level `FadeInTime`/`FadeOutTime` pair, but a
  `motion3.json` v3 file declares both inside `Meta`, so every motion silently
  fell back to a one-second crossfade. These models declare `0.0` — an instant
  cut — and the unwanted fade walked the pose through values the artist never
  keyed: on `feiteliedadi_4`, switching `idle2` to `idle20` hides the redundant
  arm at 0.5, shows another variant at 0.0, and the blend spent 0.87 s in the
  interval where both are hidden, so the arm disappeared and then reappeared, in
  both directions. Vendored patch `0009` reads the fade times from `Meta` (the
  top-level pair stays as the fallback for older files), so a declared cut stays
  a cut, a declared fade keeps its authored length, and an interrupted motion
  stops at once instead of lingering for a second.
- Motion playback no longer resets the model for a frame at every loop restart.
  Mocari 0.4.2 began applying motion fades, but its animator reset parameters
  and part opacities to the model defaults before a fade, so the fade blended
  from the rest pose instead of from the pose on screen: a looping idle motion
  snapped the whole model to its defaults once per loop and eased back over the
  fade, and limbs that a `PartOpacity` curve or a pose group hides visibly
  turned transparent and reappeared. Vendored patch `0007` keeps the pose the
  previous frame's motions produced and fades from it; a motion change now also
  keeps the channels the incoming motion does not drive instead of dropping them
  to the model defaults.
- Models with many drawables no longer cost several milliseconds of CPU per
  frame to upload. Mocari 0.4.2 writes each changed drawable's vertices with its
  own buffer write; an idle animation on an 878-drawable model issued about 500
  writes and burned ~3.2 ms of CPU per frame, and a 2588-drawable model about
  10 ms, which dropped the Viewer's frame rate. Vendored patch `0008` packs the
  drawables into one vertex buffer and uploads the changed span once per frame
  (frame cost measured headless at 1280×720: 878 drawables 5.7 → 3.6 ms, 2588
  drawables 12.0 → 3.6 ms).
- Importing, renaming, or deleting motions from the control sheet no longer
  fails after the sheet closes. Those flows now use the page's provider scope
  instead of the sheet's, which is disposed as soon as the sheet pops; before
  the fix the import stopped after the file picker, and a rename or delete
  succeeded on disk but reported an error instead of refreshing the list.
- The parameter panel keeps its pins, released rows, repeat toggles, and filter
  when switching between the Motions and Parameters tabs. The offscreen tab is
  now kept alive; previously it was disposed, so the panel came back showing
  "0 pinned" while the runtime still applied the overrides, with no way to
  release them individually.
- Tapping past a group's last motion now starts the next group at its first
  file. The tap cursor kept the next group's old position, so the following tap
  jumped into the middle of that group and skipped motions.
- A failed model-renderer resize is retried on the next frame instead of being
  recorded as if it had succeeded, which left the renderer drawing into targets
  it had never sized for. The warning is throttled to the first and every 300th
  attempt.
- Queued parameter writes no longer leak across a model change or a reset. A
  pin that was still in flight when a new model loaded could land on the new
  model's parameter at the same index, and a slider sample accepted while
  "reset all" was clearing could re-pin a parameter the panel had just shown as
  released. A failed snapshot fetch also no longer puts the Viewer into its
  error state: the panel shows the message with a Retry button, and a model
  reload with the sheet open refreshes the list by itself.
- A model that fails to load no longer disables every control while the
  previously loaded model keeps rendering. Mocari only replaces its stage on
  success, so the Viewer keeps addressing the model that is on screen and
  reports the failure in the error banner.
- The control sheet sizes itself from its own route context, and the motion
  import, rename, and delete actions stop when the viewer page has been
  disposed — for example after the wide window is resized below the narrow
  breakpoint while the sheet is open.
- The per-parameter repeat control is now a menu — Inherit, Wrap, Clamp — so a
  parameter touched in the panel can return to the flag its model authored. A
  rejected write reverts the menu instead of leaving the row claiming a mode
  the runtime never took, and the panel rows are disabled while "reset all"
  clears the runtime so a drag cannot look applied and then snap back.
- The gaze recentres when the app loses focus or is backgrounded instead of
  holding the last pointer target.
- `sweep_models` now reports why no models could be resolved and exits `2`
  instead of dying silently with status 101 when the test-model config is
  missing, unreadable, or points at a folder without models. When the config
  has no `directory`, it says that it is sweeping the fallback selection
  instead of a library.
- Models whose glue table contains a degenerate entry — both ends naming the
  same drawable — now load. The vendored runtime rejected such an entry and
  failed the whole model with "failed to build drawable meshes", so an
  authoring leftover made an otherwise valid model unloadable in the Viewer;
  vendored patch `0006` skips the entry the way the reference runtime does.
  With it, all 248 models in a local model library load.
- On Windows, UI text now uses Microsoft YaHei instead of Segoe UI plus a
  system CJK fallback. Chinese model, motion, and package names no longer
  render with a different weight or glyph shape from the Latin text in the
  same label. Android keeps its platform font.
- The Windows fullscreen viewer's hover sidebar now uses the app's themed
  surface color instead of a black overlay, matching the wide layout and the
  rest of the app.
- On the narrow (mobile) shell, the home screen's product mark is now
  larger, horizontally centred, and raised above the exact vertical centre
  instead of sitting against the left edge with equal empty space around the
  card.
- On the narrow (mobile) shell, the home screen's model count now refreshes
  after returning from Library, Remote, or Settings, instead of staying stale
  until the Choose model page was opened.

### Changed

- The desktop viewer sidebar now lists expressions directly below the motion
  list instead of behind an **Expressions** button in the Gestures section.
  Expression rows play on tap and both lists can be collapsed independently;
  the expression header keeps the import, clear, and collapse actions.
- Model playback now uses Mocari's motion manager and animator: motions
  crossfade by priority, the idle group resumes after a triggered motion
  finishes, and eye-blink and breathing controllers run continuously. The
  animator's look-at controller is driven by the pointer (see Added).
  Parameters are re-evaluated from model defaults every frame, which is the
  Cubism update order; the parameter panel's manual pins are applied through
  Mocari's override hook after the controllers and before physics, so a pinned
  value survives that reset and still feeds physics.
- The vendored Mocari runtime moved from 0.4.0 to 0.4.2. Upstream now provides
  incremental mesh updates, deformer evaluation order, and the Cubism
  out-of-range disable mechanism, so two local patches retired and the rest
  shrank. Model rendering now goes through Mocari's `WgpuModelRenderer`, which
  composites offscreen groups and their blend modes; models with offscreen
  effects render correctly instead of showing their source drawables. The
  out-of-range tolerance still comes from the model's parameter metadata
  (`10^-decimal_places`), and the negative-mask tolerance and texture mip chain
  are retained. The crate's blend shapes, motion manager, and parameter repeat
  flags are all in use now: blend shapes enter the mesh build, the animator
  drives playback, and the parameter panel reads and overrides the repeat flags.
  Lip sync and motion events stay unexposed while the app has no audio path.
- The Windows window now enforces a 480dp minimum client width, so it can no
  longer be dragged so narrow that the shell's controls overlap.
- The Windows window now opens centered in the monitor's work area instead of
  at a fixed top-left offset.
- Tagged releases are now published automatically once the Android and Windows
  builds succeed, and the README documents where to download and verify the
  installers.
- Android builds now pin NDK `r27` (`27.0.12077973`) instead of `r26d`, for both
  Gradle and the `libmocari_host.so` cross-compile. The bundled plugins
  (`file_picker`, `path_provider_android`, `permission_handler_android`,
  `flutter_plugin_android_lifecycle`) declare r27, so every Gradle build warned
  that the project used an older NDK. CI's `setup-ndk` and the documented
  `ANDROID_NDK_HOME` examples moved with it.

## [0.2.1] - 2026-11-02

### Fixed

- Home now waits for persisted settings before its initial library scan, so a
  configured custom model path is visible after a cold start instead of a
  spurious "No models yet" state.
- The "Unlimited" frame-rate cap label scales down instead of wrapping at narrow
  phone widths.

### Changed

- Documented that the initial view fits the union of drawable mesh bounds;
  models authored for a custom in-game camera may need manual zoom.
- Documented that debug-signed APKs from different CI runs may not upgrade each
  other because Android debug keys are runner-local; configure signing secrets
  for upgradeable builds.

## [0.2.0] - 2026-11-01

First public-source release. This is an MVP, not a store-ready release.

### Added

- Windows and Android native rendering through Rust/wgpu and Mocari.
- D3D12 shared-texture path for Flutter Windows and Vulkan SurfaceTexture path
  for Android.
- Flutter shell with Library, Viewer, Settings, and Remote pages.
- Local model discovery, custom model paths, and persisted settings.
- Remote `pkg-index/v1` catalogs with SHA-256 verification, download limits,
  traversal/zip-bomb rejection, atomic installation, and deletion.
- Immersive Windows fullscreen, optional FPS overlay, and frame-rate caps.
- MIT licensing, third-party notices, contribution/security/conduct policies,
  issue templates, and automated release workflows.
- Model-agnostic test setup through `L2D_TEST_MODEL`, `L2D_STRESS_MODELS`, and
  `L2D_RENDER_MODEL`.

### Changed

- Android application ID is now `io.github.dev.live2dviewer`; Windows metadata
  and the in-app About section identify the project as unofficial.
- Android broad storage access is requested only for custom external paths.
- Remote source configuration accepts a directory URL or a full `index.json`
  URL and rejects non-http(s) schemes.
- Rust is pinned to 1.97.1; Flutter to 3.35.5; Android NDK to r26d.
- Android Gradle wrapper and the Dart `.so` staging helper are now tracked and
  reused by local and CI builds.

### Removed

- The unlicensed bundled model and the built-in model extraction flow.
- No-op window-mode/input stubs, legacy PoC modules, the placeholder
  `frb_codegen` crate, and unused dependencies.
- Internal plans, session archives, and personal paths from the public tree.

### Fixed

- D3D12 shared-texture teardown and resize handle-swap crashes.
- Android stale surface resources after device replacement.
- Multi-variant part visibility and negative drawable-mask placeholders in the
  vendored Mocari runtime.
- Corrupt/oversized texture handling and wgpu uncaptured-error process aborts.
- Remote path/zip-bomb validation, empty version entries, and delete rollback.

### Security

- Remote package size, SHA-256, path traversal, and zip-bomb guards.
- Texture preflight before decoding.
- Debug logs and error banners avoid local paths and full remote URLs.
