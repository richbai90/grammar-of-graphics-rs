# Python usage

`gog` is a declarative plotting package: you describe data, mappings,
layers, scales, facets and coordinates as a spec, and the engine
compiles and renders it. This guide covers the Python surface
(`python/gog/__init__.py`), which wraps the compiled Rust module
`gog._native`. For the Rust core see rust-usage.md, and for how the
modules fit together see architecture.md.

Every example in this guide was executed against the built package
(checks dated 2026-12-10, commit 99c8eb5, venv build gog 0.2.0; see
"Sources and verification").

## The public surface

Four functions cover the whole workflow:

| Name | Purpose |
|---|---|
| `ggplot(data, mapping)` | Start a plot spec from a dataset and a default mapping |
| `aes(...)` | Declare an aesthetic mapping |
| `after_stat(name)` | Reference a variable computed by a statistic |
| `figure(plots, ...)` | Compose finished plots on one canvas |

They return `Plot` and `Figure` objects. Chain methods configure the
spec; every chain method returns a new independent spec, so partial
specs stay reusable:

```python
from gog import ggplot, aes

base = ggplot(df, aes(x="x", y="y")).geom_point()
with_line = base.geom_line()   # base still has one layer
```

`repr(p)` prints a one-line summary, for example
`<gog.Plot: 2 layer(s), 800x600>`. `help(gog.Plot.method_name)` shows
the full signature and parameters of any method; the docstrings in
`python/gog/__init__.py` are the owner of that reference.

## A first plot

```python
from gog import ggplot, aes

df = {"x": [1.0, 2.0, 3.0, 4.0], "y": [2.0, 1.5, 3.3, 3.0]}

(ggplot(df, aes(x="x", y="y"))
    .geom_point()
    .scale_x_log10()
    .save("scatter.png", 800, 600))
```

The chain reads as: data plus mapping, a point layer, an x transform,
then render. `save` writes PNG unless the path ends in `.svg`, and the
two numbers set the canvas size in pixels.

The flagship chain: color, a log scale and facets together.

```python
(ggplot(df, aes(x="x", y="y", color="g"))
    .geom_point()
    .scale_x_log10()
    .facet_wrap("g", ncol=2)
    .save("plot.png"))
```

## aes: aesthetic mappings

`aes` maps columns, constants or statistic variables to aesthetics:
`x`, `y`, `color`, `fill`, `shape`, `size`, `alpha`, `linetype`,
`weight`, `label` and `group`. Positional arguments fill `x` then `y`.

```python
aes("x", "y")                             # x="x", y="y"
aes(x="carat", y="price", color="clarity")  # column names
aes(x="x", y="y", size=3)                 # size=3 is a constant
aes(x="price", y=after_stat("density"))   # a stat-computed variable
```

A mapping set on `ggplot()` is the default for every layer. Layer
kwargs (for example `.geom_point(color="g")`) override the default per
aesthetic.

`after_stat(name)` maps the output of a statistic into an aesthetic.
Each stat documents the variables it computes in its docstring (for
example `help(gog.Plot.geom_histogram)`); binning stats compute `count`
and `density`.

## Data sources

| Input | Becomes |
|---|---|
| `dict` of columns | Rows; values may be lists, tuples, 1-D numpy arrays or anything with `.tolist()`; `None` marks a missing value |
| object with `__arrow_c_stream__` | Rows (polars, pandas >= 2.2, pyarrow) |
| 1-D numpy ndarray | A single column named `value` |
| 2-D numpy ndarray | An image for `geom_raster` (x = column index, y = row index, value = intensity) |
| `None` | An empty-data plot, for pure image rendering |

```python
import numpy as np

ggplot(df, aes(x="x", y="y")).geom_point()            # a dict
ggplot(np.array([1.0, 3.0, 2.0]), aes(x="value")).geom_histogram()
ggplot(image_2d).geom_raster()                         # imshow-style
```

Two binning notes: `geom_bar` counts per discrete x level, so continuous
x needs `geom_histogram` instead; and a 1-D ndarray's data column is
named `value`, which is what `aes` must reference.

## Layers

Layer methods add one (geom, stat, position) layer each. All of them
accept three shared kwargs:

- aesthetic names mapped to columns, constants or `after_stat(...)`:
  `color="g"`, `y=after_stat("count")`;
- `data=`: a per-layer dataset override, for multi-layer specs with
  different tables;
- `position=`: `"identity"` (the default), `"stack"`, `"dodge"` or
  `"jitter"`. `"stack"` is the default for `geom_bar` and
  `geom_histogram`.

| Method | Draws | Distinctive kwargs |
|---|---|---|
| `geom_point` | Points | |
| `geom_text` | The `label` aesthetic at each position | `size` (constant, font size) |
| `geom_path` | Points connected in data order, split by `group` | |
| `geom_line` | A path sorted by x within each group | |
| `geom_polygon` | Filled polygons, closed per `group` | |
| `geom_bar` | Counts per discrete x level (stacked under a fill) | `width` (slot fraction; 1.0 fills the slot) |
| `geom_histogram` | Binned counts | `bin_width`, `bins`, `breaks` |
| `geom_boxplot` | Per-group five-number summaries | |
| `geom_errorbar` | Error bars | needs `ymin`/`ymax` |
| `geom_ribbon` | A band spanning `ymin` to `ymax` | |
| `geom_tile` | Heatmap cells with small gaps | `width` (cell fraction, default 0.9) |
| `geom_raster` | Heatmap cells filling their extents; array images | `image`, `origin` |
| `geom_matrix` | Matrix cells for confidence/correlation matrices; cell value labels | `labels` (`True` = values, `"percent"`) |
| `geom_image` | One image stamp per row | `image_path`, `size` (px) |
| `geom_jitter` | Jittered points | `amount` |
| `geom_density` | Gaussian KDE as a filled ribbon | `bandwidth`, `n` |
| `geom_contour` | KDE contour isolines | `n` (grid resolution) |

The histogram is parameterized by width (paper §6.1): give
`bin_width=` in data units, or `bins=` (default 30), or `breaks=`.
Bin edges resolve on the full data range, so facetted histograms share
edges.

Raster and image rendering:

```python
ggplot(two_d_array).geom_raster()            # 2-D array, imshow-style
ggplot().geom_raster(image=rgb_3d)           # (H, W, 3 or 4) true color
ggplot().geom_raster(image=image, origin="lower")
ggplot(df, aes(x="x", y="y", fill="v")).geom_raster()  # a data raster
```

2-D arrays render like matplotlib's `imshow`: row 0 at the top by
default (`origin="upper"`), the value on the fill scale, axes pinned to
the pixel grid. Float RGB arrays read as `[0, 1]` intensities and other
dtypes as `[0, 255]`; convert BGR to RGB yourself when the data comes
from cv2.

Matrices (confidence matrices, cross-correlations):

```python
ggplot(corr_2d).geom_matrix()               # 2-D array, natural y axis
ggplot(corr).geom_matrix(labels=True)       # cell annotations: values
ggplot(corr).geom_matrix(labels="percent")  # 0.075 → "7.5%"
(ggplot(df, aes(x="var", y="lag", fill="corr", label=after_stat("percent")))
    .geom_matrix())                         # explicit form
```

`geom_matrix` lays rows on `y`, columns on `x` and the value on the
fill/color scale as contiguous cells (no gaps). Cell annotations are
colored for contrast against the fill and shrink with the cell so dense
matrices keep labels inside. The reserved `after_stat("percent")`
label renders the fill value × 100 rounded to one decimal place
(0.075 → "7.5%"), and works on any geom that draws labels.

## Statistics

The `stat_*` methods pair a statistic with a geom, following the
paper's stat family (Table 7):

| Method | Computes | Distinctive kwargs |
|---|---|---|
| `stat_bin` | Bin counts, then bars | `bin_width`, `bins`, `breaks` |
| `stat_bin2d` | Rectangular binning of (x, y), one cell per non-empty bin | `bins`, `bin_width`, `bin_height` |
| `stat_smooth` | Least-squares line with a standard-error band | `se` (default true), `n` |
| `stat_qq` | Sample vs theoretical normal quantiles | |
| `stat_quantile` | Quantile-regression lines | `quantiles` (default 0.25/0.5/0.75) |

`geom_density`, `geom_contour`, `geom_histogram` and `geom_boxplot`
carry their stats built in.

```python
(ggplot(df, aes(x="x", y="y", fill=after_stat("count")))
    .stat_bin2d(bins=16))                 # a binned heatmap

ggplot(df, aes(x="x", y="y")).geom_point().stat_smooth()   # lm + se band
```

## Scales

Scale methods configure transforms, domains, breaks and palettes.
Transforms run before statistics (paper §2.2), so `scale_x_log10`
changes what a histogram counts, and log ticks appear automatically.

| Method | Controls |
|---|---|
| `scale_x_log10`, `scale_y_log10` | Log10 transform before stats |
| `scale_x_reverse`, `scale_y_reverse` | Axis direction |
| `scale_x_continuous`, `scale_y_continuous` | `limits`, `breaks`, `labels`, `name` |
| `scale_fill_continuous`, `scale_color_continuous` | `limits`, `breaks`, `labels`, `name` for the legend |
| `scale_color_manual`, `scale_fill_manual` | A dict of level name to color, e.g. `{"a": "red"}` |
| `scale_fill_scheme`, `scale_color_scheme` | A named scheme from the full registry: continuous colormaps (`"viridis"`, `"magma"`, `"batlow"`, ...) as gradients, qualitative palettes (`"Set1"`, `"Dark2"`, `"Tableau10"`, ...) as fixed categorical colors (excess levels cycle); either kind works on either domain |
| `colorbar` | Colorbar placement and look: `position` ("right"/"left"/"none"), `scheme` (a colormap name), `height`, `width` |
| `scale_size` | A continuous variable to size in px: `range` (required), `breaks`, `labels`, `limits` |

```python
p = (ggplot(df, aes(x="x", y="y", color="g"))
        .geom_point()
        .scale_color_manual({"a": "red", "b": "grey50"})
        .scale_x_continuous(limits=(0, 10), breaks=[0, 5, 10], labels=["0", "5", "10"]))
```

The colorbar's `height`/`width` are dual-unit: a value of 1.0 or less
is a fraction of the figure, larger values are absolute pixels.

## Coordinates

| Method | Purpose |
|---|---|
| `coord_cartesian` | The default |
| `coord_polar(theta="y")` | Bar height becomes angle: pies (combine with `geom_bar(width=1.0)`) |
| `coord_polar(theta="x")` | Bar height becomes radius: bullseyes |
| `coord_log(log_x, log_y, base)` | Log at draw time (paper §6.3): straight geoms curve |

`coord_log` differs from `scale_x_log10` in one sentence: scales
transform before statistics and give log ticks, the coord transforms
last and curves straight lines. Prefer the scale for log ticks, the
coord for curved geometry.

```python
ggplot(df, aes(x="", fill="g")).geom_bar(width=1.0).coord_polar("y")  # pie
```

## Facets

```python
ggplot(df, aes(x="x", y="y", color="g")).geom_point().facet_wrap("g", ncol=2)
ggplot(df, aes(x="x", y="y", color="g")).geom_point().facet_grid(rows="g")
```

`facet_wrap(*vars, ncol=, nrow=)` lays panels left to right, top to
bottom. `facet_grid(rows=, cols=)` builds the full cross product and
keeps empty panels; column strips go on top, row strips on the right.
Scales train across all panels, so panels share axis ranges.

## Labels

```python
p.labs(title="The title", x="x axis", y="y axis")   # all three at once
p.ggtitle("The title")        # or individually
p.xlab("x axis")
p.ylab("y axis")
```

Passing an empty string shrinks the reserved axis band, so the panel
reclaims the space.

## Themes

`theme()` carries font sizes, layout metrics and the chrome colors —
everything that is not data. One number derives all sizes; individual
properties override the derived values; sizes are px at the 96 dpi
reference density (`base_size=12` is the default and reproduces the
historical look).

```python
from gog import theme

(ggplot(df, aes(x="x", y="y"))
    .geom_point()
    .ggtitle("T")
    .theme(base_size=14, family="serif", title_size=24))
```

Chrome colors take color specs (hex like `#RRGGBB` or `#RRGGBBAA`,
`greyNN`, or common names like `"white"`):

| Property | Element | Default |
|---|---|---|
| `background=` | Canvas behind margins and axis chrome | white |
| `panel_bg=` | Panel fill behind the data | `#EBF0F5` (ggplot2 grey) |
| `grid=` | Grid lines | white |
| `text=` | Title, axis text, strips, legends, tick marks | black |

A dark theme is a few properties:

```python
(ggplot(df, aes(x="x", y="y"))
    .geom_point()
    .theme(background="#101010", panel_bg="#1A1A2E",
           grid="#3E4A61", text="#E0E0E0"))
```

The axis bars (the spines along the panel edges) have their own
thickness, `axis_line_size`, in px at the 96 dpi reference density —
default 1. `axis_line_size=0` removes the bars entirely, leaving just
the tick marks and labels:

```python
ggplot(df, aes(x="x", y="y")).geom_point().theme(axis_line_size=0)
```

The axis chrome is fully tunable in the same spirit:
`axis_tick_size=`/`axis_tick_length=` set the tick mark thickness and
length (either 0 removes the marks), `tick_label_margin=` the gap
between the panel edge and the tick labels (the axis titles shift with
it), `plot_margin=` the outer padding around the whole plot,
`panel_spacing=` the gap between facet panels, and `grid_size=` the
gridline thickness. All are px at the 96 dpi reference density and
scale with `dpi=` rendering:

```python
(ggplot(df, aes(x="x", y="y"))
    .geom_point()
    .theme(axis_line_size=0, axis_tick_length=6, tick_label_margin=10,
           plot_margin=24, grid_size=2))
```

The full theme can also live in a flat TOML file. Its keys are exactly
the `theme()` argument names — a simple `key = value` table, no nested
objects:

```toml
# dark.toml
base_size = 12
family = "sans-serif"
background = "#101010"
panel_bg = "#1A1A2E"
grid = "#3E4A61"
text = "#E0E0E0"
```

```python
p = ggplot(df, aes(x="x", y="y")).geom_point().theme("dark.toml")
p = p.theme("dark.toml", base_size=16)   # coded properties overrule the file
```

Precedence is explicit: keyword arguments > TOML file > (for
`Plot.theme`) the plot's existing values. Unknown keys and unparseable
colors are rejected with guidance. `figure(..., theme="dark.toml")`
applies the file to the figure chrome and every subplot (patchwork `&
theme()` semantics); without one, each subplot keeps its own theme.

## Output

| Call | Effect |
|---|---|
| `p.save(path, width=800, height=600)` | Writes SVG for a `.svg` suffix, PNG otherwise |
| `p.png(width, height)` | PNG bytes (the GIL is released during rendering) |
| `p.svg(width, height)` | An SVG string |
| `p.show()` | Renders to a temp file and opens a browser |
| `p.display()` | `IPython.display` in a notebook, else `show()` |

In Jupyter and marimo a `Plot` at the end of a cell renders itself via
the repr hooks (`_repr_png_`, `_repr_svg_`, `_repr_html_`,
`_repr_mimebundle_`); `display(p)` shows it explicitly.

## Figures

`figure` composes finished plots on one canvas. Each subplot keeps its
own data, scales and axes, and each is re-laid-out at its grid cell.

```python
from gog import figure

fig = figure([p1, p2, p3], ncol=3, widths=[2, 1, 1], title="channels",
             width=900, height=600)
fig.save("figure.png")            # or fig.svg(), fig.png(), fig.show()
```

`ncol` shapes the grid (default: one row), `widths`/`heights` are
relative weights per column or row, and `width`/`height` set the canvas
(default 900x600). The output calls and the notebook repr hooks render
at that size unless overridden per call.

`fig.gather_scales("fill")` collects one unified legend per named
aesthetic across subplots. Every subplot must carry an equivalent
scale: pin them with `scale_fill_continuous(limits=(lo, hi))` when
subplots have different value ranges. Mismatching scales are an error,
never normalized, and the error surfaces at render time. Unknown
aesthetic names fail at chain time.

## Errors

Spec problems raise `ValueError` and render failures raise
`RuntimeError` (the mapping lives in `src/python/mod.rs`). Some checks
run when you chain, others at render time:

```python
ggplot(None).geom_raster()
# ValueError at chain time: no positions and no image data

ggplot({"v": [1.0, 2.0]}).geom_bar(x="v").svg(400, 300)
# ValueError at render time: stat count requires a discrete x
```

An error raised while chaining means the spec is already invalid; an
error at render time means the spec chained fine and the compiler
rejected it.

One wrapper quirk: `geom_bar`, `geom_histogram` and `stat_bin` take
their numeric parameters (`width`, `bin_width`, `bins`) as positional
arguments before the kwargs, so pass aesthetics by keyword to those
methods: `geom_bar(x="g")`, never `geom_bar(aes(x="g"))`.

## Sources and verification

- Method signatures, defaults and parameter names come from the
  docstrings in `python/gog/__init__.py` and the stubs in
  `python/gog/_native.pyi`; `help()` shows the same text at runtime.
- Error behavior is implemented in `src/python/mod.rs` and enforced by
  the chain and render paths of `src/build.rs`.
- Every example block in this guide was executed against the venv build
  (gog 0.2.0, CPython 3.14) on 2026-12-10 at commit 99c8eb5; the
  arrow-stream row (polars, pandas, pyarrow) is documented in
  README.md and implemented in `src/data.rs`, and the three libraries
  were not installed in the check environment.
- Notebook display behavior (`display`, repr hooks, browser fallback)
  is implemented in `python/gog/__init__.py` and `src/python/mod.rs`.
