# gog-rs

A layered grammar of graphics plotting engine (Rust) with Python bindings:
a direct implementation of Leland Wilkinson's [*The Grammar of
Graphics*](https://www.springer.com/gp/book/9780387245447), second edition,
in the spirit of ggplot2's declarative specification language.

The full text of the paper underpinning the design (§2.2 pipeline order, §3
component algebra, §3.1.2's eleven statistics, §4's hierarchy of defaults,
§6's after-stat variables and polar coordinates) is kept in
`resources/A Layered Grammar of Graphics.txt` and is the source of truth
for the semantics.

## Documentation

User documentation is organized as a GitBook in [`docs/`](docs/README.md) (see [`docs/SUMMARY.md`](docs/SUMMARY.md) for the full table of contents):

- [Installation](docs/getting-started/installation.md)
- [Quickstart (Python)](docs/getting-started/quickstart-python.md) & [Quickstart (Rust)](docs/getting-started/quickstart-rust.md)
- [The layered grammar](docs/concepts/layered-grammar.md) & [Data and aesthetic mappings](docs/concepts/data-and-aesthetics.md)
- [Python guide](docs/python-guide/layers-and-stats.md) (layers, scales & color schemes, facets, themes, images/matrices, figures, export & async)
- [Rust API guide](docs/rust-guide/overview.md)
- [Common errors and recipes](docs/reference/troubleshooting.md) & [Architecture](docs/architecture.md)

## Features

- **Declarative specs**: data + mappings + layers of (geom, stat, position),
  one scale per aesthetic, a coordinate system, and a facet spec, compiled by
  `build.rs` exactly in the paper's pipeline order: materialize → scale
  transform → facet split → stat → global scale training → scale mapping →
  position adjustment → draw-time coord transform.
- **The paper's stat family** (Table 7): `bin`, `bin2d`, `count`,
  `boxplot`, `contour` (2d KDE + marching squares), `density` (Gaussian
  KDE, Silverman bandwidth), `identity`, `jitter`, `qq`, `quantile`
  (quantile regression), `smooth` (lm + se band), `summary`, `unique`.
- **Scales**: linear/log10/ln/sqrt/reverse transforms, pretty breaks with
  comma labels, discrete/ordered levels trained across facets and layers,
  HCL color gradients and hue palettes, manual scales, size/alpha ranges,
  limits and expansion.
- **Geoms**: point, text, path, line, polygon, bar, histogram, boxplot,
  errorbar, ribbon, tile/raster (heatmap cells with stat extents, discrete
  slot or inferred-grid widths), image (per-row image stamps), with
  location-based interval rendering so bars work in Cartesian and polar
  coordinates alike.
- **Images**: image annotations spanning data-space rectangles
  (`annotate_image`), drawn under every layer in each panel, embedded
  directly in SVG output; imshow-style rasters
  (`ggplot(two_d_array).geom_raster()` and true-color
  `geom_raster(image=rgb)`) with pixel-grid axes, `origin=` handling,
  and offscreen-rasterized SVG so image-sized grids stay small.
- **Color schemes**: named scientific colormaps (matplotlib's
  viridis/magma/plasma/inferno/cividis plus 40 Crameri maps, via the
  prismatica crate) and qualitative palettes (ColorBrewer Set1, D3
  Tableau10) through `scale_fill_scheme`/`scale_color_scheme` and
  `colorbar(scheme=)`; the colorbar itself is configurable
  (`position=`, dual-unit `height=`/`width=`).
- **Figure composition**: `figure([p1, p2, p3], ncol=, widths=,
  title=)` arranges independent plots on one canvas, each re-laid-out
  at its grid cell; `gather_scales("fill")` collects one unified legend
  across subplots (refusing mismatching scales instead of normalizing).
- **Positions**: identity, stack (incl. stack-aware axis training),
  dodge, jitter.
- **Facets**: `facet_wrap` and `facet_grid` (level-count layout, grid
  strips, global scale training across panels).
- **Coordinates**: Cartesian, polar (`theta="y"` pies, `theta="x"`
  bullseyes; expansion is dropped so pies span the full radius), and
  draw-time log coords that curve straight geoms (§6.3).
- **Renderers**: SVG (plotters) and PNG (manual pixel fast path for very
  large scatters), legends whose keys respond to the geoms used (Fig. 7).
- **Performance gate**: `tests/perf_1m_rows.rs` converts a 1M-row Arrow
  table and renders it end-to-end in well under a second in release
  builds (hard budget: 1 s).

## Rust usage

```rust
use std::sync::Arc;
use gog_rs::build::{build, PlotSpec};
use gog_rs::data::{Column, Data};
use gog_rs::geom::{Geom, GeomKind};
use gog_rs::layer::Layer;
use gog_rs::mapping::{Aesthetic, Mapping};
use gog_rs::render::render_png;

let data = Data::from_columns(vec![
    ("carat".into(), Column::float(vec![0.2, 0.5, 1.0])),
    ("price".into(), Column::float(vec![300.0, 900.0, 5000.0])),
]).unwrap();

let mut mapping = Mapping::new();
mapping.set(Aesthetic::X, "carat");
mapping.set(Aesthetic::Y, "price");

let spec = PlotSpec {
    data: Arc::new(data),
    mapping,
    layers: vec![Layer::new(Geom::new(GeomKind::Point))],
    ..PlotSpec::default()
};
let png = render_png(&build(&spec).unwrap(), 96).unwrap();
```

Run the full gallery (the paper's Fig. 3, 10, 13 and the §5 Minard
specification):

```sh
cargo run --release --example gallery gallery/
```

## Python usage

```sh
maturin develop            # in a virtualenv; pyproject.toml included
```

```python
from gog import ggplot, aes, after_stat

df = {"carat": [...], "price": [...], "clarity": [...]}

(ggplot(df, aes(x="carat", y="price", color="clarity"))
    .geom_point()
    .scale_x_log10()
    .facet_wrap("clarity", ncol=3)
    .save("plot.png", width=800, height=600))

# Histograms parameterized by bin width (paper §6.1)
ggplot(df, aes(x="price")).geom_histogram(bin_width=500)

# Stacked bar → pie via polar coordinates (paper §6.2)
ggplot(df, aes(x="", fill="cut")).geom_bar(width=1.0).coord_polar("y")

# Stat-computed variables via after-stat mappings (paper §6.1)
ggplot(df, aes(x="price", y=after_stat("density"))).geom_histogram(bin_width=500)

# 2d-binned heatmap (Table 7's bin2d) and a matrix raster
ggplot(df, aes(x="x", y="y", fill=after_stat("count"))).stat_bin2d(bins=16)
ggplot(grid, aes(x="col", y="row", fill="v")).geom_raster()

# Confidence/correlation matrices with contrast-colored cell labels
ggplot(corr).geom_matrix(labels="percent")   # 0.075 → "7.5%" in each cell

# Images: an ndarray renders like plt.imshow (row 0 at top, pixel axes)
ggplot(image).geom_raster()          # 2-D grayscale → fill-scale heatmap
ggplot().geom_raster(image=rgb)      # 3-D H×W×3 array → true-color image
ggplot().geom_raster(image=image, origin="upper")

# Composition: independent plots on one canvas (a subplot is a full Plot)
figure([p_blue, p_green, p_red], ncol=3, title="channels").gather_scales("fill")
```

Every chain method returns a new cheap clone, so partial specs stay
reusable. Data sources: anything exposing `__arrow_c_stream__` (polars,
pandas ≥ 2.2, pyarrow), a plain dict of columns (1-D numpy arrays work
as column values), or an ndarray (1-D → a `value` column; 2-D → an
image). Jupyter and marimo
render plots automatically via the `_repr_html_` / `_repr_svg_` /
`_repr_png_` display hooks and `_repr_mimebundle_`; `display()` shows
explicitly (falling back to a browser tab outside notebooks).

Run the Python gallery:

```sh
python python/gog/gallery.py gallery_py/
```

| Minard's march (multi-layer) | Multi-plot figure (`gather_scales`) |
|---|---|
| ![Minard's march rendered with gog](python/gallery/fig12_minard.svg) | ![Multi-plot figure with shared fill scale](python/gallery/tour_figure.svg) |

| Correlation matrix (`geom_matrix`) | Polar pie (`coord_polar`) |
|---|---|
| ![Correlation matrix with percentage labels](python/gallery/tour_matrix_correlation.svg) | ![Pie chart built from stacked bars and polar coordinates](python/gallery/tour_pie.svg) |

## Editor support

The public API (`Plot`, `aes`, `after_stat`, `ggplot`) is plain,
documented Python wrapping the compiled module, so every editor shows the
docstrings by reading the source, no binary inspection needed. Type
stubs for the compiled `gog._native` classes live in
`python/gog/_native.pyi` with a PEP 561 `py.typed` marker.

For import resolution, configure your LSP to the project's
environment:

- **VS Code / Pylance**: `.vscode/settings.json` in this repo pins the
  interpreter to `.venv/bin/python` and adds `python/` to the analysis
  path; nothing else to configure.
- **nvim + pyright / basedpyright**: `[tool.pyright]` in
  `pyproject.toml` points pyright at `.venv` and the `python/` source
  dir. Pyright does not execute `.pth` files, so the editable install's
  source path must be declared there, which is what makes hover
  documentation resolve.
- **nvim + python-lsp (pylsp/jedi)**: pylsp serves docs from the Python
  it runs under, which is usually the system python where `gog` is not
  installed. Point jedi's environment at the project venv in your
  lspconfig setup:

  ```lua
  require('lspconfig').pylsp.setup({
    settings = {
      pylsp = {
        plugins = {
          jedi = { environment = vim.fn.getcwd() .. '/.venv/bin/python' },
        },
      },
    },
  })
  ```

- In every case, run `maturin develop` (in the venv) so the compiled
  `gog._native` module exists for execution.

## Development

```sh
cargo test                 # unit + integration tests
cargo test --release --test perf_1m_rows   # the performance gate
cargo clippy --all-features && cargo fmt --check
maturin develop            # build + install the Python module
python -m unittest tests.test_python_api   # Python API tests
```

## Layout

- `src/data.rs`: columnar data (Float/Int/Str/Bool/Ordered) with missing
  masks, Arrow import (incl. dictionary/datetime casting)
- `src/mapping.rs`: aesthetics, `aes` specs, after-stat references
- `src/scale.rs`: transform/train/map scales, palettes, breaks, guides
- `src/stat.rs`: Table 7 statistics
- `src/geom.rs`, `src/position.rs`, `src/coord.rs`, `src/facet.rs`,
  `src/layer.rs`: the remaining grammar components
- `src/build.rs`: the plot compiler (the paper's pipeline)
- `src/render.rs`: SVG/PNG/PDF renderers over plotters
- `src/python/mod.rs`: PyO3 bindings
- `examples/gallery.rs`, `python/gog/gallery.py`: the gallery
