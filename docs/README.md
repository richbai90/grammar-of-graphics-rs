# gog (`gog-rs`)

`gog` is a declarative plotting engine written in Rust with Python bindings. It implements Leland Wilkinson's *The Grammar of Graphics* and Hadley Wickham's *A Layered Grammar of Graphics* in a fluent, ggplot2-style API.

You describe **what** to plot (data, aesthetic mappings, geometric layers, statistical transformations, scales, facets, and coordinates), and the engine compiles and renders the graphic to PNG, SVG, or vector PDF.

## Capabilities

- Every method in Python returns a new `Plot` copy, so you can build a base plot once and branch it into variations without mutating state.
- The Rust core ingests Arrow streams from Polars, Pandas, and PyArrow, and `tests/perf_1m_rows.rs` exercises 1,000,000-row datasets in release builds.
- Over 300 continuous colormaps and 70 qualitative palettes are built in and exposed as typed enums under `gog.colors` (`viridis`, `batlow`, `RdBu`, `Set1`, `Tableau10`, and more).
- Jupyter and marimo render plots automatically, switching dense scatter plots to compact PNGs so frontends stay responsive, while `svg_async()`, `png_async()`, `pdf_async()`, and `save_async()` run off the GIL.
- Export crisp SVG (with optional physical print units), high-DPI PNG, or single-page vector PDF with selectable text, styled via `theme()` or a flat TOML theme file.

## At a glance (Python)

```python
from gog import ggplot, aes
from gog.colors import categorical

df = {
    "carat": [0.2, 0.4, 0.7, 1.0, 1.5, 2.0],
    "price": [326, 850, 2400, 5200, 9800, 16500],
    "clarity": ["SI1", "VS2", "VS2", "SI1", "IF", "IF"],
}

(
    ggplot(df, aes(x="carat", y="price", color="clarity"))
    .geom_point()
    .scale_x_log10()
    .scale_color_scheme(categorical.Set1)
    .labs(title="Diamond price by carat", x="Carat (log10)", y="Price (USD)")
    .save("diamonds.png", width=800, height=500, dpi=150)
)
```

## Where to start

- Start with [Installation](getting-started/installation.md) and [Quickstart (Python)](getting-started/quickstart-python.md) for Python usage.
- Read [Quickstart (Rust)](getting-started/quickstart-rust.md) and the [Rust API guide](rust-guide/overview.md) to embed `gog_rs` in Rust.
- Read [The layered grammar](concepts/layered-grammar.md) for how plots are compiled.
- Jump to [Layers: geoms and statistics](python-guide/layers-and-stats.md), [Scales and color schemes](python-guide/scales-and-colors.md), [Images, rasters, and matrices](python-guide/images-and-matrices.md), or [Multi-plot figures](python-guide/figures.md) for task guides.

![Minard's march rendered with gog](assets/fig12_minard.svg)
