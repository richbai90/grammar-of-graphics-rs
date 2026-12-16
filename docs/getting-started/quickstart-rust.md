# Quickstart (Rust)

This walkthrough builds a scatter plot, layers on a log scale and facets, shows how to reuse `PlotSpec` values, plots a 1-D signal and its histogram, and renders to multiple formats.

In Rust, every plot follows the same five-step pattern:

1. Build columnar data (`Data`, `Column`)
2. Define aesthetic mappings (`Mapping`, `Aesthetic`)
3. Assemble layers (`Layer`, `Geom`, `GeomKind`, optional `StatKind`)
4. Combine them into a `PlotSpec`
5. Compile with `build(&spec)` and render with `render_svg`, `render_png`, or `render_pdf`

## 1. Your first plot

Build a `Data` table, map `x` and `y`, attach a `GeomKind::Point` layer, compile with `build(&spec)`, and write out an image:

```rust
use std::sync::Arc;

use gog_rs::build::{build, PlotSpec};
use gog_rs::data::{Column, Data};
use gog_rs::geom::{Geom, GeomKind};
use gog_rs::layer::Layer;
use gog_rs::mapping::{Aesthetic, Mapping};
use gog_rs::render::render_png;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![1.0, 2.0, 3.0, 4.0, 5.0])),
        ("y".into(), Column::float(vec![2.0, 1.5, 3.3, 3.0, 4.8])),
    ])?;

    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");

    let spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(GeomKind::Point))],
        width: 800,
        height: 500,
        ..PlotSpec::default()
    };

    let built = build(&spec)?;
    std::fs::write("scatter.png", render_png(&built, 96)?)?;
    Ok(())
}
```

Use `render_svg(&built, false)?` for SVG or `render_pdf(&built)?` for vector PDF.

![Basic scatter plot](../assets/quickstart_scatter.svg)

## 2. Add color, a log scale, and facets

Chain additional grammar components onto `PlotSpec`. Here we color points by `group`, add a smoothed trend line (`StatKind::Smooth`) with a constant gray color, apply a base-10 log transform to the x-axis, pick the `Set1` qualitative palette, and split the plot into one panel per group:

```rust
use std::sync::Arc;

use gog_rs::build::{build, PlotLabels, PlotSpec};
use gog_rs::data::{Column, Data};
use gog_rs::facet::Facet;
use gog_rs::geom::{Geom, GeomKind};
use gog_rs::layer::Layer;
use gog_rs::mapping::{AesSpec, Aesthetic, Mapping, Value};
use gog_rs::render::render_svg;
use gog_rs::scale::{DomainKind, Scale};
use gog_rs::stat::StatKind;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data = Data::from_columns(vec![
        (
            "x".into(),
            Column::float(vec![1.0, 2.0, 5.0, 10.0, 1.5, 3.0, 8.0, 15.0]),
        ),
        (
            "y".into(),
            Column::float(vec![2.1, 3.0, 4.8, 6.2, 1.4, 2.5, 3.9, 5.1]),
        ),
        (
            "group".into(),
            Column::str(vec![
                "A".into(), "A".into(), "A".into(), "A".into(),
                "B".into(), "B".into(), "B".into(), "B".into(),
            ]),
        ),
    ])?;

    let mut base_mapping = Mapping::new();
    base_mapping.set(Aesthetic::X, "x");
    base_mapping.set(Aesthetic::Y, "y");

    let mut point_mapping = Mapping::new();
    point_mapping.set(Aesthetic::Color, "group");

    let mut smooth_mapping = Mapping::new();
    smooth_mapping.set(Aesthetic::Color, AesSpec::Const(Value::Str("#4d4d4d".into())));

    let mut color_scale = Scale::scheme(Aesthetic::Color, "Set1")?;
    color_scale.kind = DomainKind::Discrete;

    let spec = PlotSpec {
        data: Arc::new(data),
        mapping: base_mapping,
        layers: vec![
            Layer::new(Geom::new(GeomKind::Point)).with_mapping(point_mapping),
            Layer::new(Geom::new(GeomKind::Line))
                .with_stat(StatKind::Smooth)
                .with_mapping(smooth_mapping),
        ],
        scales: vec![Scale::log10(Aesthetic::X), color_scale],
        facet: Facet::Wrap {
            vars: vec!["group".into()],
            ncol: Some(2),
            nrow: None,
        },
        labels: PlotLabels {
            title: Some("Response by group".into()),
            x: Some("Dose (log10)".into()),
            y: Some("Response".into()),
        },
        width: 800,
        height: 450,
        ..PlotSpec::default()
    };

    let built = build(&spec)?;
    std::fs::write("grouped.svg", render_svg(&built, false)?)?;
    Ok(())
}
```

![Grouped scatter plot with log10 x-axis, trend lines, and facets](../assets/quickstart_grouped.svg)

## 3. Reuse partial specs

`PlotSpec` implements `Clone` and stores `data` in an `Arc<Data>`, so branching from a base specification is cheap and has no side effects:

```rust
let base = PlotSpec {
    data: Arc::new(data),
    mapping: base_mapping,
    layers: vec![Layer::new(Geom::new(GeomKind::Point)).with_mapping(point_mapping)],
    ..PlotSpec::default()
};

let mut with_trend = base.clone();
with_trend.layers.push(
    Layer::new(Geom::new(GeomKind::Line))
        .with_stat(StatKind::Smooth)
        .with_mapping(smooth_mapping),
);

let mut faceted = base.clone();
faceted.facet = Facet::Wrap {
    vars: vec!["group".into()],
    ncol: Some(2),
    nrow: None,
};
// `base` still has only the single point layer
```

## 4. Plotting a 1-D signal or 2-D grid

Build `index` and `value` columns for a 1-D signal and pass them to `GeomKind::Line` or `GeomKind::Histogram`:

```rust
let n = 200;
let index: Vec<f64> = (0..n).map(|i| i as f64).collect();
let value: Vec<f64> = (0..n)
    .map(|i| (6.28 * i as f64 / (n - 1) as f64).sin())
    .collect();

let signal = Arc::new(Data::from_columns(vec![
    ("index".into(), Column::float(index)),
    ("value".into(), Column::float(value)),
])?);

// Line plot: x = index, y = value
let mut line_map = Mapping::new();
line_map.set(Aesthetic::X, "index");
line_map.set(Aesthetic::Y, "value");

let line_spec = PlotSpec {
    data: Arc::clone(&signal),
    mapping: line_map,
    layers: vec![Layer::new(Geom::new(GeomKind::Line))],
    ..PlotSpec::default()
};
std::fs::write("signal.png", render_png(&build(&line_spec)?, 96)?)?;

// Histogram: x = value, 20 bins
let mut hist_map = Mapping::new();
hist_map.set(Aesthetic::X, "value");

let mut hist_layer = Layer::new(Geom::new(GeomKind::Histogram));
hist_layer.stat_params.bins = 20;

let hist_spec = PlotSpec {
    data: signal,
    mapping: hist_map,
    layers: vec![hist_layer],
    ..PlotSpec::default()
};
std::fs::write("hist.png", render_png(&build(&hist_spec)?, 96)?)?;
```

| 1-D line plot (`GeomKind::Line`) | Value distribution (`GeomKind::Histogram`) |
|---|---|
| ![1-D sine wave line plot](../assets/quickstart_signal.svg) | ![Histogram of sine wave values](../assets/quickstart_hist.svg) |

For 2-D grids, build `x`, `y`, and `fill` columns and render with `GeomKind::Raster`.

## 5. Compile once, render to any format

`build(&spec)` returns a `BuiltPlot`. Rendering a `BuiltPlot` is pure and repeatable, so you can compile once and emit SVG, PNG (at multiple DPIs), and PDF from the same compiled plot:

```rust
let built = build(&spec)?;
let svg: String = render_svg(&built, false)?;
let png_96: Vec<u8> = render_png(&built, 96)?;
let png_300: Vec<u8> = render_png(&built, 300)?;
let pdf: Vec<u8> = render_pdf(&built)?;
```

## Next steps

- Learn how the grammar stages interact in [The layered grammar](../concepts/layered-grammar.md).
- See all `Data`, `Column`, and `Mapping` options in [Data and aesthetic mappings](../concepts/data-and-aesthetics.md).
- See the [Rust API guide](../rust-guide/overview.md) for Arrow `RecordBatch` ingestion, custom scales and palettes, themes, `FigureSpec` composition, and error handling.
