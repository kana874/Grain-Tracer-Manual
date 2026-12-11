# GrainTracer Manual Rust — native-first migration

Branch rust-rewrite retains the original main HTML/JS as a reference. Windows is a native Rust executable using eframe/egui + OpenGL, with no browser, WebView, local HTTP server, HTML, JavaScript or WASM at runtime. Browser distribution continues to use the original v0.2.20-alpha HTML/CSS with Rust/WASM kernels. The native-first modules are intended for later reuse in WASM. main and the existing Pages deployment are unchanged.

## Windows
```powershell
cd rust
cargo test
cargo run --release --bin graintracer-rust
```

Release artifact: graintracer-rust-windows-native / graintracer-rust.exe. The GUI subsystem hides the console. UI supports Japanese system fonts, light/dark themes and text size. The old rust/desktop launcher is historical and excluded from distribution.

### Native-first changes
- VSI/ETS, uncompressed/JPEG/JPEG2000 tiles (hayro-jpeg2000), single-plane 8-bit gray/RGB. Shared 128 MiB decoded tile LRU. BMP and classic TIFF uncompressed 8-bit gray/RGB strip-based region reads. OME metadata calibration. Large images use bounded previews and delayed background viewport detail reads, with stale results rejected by source/rectangle/quality key. Region rendering supports original-coordinate measurement.
- Round caps and joins using lyon stroke tessellation, including draft geometry; numeric stepper buttons; ribbon spacing, group captions and selected-tab underline adapted from main CSS.
- Source identity sampling compatible with main (first/middle/last 64 KiB plus dimensions/depth); legacy full hash retained for import of previous native JSON. Project JSON uses graintracer-manual formatVersion 1. Per-image autosave and global brush/quality settings under LOCALAPPDATA/GrainTracerManual. Stroke history uses shared immutable arrays (500 entries, polyline vertex undo).
- Planimetric stale/verified/origin state, source and calibration labels, per-line/aggregate measurements. Uncalibrated output warning. 17-column intercept and 20-column plan CSV with paired JPG, Excel-only XLSX with embedded measurement image, VSI-name-based filenames. New XLSX layout uses same columns and package-level styling; active visible worksheet append preserves unchanged XML/media parts and prior images, checks sheet protection, image anchors and row limits; original workbook is not overwritten.
- Automated tests added for source fingerprint, TIFF strip reading, OME calibration, report columns/overrides, XLSX consecutive append, project JSON roundtrip, polyline undo and round join raster.

### Verification and limitations
This is still an alpha. Code changes are not proof of successful CI or real-image compatibility. Confirm latest Windows CI, test actual microscope VSI/OME-TIFF, existing user XLSX files, workspace roundtrip between browsers/native, and zoom/pan with real images before production use. Native appearance is a recreation and cannot be claimed pixel identical; some controls, tab layout, interaction and JPG annotation details still differ. Native SVG/composite/transparent preview PNG exports, drag/drop of local files/folders, recursive VSI/ETS discovery, cooperative image-load cancellation, planimetry percentage/cancellation, ribbon persistence and keyboard navigation, and source/detail information are implemented. Preview PNG uses the unadjusted preview, matching main; SVG retains original coordinates. Image reading can cancel between rows, tiles and chunks; ordinary compressed image decode runs on a worker and its result is discarded on cancellation, but an individual decoder call cannot be interrupted mid-call. Full viewport cache optimization and browser portability of the new native modules remain pending. Compressed TIFF/BigTIFF and multi-plane ETS are outside original supported partial-read format. The 128 MiB input/24 MP cap remains for other full-decode formats. No performance figures are claimed without benchmarks.

## Browser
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

Host the entire dist folder over HTTPS for distribution. Original browser HTML/CSS is preserved. Existing Rust/WASM paths include intercept, planimetry Worker, statistics, pixel quality, color suggestions, distance, BMP header, BMP/TIFF row sampling, CSV encoding, SHA-256 identity. Browser shell still uses original JavaScript for DOM, file APIs, rendering, state, storage, TIFF/VSI metadata, ETS/JPEG2000, report assembly and workbook editing. The new native-first functions are not all connected to the browser yet.
