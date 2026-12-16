# Layers: geoms and statistics

Each `geom_*` or `stat_*` method adds one layer `(geom, stat, position)` to the plot. Layers draw in the order you chain them; later layers draw on top of earlier ones.

## Shared layer arguments

Every layer method accepts:

- Aesthetic overrides (`x=`, `y=`, `color=`, `fill=`, `shape=`, `size=`, `alpha=`, `linetype=`, `weight=`, `label=`, `group=`) accept column names, constants, RGBA tuples, enum members, or `after_stat(...)`.
- `data=` sets a per-layer dataset override for combining multiple tables on one plot.
- `position=` accepts a `Position` enum (`Position.Identity`, `Position.Stack`, `Position.Dodge`, `Position.Jitter`) or string (`"identity"`, `"stack"`, `"dodge"`, `"jitter"`), defaulting to `"stack"` for `geom_bar` and `geom_histogram` and `"identity"` for all other layers.

## Geometric layers (`geom_*`)

| Method | What it draws | Key parameters |
|---|---|---|
| `geom_point(**kwargs)` | Scatter points | `shape`, `size`, `color`, `alpha` |
| `geom_text(**kwargs)` | Text labels from `label` at `(x, y)` | `size` (font size in px) |
| `geom_path(**kwargs)` | Points connected in row order, split by `group` | `linetype`, `size`, `color` |
| `geom_line(**kwargs)` | Path sorted by `x` within each `group` | `linetype`, `size`, `color` |
| `geom_polygon(**kwargs)` | Closed filled polygons per `group` | `fill`, `color`, `alpha` |
| `geom_bar(width=None, **kwargs)` | Bar counts per discrete `x` level (stacked by `fill`) | `width` (slot fraction; `1.0` fills slot) |
| `geom_histogram(bin_width=None, bins=None, **kwargs)` | Binned distribution bars | `bin_width`, `bins` (default `30`), `breaks` |
| `geom_boxplot(**kwargs)` | Per-group five-number summary (box, median, whiskers) | `fill`, `color` |
| `geom_errorbar(**kwargs)` | Vertical error bars | requires `ymin` and `ymax` |
| `geom_ribbon(**kwargs)` | Shaded band spanning `ymin` to `ymax` | `fill`, `alpha` |
| `geom_tile(**kwargs)` | Heatmap cells centered at `(x, y)` with gaps | `width` (cell fraction, default `0.9`) |
| `geom_raster(image=None, origin=None, **kwargs)` | Gapless heatmap cells or 2-D/3-D array images | `image`, `origin` (`"upper"` / `"lower"`) |
| `geom_matrix(labels=None, **kwargs)` | Contiguous matrix cells with contrast-colored labels | `labels` (`True` or `"percent"`) |
| `geom_image(image_path=None, **kwargs)` | One image stamp per row at `(x, y)` | `image` (column) or `image_path`, `size` (px, default `48`) |
| `geom_jitter(**kwargs)` | Points with uniform random jitter | `amount` (panel fraction) |
| `geom_density(**kwargs)` | Gaussian KDE drawn as a filled ribbon | `bandwidth` (overrides Silverman rule), `n` (grid size, default `100`) |
| `geom_contour(**kwargs)` | 2-D Gaussian KDE isolines via marching squares | `n` (grid resolution, default `30`) |

| Boxplot (`geom_boxplot`) | Density (`geom_density`) | 2-D contour (`geom_contour`) |
|---|---|---|
| ![Boxplot example](../assets/tour_boxplot.svg) | ![Density curve example](../assets/tour_density.svg) | ![Contour isolines example](../assets/tour_contour.svg) |

### Common layer patterns

#### Histograms and densities

```python
from gog import ggplot, aes, after_stat

# Fixed bin width in data units
ggplot(df, aes(x="price")).geom_histogram(bin_width=500)

# Density histogram with an overlaid KDE curve
(
    ggplot(df, aes(x="price", y=after_stat("density")))
    .geom_histogram(bins=25, fill=(0.7, 0.8, 0.9))
    .geom_density(fill=(0.2, 0.4, 0.8, 0.3))
)
```

#### Grouped bar charts (stacked vs. dodged)

```python
from gog import ggplot, aes, Position

# Stacked (default when fill is mapped)
ggplot(df, aes(x="cut", fill="clarity")).geom_bar()

# Side-by-side bars
ggplot(df, aes(x="cut", fill="clarity")).geom_bar(position=Position.Dodge)
```

{% hint style="warning" %}
`geom_bar`, `geom_histogram`, and `stat_bin` accept numeric parameters (`width`, `bin_width`, `bins`) positionally before `**kwargs`. Pass aesthetic overrides by keyword to those methods: `geom_bar(x="cut")`, not `geom_bar(aes(x="cut"))`.
{% endhint %}

#### Multi-table layers

```python
# Plot a path from `troops` and overlay city names from `cities`
(
    ggplot(troops, aes(x="long", y="lat"))
    .geom_path(size="survivors", color="direction", group="group")
    .geom_text(data=cities, label="city", size=10)
)
```

![Minard's march combining path and text layers from two tables](../assets/fig12_minard.svg)

## Statistical layers (`stat_*`)

Some layers are phrased stat-first (pairing a statistical transformation with its natural geom):

| Method | What it computes | Key parameters |
|---|---|---|
| `stat_bin(bin_width=None, bins=None, breaks=None, **kwargs)` | 1-D bin counts rendered as bars | `bin_width`, `bins` (default `30`), `breaks` |
| `stat_bin2d(bins=None, bin_width=None, bin_height=None, **kwargs)` | 2-D rectangular binning rendered as a raster (one cell per non-empty bin) | `bins` (default `30`), `bin_width`, `bin_height` |
| `stat_smooth(se=None, **kwargs)` | Least-squares regression line with optional standard-error band | `se` (default `True`), `n` (grid points) |
| `stat_qq(**kwargs)` | Sample quantiles (from `y`, or `x` if `y` is absent) vs. theoretical normal quantiles | |
| `stat_quantile(**kwargs)` | Quantile regression lines via IRLS | `quantiles` (default `[0.25, 0.5, 0.75]`) |

```python
from gog import ggplot, aes, after_stat

# Scatter with linear fit + 95% standard-error ribbon
ggplot(df, aes(x="x", y="y")).geom_point().stat_smooth()

# 2-D binned heatmap
(
    ggplot(df, aes(x="x", y="y", fill=after_stat("count")))
    .stat_bin2d(bins=16)
)

# Quantile regression at the 10th, 50th, and 90th percentiles
(
    ggplot(df, aes(x="x", y="y"))
    .geom_point(alpha=0.4)
    .stat_quantile(quantiles=[0.1, 0.5, 0.9])
)
```

| Linear smoother (`stat_smooth`) | 2-D binned heatmap (`stat_bin2d`) | Q-Q plot (`stat_qq`) |
|---|---|---|
| ![Scatter plot with linear fit and standard-error band](../assets/fig13_smooth.svg) | ![2-D binned heatmap](../assets/tour_heatmap_bin2d.svg) | ![Normal Q-Q plot](../assets/tour_qq.svg) |

## Image annotations

Use `annotate_image()` to place a raster image (PNG, JPEG, GIF, or BMP) across a data-space rectangle **underneath** every layer in each panel:

```python
(
    ggplot(df, aes(x="x", y="y"))
    .annotate_image("map.png", xmin=0.0, xmax=10.0, ymin=0.0, ymax=10.0)
    .geom_point(color=(220, 40, 40))
)
```

`source` accepts either a file path (`str`) or raw encoded image `bytes`.
