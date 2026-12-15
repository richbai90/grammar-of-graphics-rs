# Changelog

## Unreleased

### Breaking changes
- The named color scales are consolidated into one entry point:
  `scale_fill_scheme`/`scale_color_scheme` accept **any** scheme in the
  prismatica registry — continuous colormaps (viridis, batlow, RdBu, ...)
  as multi-stop ramps and qualitative palettes (Set1, Tableau10, ...) as
  fixed categorical colors — replacing the split
  `scale_fill_cmap`/`scale_color_cmap` (colormaps only) and
  `scale_fill_brewer`/`scale_color_brewer` (qualitative palettes; the
  ggplot2-derived name encoded palette provenance rather than anything
  the function enforces). The domain kind was already data-driven and
  every palette variant samples both ways — a ramp on discrete data
  samples evenly across levels (ggplot2's `viridis_d`) and a palette on
  continuous data steps through its colors (matplotlib `ListedColormap`
  semantics) — so the split had no behavioral content; the wrong-kind
  `TypeError`s are gone because there is no wrong kind. The Rust side
  mirrors this: `Palette::named(name)` now resolves both collections and
  `Scale::cmap`/`Scale::brewer` fold into `Scale::scheme(aesthetic,
  name)`. Unknown names error with the full list of both collections.

### Fixed
- `geom_matrix` cell labels no longer shift onto the panel edges when a
  `scale_x_continuous`/`scale_y_continuous` call follows the geom without
  `limits=` (e.g. `breaks=[0, 1]` + `scale_y_reverse()`): the breaks-only
  call wiped the cell-grid pinning `geom_matrix` applies to the position
  scales, so with zero expansion the retrained data domain put cell
  centers on the panel boundary. Omitted limits now keep whatever the
  scale already carries.
- Dense scatter PNGs (the notebook display fallback above ~100k points)
  now honor `shape=`: the heavy-point raster fast path stamped circles
  for every marker shape, so `geom_point(shape=Shape.Square)` (and any
  other glyph) rendered as round blobs that merged into star-like
  clusters at the edge of a dense cloud. All six marker shapes are now
  rasterized with the same geometry as the vector path.

### Color scheme enums (`gog.colors`)
- New `gog.colors` submodule: the color-scale vocabulary as typed enums
  instead of magic strings, generated from the prismatica registry's own
  classification (`ColormapKind`). `continuous`, `divergent`, `cyclic` and
  `multi_sequential` hold the continuous colormaps (rendered as gradients
  by `scale_color_scheme(colors.divergent.RdBu)`), and `categorical` the
  70 qualitative palettes (`scale_color_scheme(categorical.Set1)`).
  The unified `scale_color_scheme`/`scale_fill_scheme` and
  `colorbar(scheme=)` accept enum members or plain strings from either
  kind — the kind selects the palette variant, not validity. Members
  mirror canonical registry names (hyphens become underscores:
  `cyclic.CET_C1`) and subclass `str`, so
  `continuous.viridis == "viridis"`; strings keep working everywhere.
- `available_schemes_by_kind()` exposes the registry classification
  (sequential / diverging / cyclic / multi_sequential / qualitative) behind
  the enums, and `gog._native` gained the same function. The checked-in
  `python/gog/colors.py` is regenerated with `python -m gog._gen_colors`;
  a test sweep keeps it in sync with the registry.

### Closed-set aesthetics as enums
- Marker shapes and linetypes are now validated enums instead of raw
  strings end to end (`MarkerShape`/`LineType` in the Rust core, the
  built mark data, legend keys and the renderer). A typo'd glyph name
  is a spec error listing the valid names — previously `aes(shape=...)`
  constants with an unknown name were unreachable from Python and a
  Rust-side typo silently drew circles.
- Python API gains `gog.Shape`, `gog.LineType` and `gog.Position`
  native enum classes (`Shape.Circle`, `Shape.Triangle`, ...,
  `Position.Stack`, ...; `.value` gives the canonical name). An enum
  member in `aes(shape=...)` / `aes(linetype=...)` is a constant
  glyph/style; a plain string keeps mapping a column whose levels
  cycle through the whole set, as before. `position=` accepts
  `Position` members or the existing strings. Legend keys for `star`
  also now draw an actual star instead of a circle.
- Shapes permitted for `aes(shape=...)`: circle, square, triangle,
  cross, diamond, star. Linetypes: solid, dashed, dotted, dashdot,
  longdash, twodash. Positions: identity, stack, dodge, jitter.

### Async render off the GIL
- Notebook display for dense plots: the rich-display hooks now fall
  back to a compact PNG when the serialized SVG would exceed ~1.5 MB
  (one DOM node per mark — a 100k-point scatter was a ~9 MB SVG that
  notebook frontends parsed for several seconds). `_repr_html_` embeds
  a base64 PNG data URL (~72 KB) and the mime bundle serves only
  `image/png`; light plots keep crisp vector SVG. Force the vector
  rendition with `plot.svg()` or `include=["image/svg+xml"]` on the
  mime bundle.
- `svg_async()`, `png_async()`, `pdf_async()` and `save_async()` on
  `Plot` and `Figure`: awaitable renders that return an `asyncio`
  future. The native render already releases the GIL for the actual
  build+render work, so awaiting these keeps the event loop, other
  coroutines and threads running while large plots render (verified:
  the loop services timers continuously during a ~400 ms render).
  Implementation is Python-side (`loop.run_in_executor` around the
  GIL-releasing native calls) — cancelling the await stops waiting but
  an in-flight render finishes in the background.

### RGBA values and blankable theme elements
- Axis lines (spines) drawn along the outer panel edges — bottom for x,
  left for y, per panel in faceted layouts, in the chrome text color.
  Together with the tick-mark fix below, the axes stay readable on any
  panel or canvas background (white panels, transparent canvases, dark
  themes). Polar coordinates draw no straight axis lines.
- Axis tick marks are now drawn as small filled marks on **both** axes
  (x below the panel edge, y left of it) in the chrome text color.
  Previously only x had marks, and they were zero-width stroked rects
  that rendered as invisible hairlines — so plots with a white/blank
  panel and no gridlines showed no axis structure at all. `text=None`
  removes the tick marks along with the rest of the chrome text.
- Bug fix: a blanked background (`theme(background=None)`) no longer
  hides the axes on PNG/PDF output — the opaque bitmap buffer starts
  black, so blanked backgrounds now fill the historical white (PNG has
  no alpha channel) and axis text, ticks and labels render normally.
  SVG keeps a truly transparent canvas. A fully transparent background
  color (`background="transparent"`) resolves the same way on PNG.
- Every color setting now accepts an RGBA value anywhere a color spec
  string is accepted: 3–4 numbers, floats in `0.0..=1.0` or ints in
  `0..=255` (`theme(panel_bg=(0.2, 0.4, 0.8))`,
  `aes(fill=(1, 0, 0))`, `geom_point(color=(0, 0, 255))`,
  `scale_color_manual({"a": (255, 0, 0)})`, and the TOML theme keys as
  arrays). Mixing conventions is an error: floats must stay within
  `0.0..=1.0`, ints within `0..=255`.
- `theme(grid=None)` (also `panel_bg=None`, `background=None`,
  `text=None`, and the string `"none"`) blanks the element instead of
  setting a color: gridlines are not drawn, the panel/canvas fill is
  omitted (transparent), chrome text renders invisible. Explicit
  `None` overrules a TOML theme file's value; the string `"none"` is
  the TOML spelling. Omitted arguments keep their previous behavior.
- New `theme(axis_line_size=)` sets the axis bar (spine) thickness in
  px at the 96 dpi reference density; `0` removes the axis bars
  entirely (the tick marks and labels stay). Unset keeps the
  historical 1 px stroke; an explicit value scales with `dpi=`/dpi
  rendering like the other size overrides. Also accepted as a
  `axis_line_size` key in TOML theme files.
- More structural theme knobs in the same family: `axis_tick_size=`
  and `axis_tick_length=` set the tick mark thickness and length (0
  removes the marks), `tick_label_margin=` the gap between the panel
  edge and the tick labels (also shifting the axis titles and growing
  the axis band reservations by the difference from the 6 px
  default), `plot_margin=` the outer padding around the whole plot,
  `panel_spacing=` the gap between facet panels, and `grid_size=` the
  gridline thickness (0 removes the gridlines). All are px at the 96
  dpi reference density, all scale with dpi rendering like the size
  overrides, and all are accepted as TOML theme file keys.

### Full color registry (300+ schemes, 70 qualitative palettes)
- The entire prismatica registry is now enabled and reachable, not just
  the 48-map matplotlib/Crameri core: CET, CMOcean, ColorBrewer,
  CMasher, NCAR, CARTOColors, Moreland and D3 add up to 308 continuous
  colormaps (`scale_fill_scheme`/`scale_color_scheme`/`colorbar(scheme=)`)
  and 70 discrete qualitative palettes. Lookups are case-insensitive
  over the whole registry with `_`/`-` ignored, so canonical mixed-case
  names (`batlowK`, `romaO`, `RdBu`) resolve.
- `scale_fill_scheme(palette)` / `scale_color_scheme(palette)` map
  categorical color/fill through a named qualitative palette
  (ColorBrewer `Set1`/`Set2`/`Dark2`/`Paired`/..., D3 `Tableau10`),
  cycling the fixed colors for excess levels; continuous positions step
  through the palette instead of rendering black. The same entry point
  also takes the continuous colormaps (see the breaking-changes note).
- `gog.available_schemes()` and `gog.available_palettes()` list every
  usable name (sorted case-insensitively), and unknown-name errors now
  enumerate the full registry instead of five examples.

### PDF export
- `save("fig.pdf")` and a `pdf()` method on `Plot` and `Figure`: vector
  PDF export via `svg2pdf` — shapes stay true vectors, text stays
  embedded as selectable glyphs, and the single-page size is
  `px / 96` inch (the same physical size as `physical=` SVG and the PNG
  pHYs). PDF is resolution-independent, so there is no dpi knob — use
  `width=`/`height=` to set the physical print size. The `save` path
  dispatches on extension: `.svg` → SVG, `.pdf` → vector PDF, anything
  else → PNG.

### Theme, dpi and print output
- `theme(base_size=, family=, ...)` (and `Plot.theme(...)`, chainable):
  one base size derives every font size and layout metric (ggplot2
  `theme_gray` style) with optional per-element px overrides
  (`title_size=`, `axis_title_size=`, `axis_text_size=`,
  `strip_text_size=`, `legend_title_size=`, `legend_text_size=`).
  `base_size=12` (the default) reproduces the previous hardcoded output
  exactly; layout metrics (margins, gaps, axis reservations, legend
  column width) scale by `base_size / 12`. `geom_text` labels without an
  explicit `size=` now follow the theme's axis text size.
- Chrome colors are now themeable: `theme(background=, panel_bg=, grid=,
  text=)` recolors the canvas, panel fill, grid lines and chrome text /
  tick marks (hex like `#RRGGBB`/`#RRGGBBAA`, `greyNN`, or common
  names). Defaults reproduce the historical look (white canvas, grey
  `#EBF0F5` panels, white grid, black text); unset at any dpi the
  physical appearance is unchanged. A dark theme is now a few
  properties: `theme(background="#101010", panel_bg="#1A1A2E",
  grid="#3E4A61", text="#E0E0E0")`.
- The full theme can live in a flat TOML file: `theme("my-theme.toml")`
  (also `Plot.theme("my-theme.toml", ...)` and
  `figure(..., theme="my-theme.toml")`). The file's keys are exactly the
  `theme()` argument names — a simple `key = value` table, no nested
  objects — and explicit keyword arguments overrule the file. Unknown
  keys and unparseable colors are rejected with guidance.
- `figure(..., theme=...)` applies a figure-level theme to the figure
  chrome *and* every subplot (patchwork `& theme()` semantics); without
  one, each subplot keeps its own theme.
- `save(..., dpi=N)` / `png(..., dpi=N)` (Plot and Figure) set the
  raster density: pixels, fonts, margins and stroke widths scale by
  `N / 96` while the physical size stays `px / 96` inch (matplotlib
  print behavior; default 96 = previous output, capped at 9600 since
  pixel count grows with dpi²). The PNG carries a pHYs chunk with the
  density.
- `svg(..., physical=True)` (Plot and Figure) tags the SVG root with pt
  print units (`px × 72/96`) plus a px viewBox, so the document renders
  identically in browsers but embeds at `px / 96` inch physical size.
- `save`/`png`/`svg` on `Plot` take `width=`/`height=` as optional
  overrides (None = the plot's configured size); positional
  `save(path, 800, 600)` calls keep working.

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
- A bare 1-D array (ndarray or list) passed as plot data now infers the
  position aesthetics the way matplotlib plots a vector: `x` = row
  index, `y` = value for position geoms (`geom_point`, `geom_line`,
  ...). Stat-driven geoms treat the values as their variable instead —
  `geom_histogram`/`stat_bin` and `geom_density` bin/summarize the
  values, `stat_qq` uses them as the sample, `geom_boxplot` draws one
  box. Explicit `aes()` mappings always override the inference. 1-D
  data is stored as `index`/`value` columns.
- A 2-D ndarray is treated as an image (`x` = column index, `y` = row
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
- `scale_fill_scheme(name)` / `scale_color_scheme(name)`: aesthetic-level
  named schemes (the grammar-proper home of the colormap; the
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

### geom_matrix
- New `geom_matrix()`: contiguous full-slot cells for confidence
  matrices, cross-correlations and other gridded value displays — rows
  on `y`, columns on `x`, the value on the fill/color scale (the
  `GeomKind::Matrix` rendering of the tile family: no cell gaps, the
  legend key is a filled rectangle, dense layers rasterize offscreen
  like tile/raster).
- Cell annotations: `geom_matrix(labels=True)` annotates each cell with
  its fill variable's value and `labels="percent"` with the percentage
  form; the label is drawn centered in the cell, colored for contrast
  against the fill (white on dark cells, black on light ones).
- Reserved `after_stat("percent")` (also spelled `..percent..`): the
  label aesthetic resolves to the fill (or color) value rendered as a
  percentage rounded to one decimal place — 0.075 → `"7.5%"`,
  -0.25 → `"-25%"` — so confidence matrices and intervals can display
  their values without pre-formatting the data. Works on any geom that
  renders labels (e.g. `geom_text`), not only matrices.
- Numeric label columns: on `geom_matrix`, `aes(label="value")` with a
  numeric column annotates the formatted value (shortest round-trip
  decimal, the axis-label convention); other geoms keep string labels.
- Matrix cell labels shrink with the cell extent (bounded below at
  4 px), so dense matrices keep their annotations inside the cells.
- `geom_matrix()` auto-maps image-style plot data (columns `x`, `y`,
  `value` — e.g. `ggplot(matrix_2d)`) and pins the position scales to
  the cell grid, so the matrix fills the panel with the natural y
  orientation (row 0 at the bottom; `geom_raster`'s image mode flips
  row 0 to the top instead).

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
