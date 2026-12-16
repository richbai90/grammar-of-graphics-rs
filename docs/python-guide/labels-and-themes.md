# Labels and themes

## Titles and axis labels

Set titles individually or in a single `labs()` call:

```python
p = (
    ggplot(df, aes(x="x", y="y"))
    .geom_point()
    .labs(title="Quarterly revenue", x="Quarter", y="USD (millions)")
)

# Equivalent individual methods:
p = p.ggtitle("Quarterly revenue").xlab("Quarter").ylab("USD (millions)")
```

Passing an empty string (`xlab("")` or `ylab("")`) collapses the reserved label band so the plot panel reclaims that space.

## Themes

Themes control everything that is **not** data: font family, text sizes, margins, axis spines, tick marks, gridlines, and background colors.

### Sizing model

All sizes are specified in **pixels at the 96 dpi reference density**:

- `base_size=12` is the default.
- Changing `base_size` automatically scales all derived text sizes (title `1.5×`, axis title `1.1×`, legend title `1.0×`, axis/strip/legend text `0.9×`) and layout margins proportionally.
- Any individual size argument overrides its derived value.
- When exporting high-DPI raster images via `save(..., dpi=300)`, `gog` scales pixels, fonts, margins, and stroke widths by `dpi / 96` automatically, keeping the physical print size (`px / 96` inches) identical.

### Theme properties

| Category | Argument | Default | Notes |
|---|---|---|---|
| **Typography** | `base_size` | `12` | Positive float; derives all other text sizes and margins |
| | `family` | `"sans-serif"` | Font family name (e.g., `"serif"`, `"monospace"`) |
| | `title_size` | `1.5 × base` | Plot title size |
| | `axis_title_size` | `1.1 × base` | Axis title size |
| | `axis_text_size` | `0.9 × base` | Tick label size (and default `geom_text` size) |
| | `strip_text_size` | `0.9 × base` | Facet strip label size |
| | `legend_title_size` | `1.0 × base` | Legend title size |
| | `legend_text_size` | `0.9 × base` | Legend entry text size |
| **Chrome geometry** | `axis_line_size` | `1` | Spine thickness; `0` removes axis spines |
| | `axis_tick_size` | `2` | Tick mark thickness; `0` removes tick marks |
| | `axis_tick_length` | `4` | Tick mark length |
| | `tick_label_margin` | `6` | Gap between panel edge and tick labels |
| | `plot_margin` | `18` | Outer canvas padding |
| | `panel_spacing` | `12` | Gap between facet panels |
| | `grid_size` | `1` | Gridline thickness; `0` removes gridlines |
| **Chrome colors** | `background` | `"#FFFFFF"` | Outer canvas background (`None` = transparent in SVG) |
| | `panel_bg` | `"#EBF0F5"` | Panel fill behind data (`None` removes panel fill) |
| | `grid` | `"#FFFFFF"` | Gridline color (`None` removes gridlines) |
| | `text` | `"#000000"` | Titles, axis labels, strips, legends, spines, and ticks (`None` hides them) |

Chrome colors accept color strings (`"#1A1A2E"`, `"grey90"`, `"white"`), RGBA tuples (`(0.1, 0.1, 0.2)` or `(26, 26, 46)`), or `None` to blank the element.

### Inline theme examples

#### Dark theme

```python
(
    ggplot(df, aes(x="x", y="y"))
    .geom_point(color=(88, 166, 255))
    .ggtitle("Dark mode")
    .theme(
        base_size=13,
        background="#101010",
        panel_bg="#1A1A2E",
        grid="#3E4A61",
        text="#E0E0E0",
    )
)
```

#### Minimal / publication theme (white panel, no gridlines or spines)

```python
(
    ggplot(df, aes(x="x", y="y"))
    .geom_point()
    .theme(
        family="serif",
        panel_bg=None,
        grid=None,
        axis_line_size=1,
        axis_tick_length=5,
        plot_margin=24,
    )
)
```

## Reusable TOML theme files

Save a theme as a flat `.toml` file whose keys match the `theme()` argument names (no nested tables):

```toml
# dark.toml
base_size = 12
family = "sans-serif"
background = "#101010"
panel_bg = "#1A1A2E"
grid = "#3E4A61"
text = "#E0E0E0"
axis_line_size = 1
grid_size = 1
```

In TOML files, chrome colors accept color strings, RGBA arrays (`[26, 26, 46]`), or `"none"` to blank an element.

Load the file by passing its path as the first argument to `Plot.theme()`, `gog.theme()`, or `figure(..., theme=)`:

```python
from gog import ggplot, aes, theme, figure

# Apply a TOML theme to a single plot
p = ggplot(df, aes(x="x", y="y")).geom_point().theme("dark.toml")

# Load the file and override one property inline
p2 = ggplot(df, aes(x="x", y="y")).geom_point().theme("dark.toml", base_size=16)

# Apply a shared Theme object (or TOML path) across a whole figure
dark = theme("dark.toml", family="serif")
fig = figure([p, p2], ncol=2, theme=dark)
```

**Precedence order:** explicit keyword arguments > TOML file > the plot's existing theme values. Unknown keys or invalid colors raise a `ValueError` listing the valid keys.
