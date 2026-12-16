# Multi-plot figures

Facets split **one** dataset across panels with shared axes. When you want to arrange **independent** plots (with different datasets, geoms, or axis ranges) onto a single canvas, use `figure()`.

## Composing plots in a grid

```python
from gog import ggplot, aes, figure

p1 = ggplot(df1, aes(x="x", y="y")).geom_point().ggtitle("Scatter")
p2 = ggplot(df2, aes(x="x")).geom_histogram(bins=20).ggtitle("Distribution")
p3 = ggplot(df3, aes(x="cat", fill="cat")).geom_bar().ggtitle("Counts")

fig = figure(
    [p1, p2, p3],
    ncol=3,
    widths=[2, 1, 1],
    title="Experiment overview",
    width=1100,
    height=400,
)
fig.save("overview.png", dpi=150)
```

### `figure()` parameters

| Parameter | Default | Description |
|---|---|---|
| `plots` | *(required)* | Sequence of `Plot` objects in row-major order |
| `ncol` | `len(plots)` (one row) | Number of columns in the grid |
| `nrow` | derived from `ncol` | Number of rows in the grid |
| `widths` | equal | Relative column width weights (one per column) |
| `heights` | equal | Relative row height weights (one per row) |
| `title` | `None` | Overall title drawn above the grid |
| `width` | `900` | Canvas width in px at 96 dpi |
| `height` | `600` | Canvas height in px at 96 dpi |
| `theme` | `None` | A `Theme` object or path to a TOML theme file applied to the figure chrome **and** every subplot |

Each subplot is re-laid-out at its cell dimensions, so typography stays crisp and every subplot keeps its own axes.

## Gathering shared legends (`gather_scales`)

If multiple subplots share an identical non-position scale (such as `fill` or `color`), call `fig.gather_scales(...)` to replace per-subplot legends with one unified legend column on the right of the canvas:

```python
from gog import ggplot, figure
from gog.colors import continuous

def channel_plot(arr, name):
    return (
        ggplot(arr)
        .geom_raster()
        .scale_fill_scheme(continuous.viridis)
        .scale_fill_continuous(limits=(0.0, 1.0))
        .ggtitle(name)
    )

fig = (
    figure(
        [channel_plot(r, "Red"), channel_plot(g, "Green"), channel_plot(b, "Blue")],
        ncol=3,
        title="RGB channels",
    )
    .gather_scales("fill")
)
fig.save("channels.png")
```

![Multi-plot figure with a shared gathered fill scale](../assets/tour_figure.svg)

{% hint style="warning" %}
`gather_scales()` requires every subplot to carry an **identical** scale (limits, breaks, labels, palette, and trained range). `gog` never silently re-normalizes mismatching scales; if subplots have different value ranges, pin them explicitly with `scale_fill_continuous(limits=(lo, hi))` or `scale_color_continuous(limits=(lo, hi))`. Mismatches raise a `ValueError` at render time.
{% endhint %}

## Applying a figure-wide theme

Passing `theme=` to `figure()` overrides the figure chrome and every subplot (similar to patchwork's `& theme()` in R):

```python
from gog import figure, theme

dark = theme(background="#101010", panel_bg="#1A1A2E", grid="#3E4A61", text="#E0E0E0")
fig = figure([p1, p2], ncol=2, theme=dark)

# Or directly from a TOML file:
fig = figure([p1, p2], ncol=2, theme="dark.toml")
```

Without a figure-level `theme=`, each subplot keeps its own theme.
