# Rust API guide

The `gog_rs` crate compiles a declarative `PlotSpec` into a `BuiltPlot` and renders it to SVG, PNG, or PDF. For a minimal end-to-end example, see [Quickstart (Rust)](../getting-started/quickstart-rust.md); `examples/gallery.rs` demonstrates every pattern in this guide.

## 1. Building `Data`

Construct tabular data from typed columns (`Column::float`, `Column::int`, `Column::str`) or import Apache Arrow data directly:

```rust
use gog_rs::data::{Column, Data};

// From Rust vectors
let data = Data::from_columns(vec![
    ("x".into(), Column::float(vec![1.0, 2.0, 3.0])),
    ("y".into(), Column::float(vec![2.5, 3.1, 4.8])),
    ("group".into(), Column::str(vec!["a".into(), "b".into(), "a".into()])),
])?;

// From Apache Arrow (zero Python overhead)
// let data = Data::from_record_batch(&record_batch)?;
// let col = Column::from_arrow(&arrow_array)?;
```

Columns store missing values via explicit validity masks (`src/data.rs`).

## 2. Aesthetic mappings

`Mapping` binds each `Aesthetic` to a column name, a constant `Value`, or an `AesSpec::AfterStat` reference:

```rust
use gog_rs::mapping::{AesSpec, Aesthetic, Mapping, Value};

let mut mapping = Mapping::new();
mapping.set(Aesthetic::X, "x");
mapping.set(Aesthetic::Y, "y");
mapping.set(Aesthetic::Color, "group");                         // column
mapping.set(Aesthetic::Size, Value::Num(4.0));                  // constant
mapping.set(Aesthetic::Fill, AesSpec::AfterStat("count".into())); // stat output
```

## 3. Layers and statistics

A `Layer` combines a `Geom` with an optional `StatKind`, `StatParams`, per-layer `mapping` overrides, and optional per-layer `data`:

```rust
use std::sync::Arc;
use gog_rs::geom::{Geom, GeomKind};
use gog_rs::layer::Layer;
use gog_rs::mapping::Aesthetic;
use gog_rs::stat::StatKind;

// 2-D binned raster layer with explicit stat and parameter
let mut heatmap = Layer::new(Geom::new(GeomKind::Raster)).with_stat(StatKind::Bin2d);
heatmap.stat_params.bins = 16;

// Text overlay backed by a separate table
let mut labels = Layer::new(Geom::new(GeomKind::Text));
labels.data = Some(Arc::new(cities_data));
labels.mapping.set(Aesthetic::Label, "city");
```

If you omit `with_stat(...)`, `build()` resolves the grammar's default statistic for the geom (for example, `GeomKind::Histogram` receives `StatKind::Bin`).

## 4. Scales and palettes

User-supplied `Scale` entries in `PlotSpec::scales` override the compiler's defaults.

### Named color schemes

`Scale::scheme(aesthetic, name)` accepts any continuous colormap or qualitative palette from the bundled prismatica registry (300+ colormaps and 70 qualitative palettes):

```rust
use gog_rs::mapping::Aesthetic;
use gog_rs::scale::{Palette, Scale};

let fill_scale = Scale::scheme(Aesthetic::Fill, "viridis")?;
let color_scale = Scale::scheme(Aesthetic::Color, "Set1")?;

// Enumerate available registry names
let colormaps: Vec<&str> = Palette::available_schemes();
let palettes: Vec<&str> = Palette::available_palettes();
```

Both colormaps and qualitative palettes sample in either domain (continuous or discrete), so scheme choice is independent of the column's data type.

### Custom limits, breaks, labels, and manual palettes

Start from `Scale::default_for(aesthetic, dtype)` when customizing a scale directly:

```rust
use gog_rs::data::DType;
use gog_rs::mapping::{Aesthetic, Value};
use gog_rs::scale::{Palette, Scale, ScaleLimits};

let mut size_scale = Scale::default_for(Aesthetic::Size, DType::Continuous)?;
size_scale.palette = Palette::SizeRange { min: 1.0, max: 10.0 };
size_scale.breaks = Some(vec![Value::Num(50.0), Value::Num(200.0)]);
size_scale.labels = Some(vec![Value::Str("50".into()), Value::Str("200".into())]);
size_scale.limits = Some(ScaleLimits::Continuous(0.0, 340.0));

let mut color_scale = Scale::default_for(Aesthetic::Color, DType::Discrete)?;
color_scale.palette = Palette::ManualColors(vec![
    ("a".into(), [0.45, 0.20, 0.15, 1.0]),
    ("b".into(), [0.15, 0.45, 0.70, 1.0]),
]);
```

## 5. `PlotSpec` fields

| Field | Type | Default / Purpose |
|---|---|---|
| `data` | `Arc<Data>` | Default dataset shared by layers |
| `mapping` | `Mapping` | Plot-level aesthetic defaults |
| `layers` | `Vec<Layer>` | Layers in draw order |
| `scales` | `Vec<Scale>` | User scale overrides |
| `coord` | `Coord` | `Coord::Cartesian` (default), `Coord::Polar { theta, start, direction, r_min }`, `Coord::SemiLog { log_x, log_y, base }`; helpers `Coord::cartesian()`, `Coord::polar_y()`, `Coord::polar_x()` |
| `facet` | `Facet` | `Facet::None`, `Facet::Wrap { vars, ncol, nrow }`, `Facet::Grid { rows, cols }` |
| `labels` | `PlotLabels` | `title`, `x`, `y` (`Option<String>`) |
| `legend` | `LegendSpec` | Colorbar placement, scheme, and dimensions |
| `images` | `Vec<ImageSpec>` | Background raster annotations under all layers |
| `width`, `height` | `u32` | Canvas size in px at 96 dpi (default `800 × 600`) |
| `theme` | `ThemeSpec` | Typography, chrome geometry, and `ChromeColor` settings |

## 6. Rendering and multi-plot figures

### Single plot (`src/render.rs`)

```rust
use gog_rs::build::build;
use gog_rs::render::{render_pdf, render_png, render_svg};

let built = build(&spec)?;
let svg: String = render_svg(&built, false)?;   // physical = true adds pt print units
let png: Vec<u8> = render_png(&built, 150)?;    // dpi = 150
let pdf: Vec<u8> = render_pdf(&built)?;         // single-page vector PDF
```

### Multi-plot figures (`src/figure.rs`)

Use `FigureSpec` to arrange multiple `PlotSpec` instances in a grid (`rows`/`cols`, relative `widths`/`heights`, `title`, optional `theme`, and `gather_scales` for unified legends), then render with:

- `render_figure_svg(&fig_spec, width, height, physical)`
- `render_figure_png(&fig_spec, width, height, dpi)`
- `render_figure_pdf(&fig_spec, width, height)`

## 7. Error handling

`build` and all renderers return `GogResult<T>` (`Result<T, GogError>`, defined in `src/error.rs`):

- `GogError::Spec`, `GogError::Data`, `GogError::Scale`, `GogError::UnknownVariable`: invalid specifications, missing columns, or incompatible scale/stat settings.
- `GogError::Render`: drawing or encoding failures.
