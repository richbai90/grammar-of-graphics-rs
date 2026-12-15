# Rust usage

The Rust core (`gog_rs`) compiles a `PlotSpec` and renders it to SVG
or PNG. This guide covers the five-step pattern, the types each step
needs, and the feature flags. For how the modules fit together see
architecture.md; `examples/gallery.rs` is a working reference for every
pattern shown here.

All snippets in this guide compile and run against this crate (checked
2026-12-10, commit 99c8eb5; see "Sources and verification").

## The five-step pattern

1. Columnar data (`Data`, `Column`)
2. An aesthetic mapping (`Mapping`, `Aesthetic`)
3. Layers (`Layer`, `Geom`, `GeomKind`, optional `StatKind`)
4. The spec (`PlotSpec`)
5. Build and render (`build`, `render_svg`, `render_png`, `render_pdf`)

```rust
use std::sync::Arc;

use gog_rs::build::{build, PlotLabels, PlotSpec};
use gog_rs::data::{Column, Data};
use gog_rs::facet::Facet;
use gog_rs::geom::{Geom, GeomKind};
use gog_rs::layer::Layer;
use gog_rs::mapping::Aesthetic;
use gog_rs::render::{render_png, render_svg};

let data = Data::from_columns(vec![
    ("x".into(), Column::float(vec![1.0, 2.0, 3.0, 4.0])),
    ("y".into(), Column::float(vec![2.0, 1.5, 3.3, 3.0])),
    ("g".into(), Column::str(vec!["a".into(), "a".into(), "b".into(), "b".into()])),
]).unwrap();

let mut mapping = gog_rs::mapping::Mapping::new();
mapping.set(Aesthetic::X, "x");
mapping.set(Aesthetic::Y, "y");
mapping.set(Aesthetic::Color, "g");

let spec = PlotSpec {
    data: Arc::new(data),
    mapping,
    layers: vec![Layer::new(Geom::new(GeomKind::Point))],
    facet: Facet::Wrap { vars: vec!["g".into()], ncol: Some(2), nrow: None },
    labels: PlotLabels {
        title: Some("A plot".into()),
        x: Some("x axis".into()),
        ..Default::default()
    },
    width: 600,
    height: 450,
    ..PlotSpec::default()
};

let built = build(&spec).unwrap();
let svg = render_svg(&built, false).unwrap();
let png = render_png(&built, 96).unwrap();
```

`build` returns a `BuiltPlot`; rendering it is pure and repeatable, so
you can build once and render at several sizes.

## Data

`Data::from_columns(vec![(name, Column)])` builds a columnar table.
The `Column` constructors are `Column::float(Vec<f64>)`,
`Column::int(Vec<i64>)` and `Column::str(Vec<String>)`. Columns carry
typed values; missing values use explicit masks (src/data.rs). Arrow
import works per table and per column: `Data::from_record_batch(&RecordBatch)`
and `Column::from_arrow(&dyn Array)`.

Aesthetic values can be columns, constants or after-stat references:

```rust
use gog_rs::mapping::{AesSpec, Value};

mapping.set(Aesthetic::Color, "g");                    // a column
mapping.set(Aesthetic::Size, Value::Num(4.0));         // a constant
mapping.set(Aesthetic::Fill, AesSpec::AfterStat("count".into()));  // a stat output
```

## Layers and statistics

`Layer::new(Geom::new(GeomKind::Point))` is a plain point layer. A
layer may carry its own mapping (merged over the plot default per
aesthetic), its own data, a stat and stat parameters:

```rust
use gog_rs::stat::StatKind;

let mut layer = Layer::new(Geom::new(GeomKind::Raster)).with_stat(StatKind::Bin2d);
layer.stat_params.bins = 16;

let mut text_layer = Layer::new(Geom::new(GeomKind::Text));
text_layer.data = Some(Arc::new(cities));              // per-layer data
text_layer.mapping.set(Aesthetic::Label, "city");
```

A geom carries no default stat in the spec; the compiler resolves the
paper's defaults at build time (a `Histogram` geom gets the `bin` stat,
for example). `with_stat` forces a specific stat instead.

## Scales

User-supplied scales override the compiler's defaults. Construct one
from the aesthetic and its data type, then set palette, breaks, labels
and limits:

```rust
use gog_rs::data::DType;
use gog_rs::scale::{Palette, Scale, ScaleLimits};

let mut size_scale = Scale::default_for(Aesthetic::Size, DType::Continuous)
    .expect("size default");
size_scale.palette = Palette::SizeRange { min: 1.0, max: 10.0 };
size_scale.breaks = Some(vec![Value::Num(50.0), Value::Num(200.0)]);
size_scale.labels = Some(vec![Value::Str("50".into()), Value::Str("200".into())]);
size_scale.limits = Some(ScaleLimits::Continuous(0.0, 340.0));

let mut color_scale = Scale::default_for(Aesthetic::Color, DType::Discrete)
    .expect("color default");
color_scale.palette = Palette::ManualColors(vec![("a".into(), [0.45, 0.2, 0.15, 1.0])]);

let spec = PlotSpec { scales: vec![size_scale, color_scale], ..spec };
```

`Scale::default_for(aesthetic, dtype)` mirrors what the compiler would
pick, which is why the `DType` argument is required. Named schemes come
from the prismatica crate through `Palette::named(name)`: continuous
colormaps return a multi-stop `Palette::Stops` ramp and qualitative
palettes fixed `Palette::Categorical` colors — both sample in either
domain, so the scheme choice is independent of the data's dtype
(src/scale.rs). `Scale::scheme(aesthetic, name)` is the one-call
constructor over the full registry, enumerable via
`Palette::available_schemes()` (colormaps) and
`Palette::available_palettes()` (qualitative palettes).

## Spec fields

`PlotSpec` (src/build.rs) carries the whole spec:

| Field | Type | Purpose |
|---|---|---|
| `data` | `Arc<Data>` | The default dataset |
| `mapping` | `Mapping` | Plot-level aesthetic defaults |
| `layers` | `Vec<Layer>` | (geom, stat, position) layers in draw order |
| `scales` | `Vec<Scale>` | User scale overrides |
| `coord` | `Coord` | `Cartesian` (default), `Polar { theta, start, direction, r_min }`, `SemiLog { log_x, log_y, base }`; helpers `Coord::cartesian()`, `Coord::polar_y()`, `Coord::polar_x()` |
| `facet` | `Facet` | `None`, `Wrap { vars, ncol, nrow }`, `Grid { rows, cols }` |
| `labels` | `PlotLabels` | `title`, `x`, `y` |
| `legend` | `LegendSpec` | Colorbar placement, scheme and geometry |
| `images` | `Vec<ImageSpec>` | Image annotations under the layers |
| `width`, `height` | `u32` | Canvas size in px (default 800x600) |

Figure composition lives in src/figure.rs: `FigureSpec` arranges
`PlotSpec`s in a grid (`rows`/`cols`, relative `widths`/`heights`,
`title`, canvas size) and `gather_scales` merges one legend across
subplots that carry equivalent scales. Render with
`render_figure_svg`/`render_figure_png`/`render_figure_pdf` (PDF via svg2pdf).

## Errors and features

`build` and the renderers return `GogResult` (src/error.rs):
`GogError::Spec`, `Data`, `Scale` and `UnknownVariable` for spec
problems, `GogError::Render` for draw failures.

Feature flags (Cargo.toml):

- default: the pure-Rust core only;
- `python`: PyO3 bindings as an extension module (used by maturin);
- `python-test`: PyO3 without extension-module, so
  `cargo test --features python-test` links the bindings for tests.

## Sources and verification

- Types and signatures come from src/build.rs (`PlotSpec`, `build`),
  src/data.rs (`Column` constructors at lines 42 to 54), src/layer.rs
  (`Layer::new`, `with_stat`, `stat_params`), src/scale.rs
  (`Scale::default_for`, `Palette`, `ScaleLimits`) and src/render.rs
  (`render_svg`, `render_png`).
- The snippets compile and run as one example binary built from this
  crate (checked 2026-12-10, commit 99c8eb5, cargo 1.99 toolchain); the
  same patterns appear in examples/gallery.rs, which is compiled by
  every `cargo test` run.
- `scale_size` semantics and the Minard pattern (per-layer data,
  `Palette::SizeRange`, `ScaleLimits::Continuous`) follow
  examples/gallery.rs fig12.
