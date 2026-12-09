# GrainTracer Manual Rust — two independent frontends

Branch rust-rewrite retains the legacy source and main remains untouched. Windows is now a native Rust executable using eframe/egui + OpenGL. It does not use a browser, a WebView, a local HTTP server, HTML, JavaScript, or WASM at runtime. The web build uses the original v0.2.20-alpha HTML/CSS with Rust/WASM kernels. Both targets use the same Rust measurement and reporting modules.

## Windows (native)

```powershell
cd rust
cargo test
cargo run --release --bin graintracer-rust
```

The artifact is graintracer-rust-windows-native, containing graintracer-rust.exe. It opens a standalone native window. The old rust/desktop localhost launcher is retained only as historical reference and is excluded from CI and distribution.

Native UI recreates the eight Japanese ribbon tabs, dark palette, drawing, width editing, layer display, calibration, intercept and planimetric controls. Japanese font fallback uses fonts installed in Windows; no font is bundled. Native appearance is a reconstruction, not pixel-identical HTML/CSS. Uses Rust file dialogs, BMP/PNG/JPEG/TIFF/WebP reading, OpenGL preview, history, image quality adjustment, sampled BMP row reads, Rust JSON/CSV/JPG/new XLSX export. Planimetry runs on a background Rust thread. Native BMP preview and result image decode directly from source file in bounded rows, not full-image allocation. Other formats retain 128 MiB input / 24 MP full-decode limits.

**Native gaps:** real VSI/ETS/JPEG2000 compatibility validation, high-resolution viewport tiles, large TIFF partial decoding and automatic metadata calibration, browser JSON compatibility and persistent autosave/preferences, existing XLSX append, SVG/PNG exports, exact annotation/report formatting and paired export, some UI and status behavior. Native is still alpha; do not use as the production replacement before real-image parity checks.

## Browser (same original HTML/CSS)

```sh
cd rust
rustup target add wasm32-unknown-unknown
cargo install wasm-pack --locked
wasm-pack build --target web --release --out-dir dist/pkg --out-name graintracer_rust --no-opt
node build-parity.mjs
node test-parity.mjs
cd dist
python -m http.server 8080
```

Open http://localhost:8080. Host the full dist folder on HTTPS for browser distribution. The browser artifact is graintracer-rust-web. Existing GitHub Pages deployment is not changed.

Rust/WASM paths: intercept calculation, full-image planimetry in a module Worker, planimetric metrics, brightness/contrast/saturation/sharpness, color suggestions, line distance, BMP header parsing, bounded BMP/TIFF row sampling, CSV quoting/encoding, sampled SHA-256 source identity. The build preserves the original UI prefix exactly.

The browser shell still uses JavaScript for DOM events, browser file APIs, Canvas, project state, storage, TIFF metadata parsing, VSI/ETS/JPEG2000, and export composition/OOXML workbook editing. Existing behavior is kept to avoid dropping features; migration is not complete. Generated wasm-bindgen glue will remain even after further migration.

## Verification

Independent web and Windows CI jobs: native Rust tests/build, WASM build, legacy fixture comparison, pixel/report/hash comparison, Chromium smoke tests of all eight ribbon layouts, BMP load, tracing and measurement. No measured speed or memory improvement is claimed. Native UI and real VSI/workbook parity still require verification.

Native VSI alpha: choose a .vsi or .ets file in the image dialog, or choose the parent directory containing the .vsi and _name_/stack*/ ETS companions. Select a stack and retry if necessary. The reader supports single-plane 8-bit grayscale/RGB, uncompressed, JPEG and JPEG2000 tiles (hayro-jpeg2000), with bounded disk reads and pyramid preview. Calibration is only applied when metadata and geometry are consistent and origin is known. Unknown geometry is flagged; verify before measurement. Synthetic uncompressed ETS test added; compressed tiles and actual microscope specimens still require validation. Windows release uses the GUI subsystem, forces dark theme and reports startup errors in a dialog.
