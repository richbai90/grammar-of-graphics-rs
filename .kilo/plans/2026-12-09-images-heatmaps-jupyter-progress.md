# Progress: images + heatmaps, Jupyter/Marimo integration (2026-12-09)

Handoff note for a new agent resuming mid-implementation. Working tree has
uncommitted changes (4 files, ~390 insertions). **`src/build.rs` currently
does not compile**: it calls `build_cell_rects(...)`, which has not been
written yet. Everything else compiles pending a `cargo check`.

## Task (user request)

Two features became critical in this ggplot-style Rust plotting engine:

1. **Render images and heatmaps**
2. **Jupyter/Marimo integration**

Design source of truth: `resources/A Layered Grammar of Graphics.txt`
(Wickham 2010). Existing geoms: point, text, path, line, polygon, bar,
histogram, boxplot, errorbar, ribbon. Stats: Table 7 (bin, count, boxplot,
contour, density, identity, jitter, qq, quantile, smooth, summary, unique).

## Decided design

### Heatmaps

- `GeomKind::Tile` and `GeomKind::Raster` in `src/geom.rs` — rectangle
  cells centered at (x, y). Cell extents resolved per axis, in priority
  order: (a) stat-computed `xmin`/`xmax` (resp. `ymin`/`ymax`) columns
  mapped through the position scale; (b) discrete slot width × frac
  centered on the slot center; (c) inferred grid: sorted unique normalized
  values, edges at midpoints, extended half a step at the boundary
  (single value → ±0.5). Raster forces frac = 1.0; Tile uses
  `Geom::width` (default 0.9 → visible gaps). Identity default stat.
- `StatKind::Bin2d` in `src/stat.rs` — rectangular binning of (x, y);
  emits `x`, `y` (cell centers), `xmin`, `xmax`, `ymin`, `ymax`,
  `count`, `density` (= count / group_total / cell_area), plus preserved
  group columns; one row per non-empty (cell, group); sorted by (ix, iy,
  group). `default_geom()` → Raster. `StatParams.bin_height: Option<f64>`
  added (bin_width covers x, bin_height covers y, `bins` covers both axes
  when no widths given). Python: `stat_bin2d(bins=, bin_width=,
  bin_height=)`.

### Images

- `Aesthetic::Image` in `src/mapping.rs` — name `"image"`. Pass-through:
  **no scale** (excluded in `build_scale_table`'s needed loop) and never
  trained; excluded from legends too (one exclusion not yet done, see
  below).
- `GeomKind::Image` — per-row image stamps: the `image` aesthetic holds a
  file path (Str column or constant via `image_path=` param); rendered
  centered at (x, y); `size` aesthetic = width in px (default 48, clamp
  4..512), height from aspect ratio; `alpha` applied. Validation in
  `build()`: Image geom requires an Image mapping.
- `ImageSpec { data: Arc<[u8]> (encoded PNG/JPEG/GIF/BMP), xmin, xmax,
  ymin, ymax }` added to `PlotSpec.images` (data-space rect). `build()`
  normalizes after scale training (post polar-expansion adjustment) into
  `BuiltPlot.images: Vec<BuiltImage { data, x0, x1, y0, y1 }>` in
  normalized [0,1] units via `scale.map_continuous(scale.transform_value(v))`.
  Drawn in EVERY panel, under the layers (ggplot2 annotation semantics).
  Python: `annotate_image(source, xmin, xmax, ymin, ymax)` where source is
  bytes or a path (wrapper reads the file).

### Jupyter/Marimo

- Native `Plot`: keep `_repr_png_`/`_repr_svg_`; ADD `_repr_html_`
  (returns the inline SVG string) and `_repr_mimebundle_(**kwargs)`
  returning `{"image/svg+xml": str, "image/png": bytes}`, honoring
  `include`/`exclude` kwargs (lists of mime strings); if the bundle is
  empty, fall back to `{"text/plain": repr}`. This covers IPython
  (mimebundle first) and marimo (checks `_repr_html_`/`_repr_png_`/...).
- Wrapper `Plot`: same `_repr_html_`/`_repr_mimebundle_` delegates + a
  `display()` method (uses `IPython.display.display` when importable,
  else falls back to `show()`).
- NOTE: no IPython/marimo installed in `.venv` — test the methods
  directly, not real notebook rendering.

## State on disk (uncommitted)

Done and self-consistent:

- `src/mapping.rs` — `Aesthetic::Image` (+ name/parse + roundtrip test).
- `src/geom.rs` — Tile/Raster/Image kinds (`default_stat` Identity,
  `supported()` lists, `is_tile()`, `name()`, `Geom::new` width: Raster→1.0,
  Tile/Image→0.9) + test `tile_kinds_default_full_or_gapped`.
- `src/stat.rs` — Bin2d variant (+ name, default_geom, computed_variables),
  `StatParams.bin_height`, `compute_bin2d` + `axis_edges` + `edge_bin`
  helpers, tests `bin2d_counts_and_extents`,
  `bin2d_fixed_cell_size_and_grouping`, updated
  `bin_computed_variables_documented`.
- `src/build.rs` (PARTIAL, does not compile) —
  `MappedData.image: Vec<String>`; `ImageSpec`/`BuiltImage` structs;
  `PlotSpec.images` + `BuiltPlot.images` + Default fields; `build()`:
  image-geom validation, image normalization block (after polar
  expansion), `BuiltPlot.images` wiring; `build_scale_table` skips Image;
  `materialize` pads a constant Str column for X **and** Image; `map_data`:
  image-path extraction + dispatch `if kind.is_tile() { build_cell_rects }
  else if is_interval() || wants_band { build_rects }`.

## Remaining work (in order)

1. **build.rs — write `build_cell_rects` + helpers** (insert before
   `build_rects`, ~line 1530). Suggested shape:
   - `struct CellGrid { values: Vec<f64>, edges: Vec<f64> }` with
     `span_of(v) -> (f64, f64)` (binary_search on values; Err → (v, v));
     `fn cell_edges(values: &[f64]) -> CellGrid` (dedup finite values,
     sorted; edges = u0-h0, midpoints, u_last+h_last; h = half first/last
     step; single value → ±0.5).
   - `fn cell_span(scale, lo_col, hi_col, i, center, slot_width: Option<f64>,
     grid: Option<&CellGrid>, frac) -> GogResult<(f64, f64)>`: stat extents
     (`as_f64` both, map through scale, min/max) > slot width×frac centered
     > grid span shrunk around its midpoint by frac > fallback (center, center).
   - `build_cell_rects(work, out, scales, md)`: xs/ys scales; xmin/xmax +
     ymin/ymax columns; frac = 1.0 for Raster else geom.width; slot widths
     via `discrete_slot_width()` only when `kind != DomainKind::Continuous`;
     build grids only when no stat extents and no slot (i.e. continuous);
     clamp rect sides min/max; push into `md.rects`.
2. **build.rs — `build_legends`**: add `Aesthetic::Image` to the skip list
   (`aes.is_position() || matches!(aes, Weight | Group | Label)` ~line 1770).
3. **src/render.rs**:
   - Dispatch in `draw_layer`: `Tile | Raster => draw_tiles(...)`,
     `Image => draw_images(...)`.
   - `draw_tiles`: like `draw_intervals` minus the errorbar/boxplot/polar
     branches — fill-only `Rectangle` per rect, clamp rect to [0,1] like
     `draw_intervals` does, fill = `point_fill` + alpha.
   - `draw_images`: per row, skip empty `md.image[i]`; load+decode with a
     `HashMap<String, image::DynamicImage>` cache (thread through
     `draw_plot` → `draw_panel` → `draw_layer`); width = `md.size[i]`
     (default 48, clamp 4..512), height by aspect; composite alpha
     (`md.alpha[i]`) onto PANEL_BG; draw via
     `BitMapElement::with_owned_buffer(pos, (w, h), rgb_buf)` (in
     `plotters::prelude`), pos = top-left = center − (w/2, h/2).
   - Image annotations: decode each `BuiltImage.data` once in `draw_plot`
     into `Vec<image::DynamicImage>`; in each panel, after grid lines and
     BEFORE layer geoms, map the normalized rect through `tf.point`
     (corners), resize to the pixel rect (stretch, like ggplot2
     annotation_raster), composite, blit with `BitMapElement`.
   - Helpers: `fn decode_image(bytes) -> GogResult<DynamicImage>` and
     `fn image_to_rgb(img, w, h, alpha, bg) -> GogResult<Vec<u8>>`
     (`image::imageops::resize(&img.to_rgba8(), w, h, Triangle)`, then
     blend each px over bg; w/h min 1).
   - `draw_legend_key`: add `Tile | Raster` to the Bar/Histogram rect arm;
     `Image` → small filled rect.
4. **Cargo.toml** — `image` features `["png", "jpeg", "gif", "bmp"]`
   (currently png only, 0.24.9) AND add
   `plotters-svg = { version = "0.3.7", default-features = false,
   features = ["image"] }`. **Critical**: plotters-svg has NO default
   features; without its `image` feature `SVGBackend::blit_bitmap` falls
   back to per-pixel `draw_pixel` (giant SVGs). Same 0.3.7 version as
   plotters' dependency → feature unification applies. `image` 0.24.9 is
   already in Cargo.lock (plotters-svg uses image 0.24 too).
5. **src/python/mod.rs**:
   - `geom_raster`/`geom_tile` via `add_geom(py, kind, kwargs, None)`.
   - `kwargs_to_layer`: add `"bin_height"` param → StatParams.bin_height;
     `"image_path"` → `mapping.set(Aesthetic::Image,
     AesSpec::Const(Value::Str(path)))` (the plain `image="col"` kwarg
     already flows through `Aesthetic::parse` → Var).
   - `stat_bin2d(bins, bin_width, bin_height, **kwargs)` → Layer
     Raster + StatKind::Bin2d (mirror stat_bin).
   - `annotate_image(data: Vec<u8>, xmin: f64, xmax: f64, ymin: f64,
     ymax: f64)` → push `ImageSpec { data: data.into(), ... }`
     (`Arc<[u8]>` from Vec<u8> via `.into()`).
   - `_repr_html_` (returns `self.svg(py, 640, 480)`),
     `_repr_mimebundle_` (see design above).
   - `params_to_stat`: thread bin_height.
6. **python/gog/__init__.py** — documented wrapper methods (mypy --strict
   clean, jedi-resolvable): `geom_raster`, `geom_tile`, `geom_image`
   (image_path= str param; image= via kwargs), `stat_bin2d`,
   `annotate_image` (bytes | path → read), `display()`,
   `_repr_html_`, `_repr_mimebundle_`.
7. **python/gog/_native.pyi** — stubs for EVERY new native Plot method
   (tests/test_python_api.py `test_stub_covers_every_plot_method` enforces
   parity with `dir(_native.Plot)`).
8. **Tests**:
   - build.rs: discrete×discrete tile rects (slot extents), bin2d rects
     from stat columns, image path extraction, BuiltImage normalization.
   - render.rs: raster svg has `<rect` elements; annotate_image svg
     contains `<image` (SVG embeds base64 PNG — only after the
     plotters-svg/image feature); png magic valid.
   - tests/test_python_api.py: geom_raster svg/png; stat_bin2d;
     annotate_image with an embedded 1×1 PNG constant (or write one to a
     temp file with the `image` crate? No — embed base64 constant);
     `_repr_html_` contains "<svg"; `_repr_mimebundle_` keys + bytes;
     geom_image with a temp PNG file.
9. **Gallery + docs**: examples/gallery.rs + python/gog/gallery.py
   (heatmap via stat_bin2d + a matrix raster; annotate_image example),
   README features/layout bullets, CHANGELOG entries.
10. **Verification**: `cargo fmt --check`, `cargo clippy --all-features`
    (-D warnings per README), `cargo test` (perf gate
    tests/perf_1m_rows.rs ≤1s release must keep passing), `maturin
    develop` (in .venv), `python -m unittest tests.test_python_api`,
    `dmypy`/`mypy` on python/gog.

## Gotchas learned

- `MappedData` filter: Str columns are NOT filtered (only continuous
  missing + unseen discrete codes) — empty image paths (missing values)
  must be skipped at render, not error.
- `materialize` inserts mapped Var columns under `aes.name()` →
  `resolve_column` falls back `out.column(var).or(out.column("image"))`.
- `map_position` errors on missing values, but `build_filter` drops
  missing continuous rows first, so `md.x` has no NaN.
- `draw_intervals` clamps rects to [0,1]; `draw_tiles` must too.
- `BitMapElement::with_owned_buffer(pos, (w, h), buf)` needs exactly
  3 bytes/px (RGBPixel); draws at the TOP-LEFT corner; no auto-scaling —
  resize yourself. `From<(Coord, DynamicImage)>` needs plotters' `image`
  feature (default-on), but SVG embedding needs plotters-svg's own
  `image` feature (NOT default — hence the direct dep).
- `palette`/HCL fill gradient machinery already supports continuous fill
  scales → heatmap legends come free (`Legend::Continuous` gradient bar).
- Repo conventions: edition 2024 (let-chains used), extensive `///` doc
  comments mirroring the paper's section numbers, clippy -D warnings,
  GIL released for render paths in Python bindings.
- `python/gog/__pycache__` and `_native.cpython-314...so` exist;
  rebuild with `maturin develop` after Rust changes before Python tests.
- The `kilo_memory_save` tool kept failing with "Provide text to
  remember." — if saving memory again, pass the `text` parameter (the
  `reason` param belongs to action=skip only).

## Reference: existing code landmarks

- `src/build.rs`: build() ~line 200; build_scale_table ~440; materialize
  ~470; map_data ~840; build_map_ctx ~965; map_position ~1065; build_rects
  ~1560; apply_position ~1710; build_legends ~1790.
- `src/render.rs`: draw_plot ~155; draw_panel ~240; draw_layer ~540;
  draw_intervals ~850; draw_legends ~1140; draw_legend_key ~1230;
  HEAVY_POINTS threshold ~150.
- `src/stat.rs`: compute ~195; compute_bin ~275; compute_count ~380;
  tests ~1210.
- `src/python/mod.rs`: kwargs_to_layer ~130; add_geom ~1150; output
  methods (save/png/svg/show/_repr_*) ~1050-1130; pymodule ~1270.
