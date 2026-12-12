# Models and Assets

## No bundled models

This repository does not distribute Live2D model assets. The application starts
with an empty library. You must supply models that you own or are licensed to
use.

Do not add a model, texture, motion, physics file, or audio clip to a pull
request unless you can document its redistribution license. Commercial game
extractions and paid sample packages are not acceptable unless their license
explicitly permits redistribution.

The `.gitignore` rejects `.moc3`, `.motion3.json`, `.physics3.json`, and the
model asset directories, but those rules are a safety net, not a license.

## Supported model format

The product scope is Cubism 5 with `.moc3` v3 data. A model directory contains
a standard `*.model3.json` plus the files it references:

```text
my-model/
├── my-model.model3.json
├── my-model.moc3
├── my-model.physics3.json
├── textures/
│   └── texture_00.png
├── motions/
│   └── idle.motion3.json
└── expressions/
    └── smile.exp3.json
```

`LocalModelRepo` also accepts an optional `manifest.json` using the
`live2d-viewer.manifest/v1` schema. The standard Cubism model3 file is usually
enough. The two formats are not interchangeable.

Expressions are the model's own: the Viewer loads every entry in
`FileReferences.Expressions` (`Name` plus the relative `File` path) when the
model loads and offers them in the **Expressions** tab and, on desktop, in the
sidebar list below the motion list. Files that are missing, malformed, larger
than 1 MiB, or addressed outside the model directory are skipped with a log
warning; the model still loads. Entries past the first 1024 are ignored the
same way. The `expression` array in
`manifest.json` is accepted for schema compatibility but the running model is
driven by the model3 list, and expression files cannot be imported separately
the way motions can.

## Adding a local model

1. Open **Settings**.
2. Add the model directory, or a directory containing model subdirectories,
   under **Custom model paths**.
3. Return to **Library** and select the model.

On Windows this is a normal folder path. On Android, browsing outside the app
sandbox may require Android's "All files access" permission. The permission is
requested only when you add an external path; app-managed and remote models do
not require it.

The initial view fits the union of all drawable mesh bounds. That includes
background, deformation, and other geometry that may be mostly transparent or
clipped. Models authored for a custom in-game camera can therefore look small
at 1x even though the renderer is behaving correctly. Pinch on a phone, scroll
on Windows, or use the **In** button to zoom; **Reset** returns to the
mesh-bounds fit.

## Importing custom motions

The Viewer can import user-supplied Cubism `*.motion3.json` files for the
currently loaded model. Imported motions are copied into the app-private
motion library; the model directory and `model3.json` are never modified.

- On Windows the library lives under `C:\Users\<user>\.l2d-viewer\`.
- On Android it lives under the application-support directory
  (`files/live2d-viewer/` for the app's private storage).
- Each imported file becomes a motion group. Groups can be renamed or deleted
  from the Viewer's motion panel.
- Motion files are validated before import: `motion3.json` version 3, UTF-8,
  finite duration, at most 8 MiB per file, and bounded curve/segment counts.
- Motions are model-specific: curves target parameter IDs. A motion authored
  for another model can be imported, but only curves whose IDs exist in the
  current model take effect.
- Motion `UserData` and audio cues are not played in this version.

Do not commit imported motion files or include proprietary motion data in a
pull request without documented redistribution rights.

## Importing custom expressions

The Viewer can import user-supplied Cubism `*.exp3.json` files for the
currently loaded model, from the **Expressions** tab's import action or the
desktop sidebar expression list's import action. Imported expressions are
copied into the app-private expression library; the model directory and
`model3.json` are never modified.

- The library lives next to the motion library (`expression-library/v1` under
  the same app-data root), keyed by the model file, so imports are
  model-specific.
- Each imported file becomes one named expression. Names can be renamed or
  deleted from the Expressions tab or the desktop sidebar expression list;
  model-declared names are read-only and win a collision case-insensitively.
- Files are validated before import: UTF-8 (a BOM is accepted), at most 1 MiB,
  at most 1024 parameter operations with non-empty ids and finite values, and
  the `Type` string is shown in the dialog. Rejected files are listed instead
  of being written.
- The import dialog shows each file's parameter count and the fade-in/fade-out
  times that will be used (Cubism's one-second default when the file omits
  them). The first imported expression is played immediately after import.
- Deleting or renaming the playing imported expression fades it out and clears
  the selection; playing an expression is otherwise independent from motion
  playback, and manual parameter pins still win over expression values.

Do not commit imported expression files or include proprietary expression data
in a pull request without documented redistribution rights.

## Test models

Asset-dependent Rust tests are marked `#[ignore]` and resolve their model
through `mocari_host::test_support`. Two sources, in priority order:

1. Environment variables — they win, so a one-off run or a CI job stays
   explicit.
2. A git-ignored `test-models.json` at the repository root, or the path in
   `L2D_TEST_CONFIG`.

Environment variables:

- `L2D_TEST_MODEL`: path to a `.model3.json`.
- `L2D_STRESS_MODELS`: `;`-separated list of `.model3.json` paths for the
  stress test.
- `L2D_STRESS_ITERS`: optional stress iteration count (default 500).
- `L2D_RENDER_MODEL`: fallback model path for the `render_poc` example.
- `L2D_TEST_CONFIG`: alternate config file path.

Config file — copy [`test-models.example.json`](../test-models.example.json) to
`test-models.json` and edit it:

```json
{
  "directory": "D:/Live2D/models",
  "model": "D:/Live2D/models/haru/haru.model3.json",
  "stress": ["D:/Live2D/models/haru/haru.model3.json"]
}
```

- `directory` is scanned (up to four levels deep) for `*.model3.json`. Results
  are sorted, and the first model becomes the single model most tests use.
- `model` overrides the scan for those tests.
- `stress` overrides the list the reload stress test uses; by default it is
  every discovered model.
- Relative paths resolve against the config file.
- Unknown keys and missing files are hard errors, so a typo cannot silently run
  the gated suite without a model.

```bash
cp test-models.example.json test-models.json   # edit "directory"
cargo test --workspace -- --ignored
```

Check what the config resolves to:

```bash
cargo run -q -p mocari_host --example test_models             # summary
cargo run -q -p mocari_host --example test_models -- --model  # single path
cargo run -q -p mocari_host --example test_models -- --stress # ';' list
```

The vendored Mocari crate cannot be patched for this — it reads
`L2D_TEST_MODEL` itself — so feed that variable from the same config:

```bash
export L2D_TEST_MODEL="$(cargo run -q -p mocari_host --example test_models -- --model)"
cargo test --manifest-path third_party/mocari/Cargo.toml --lib -- --ignored --skip hiyori
```

```powershell
$env:L2D_TEST_MODEL = (cargo run -q -p mocari_host --example test_models -- --model)
cargo test --manifest-path third_party/mocari/Cargo.toml --lib -- --ignored --skip hiyori
```

`--skip hiyori` is required unless you also place the upstream Hiyori sample
assets under the git-ignored `third_party/mocari/assets/`: two ignored tests
(`hiyori_binding_parameter_map_matches_layout` and
`parses_hiyori_parts_with_default_opacity`) read those files directly and are
not satisfied by `L2D_TEST_MODEL`. Without the skip they fail, not skip.

The model and its textures remain local. CI does not download them, so GPU and
real-model coverage is manual. Never commit `test-models.json`, model files, or
exported variables.

### Sweeping a whole library

When `directory` points at a real library, check every model at once instead of
the few the gated tests select:

```bash
cargo run -p mocari_host --release --example sweep_models
```

The sweep loads each discovered model, renders a frame, and prints its motion
group, parameter, and load-time counts. Pass `--frames N` to render `N` frames
per model, which also exercises the incremental mesh, glue, and animator update
path. Failures appear inline and in the
summary, and the command exits non-zero, so it works as a corpus gate. Use
release mode: a debug build spends most of the run decoding `.moc3` files.
`directory` alone decides the list, so an explicit `model`/`stress` entry does
not hide models from a sweep; a config without `directory` falls back to the
stress list and the command says so before it starts. When nothing resolves (no
config, an unreadable config, or a `directory` that contains no models) the
command prints the resolver's message and exits `2`.

A failure here means the model does not load in the viewer either. Recent
findings went into the vendored patches: 248 of 248 models in the local corpus
load since `0006` stops a degenerate glue entry from failing the whole model
(`third_party/mocari/UPSTREAM.md`).

## Remote catalogs

A remote catalog is a directory served over HTTP(S) with this layout:

```text
catalog/
├── index.json
└── packages/
    ├── model_a.zip
    └── model_b.zip
```

`index.json` follows `live2d-viewer.pkg-index/v1`:

```json
{
  "schema": "live2d-viewer.pkg-index/v1",
  "packages": [
    {
      "id": "model_a",
      "name": "Model A",
      "latest": "1.0.0",
      "versions": [
        {
          "version": "1.0.0",
          "url": "packages/model_a.zip",
          "sha256": "<lowercase hex>",
          "size": 123456
        }
      ]
    }
  ]
}
```

The app accepts either the directory containing `index.json` or the full
`index.json` URL. Package URLs resolve against the catalog directory. ZIP paths
are validated against traversal, absolute paths, drive letters, and zip bombs;
the installed directory is renamed into place atomically.

The SHA-256 hash proves integrity relative to the index. It does not
authenticate the publisher. Use HTTPS and a catalog you trust. See
`server/README.md` for the generator and nginx sample.

## Android storage permission

The manifest retains `MANAGE_EXTERNAL_STORAGE` and pre-Android-13 read access
for the optional custom-path feature. Google Play restricts these permissions;
this project does not currently claim Play Store readiness. The core app works
with remote and app-managed models without broad storage access.
