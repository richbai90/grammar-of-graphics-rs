# Facets and coordinates

## Facets (small multiples)

Faceting splits a single dataset into panels and draws the same layers in each panel. Scales are trained globally across all panels, so axes and legends stay directly comparable.

### `facet_wrap(*vars, ncol=None, nrow=None)`

Wraps panels left-to-right, top-to-bottom. Omit `ncol` and `nrow` for an automatic roughly-square grid.

```python
(
    ggplot(df, aes(x="carat", y="price", color="cut"))
    .geom_point()
    .facet_wrap("clarity", ncol=3)
)
```

| Faceted scatter (`facet_wrap`) | Faceted histograms with shared x range |
|---|---|
| ![Faceted scatter plot colored by group](../assets/fig03_facets.svg) | ![Faceted histograms sharing a global x range](../assets/fig10_histograms.svg) |

### `facet_grid(rows=None, cols=None)`

Arranges panels in a `row × col` matrix. Column strip labels appear along the top and row strip labels appear along the right. Empty combinations are preserved as empty panels so row/column alignment never shifts.

```python
# Rows by "cut", columns by "color"
(
    ggplot(df, aes(x="carat", y="price"))
    .geom_point()
    .facet_grid(rows="cut", cols="color")
)

# Single-dimension grid (columns only)
ggplot(df, aes(x="x", y="y")).geom_point().facet_grid(cols="group")
```

## Coordinate systems

Coordinate transformations run at draw time (step 8 of the pipeline), after statistics and scale mapping have finished.

| Method | Behavior |
|---|---|
| `coord_cartesian()` | Standard linear `(x, y)` plane (default) |
| `coord_polar(theta="y", start=0.0, direction=1.0)` | Maps one axis to angle (`theta`) and the other to radius |
| `coord_log(log_x=True, log_y=False, base=10.0)` | Applies a logarithmic transform at draw time |

### Polar coordinates: pie charts and bullseyes

- **`theta="y"`** maps bar height to arc angle (pie charts). Use `x=""` (constant single slot) and `geom_bar(width=1.0)` so the wedges fill a full circle:

  ```python
  (
      ggplot(df, aes(x="", fill="category"))
      .geom_bar(width=1.0)
      .coord_polar(theta="y", start=0.0, direction=1.0)
  )
  ```

- **`theta="x"`** maps bar height to radius (bullseye / Coxcomb charts):

  ```python
  ggplot(df, aes(x="", fill="category")).geom_bar(width=1.0).coord_polar(theta="x")
  ```

`start` sets the opening angle in degrees; `direction` is `+1.0` for counterclockwise and `-1.0` for clockwise.

![Pie chart rendered with coord_polar(theta="y")](../assets/tour_pie.svg)

### `coord_log()` vs. `scale_x_log10()`

| Aspect | `scale_x_log10()` | `coord_log(log_x=True)` |
|---|---|---|
| Pipeline stage | Step 2 (before statistics) | Step 8 (at draw time) |
| Statistics (e.g., `stat_smooth`, `geom_histogram`) | Computed on `log10(x)` | Computed on raw `x` |
| Straight lines (`stat_smooth`, `geom_line`) | Stay straight | Curve in log space |
| Axis ticks | Log-spaced ticks | Linear ticks mapped into log space |

Prefer `scale_x_log10()` / `scale_y_log10()` when you want log ticks and log-space statistics; use `coord_log()` when you want linear-space models curved onto log axes.
