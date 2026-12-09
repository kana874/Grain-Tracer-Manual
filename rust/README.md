# GrainTracer Manual Rust — UI/feature parity migration

The default build for rust-rewrite now uses the **original v0.2.20-alpha HTML/CSS** and existing feature-complete browser shell, with Rust/WASM replacing the measurement and image-processing kernels. The previous egui prototype is retained in rust/src/main.rs for reference only; it is no longer the primary distributed UI. The main branch and current GitHub Pages deployment are untouched.

## Browser build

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

Open http://localhost:8080. Serve the entire dist directory together, not index.html alone. Use HTTPS for remote deployment.

## Windows build

After the browser build, run from rust:
```sh
cargo build --manifest-path desktop/Cargo.toml --release
```
The standalone EXE embeds the same web files and starts a read-only HTTP server bound to 127.0.0.1:18193 only. It opens the default browser; keep its console open. The stable port preserves browser-local storage across launches in the same profile. It is not an embedded native WebView window. The launcher does not read or transmit user images.

## Rust/WASM paths

- H1–H3 / V1–V3 intercept calculation, round-ended stroke bands, overlap and half weights.
- Full-image scanline union-find planimetry in a separate module Web Worker. Progress currently starts/ends instead of reporting each row.
- Brightness, contrast, saturation, sharpening, line-color suggestions.
- BMP header parsing and bounded BMP/TIFF row sampling; browser File.slice preserves legacy large-image limits.
- Point-to-segment distance used by erase and select.

The build checks exact original HTML/CSS prefix preservation and replaces named legacy functions at build time; it aborts if a source marker is missing/ambiguous. The old bundle stays intact at the repository root.

## Functionality retained in original browser shell (not yet translated to Rust)

VSI/ETS folder selection and tiled JPEG/JPEG2000 decoding/cache, TIFF metadata parsing/calibration, native browser Canvas rendering, controls and event handling, autosave and project settings, image fingerprint and legacy JSON compatibility, export including existing workbook append and annotated JPG, file permissions, and remaining application state. These are intentionally not removed to avoid regressions. This is a compatibility-preserving **partial Rust migration**, not a complete language rewrite. Original browser limitations remain, including format coverage. Browser-local data are origin-specific; use JSON to transfer work between Pages and the local launcher.

## Verification

CI builds the WebAssembly library and the embedded Windows launcher, runs Rust unit tests, compares 25 trace fixtures against the actual legacy source, tests image-processing parity, and runs Chromium smoke tests for eight ribbon tabs, BMP loading, drawing, intercepts and worker planimetry. Successful compilation alone is not proof of real VSI compatibility or complete visual/functional parity; compare real microscope images and XLSX results before production use. No performance improvement is claimed until measured.
