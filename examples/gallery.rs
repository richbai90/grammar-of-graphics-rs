//! Gallery: the paper's running examples rendered with gog-rs.
//!
//! Usage: cargo run --release --example gallery [output-dir]
//! Writes SVG files: fig03_facets.svg, fig10_histograms.svg,
//! fig13_smooth.svg, fig12_minard.svg, plus image/heatmap tour files.
use std::path::PathBuf;
use std::sync::Arc;

use gog_rs::build::{PlotLabels, PlotSpec, build};
use gog_rs::data::{Column, Data};
use gog_rs::facet::Facet;
use gog_rs::geom::{Geom, GeomKind};
use gog_rs::layer::Layer;
use gog_rs::mapping::{AesSpec, Aesthetic, Mapping, Value};
use gog_rs::render::render_svg;
use gog_rs::scale::{Palette, Scale, ScaleLimits};

fn render_to(dir: &PathBuf, name: &str, spec: &PlotSpec) {
    let built = build(spec).expect("build");
    let svg = render_svg(&built, false).expect("render");
    let path = dir.join(name);
    std::fs::write(&path, svg).expect("write");
    println!("wrote {}", path.display());
}

/// Paper Fig. 3: scatter of Table 1 data colored and faceted by D —
/// demonstrates data → aesthetic mapping, discrete scales, and faceting.
fn fig03(dir: &PathBuf) {
    let data = Data::from_columns(vec![
        ("A".into(), Column::float(vec![2.0, 1.0, 4.0, 9.0])),
        ("B".into(), Column::float(vec![3.0, 2.0, 5.0, 10.0])),
        ("C".into(), Column::float(vec![4.0, 1.0, 15.0, 80.0])),
        (
            "D".into(),
            Column::str(vec!["a".into(), "a".into(), "b".into(), "b".into()]),
        ),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "A");
    mapping.set(Aesthetic::Y, "C");
    mapping.set(Aesthetic::Color, "D");
    let spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(GeomKind::Point))],
        facet: Facet::Wrap {
            vars: vec!["D".into()],
            ncol: Some(2),
            nrow: None,
        },
        labels: PlotLabels {
            title: Some("Fig. 3 — facets + color".into()),
            ..Default::default()
        },
        ..PlotSpec::default()
    };
    render_to(dir, "fig03_facets.svg", &spec);
}

/// Paper Fig. 10: histograms of the same variable across panels — shared
/// x range (left) demonstrates scale training across facets.
fn fig10(dir: &PathBuf) {
    // Two groups with disjoint ranges; both panels share one x scale.
    let n = 400;
    let mut x = Vec::with_capacity(n);
    let mut g = Vec::with_capacity(n);
    let mut s: u64 = 99;
    for i in 0..n {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
        let u = ((s >> 33) as f64) / ((1u64 << 31) as f64);
        let center = if i % 2 == 0 { 0.0 } else { 10.0 };
        x.push(center + (u - 0.5) * 6.0);
        g.push(if i % 2 == 0 { "left" } else { "right" }.to_string());
    }
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(x)),
        ("g".into(), Column::str(g)),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    let mut layer = Layer::new(Geom::new(GeomKind::Histogram));
    layer.stat_params.bins = 15;
    let spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![layer],
        facet: Facet::Wrap {
            vars: vec!["g".into()],
            ncol: Some(2),
            nrow: None,
        },
        labels: PlotLabels {
            title: Some("Fig. 10 — facetted histograms, shared x range".into()),
            ..Default::default()
        },
        ..PlotSpec::default()
    };
    render_to(dir, "fig10_histograms.svg", &spec);
}

/// Paper Fig. 13: a smoother of y on x with the standard-error band.
fn fig13(dir: &PathBuf) {
    let n = 80;
    let mut xs = Vec::with_capacity(n);
    let mut ys = Vec::with_capacity(n);
    let mut s: u64 = 55;
    for _ in 0..n {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
        let u1 = ((s >> 33) as f64) / ((1u64 << 31) as f64);
        let u2 = ((s >> 11) as f64) / ((1u64 << 53) as f64);
        let x = u1 * 10.0;
        xs.push(x);
        ys.push(1.0 + 0.8 * x + (u2 - 0.5) * 4.0);
    }
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(xs)),
        ("y".into(), Column::float(ys)),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");
    let spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![
            Layer::new(Geom::new(GeomKind::Point)),
            Layer::new(Geom::new(GeomKind::Line)).with_stat(gog_rs::stat::StatKind::Smooth),
        ],
        labels: PlotLabels {
            title: Some("Fig. 13 — smoother with se band".into()),
            ..Default::default()
        },
        ..PlotSpec::default()
    };
    render_to(dir, "fig13_smooth.svg", &spec);
}

/// Paper §5/Fig. 12: the Minard march — a path layer sized and colored by
/// troop survivors plus a text layer with its own data override.
fn fig12_minard(dir: &PathBuf) {
    // Illustrative reconstruction of the retreat path (long, lat, survivors
    // in thousands, direction, path group).
    let troops = Data::from_columns(vec![
        (
            "long".into(),
            Column::float(vec![
                24.0, 24.5, 25.0, 26.0, 27.0, 28.0, 29.0, 30.0, 31.0, 33.0, 34.0, 35.0, 37.0,
            ]),
        ),
        (
            "lat".into(),
            Column::float(vec![
                55.3, 54.9, 54.4, 54.3, 54.8, 54.9, 55.0, 55.2, 54.7, 54.6, 55.1, 55.2, 55.6,
            ]),
        ),
        (
            "survivors".into(),
            Column::float(vec![
                340.0, 300.0, 280.0, 210.0, 175.0, 145.0, 140.0, 127.0, 100.0, 90.0, 55.0, 37.0,
                24.0,
            ]),
        ),
        ("direction".into(), Column::str(vec!["retreat".into(); 13])),
        ("group".into(), Column::float(vec![1.0; 13])),
    ])
    .unwrap();
    let cities = Data::from_columns(vec![
        (
            "long".into(),
            Column::float(vec![24.03, 27.5, 30.3, 33.5, 37.3]),
        ),
        (
            "lat".into(),
            Column::float(vec![55.37, 54.85, 55.33, 55.42, 55.75]),
        ),
        (
            "city".into(),
            Column::str(vec![
                "Kowno".into(),
                "Witebsk".into(),
                "Smolensk".into(),
                "Wixma".into(),
                "Moscow".into(),
            ]),
        ),
    ])
    .unwrap();

    // Plot-level defaults; the troops path layer sizes/colorizes by group.
    let mut plot_mapping = Mapping::new();
    plot_mapping.set(Aesthetic::X, "long");
    plot_mapping.set(Aesthetic::Y, "lat");

    let mut troops_layer = Layer::new(Geom::new(GeomKind::Path));
    troops_layer.mapping.set(Aesthetic::Size, "survivors");
    troops_layer.mapping.set(Aesthetic::Color, "direction");
    troops_layer.mapping.set(Aesthetic::Group, "group");

    let mut cities_layer = Layer::new(Geom::new(GeomKind::Text));
    cities_layer.data = Some(Arc::new(cities));
    cities_layer.mapping.set(Aesthetic::Label, "city");
    cities_layer.mapping.set(Aesthetic::Size, Value::Num(4.0));

    let mut size_scale =
        Scale::default_for(Aesthetic::Size, gog_rs::data::DType::Continuous).expect("size default");
    size_scale.palette = Palette::SizeRange {
        min: 1.0,
        max: 10.0,
    };
    size_scale.breaks = Some(vec![
        Value::Num(50_000.0),
        Value::Num(200_000.0),
        Value::Num(340_000.0),
    ]);
    size_scale.labels = Some(vec![
        Value::Str("50k".into()),
        Value::Str("200k".into()),
        Value::Str("340k".into()),
    ]);
    size_scale.limits = Some(ScaleLimits::Continuous(24_000.0, 340_000.0));

    let mut color_scale =
        Scale::default_for(Aesthetic::Color, gog_rs::data::DType::Discrete).expect("color default");
    color_scale.palette = Palette::ManualColors(vec![("retreat".into(), [0.45, 0.2, 0.15, 1.0])]);
    color_scale.title = Some("Direction".into());

    let spec = PlotSpec {
        data: Arc::new(troops),
        mapping: plot_mapping,
        layers: vec![troops_layer, cities_layer],
        scales: vec![size_scale, color_scale],
        labels: PlotLabels {
            title: Some("Fig. 12 — Minard's march (illustrative)".into()),
            x: Some("Longitude".into()),
            y: Some("Latitude".into()),
        },
        width: 900,
        height: 500,
        ..PlotSpec::default()
    };
    render_to(dir, "fig12_minard.svg", &spec);
}

/// Images and heatmaps: a stat_bin2d heatmap (counts on the fill scale).
fn heatmap_bin2d(dir: &PathBuf) {
    let n = 3000;
    let mut xs = Vec::with_capacity(n);
    let mut ys = Vec::with_capacity(n);
    let mut s: u64 = 7;
    let next = |s: &mut u64| {
        *s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((*s >> 33) as f64) / ((1u64 << 31) as f64) * 2.0 - 1.0
    };
    for _ in 0..n {
        let x = next(&mut s);
        xs.push(x);
        ys.push(0.6 * x + next(&mut s));
    }
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(xs)),
        ("y".into(), Column::float(ys)),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");
    mapping.set(Aesthetic::Fill, AesSpec::AfterStat("count".into()));
    let mut layer =
        Layer::new(Geom::new(GeomKind::Raster)).with_stat(gog_rs::stat::StatKind::Bin2d);
    layer.stat_params.bins = 16;
    let spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![layer],
        labels: PlotLabels {
            title: Some("stat_bin2d heatmap".into()),
            ..Default::default()
        },
        ..PlotSpec::default()
    };
    render_to(dir, "tour_heatmap_bin2d.svg", &spec);
}

/// A matrix raster: discrete grid with a continuous fill scale.
fn raster_matrix(dir: &PathBuf) {
    let letters = ["a", "b", "c", "d", "e"];
    let mut cols = Vec::new();
    let mut rows = Vec::new();
    let mut vs = Vec::new();
    let mut s: u64 = 11;
    let next = |s: &mut u64| {
        *s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((*s >> 33) as f64) / ((1u64 << 31) as f64)
    };
    for (i, cx) in letters.iter().enumerate() {
        for (j, cy) in letters.iter().enumerate() {
            cols.push((*cx).to_string());
            rows.push((*cy).to_string());
            vs.push(next(&mut s) * (i + 1) as f64 * (j + 1) as f64);
        }
    }
    let data = Data::from_columns(vec![
        ("col".into(), Column::str(cols)),
        ("row".into(), Column::str(rows)),
        ("v".into(), Column::float(vs)),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "col");
    mapping.set(Aesthetic::Y, "row");
    mapping.set(Aesthetic::Fill, "v");
    let spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(GeomKind::Raster))],
        labels: PlotLabels {
            title: Some("geom_raster matrix".into()),
            ..Default::default()
        },
        ..PlotSpec::default()
    };
    render_to(dir, "tour_raster_matrix.svg", &spec);
}

fn main() {
    let dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("gallery"));
    std::fs::create_dir_all(&dir).expect("mkdir");
    fig03(&dir);
    fig10(&dir);
    fig13(&dir);
    fig12_minard(&dir);
    heatmap_bin2d(&dir);
    raster_matrix(&dir);
}
