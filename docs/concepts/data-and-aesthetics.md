# Data and aesthetic mappings

## Supported data inputs (Python)

`ggplot(data, mapping)` accepts five kinds of inputs:

| Input | How `gog` reads it |
|---|---|
| `dict` of columns | Values may be Python lists, tuples, 1-D NumPy arrays, or anything with `.tolist()`. Use `None` for missing values. |
| Arrow stream object | Any dataframe exposing `__arrow_c_stream__`: **Polars**, **Pandas >= 2.2**, and **PyArrow** tables are ingested directly without Python row loops. |
| 1-D NumPy `ndarray` | Creates two columns: `index` (`0..N-1`) and `value`. Without an explicit `aes()`, `x` defaults to `"index"` and `y` defaults to `"value"`. |
| 2-D NumPy `ndarray` | Treated as an image/grid with `x` (column index), `y` (row index), and `value` (intensity) for `geom_raster()` and `geom_matrix()`. |
| `None` | Empty-data plot, useful when passing `image=` directly to `geom_raster()` or supplying `data=` per layer. |

```python
import numpy as np
from gog import ggplot, aes

# Dict of columns
ggplot({"x": [1, 2, 3], "y": [4, 5, 6]}, aes("x", "y")).geom_point()

# 1-D array: plots index vs value automatically, or map "value" explicitly
arr = np.array([1.2, 2.5, 1.8, 3.1, 2.9])
ggplot(arr).geom_line()
ggplot(arr, aes(x="value")).geom_histogram(bins=5)

# 2-D array: imshow-style raster
grid = np.arange(12, dtype=float).reshape(3, 4)
ggplot(grid).geom_raster()
```

{% hint style="warning" %}
`geom_bar()` counts occurrences of a **discrete** `x` variable. If your `x` column is continuous (like a 1-D float array), use `geom_histogram()` instead.
{% endhint %}

## Aesthetic mappings with `aes()`

`aes()` binds data columns, constants, or stat-computed variables to visual properties.

The supported aesthetics are:

`x`, `y`, `color`, `fill`, `shape`, `size`, `alpha`, `linetype`, `weight`, `label`, and `group`.

Positional arguments fill `x` first, then `y`. All other aesthetics are passed by keyword:

```python
from gog import aes, after_stat

aes("carat", "price")                         # x="carat", y="price"
aes(x="carat", y="price", color="clarity")    # column mappings
aes(x="x", y="y", size=4, alpha=0.6)          # constants
aes(x="price", y=after_stat("density"))       # stat-computed variable
```

### Default vs. per-layer mappings

A mapping passed to `ggplot(df, aes(...))` applies to every layer. Any aesthetic keyword passed directly to a `geom_*` or `stat_*` call overrides the plot default for that layer only:

```python
(
    ggplot(df, aes(x="x", y="y"))
    .geom_point(color="group")          # points colored by "group"
    .stat_smooth(color=(0.2, 0.2, 0.2)) # single dark-grey trend line
)
```

You can also pass `data=other_df` to any layer to combine multiple tables on the same canvas (for example, plotting city labels from a separate table over a path layer).

## Colors and RGBA values

In `aes()`, `geom_*()`, and `stat_*()`, a **string** passed to `color=` or `fill=` is always interpreted as a **data column name**. To set a **constant** color on a layer, pass an **RGBA sequence** (3 or 4 numbers):

- floats in `0.0..=1.0`, e.g. `(0.2, 0.4, 0.8)` or `(0.2, 0.4, 0.8, 0.5)`
- ints in `0..=255`, e.g. `(51, 102, 204)` or `(51, 102, 204, 128)`

In `scale_color_manual()`, `scale_fill_manual()`, and `theme()`, both RGBA sequences **and** color spec strings (hex `"#RRGGBB"` or `"#RRGGBBAA"`, grayscale `"grey50"`, or common names `"red"`, `"steelblue"`, `"white"`, `"black"`) are accepted.

Do not mix conventions (such as floats above `1.0`); out-of-range values raise a `ValueError`.

## Closed-set aesthetics: `Shape`, `LineType`, and `Position`

`shape`, `linetype`, and `position` have typed enums exported from `gog`:

| Enum | Members |
|---|---|
| `Shape` | `Circle`, `Square`, `Triangle`, `Cross`, `Diamond`, `Star` |
| `LineType` | `Solid`, `Dashed`, `Dotted`, `DashDot`, `LongDash`, `TwoDash` |
| `Position` | `Identity`, `Stack`, `Dodge`, `Jitter` |

Passing an enum member sets a **constant** style for every mark in the layer. Passing a **string** to `shape=` or `linetype=` maps a data column whose discrete levels cycle through the set:

```python
from gog import ggplot, aes, Shape, LineType, Position

# Constant triangle markers, dashed lines
(
    ggplot(df, aes(x="x", y="y"))
    .geom_point(shape=Shape.Triangle, size=5)
    .geom_line(linetype=LineType.Dashed)
)

# Column-mapped shapes (each level of "cyl" gets a distinct glyph)
ggplot(df, aes(x="x", y="y", shape="cyl")).geom_point()

# Position accepts either a Position enum or a string
ggplot(df, aes(x="category", fill="group")).geom_bar(position=Position.Dodge)
```

## Computed variables with `after_stat()`

Statistics create new columns during step 4 of the pipeline. Reference those generated columns with `after_stat(name)`:

```python
from gog import ggplot, aes, after_stat

# Plot density instead of raw counts on a histogram
ggplot(df, aes(x="price", y=after_stat("density"))).geom_histogram(bin_width=500)

# Map 2-D bin counts to fill color
ggplot(df, aes(x="x", y="y", fill=after_stat("count"))).stat_bin2d(bins=16)

# Format fill values as percentages (0.075 -> "7.5%") in cell labels
ggplot(df, aes(x="col", y="row", fill="corr", label=after_stat("percent"))).geom_matrix()
```
