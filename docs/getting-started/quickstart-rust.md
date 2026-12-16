# Quickstart (Rust)

In Rust, every plot follows the same five-step pattern:

1. Build columnar data (`Data`, `Column`)
2. Define aesthetic mappings (`Mapping`, `Aesthetic`)
3. Assemble layers (`Layer`, `Geom`, `GeomKind`, optional `StatKind`)
4. Combine them into a `PlotSpec`
5. Compile with `build(&spec)` and render with `render_svg`, `render_png`, or `render_pdf`

## Complete example

```rust
use std::sync::Arc;

use gog_rs::build::{build, PlotLabels, PlotSpec};
use gog_rs::data::{Column, Data};
use gog_rs::facet::Facet;
use gog_rs::geom::{Geom, GeomKind};
use gog_rs::layer::Layer;
use gog_rs::mapping::{Aesthetic, Mapping};
use gog_rs::render::{render_pdf, render_png, render_svg};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 1. Columnar data
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![1.0, 2.0, 3.0, 4.0])),
        ("y".into(), Column::float(vec![2.0, 1.5, 3.3, 3.0])),
        (
            "g".into(),
            Column::str(vec!["a".into(), "a".into(), "b".into(), "b".into()]),
        ),
    ])?;

    // 2. Aesthetic mapping
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");
    mapping.set(Aesthetic::Color, "g");

    // 3 & 4. Layers and plot specification
    let spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(GeomKind::Point))],
        facet: Facet::Wrap {
            vars: vec!["g".into()],
            ncol: Some(2),
            nrow: None,
        },
        labels: PlotLabels {
            title: Some("A plot".into()),
            x: Some("x axis".into()),
            y: Some("y axis".into()),
        },
        width: 800,
        height: 500,
        ..PlotSpec::default()
    };

    // 5. Compile once, render to any format
    let built = build(&spec)?;
    let svg: String = render_svg(&built, false)?;
    let png: Vec<u8> = render_png(&built, 96)?;
    let pdf: Vec<u8> = render_pdf(&built)?;

    std::fs::write("plot.svg", svg)?;
    std::fs::write("plot.png", png)?;
    std::fs::write("plot.pdf", pdf)?;
    Ok(())
}
```

`build(&spec)` returns a `BuiltPlot`. Rendering a `BuiltPlot` is pure and repeatable, so you can compile once and emit SVG, PNG (at multiple DPIs), and PDF from the same compiled plot.

![Faceted scatter plot rendered from Rust PlotSpec](../assets/quickstart_rust.svg)

## Next steps

See the [Rust API guide](../rust-guide/overview.md) for Arrow `RecordBatch` ingestion, custom scales and palettes, themes, `FigureSpec` composition, and error handling.
