# Changelog

## Unreleased

### Figure composition
- `figure([p1, p2, p3], ncol=, nrow=, widths=, heights=, title=, width=,
  height=)` composes independent plots onto one canvas at the given
  canvas size; the output methods and repr hooks render at the
  configured size unless overridden per call. A subplot is a complete `Plot` —
  composition sits one level above the grammar (facets partition one
  graph; a figure juxtaposes finished graphs). Each subplot is
  re-laid-out at its grid cell, so text stays crisp and every axis keeps
  its own range. Subplot build errors are prefixed with the subplot
  number.
- `Figure.gather_scales(*aesthetics)` collects one unified legend per
  named non-position aesthetic: every subplot must carry an equivalent
  scale (limits, breaks, labels, palette and trained range compared
  within floating point tolerance — e.g. 0.0 vs 5.55e-17 trained lows
  count as the same scale); genuinely different scales error instead of
  being normalized. Gathered legends render in a single column on the
  right of the canvas.
- The `Figure` type carries the same output surface as `Plot`
  (`save`/`png`/`svg`/`show`/`display` and the notebook repr hooks).
- Fixed: the composed SVG emitted malformed `translate(x,y` transforms,
  so notebook renderers dropped them and every subplot drew on top of
  each other at the origin.
- `scale_fill_continuous(limits=, breaks=, labels=, name=)` and
  `scale_color_continuous(...)`: configure non-position continuous
  scales — data-space limits let figure subplots with different value
  ranges produce identical scales so `gather_scales` accepts them.
- Fixed: axis tick/title bands shrink when empty (e.g. `breaks=[]`,
  `ylab("")`), so narrow canvases — figure subplot cells in particular —
  give the reclaimed space to the panel instead of clipping it.

Native ndarray input and imshow-style raster rendering.

### Data input
- numpy ndarrays are accepted natively: dict column values may be
  ndarrays (or any `tolist()`-able array-like — pandas Series, pyarrow
  arrays) and are converted through `tolist()` so numeric dtypes infer
  correctly instead of stringifying; nested column values now error with
  guidance instead of silently garbling.
- A 1-D ndarray passed as plot data becomes a single `value` column; a
  2-D ndarray is treated as an image (`x` = column index, `y` = row
  index, `value` = intensity).

### geom_raster
- `geom_raster(image=<2-D array>)` renders the array like matplotlib's
  `imshow`: `x` = column index, `y` = row index, value on the fill
  scale, cell edges at half-pixel extents, position scales pinned to the
  pixel grid with no expansion, and (default `origin="upper"`) a
  reversed y axis putting row 0 at the top; `origin="lower"` restores
  bottom-up rows.
- `geom_raster(image=<3-D (H, W, 3|4) array>)` renders true-color
  RGB(A): float arrays are read as `[0, 1]` intensities (clamped, like
  imshow), other dtypes as `[0, 255]`, encoded to PNG and stretched
  across the pixel grid as an under-layer annotation (no fill scale, no
  legend).
- `geom_raster()` with no position aesthetics and image-style data
  (columns `x`, `y`, `value` — e.g. `ggplot(two_d_array)`) auto-maps
  `x`/`y`/`fill` and applies the same image geometry.

### Rendering
- `colorbar(position=, scheme=, height=, width=)`: plot-level colorbar
  configuration — placement `position=` `"right"` (default) / `"left"` /
  `"none"` (hides all legends and reclaims the column); color scheme
  `scheme=` selecting a named scientific colormap for the fill aesthetic
  (48 built-in via the prismatica crate: matplotlib's viridis/magma/
  plasma/inferno/cividis/twilight/mako/rocket plus 40 Crameri maps;
  case-insensitive); and dual-unit `height`/`width`: values ≤ 1.0 are
  fractions of the total figure height (resp. width), values > 1.0 are
  absolute pixels (truncated). Defaults: height 1.0 (full panel height,
  centered on the panel), width 18 px. Multiple continuous legends split
  the panel span into slots, and named schemes render their true
  multi-stop ramp in the bar.
- `scale_fill_cmap(name)` / `scale_color_cmap(name)`: aesthetic-level
  named color schemes (the grammar-proper home of the colormap; the
  colorbar's `scheme=` is a shortcut for the fill scale).
- Tile/raster layers above 4096 cells rasterize into an offscreen bitmap
  embedded in the SVG output, keeping document size independent of the
  cell count (a 570×570 image previously emitted ~325k `<rect>`
  elements, ~26 MB, which marimo refuses to display).
- Continuous legends (colorbars) stretch from the top of the legend
  column down to the panel bottom (matplotlib colorbar semantics)
  instead of a fixed 40 px bar; multiple continuous legends share the
  band, and discrete legends stack above them.
- `build()` accepts annotation-only plots (image annotations with no
  layers), which the true-color path relies on.
- `Scale::range()` keeps the transformed domain ordered under a
  decreasing transform, so `scale_y_reverse` combined with explicit
  limits orients correctly (low values at the top) instead of silently
  un-reversing.

## 0.2.0

Images, heatmaps and Jupyter/marimo integration.

### Grammar core
- `tile` / `raster` geoms (paper §3.1.3): rectangle cells centered at
  (x, y) with extents resolved in priority order — stat cell extents
  (`xmin`/`xmax`/`ymin`/`ymax` columns mapped through the position
  scales), discrete slot widths × the cell fraction, or an inferred grid
  (sorted unique values, edges at midpoints, half-step boundary
  extension). Raster fills its extent completely; tile defaults to 0.9
  for visible gaps.
- `image` geom: per-row image stamps from a file-path column (or a
  constant `image_path=`), drawn centered at (x, y) with the size
  aesthetic as the stamp width in px (default 48) and the layer alpha
  applied; missing/empty paths render nothing.
- `image` aesthetic: a pass-through (no scale, never trained, excluded
  from legends).
- `bin2d` stat (paper Table 7's bin in two dimensions): rectangular
  binning of (x, y) emitting cell centers, `xmin`/`xmax`/`ymin`/`ymax`
  extents, `count` and `density`, one output row per non-empty
  (cell, group); parameterized by `bins`, `bin_width` and `bin_height`.
- Image annotations (`annotate_image`): encoded image bytes spanning a
  data-space rectangle, normalized through the position scales after
  training and drawn under every layer in each panel (ggplot2
  annotation semantics), stretched to the rectangle.

### Rendering
- Tile/raster cells render as fill-only rectangles clamped to the panel;
  legend keys respond with rect glyphs.
- Images are decoded once per render and blitted via
  `BitMapElement::with_owned_buffer`, composited with alpha over the
  panel background; SVG output embeds the bitmap directly (plotters-svg's
  `image` feature) instead of falling back to per-pixel `draw_pixel`.

### Python bindings (PyO3 + maturin)
- `geom_tile` / `geom_raster` / `geom_image`, `stat_bin2d(bins=,
  bin_width=, bin_height=)`, `annotate_image(source, xmin, xmax, ymin,
  ymax)` (bytes or a path — the wrapper reads the file).
- Jupyter/marimo display: `_repr_html_` (inline SVG) and
  `_repr_mimebundle_` (SVG + PNG bundle honoring `include`/`exclude`,
  `text/plain` fallback) on both the native and wrapper `Plot`, plus a
  wrapper `display()` helper (IPython when importable, else the browser).
- Gallery additions: a `stat_bin2d` heatmap and a `geom_raster` matrix
  (Rust and Python galleries).

## 0.1.0

Initial implementation of the layered grammar of graphics per
`.kilo/plans/1796248507732-rust-ggplot-python.md`.

### Grammar core
- Columnar `Data` with typed columns (Float/Int/Str/Bool/Ordered),
  explicit missing-value masks, row gathers, and Arrow import (floats,
  ints, strings, bools, plus casting for dictionaries, datetimes, and
  other layouts).
- `Aesthetic`s (x, y, color, fill, shape, size, alpha, linetype, weight,
  label, group) and `Mapping`s with the paper's merge rules (layer
  overrides plot defaults per aesthetic) and `..name..` after-stat
  references.
- Scales implementing transform → train → map (paper §2.2) with
  linear/log10/ln/sqrt/reverse transforms, discrete/ordered level tables,
  pretty breaks, comma number labels, HCL gradient and hue palettes,
  manual palettes, size/alpha ranges, limits, and expansion.
- Geoms classified by dimensionality (paper §3.1.3): point, text, path,
  line, polygon, bar, histogram, boxplot, errorbar, ribbon.
- Statistics (paper Table 7): identity, bin (bin-width parameterized,
  weighted), count, boxplot (five-number summaries), contour (2d KDE +
  marching squares), density (Gaussian KDE, Silverman bandwidth, ymin/
  ymax for ribbons), jitter (position form), qq (erf-bisection normal
  quantiles), quantile (iteratively reweighted least squares), smooth
  (lm + se band), summary, unique.
- Positions: identity, stack (with stack-aware y-axis training),
  dodge, jitter.
- Coordinates: Cartesian; polar with theta = x/y variants where
  position-scale expansion is dropped so pies span the full radius
  (paper §6.2); draw-time log coords that curve straight geoms
  (paper §6.3).
- Facets: wrap and grid with level-count layout, grid strip labels
  (columns on top, rows on the right), and global scale training across
  panels (paper Table 5/6).
- `build.rs`: the plot compiler, resolving the paper §4 hierarchy of
  defaults (stat from geom, geom from stat, mappings merged per
  aesthetic) and validating variable references with typed errors.

### Rendering
- SVG via plotters and PNG via a raw-RGB fast path: very large point
  layers (>100k points) are rasterized directly into the buffer.
- Panels with ggplot2-style grey background and white grid lines from
  scale breaks; shared outer axes; titles/labels with fallbacks to
  variable names; facet strips; legends whose key glyphs respond to the
  geoms using the aesthetic (paper Fig. 7), with gradient bars for
  continuous color and explicit-break keys.

### Python bindings (PyO3 + maturin)
- `ggplot(data, aes)` with chainable `geom_*`, `stat_*`, `scale_*`,
  `facet_*`, `coord_*`, label methods; every call returns a new cheap
  clone.
- Data sources: `__arrow_c_stream__` objects (polars, pandas ≥ 2.2,
  pyarrow) or dicts of lists with type promotion and None-as-missing.
- GIL-released render paths; typed exceptions (ValueError for spec
  errors, RuntimeError for render failures).
- Jupyter integration via `_repr_png_` / `_repr_svg_`.
- Per-layer `data=` overrides (Minard-style multi-layer specs).
- Docstrings on the module, both mapping/plot classes and every chain
  method (rendered in Jupyter help and `help()`); `python/gog/_native.pyi`
  type stubs with per-method docs, a PEP 561 `py.typed` marker, and a
  typed, documented package `__init__` (`mypy --strict` clean).
- The public Python surface (`Plot`, `aes`, `after_stat`, `ggplot`) is
  plain, fully documented Python that wraps the compiled module — so
  editors, `help()` and `inspect.getsource` show complete documentation
  without reading the binary; the compiled classes keep type stubs
  under `gog._native`.
- `[tool.pyright]` project configuration (venv + source `extraPaths`)
  so pyright/basedpyright in nvim and VS Code resolve hover docs —
  pyright does not execute `.pth` files, so the editable install's
  source path must be declared; README documents pylsp/jedi
  environments as well.

### Performance
- `tests/perf_1m_rows.rs`: 1M-row Arrow table → convert → build → PNG
  end-to-end, budgeted at 1 s in release (measured ~0.26 s), with
  per-stage timings printed.

### Gallery
- `examples/gallery.rs` and `python/gog/gallery.py` reproduce the
  paper's Fig. 3 (facets + color), Fig. 10 (facetted histograms),
  Fig. 13 (smoother + se band), Fig. 12 (Minard with per-layer data,
  manual size/color scales), and a tour of the stat family.
