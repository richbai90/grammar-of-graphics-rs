# Scales and color schemes

Scales translate data values into visual properties (positions, colors, fills, sizes) and generate axis ticks and legends.

## Position scales (`x` and `y`)

| Method | Purpose |
|---|---|
| `scale_x_continuous(limits=None, breaks=None, labels=None, name=None)` | Set x-axis domain `(lo, hi)`, explicit tick positions, tick labels, or axis title |
| `scale_y_continuous(limits=None, breaks=None, labels=None, name=None)` | Same for the y-axis |
| `scale_x_log10()` / `scale_y_log10()` | Base-10 log transform applied **before** statistics, with automatic log ticks |
| `scale_x_reverse()` / `scale_y_reverse()` | Reverse axis direction |

```python
(
    ggplot(df, aes(x="x", y="y"))
    .geom_point()
    .scale_x_continuous(
        limits=(0, 100),
        breaks=[0, 25, 50, 75, 100],
        labels=["0%", "25%", "50%", "75%", "100%"],
        name="Completion",
    )
)
```

## Named color schemes (`scale_color_scheme` / `scale_fill_scheme`)

`gog` bundles over 300 scientific colormaps (matplotlib, Crameri, CET, CMOcean, ColorBrewer, CMasher, NCAR, CARTOColors, Moreland, D3) and 70 qualitative palettes.

Use `scale_color_scheme(name)` for `color` aesthetics and `scale_fill_scheme(name)` for `fill` aesthetics. Both accept **either** a typed enum member from `gog.colors` (recommended for IDE autocomplete) **or** a plain string (case-insensitive, `_` and `-` ignored).

### Typed color enums (`gog.colors`)

| Enum | Use case | Examples |
|---|---|---|
| `gog.colors.continuous` | Sequential low-to-high ramps | `viridis`, `magma`, `plasma`, `inferno`, `cividis`, `batlow`, `algae`, `mako` |
| `gog.colors.divergent` | Centered ramps with a neutral midpoint | `RdBu`, `roma`, `coolwarm`, `vik`, `Spectral` |
| `gog.colors.cyclic` | Periodic / angular data | `twilight`, `romaO`, `CET_C1` |
| `gog.colors.multi_sequential` | Multi-hue sequential scales | `oleron`, `bukavu`, `fes` |
| `gog.colors.categorical` | Qualitative palettes for discrete groups | `Set1`, `Set2`, `Dark2`, `Paired`, `Tableau10` |

```python
from gog import ggplot, aes
from gog.colors import categorical, continuous, divergent

# Categorical palette on a discrete grouping column
(
    ggplot(df, aes(x="x", y="y", color="species"))
    .geom_point()
    .scale_color_scheme(categorical.Tableau10)
)

# Sequential colormap on a continuous fill
(
    ggplot(grid, aes(x="col", y="row", fill="temp"))
    .geom_raster()
    .scale_fill_scheme(continuous.batlow)
)

# Diverging colormap on signed values
(
    ggplot(df, aes(x="x", y="y", color="delta"))
    .geom_point()
    .scale_color_scheme(divergent.RdBu)
)
```

Every scheme works on both continuous and discrete data:
- A continuous ramp applied to discrete levels samples evenly across the ramp (like ggplot2's `viridis_d`).
- A qualitative palette applied to continuous data steps through its discrete colors, and cycles if there are more categories than palette entries.

### Discovering available schemes at runtime

```python
from gog import available_schemes, available_palettes, available_schemes_by_kind

print(len(available_schemes()))          # 300+ continuous colormaps
print(len(available_palettes()))         # 70 qualitative palettes
print(available_schemes_by_kind().keys())
# dict_keys(['sequential', 'diverging', 'cyclic', 'multi_sequential', 'qualitative'])
```

## Continuous color/fill limits and legends

Configure domain limits, legend ticks, labels, and legend title with `scale_fill_continuous()` and `scale_color_continuous()`:

```python
(
    ggplot(grid, aes(x="x", y="y", fill="z"))
    .geom_raster()
    .scale_fill_scheme("viridis")
    .scale_fill_continuous(limits=(0.0, 1.0), breaks=[0.0, 0.5, 1.0], name="Score")
)
```

Pinning `limits=(lo, hi)` is also how you align scales across subplots before calling `figure(...).gather_scales("fill")`.

![Diverging RdBu colormap with pinned limits on a correlation matrix](../assets/tour_matrix_correlation.svg)

## Manual discrete scales

Map specific level names to exact colors (hex, named strings, or RGBA tuples) with `scale_color_manual()` (alias `scale_colour_manual()`) and `scale_fill_manual()`:

```python
(
    ggplot(df, aes(x="x", y="y", color="status"))
    .geom_point()
    .scale_color_manual({
        "ok": "#2E7D32",
        "warn": (230, 159, 0),
        "fail": "crimson",
    })
)
```

## Colorbar configuration

Customize continuous legend placement, scheme, and dimensions with `colorbar()`:

```python
(
    ggplot(grid, aes(x="x", y="y", fill="z"))
    .geom_raster()
    .colorbar(position="right", scheme=continuous.magma, height=0.8, width=16)
)
```

- `position` sets `"right"` (default), `"left"`, or `"none"` (hides all legends and lets the panel reclaim the space).
- `scheme` is shorthand for setting the fill color scheme.
- `height` and `width` accept dual-unit numbers: values `<= 1.0` are fractions of the figure canvas, and values `> 1.0` are absolute pixels at the 96 dpi reference.

## Size scale

Map a continuous column to mark sizes in pixels with `scale_size()`:

```python
(
    ggplot(df, aes(x="x", y="y", size="population"))
    .geom_point()
    .scale_size(
        range=(2.0, 12.0),
        breaks=[10_000, 100_000, 1_000_000],
        labels=["10k", "100k", "1M"],
        limits=(0, 1_000_000),
    )
)
```
