# Quickstart (Python)

This walkthrough builds a scatter plot, layers on a log scale and facets, saves it in multiple formats, and shows how reusable specs work.

## 1. Your first plot

Every plot starts with `ggplot(data, aes(...))`, adds one or more layers (`geom_*` or `stat_*`), and finishes with an output method (`save`, `svg`, `png`, `pdf`, `show`, or `display`).

```python
from gog import ggplot, aes

df = {
    "x": [1.0, 2.0, 3.0, 4.0, 5.0],
    "y": [2.0, 1.5, 3.3, 3.0, 4.8],
}

(
    ggplot(df, aes(x="x", y="y"))
    .geom_point()
    .save("scatter.png", width=800, height=500)
)
```

`save()` writes SVG for a `.svg` path, vector PDF for a `.pdf` path, and PNG for everything else.

![Basic scatter plot](../assets/quickstart_scatter.svg)

## 2. Add color, a log scale, and facets

Chain additional grammar components onto the same plot. Here we color by group, apply a base-10 log transform to the x-axis, pick a named qualitative palette, and split the plot into one panel per group:

```python
from gog import ggplot, aes
from gog.colors import categorical

df = {
    "x": [1.0, 2.0, 5.0, 10.0, 1.5, 3.0, 8.0, 15.0],
    "y": [2.1, 3.0, 4.8, 6.2, 1.4, 2.5, 3.9, 5.1],
    "group": ["A", "A", "A", "A", "B", "B", "B", "B"],
}

(
    ggplot(df, aes(x="x", y="y"))
    .geom_point(color="group")
    .stat_smooth(color=(0.3, 0.3, 0.3))
    .scale_x_log10()
    .scale_color_scheme(categorical.Set1)
    .facet_wrap("group", ncol=2)
    .labs(title="Response by group", x="Dose (log10)", y="Response")
    .save("grouped.svg", width=800, height=450)
)
```

![Grouped scatter plot with log10 x-axis, trend lines, and facets](../assets/quickstart_grouped.svg)

## 3. Reuse partial specs

Every method on `Plot` returns a new independent copy. You can define a base specification and branch from it without side effects:

```python
base = ggplot(df, aes(x="x", y="y")).geom_point(color="group")

with_trend = base.stat_smooth(color=(0.3, 0.3, 0.3))
faceted = base.facet_wrap("group", ncol=2)
# `base` still has only the single point layer
```

## 4. Quick-plotting a 1-D or 2-D array

If you pass a 1-D NumPy array without an `aes()` mapping, `gog` automatically creates `index` and `value` columns and plots `x = index, y = value`:

```python
import numpy as np
from gog import ggplot, aes

signal = np.sin(np.linspace(0, 6.28, 200))
ggplot(signal).geom_line().save("signal.png")

# Or plot its distribution by referencing the generated "value" column:
ggplot(signal, aes(x="value")).geom_histogram(bins=20).save("hist.png")
```

| 1-D line plot (`geom_line`) | Value distribution (`geom_histogram`) |
|---|---|
| ![1-D sine wave line plot](../assets/quickstart_signal.svg) | ![Histogram of sine wave values](../assets/quickstart_hist.svg) |

Passing a 2-D NumPy array to `ggplot(arr).geom_raster()` renders it like `matplotlib.pyplot.imshow` (row 0 at the top, value mapped to fill).

## 5. Interactive display in notebooks and scripts

- Leave a `Plot` or `Figure` as the last expression in a Jupyter or marimo cell to render it via `_repr_html_` / `_repr_svg_` / `_repr_png_`.
- Call `plot.display()` to use `IPython.display` in notebooks, or open the system browser from a terminal script.
- Call `plot.show()` to render to a temporary file and open it in your default browser.

## Next steps

- Learn how the grammar stages interact in [The layered grammar](../concepts/layered-grammar.md).
- See all supported inputs and `aes()` options in [Data and aesthetic mappings](../concepts/data-and-aesthetics.md).
- Explore every geom and stat in [Layers: geoms and statistics](../python-guide/layers-and-stats.md).
