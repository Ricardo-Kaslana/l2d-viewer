# Live2D Viewer

An unofficial, native Live2D model viewer for Windows and Android. Flutter
provides the application shell; Rust, [Mocari](https://crates.io/crates/mocari),
wgpu, and the platform graphics APIs provide the model runtime and renderer.

> **Unofficial project.** Live2D Viewer is not affiliated with, endorsed by,
> sponsored by, or certified by Live2D Inc. "Live2D" and "Cubism" are
> trademarks or registered trademarks of their respective owners.

> **Version 0.3.0.** This is an MVP. Windows and Android rendering are working,
> but audio, hit-area input, store-ready signing, and automated GPU coverage
> are not complete. See [`docs/STATUS.md`](docs/STATUS.md).

## Download

Prebuilt installers for the latest tagged version are on the
[Releases page](https://github.com/Ricardo-Kaslana/l2d-viewer/releases/latest).
Each release publishes `SHA256SUMS` next to the installers; verify the download
before installing.

### Windows 10/11 x64

1. Download `Live2DViewer-<version>-windows-x64.zip`.
2. Extract the archive and run `live2d_viewer.exe`.

The Windows build is not code-signed, so SmartScreen may require
**More info → Run anyway**.

### Android 7.0+ (arm64-v8a)

1. Download `Live2DViewer-<version>-android-arm64-debug-signed.apk`.
2. Allow installs from unknown sources when prompted, then open the APK.

The public APK is debug-signed because the release keystore is not published.
Debug keys differ between CI runs, so uninstall a previous debug-signed build
before installing a new one. Configure the CI signing secrets for upgradeable
builds.

### Verify the download

On Linux or macOS, run this from the folder that contains `SHA256SUMS` and the
downloaded files:

```bash
sha256sum -c SHA256SUMS
```

On Windows PowerShell, compare the output with the matching line in
`SHA256SUMS`:

```powershell
Get-FileHash .\Live2DViewer-<version>-windows-x64.zip -Algorithm SHA256
```

The application ships without models; see
[Model assets: bring your own](#model-assets-bring-your-own).

## What it does

- Loads standard Cubism `*.model3.json` models, `.moc3` data, textures,
  motions, expressions, and physics.
- Renders with a native Rust/wgpu pipeline through Mocari's renderer,
  preserving clipping-mask passes, offscreen compositing, and draw order.
- Windows: renders into a D3D12 shared texture and displays it in Flutter
  through `Texture`.
- Android: renders directly to a Flutter `SurfaceTexture` through a Vulkan
  surface obtained from `ANativeWindow`.
- Browses local model folders, app-managed installs, and remote catalogs.
- Downloads remote ZIP packages with SHA-256 verification, path-traversal
  rejection, size limits, safe extraction, and atomic installation.
- Persists settings, remembers the last model, and supports zoom, pan, full
  screen, a fullscreen no-UI mode, pointer-driven gaze, a per-parameter panel
  with manual pins and repeat overrides, motion selection, motion import from
  local `*.motion3.json` files, the model's own expressions plus expression
  import from local `*.exp3.json` files, and a configurable FPS cap.
- Ships with no Live2D model assets. You bring a model you are licensed to use.

## Keyboard shortcuts

Shortcuts work while the Viewer has focus. Press **F1** (or the keyboard
icon in the toolbar) to show the same list in the app.

| Key | Action |
| --- | --- |
| `R` | Reset zoom and pan |
| `+` / `=` | Zoom in |
| `-` | Zoom out |
| Arrow keys | Pan (hold Shift for larger steps) |
| `T` | Tap gesture |
| `1`-`9` | Trigger motion group 1-9 |
| `Shift`+`1`-`9` | Trigger expression 1-9 |
| `F` | Toggle the FPS overlay |
| `H` | Hide or restore the UI in fullscreen |
| `F11` | Toggle fullscreen |
| `Esc` | Restore the UI, then leave fullscreen |
| `F1` | Show the shortcut list |

## App data

Windows keeps application data in `C:\Users\<user>\.l2d-viewer\`
(`settings.json`, `models\`, `motion-library\`, and `tmp\`). Android keeps the
same layout under its app-private support storage; uninstalling the app
removes it.

## Supported platforms

| Platform | Status | Notes |
| --- | --- | --- |
| Windows 10/11 x64 | Working | D3D12 shared texture; Visual Studio C++ toolchain |
| Android 7.0+ (API 24), arm64-v8a | Working | Vulkan; tested on a Mali-based device |
| macOS / Linux / Web | Not supported | No platform runners are included |

## Architecture

```mermaid
flowchart LR
  UI[Flutter UI / Riverpod] -->|flutter_rust_bridge| HOST[Rust RendererHandle]
  HOST --> RUNTIME[Mocari runtime]
  RUNTIME --> WGPU[wgpu renderer]
  WGPU -->|Windows D3D12 shared texture| WIN[Flutter Texture]
  WGPU -->|Android Vulkan SurfaceTexture| AND[Flutter Texture]
  UI -->|HTTP| IDX[Remote pkg-index/v1]
  IDX --> ZIP[SHA-256 verified ZIP]
  ZIP --> MODELS[App-managed model directory]
```

See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) for component boundaries,
frame-loop invariants, and platform details.

## Model assets: bring your own

This repository intentionally contains **no** `.moc3`, texture, motion, or
audio assets. The built-in model was removed because its redistribution rights
could not be established.

- Put a model you have the right to use in a local folder and add that folder
  under **Settings → Custom model paths**.
- Or self-host a package catalog and use **Remote models**.
- Tests resolve a local model from the git-ignored `test-models.json` or from
  `L2D_TEST_MODEL`; `render_poc` takes a `.model3.json` path as its first
  argument, or reads `L2D_RENDER_MODEL`.
- Never commit a model, texture, motion, or audio file unless you can prove
  its redistribution license.

Read [`docs/MODELS.md`](docs/MODELS.md) before adding or distributing assets.

## Requirements

- Rust `1.97.1` (pinned in `rust-toolchain.toml`)
- Flutter `3.35.5` / Dart `3.9.2`
- Windows: Visual Studio with the Desktop C++ workload and a D3D12-capable GPU
- Android: JDK 17, Android SDK, and Android NDK `r27` (`27.0.12077973`)
- Python 3.10+ only for the optional `server/` catalog generator

## Quick start

### Rust checks

From the repository root:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p mocari_host --example render_poc
cargo test --manifest-path third_party/mocari/Cargo.toml --lib
```

Tests that need a real model are explicitly ignored. GPU-only tests print a
skip reason when no adapter is available. A green automated run is not
rendering coverage until you run the asset/GPU checks with a model.

### Windows

```powershell
Set-Location app
flutter pub get --enforce-lockfile
flutter run -d windows
```

The Windows runner's CMake post-build step builds `mocari_host.dll` and copies
it next to the executable. To run the standalone renderer example:

```powershell
cargo run -p mocari_host --example render_poc -- "D:\models\model\model.model3.json"
```

`L2D_RENDER_MODEL` can be used instead of the positional argument.

### Android

Set `ANDROID_NDK_HOME`, then use the cross-platform staging script and build:

```bash
export ANDROID_NDK_HOME=/path/to/android-ndk-r27
bash scripts/build-android.sh
```

On Windows PowerShell:

```powershell
$env:ANDROID_NDK_HOME = "D:\Android\Sdk\ndk\27.0.12077973"
.\scripts\build-android.ps1 -Release
```

The build cross-compiles `libmocari_host.so`, stages it into
`app/android/app/src/main/jniLibs/arm64-v8a/`, verifies its SHA-256, and then
runs `flutter build apk`. The script can be skipped only if you already staged
a fresh `.so` yourself.

The public application ID is `io.github.dev.live2dviewer`. Pre-public builds
that used the old placeholder ID cannot be upgraded in place; uninstall them
first.

### Test with a real model

Point the ignored suite at your licensed models once, in a git-ignored config
file:

```bash
cp test-models.example.json test-models.json   # edit "directory"
cargo test --workspace -- --ignored
```

`directory` is scanned for `*.model3.json` (optional `model` and `stress`
entries override the scan). `cargo run -q -p mocari_host --example test_models`
prints what the config resolves to. To check a whole library at once, sweep it:
the command loads every discovered model, prints a per-model line, and exits
non-zero when one fails. `--frames N` renders several frames per model, which
also exercises the incremental update path.

```bash
cargo run -p mocari_host --release --example sweep_models -- --frames 4
```

The environment variables still work and
win over the file:

```bash
export L2D_TEST_MODEL=/path/to/model/model.model3.json
cargo test --workspace -- --ignored
```

```powershell
$env:L2D_TEST_MODEL = "D:\models\model\model.model3.json"
cargo test --workspace -- --ignored
```

The stress test uses `L2D_STRESS_MODELS` (a `;`-separated list of
`.model3.json` paths) and `L2D_STRESS_ITERS`. See
[`docs/MODELS.md`](docs/MODELS.md) for the config keys and how to feed the
vendored crate's tests from the same file. GPU and real-device checks are
documented in [`docs/DEBUGGING.md`](docs/DEBUGGING.md).

### Regenerate FRB bindings

```bash
flutter_rust_bridge_codegen generate \
  -r "crate::frb_api" \
  -d "app/lib/src/rust" \
  --rust-root "crates/mocari_host" \
  --dart-root "app"
```

Do not hand-edit `frb_generated.rs` or `app/lib/src/rust/**`.

## Remote model catalogs

The `server/` directory contains a Python generator for the
`live2d-viewer.pkg-index/v1` schema and a sample nginx configuration. The app
accepts either the directory containing `index.json` or the full `index.json`
URL in Settings.

Remote packages are untrusted input. Use HTTPS for any public catalog. SHA-256
verifies integrity relative to the index, not the identity of the publisher.
See [`server/README.md`](server/README.md) and [`SECURITY.md`](SECURITY.md).

## Repository layout

```text
crates/mocari_host/          Rust host API, renderer, platform bridges
crates/mocari_host/examples/ bare_triangle, render_poc, test_models, sweep_models
third_party/mocari/          Vendored runtime; see UPSTREAM.md
app/                         Flutter shell and native Android/Windows runners
app/lib/src/rust/            Generated FRB Dart bindings
server/                      pkg-index generator and nginx sample
docs/                        Architecture, models, status, debugging, postmortems
design/icon/                 Icon source and generators
```

## Known limitations

- No audio playback.
- Hit-testing exists in the Rust library but is not wired to Flutter input.
- Imported expressions are model-specific and cannot be persisted with the
  model folder; the selected expression is not remembered across restarts.
- No Google Play submission or store-ready release signing. Release signing is
  optional and read from `app/android/key.properties`.
- Without signing secrets, release workflows produce debug-signed APKs. Android
  debug keys are generated per CI runner, so APKs from different runs may
  require uninstalling the previous app before installation. Configure signing
  secrets for upgradeable builds.
- GPU-dependent tests are not run on GitHub-hosted runners. Windows 60fps
  stability, resize stress, and real-device Android checks remain manual.
- Remote resume, incremental updates, and rollback are not implemented.
- Initial fit uses the union of drawable mesh bounds. Models authored for a
  custom in-game camera (large background or clipped geometry) can appear small
  at 1x; use pinch/wheel or the **In** control to zoom.
- No macOS, Linux, or Web runner.

## Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md),
[`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md), and [`SECURITY.md`](SECURITY.md).
The active incident notes are indexed in
[`docs/postmortem/README.md`](docs/postmortem/README.md).

## License

The application source is licensed under the MIT License. See
[`LICENSE`](LICENSE) and [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
The vendored Mocari runtime retains its own MIT copyright and license in
[`third_party/mocari/LICENSE`](third_party/mocari/LICENSE).

No Live2D model assets are included or licensed by this project.
