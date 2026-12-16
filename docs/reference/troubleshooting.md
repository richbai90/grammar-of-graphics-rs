# Common errors and recipes

## How errors work in Python

`gog` maps Rust `GogError` variants to two Python exceptions:

- `ValueError` indicates an invalid plot specification, unknown column name, incompatible data type, invalid color or theme key, or mismatched scales in `gather_scales()`.
- `RuntimeError` indicates a rendering or output failure (for example, an unwritable output path or corrupt image bytes).

Some checks run **immediately while chaining**, while others run **at render time** when the compiler executes the pipeline:

```python
# Chain-time ValueError: no positions and no image data
ggplot(None).geom_raster()

# Render-time ValueError: geom_bar() expects discrete x, not continuous floats
ggplot({"v": [1.0, 2.0, 3.0]}).geom_bar(x="v").svg(400, 300)
```

## Common pitfalls and fixes

### `stat count requires a discrete x`
Cause: Calling `geom_bar()` on a continuous numeric column.

Fix: Use `geom_histogram()` to bin continuous values, or convert the column to strings if it represents discrete categories.

### Passing `aes(...)` positionally to `geom_bar`, `geom_histogram`, or `stat_bin`
Cause: Those three methods take numeric parameters (`width`, `bin_width`, `bins`) as their first positional arguments.

Fix: Pass aesthetic overrides as keyword arguments: `geom_bar(x="cut")`, not `geom_bar(aes(x="cut"))`.

### `gather_scales()` fails at render time
Cause: Two subplots have different trained domains, breaks, labels, or palettes for the gathered aesthetic, and `gog` refuses to silently re-normalize mismatched scales.

Fix: Pin identical `limits=(lo, hi)` (and matching schemes) on every subplot, for example `.scale_fill_continuous(limits=(0.0, 1.0))`.

### Colors look wrong on OpenCV (`cv2`) images
Cause: `cv2.imread()` returns BGR channel order, whereas `geom_raster(image=...)` expects RGB(A).

Fix: Flip channels before plotting: `ggplot().geom_raster(image=img[:, :, ::-1])`.

### `theme(background=None)` is white in PNG instead of transparent
Cause: Opaque bitmap buffers default to white for blanked backgrounds so dark axis text and ticks stay readable; SVG preserves full canvas transparency.

Fix: Export to `.svg` when you need a transparent canvas.

### `aesthetic color references unknown variable "red"` (or `"#RRGGBB"`)
Cause: Passing a color string to `aes(color=...)` or `geom_point(color=...)`. In aesthetic mappings, strings name data columns.

Fix: Pass a constant RGBA tuple instead: `geom_point(color=(220, 40, 40))` or `geom_point(color=(0.86, 0.16, 0.16))`.

### `cannot resolve color in stat output` with `stat_smooth()`
Cause: Mapping a discrete column like `color="group"` on `ggplot()` and chaining `stat_smooth()`, which computes one regression fit per panel without carrying the discrete column.

Fix: Map `color="group"` on `geom_point(color="group")` instead of `ggplot()`, and optionally pass a constant RGBA color to `stat_smooth(color=(0.3, 0.3, 0.3))`.

### Mixing float and int RGBA channels
Cause: Passing an RGBA tuple with floats above `1.0` (e.g., `(255.0, 0.0, 0.0)`) or ints outside `0..=255`.

Fix: Use floats in `0.0..=1.0` (e.g., `(1.0, 0.0, 0.0)`) **or** ints in `0..=255` (e.g., `(255, 0, 0)`).

## Quick recipes

### Scatter plot with linear regression and log x-axis

```python
from gog import ggplot, aes
from gog.colors import categorical

(
    ggplot(df, aes(x="x", y="y"))
    .geom_point(color="group", alpha=0.7)
    .stat_smooth(color=(0.3, 0.3, 0.3))
    .scale_x_log10()
    .scale_color_scheme(categorical.Set1)
)
```

### Pie chart

```python
(
    ggplot(df, aes(x="", fill="category"))
    .geom_bar(width=1.0)
    .coord_polar("y")
    .theme(panel_bg=None, grid=None, axis_line_size=0, axis_tick_size=0)
)
```

### Correlation matrix with percentage labels

```python
from gog import ggplot
from gog.colors import divergent

(
    ggplot(corr_matrix)
    .geom_matrix(labels="percent")
    .scale_fill_scheme(divergent.RdBu)
    .scale_fill_continuous(limits=(-1.0, 1.0))
)
```

### High-DPI publication export

```python
plot.theme(base_size=11, family="serif", panel_bg=None, grid="#E0E0E0").save(
    "fig1.png", width=700, height=450, dpi=300
)
```
