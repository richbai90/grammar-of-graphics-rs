# Changelog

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
