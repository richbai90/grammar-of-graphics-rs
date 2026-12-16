# The layered grammar

Rather than offering a separate chart function for every plot type (`bar_chart()`, `pie_chart()`, `grouped_scatter()`), `gog` builds every graphic by composing independent components.

## The six components of a plot

| Component | Question it answers | Example (Python) |
|---|---|---|
| **Data** | What table or array are we visualizing? | `ggplot(df, ...)` |
| **Aesthetic mappings** | Which columns drive visual properties (`x`, `y`, `color`, `fill`, `size`, `shape`, ...)? | `aes(x="carat", y="price", color="clarity")` |
| **Layers** (`geom` + `stat` + `position`) | What shapes are drawn, what statistical summary runs first, and how do overlapping marks adjust? | `.geom_histogram(bin_width=500)` |
| **Scales** | How do data values translate into pixels, colors, sizes, ticks, and legends? | `.scale_x_log10().scale_color_scheme(...)` |
| **Facets** | Should the data be split into small multiples? | `.facet_wrap("clarity", ncol=3)` |
| **Coordinates** | How are `(x, y)` positions projected onto the 2-D plane? | `.coord_polar("y")` |

Every layer inherits the plot's default `data` and `mapping`, and can override any individual aesthetic or supply its own `data=` table. Geoms also supply sensible defaults: `geom_histogram` automatically pairs with the `bin` statistic and `stack` position; `geom_bar` automatically pairs with `count` and maps `y` to `after_stat("count")`.

## The compilation pipeline

When you render a plot, `gog` compiles the specification in a strict, fixed order (from *A Layered Grammar of Graphics*, §2.2):

```
1. Materialize mapped columns per layer
2. Scale transform          (e.g., scale_x_log10)
3. Facet split              (partition rows into panels)
4. Statistical transform    (e.g., bin, smooth, density, boxplot)
5. Global scale training    (compute shared domains across all layers & panels)
6. Scale mapping            (data values → colors, sizes, positions, shapes)
7. Position adjustment      (stack, dodge, jitter)
8. Coordinate transform     (draw time: Cartesian, polar, or coord_log)
```

### Pipeline order consequences

- Scale transforms (`scale_x_log10()`) run at **step 2** before statistics, so histograms and linear regressions compute in log space and the axis displays log ticks. Coordinate transforms (`coord_log()`) run at **step 8** at draw time, so straight lines and regression fits curve after being computed in linear space.
- Scale training runs at **step 5** across all panels and layers, so faceted plots share axis ranges and color legends automatically.
- Histogram bin widths resolve across the full dataset before per-panel counting, so faceted histograms have aligned bin edges.
- A pie chart is a stacked bar chart (`geom_bar(width=1.0)`) rendered in polar coordinates (`coord_polar("y")`) at step 8.

![Pie chart built from stacked bars and polar coordinates](../assets/tour_pie.svg)
