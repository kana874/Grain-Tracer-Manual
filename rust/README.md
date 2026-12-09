# GrainTracer Manual Rust — 0.1.0-alpha

Experimental standalone Rust implementation on branch rust-rewrite. The JavaScript app at the repository root is retained as the reference; main and its GitHub Pages configuration are not modified. The Rust application contains no hand-written JavaScript, and uses eframe/egui with the glow GPU backend (WebGL on web).

## Build

Native (Windows, Linux with eframe/rfd system dependencies, macOS):
```sh
cd rust
cargo test
cargo run --release
```

Browser:
```sh
cd rust
rustup target add wasm32-unknown-unknown
cargo install trunk --locked
trunk serve --release
```
Open the URL printed by Trunk. For static hosting run trunk build --release and serve the contents of rust/dist over HTTPS. The branch CI builds Windows and browser artifacts without deploying Pages. The web runtime uses generated JS bindings.

## Implemented in source (not yet runtime verified)

- Native/web UI, local file selection, GPU-backed preview, pan/zoom, visibility toggle (H), polylines/straight lines/erase, history.
- BMP, PNG, JPEG, TIFF, WebP with a 128 MiB file and 24 MP decoded-image cap. Full decoding is deliberately bounded, not equivalent to the old tiled reader.
- Manual X/Y calibration and scale bar, H1–H3/V1–V3 intercepts, stroke-width merging, overlap flag and count correction.
- Full image scanline union-find planimetry, interior 1 / edge 0.5, manual markers; provisional automatic counts.
- Separate JSON format with SHA256 identity check. CSV Japanese headings; JPEG overlays; new XLSX with embedded JPEG.
- Core tests for duplicate merging, border half weight, closed region, empty image and weighted intercept mean.

## Not yet at feature parity

VSI/ETS and JPEG2000, partial/tiled reading and source-resolution detail, TIFF/VSI automatic calibration, old project JSON/IndexedDB migration and autosave, preference persistence, freehand/snap/existing stroke width editing, saturation/sharpness/color recommendation, Japanese ribbon and fonts, exact JPG labels/legacy formatting, existing XLSX non-destructive append, paired export and uncalibrated confirmation, Worker-based planimetry, precise old/new output regression tests, production memory and performance profiling. Undo currently snapshots the project (100 limit); not the final optimized data structure.

Do not use the alpha for production measurements until real-image and legacy parity tests pass. Current scanline logic preserves the legacy limits and assumptions; it is not a certification of ASTM compliance. No speed improvement is claimed without benchmarks. Source-level changes are not a successful build or deploy.

## Next steps

1. Verify CI build and desktop/browser smoke tests.
2. Port range-based BMP/TIFF and ETS pyramid reader with bounded cache and JPEG2000 decoding; verify with actual VSI specimens.
3. Add old JSON import/autosave, remaining drawing and calibration operations, and OOXML-preserving workbook append.
4. Compare results against main on identical traces including edge cases, then benchmark load time, pan FPS, calculation latency and peak RAM on the target computer.
