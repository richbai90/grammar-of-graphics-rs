//! Tests for the plot build pipeline.

use super::*;
use crate::data::Column;
use crate::geom::GeomKind;

fn table_1_data() -> Data {
    // Paper Table 1: A,B,C,D with 4 observations.
    Data::from_columns(vec![
        ("A".into(), Column::float(vec![2.0, 1.0, 4.0, 9.0])),
        ("B".into(), Column::float(vec![3.0, 2.0, 5.0, 10.0])),
        ("C".into(), Column::float(vec![4.0, 1.0, 15.0, 80.0])),
        (
            "D".into(),
            Column::str(vec!["a".into(), "a".into(), "b".into(), "b".into()]),
        ),
    ])
    .unwrap()
}

fn scatter_spec(data: Data) -> PlotSpec {
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "A");
    mapping.set(Aesthetic::Y, "C");
    PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(GeomKind::Point))],
        ..PlotSpec::default()
    }
}

#[test]
fn build_shape_constants_are_validated() {
    // A typo'd glyph name is a spec error listing the valid names —
    // previously it silently drew circles.
    let mut spec = scatter_spec(table_1_data());
    spec.mapping.set(
        Aesthetic::Shape,
        AesSpec::Const(Value::Str("cirlce".into())),
    );
    let err = build(&spec).unwrap_err().to_string();
    assert!(err.contains("valid shapes are"), "{err}");
    assert!(err.contains("square"), "{err}");

    let mut spec = scatter_spec(table_1_data());
    spec.mapping.set(
        Aesthetic::Shape,
        AesSpec::Const(Value::Str("square".into())),
    );
    let built = build(&spec).unwrap();
    let md = built.layers[0].panels[0].as_ref().unwrap();
    assert!(md.shape.iter().all(|&s| s == MarkerShape::Square));
}

#[test]
fn build_linetype_constants_are_validated() {
    let mut spec = scatter_spec(table_1_data());
    spec.mapping.set(
        Aesthetic::Linetype,
        AesSpec::Const(Value::Str("dashed".into())),
    );
    let built = build(&spec).unwrap();
    let md = built.layers[0].panels[0].as_ref().unwrap();
    assert!(md.linetype.iter().all(|&lt| lt == LineType::Dashed));

    let mut spec = scatter_spec(table_1_data());
    spec.mapping.set(
        Aesthetic::Linetype,
        AesSpec::Const(Value::Str("solidd".into())),
    );
    let err = build(&spec).unwrap_err().to_string();
    assert!(err.contains("valid linetypes are"), "{err}");
}

#[test]
fn build_basic_scatter() {
    let spec = scatter_spec(table_1_data());
    let built = build(&spec).unwrap();
    assert_eq!(built.layers.len(), 1);
    assert_eq!(built.panels.len(), 1);
    let md = built.layers[0].panels[0].as_ref().unwrap();
    assert_eq!(md.len(), 4);
    // Paper Table 3 scales x ∈ [0, 200] for range [1, 9]; with
    // expansion (0.05, 0.05) the domain fraction f maps to
    // (f + 0.05) / 1.1. A values are [2, 1, 4, 9].
    // A=1 → f=0; A=9 → f=1; A=2 → f=0.125.
    assert!((md.x[1] - 0.05 / 1.1).abs() < 1e-12);
    assert!((md.x[3] - 1.05 / 1.1).abs() < 1e-12);
    assert!((md.x[0] - 0.175 / 1.1).abs() < 1e-12);
    // y range [1, 80]: C values [4, 1, 15, 80]; y=4 → f=(4-1)/79.
    let fy = (4.0 - 1.0) / 79.0;
    assert!((md.y[0] - (fy + 0.05) / 1.1).abs() < 1e-12);
    // y=1 is the minimum → domain fraction 0 → lower expansion edge.
    assert!((md.y[1] - 0.05 / 1.1).abs() < 1e-12);
}

#[test]
fn build_faceted_by_shape_variable() {
    // Paper Fig. 3: faceting by D.
    let mut spec = scatter_spec(table_1_data());
    spec.facet = Facet::Wrap {
        vars: vec!["D".into()],
        ncol: None,
        nrow: None,
    };
    let built = build(&spec).unwrap();
    assert_eq!(built.panels.len(), 2);
    let pa = built.layers[0].panels[0].as_ref().unwrap();
    let pb = built.layers[0].panels[1].as_ref().unwrap();
    assert_eq!(pa.len(), 2);
    assert_eq!(pb.len(), 2);
    // Global training: x scale spans [1, 9] across BOTH panels (paper
    // Table 6 vs Table 5). Facet a has x ∈ {2, 1}, facet b {4, 9}.
    assert!(pa.x[1] < 0.06); // x=1 near left
    assert!(pb.x[1] > 0.94); // x=9 near right
}

#[test]
fn build_color_mapping_and_legend() {
    let mut spec = scatter_spec(table_1_data());
    spec.mapping.set(Aesthetic::Color, "D");
    let built = build(&spec).unwrap();
    let md = built.layers[0].panels[0].as_ref().unwrap();
    assert_eq!(md.color.len(), 4);
    assert_ne!(md.color[0], md.color[2]); // a vs b differ
    let legend = built
        .legends
        .iter()
        .find(|l| {
            matches!(
                l,
                Legend::Discrete {
                    aesthetic: Aesthetic::Color,
                    ..
                }
            )
        })
        .expect("color legend");
    if let Legend::Discrete { entries, title, .. } = legend {
        assert_eq!(title, "D");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].label, "a");
    }
}

#[test]
fn build_constant_color() {
    let mut spec = scatter_spec(table_1_data());
    spec.mapping.set(Aesthetic::Color, Value::Str("red".into()));
    let built = build(&spec).unwrap();
    let md = built.layers[0].panels[0].as_ref().unwrap();
    assert!(md.color.iter().all(|c| *c == [0.804, 0.0, 0.0, 1.0]));
    // Constant mappings create no legend.
    assert!(built.legends.is_empty());
}

#[test]
fn unknown_variable_errors() {
    let mut spec = scatter_spec(table_1_data());
    spec.mapping.set(Aesthetic::Y, "NOPE");
    let err = build(&spec).unwrap_err();
    assert!(matches!(err, GogError::UnknownVariable(_)));
}

#[test]
fn missing_x_errors() {
    let data = table_1_data();
    let spec = PlotSpec {
        data: Arc::new(data),
        mapping: Mapping::new(),
        layers: vec![Layer::new(Geom::new(GeomKind::Point))],
        ..PlotSpec::default()
    };
    assert!(build(&spec).is_err());
}

#[test]
fn no_layers_errors() {
    let spec = PlotSpec {
        data: Arc::new(table_1_data()),
        ..PlotSpec::default()
    };
    assert!(build(&spec).is_err());
}

#[test]
fn after_stat_validation() {
    let mut spec = scatter_spec(table_1_data());
    spec.layers[0].mapping.set(Aesthetic::Y, "..bogus..");
    let err = build(&spec).unwrap_err();
    assert!(matches!(err, GogError::Spec(_)));
}

#[test]
fn log_scale_transforms_before_stat() {
    // Scale transform happens before stats: with identity stat the
    // mapped positions must reflect the log10 transform.
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![1.0, 10.0, 100.0])),
        ("y".into(), Column::float(vec![1.0, 2.0, 3.0])),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");
    let mut spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(GeomKind::Point))],
        ..PlotSpec::default()
    };
    spec.scales.push(Scale::log10(Aesthetic::X));
    let built = build(&spec).unwrap();
    let md = built.layers[0].panels[0].as_ref().unwrap();
    // log10 domain [0, 2]: x=10 → 0.5 domain fraction → (0.5+0.05)/1.1.
    assert!((md.x[1] - 0.55 / 1.1).abs() < 1e-12);
}

#[test]
fn bar_identity_on_discrete_x_makes_rects() {
    let data = Data::from_columns(vec![
        ("cat".into(), Column::str(vec!["a".into(), "b".into()])),
        ("v".into(), Column::float(vec![3.0, 5.0])),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "cat");
    mapping.set(Aesthetic::Y, "v");
    let spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(GeomKind::Bar)).with_stat(StatKind::Identity)],
        ..PlotSpec::default()
    };
    let built = build(&spec).unwrap();
    let md = built.layers[0].panels[0].as_ref().unwrap();
    assert_eq!(md.rects.len(), 2);
    // Bar a: slot 0 of 2 (slots = 2.2*2 = 4.4), width 1.0 → full slot.
    assert!((md.rects[0].x0 - 1.2 / 4.4).abs() < 1e-12);
    assert!((md.rects[0].x1 - 2.2 / 4.4).abs() < 1e-12);
    // Bar baseline is 0: y0 at map(0) with expansion.
    let y_expected = 0.05 / 1.1; // range [0, 5]: map(0) = 0.05/1.1
    assert!((md.rects[0].y0 - y_expected).abs() < 1e-12);
    // Bar heights differ.
    assert!(md.rects[1].y1 > md.rects[0].y1);
}

#[test]
fn parse_color_names_and_hex() {
    assert_eq!(parse_color("#FF0000").unwrap(), [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(parse_color("#0F0").unwrap()[1], 1.0);
    assert_eq!(parse_color("grey50").unwrap(), [0.5, 0.5, 0.5, 1.0]);
    assert_eq!(parse_color("white").unwrap(), [1.0, 1.0, 1.0, 1.0]);
    assert!(parse_color("nope").is_err());
    assert_eq!(
        parse_color("grey50").unwrap(),
        color_from_value(&Value::Str("grey50".into())).unwrap()
    );
}

#[test]
fn axis_labels_fall_back_to_variable_names() {
    let spec = scatter_spec(table_1_data());
    let built = build(&spec).unwrap();
    assert_eq!(built.labels.x.as_deref(), Some("A"));
    assert_eq!(built.labels.y.as_deref(), Some("C"));
}

#[test]
fn layer_data_override() {
    // Minard-style: second layer with its own data.
    let troops = table_1_data();
    let cities = Data::from_columns(vec![
        ("A".into(), Column::float(vec![5.0, 7.0])),
        ("C".into(), Column::float(vec![40.0, 60.0])),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "A");
    mapping.set(Aesthetic::Y, "C");
    let mut plot_mapping = mapping.clone();
    plot_mapping.set(Aesthetic::Label, "B");
    let mut city_layer = Layer::new(Geom::new(GeomKind::Text));
    city_layer.data = Some(Arc::new(cities));
    city_layer
        .mapping
        .set(Aesthetic::Label, Value::Str("Kowno".into()));
    let spec = PlotSpec {
        data: Arc::new(troops),
        mapping: plot_mapping,
        layers: vec![Layer::new(Geom::new(GeomKind::Point)), city_layer],
        ..PlotSpec::default()
    };
    let built = build(&spec).unwrap();
    let cities_md = built.layers[1].panels[0].as_ref().unwrap();
    assert_eq!(cities_md.len(), 2);
    assert_eq!(cities_md.label, vec!["Kowno", "Kowno"]);
    // Plot default mapping (Label→"B") does not leak into the override:
    // the layer label constant wins.
    let troops_md = built.layers[0].panels[0].as_ref().unwrap();
    assert_eq!(troops_md.label.len(), 4);
}

fn matrix_data() -> Data {
    // A 2x2 categorical grid (tile/raster over discrete axes).
    Data::from_columns(vec![
        (
            "gx".into(),
            Column::str(vec!["a".into(), "a".into(), "b".into(), "b".into()]),
        ),
        (
            "gy".into(),
            Column::str(vec!["u".into(), "v".into(), "u".into(), "v".into()]),
        ),
        ("v".into(), Column::float(vec![1.0, 2.0, 3.0, 4.0])),
    ])
    .unwrap()
}

fn tile_spec(kind: GeomKind, data: Data) -> PlotSpec {
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "gx");
    mapping.set(Aesthetic::Y, "gy");
    mapping.set(Aesthetic::Fill, "v");
    PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(kind))],
        ..PlotSpec::default()
    }
}

#[test]
fn tile_rects_use_discrete_slots() {
    // Discrete x and y: cells are slot_width * frac squares centered
    // on the slot centers (Tile defaults to width 0.9).
    let built = build(&tile_spec(GeomKind::Tile, matrix_data())).unwrap();
    let md = built.layers[0].panels[0].as_ref().unwrap();
    assert_eq!(md.rects.len(), 4);
    let slot = 1.0 / (2.0 * 2.2); // 2 levels, discrete expansion 0.6 per side
    for r in &md.rects {
        assert!((r.x1 - r.x0 - 0.9 * slot).abs() < 1e-12);
        assert!((r.y1 - r.y0 - 0.9 * slot).abs() < 1e-12);
    }
    // Raster fills the slot completely.
    let built = build(&tile_spec(GeomKind::Raster, matrix_data())).unwrap();
    let md = built.layers[0].panels[0].as_ref().unwrap();
    for r in &md.rects {
        assert!((r.x1 - r.x0 - slot).abs() < 1e-12);
    }
}

#[test]
fn tile_rects_from_bin2d_stat_extents() {
    // stat_bin2d emits xmin/xmax/ymin/ymax: the rects come straight
    // from those columns (no slot or grid inference).
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![0.5, 1.5, 0.5, 1.5])),
        ("y".into(), Column::float(vec![0.5, 0.5, 1.5, 1.5])),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");
    let mut layer = Layer::new(Geom::new(GeomKind::Raster)).with_stat(crate::stat::StatKind::Bin2d);
    layer.stat_params.bins = 2;
    let spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![layer],
        ..PlotSpec::default()
    };
    let built = build(&spec).unwrap();
    let md = built.layers[0].panels[0].as_ref().unwrap();
    assert_eq!(md.rects.len(), 4);
    // One point per cell; every cell is half the normalized domain.
    for r in &md.rects {
        assert!((r.x1 - r.x0 - 0.5).abs() < 1e-6);
        assert!((r.y1 - r.y0 - 0.5).abs() < 1e-6);
    }
}

#[test]
fn image_paths_extracted_from_column_and_constant() {
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![1.0, 2.0])),
        ("y".into(), Column::float(vec![1.0, 2.0])),
        (
            "img".into(),
            Column::str(vec!["a.png".into(), "b.png".into()]),
        ),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");
    mapping.set(Aesthetic::Image, "img");
    let spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(GeomKind::Image))],
        ..PlotSpec::default()
    };
    let built = build(&spec).unwrap();
    let md = built.layers[0].panels[0].as_ref().unwrap();
    assert_eq!(md.image, vec!["a.png".to_string(), "b.png".to_string()]);

    // A constant image_path pads the source column.
    let data2 = Data::from_columns(vec![
        ("x".into(), Column::float(vec![1.0, 2.0])),
        ("y".into(), Column::float(vec![1.0, 2.0])),
    ])
    .unwrap();
    let mut mapping2 = Mapping::new();
    mapping2.set(Aesthetic::X, "x");
    mapping2.set(Aesthetic::Y, "y");
    mapping2.set(Aesthetic::Image, Value::Str("const.png".into()));
    let spec2 = PlotSpec {
        data: Arc::new(data2),
        mapping: mapping2,
        layers: vec![Layer::new(Geom::new(GeomKind::Image))],
        ..PlotSpec::default()
    };
    let built2 = build(&spec2).unwrap();
    let md2 = built2.layers[0].panels[0].as_ref().unwrap();
    assert_eq!(md2.image, vec!["const.png".to_string(); 2]);
}

#[test]
fn annotation_only_plot_builds() {
    // A plot with image annotations but zero layers (the true-color
    // geom_raster path) builds and normalizes its annotation.
    let spec = PlotSpec {
        images: vec![ImageSpec {
            data: Arc::from(vec![0u8; 4]),
            xmin: -0.5,
            xmax: 2.5,
            ymin: -0.5,
            ymax: 1.5,
        }],
        ..PlotSpec::default()
    };
    let built = build(&spec).unwrap();
    assert_eq!(built.images.len(), 1);
}

#[test]
fn matrix_cells_fill_slots() {
    // Matrix cells are contiguous (full slot) like raster cells.
    let built = build(&tile_spec(GeomKind::Matrix, matrix_data())).unwrap();
    let md = built.layers[0].panels[0].as_ref().unwrap();
    assert_eq!(md.rects.len(), 4);
    let slot = 1.0 / (2.0 * 2.2); // 2 levels, discrete expansion 0.6 per side
    for r in &md.rects {
        assert!((r.x1 - r.x0 - slot).abs() < 1e-12);
        assert!((r.y1 - r.y0 - slot).abs() < 1e-12);
    }
}

fn matrix_percent_spec(mapping: Mapping) -> PlotSpec {
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![0.0, 1.0])),
        ("y".into(), Column::float(vec![0.0, 0.0])),
        ("conf".into(), Column::float(vec![0.075, 0.85])),
    ])
    .unwrap();
    PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(GeomKind::Matrix))],
        ..PlotSpec::default()
    }
}

#[test]
fn percent_after_stat_labels_fill_value() {
    // after_stat("percent") renders the fill value × 100, with float
    // noise rounded away (0.075 → "7.5%", not "7.500000000000001%").
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");
    mapping.set(Aesthetic::Fill, "conf");
    mapping.set(Aesthetic::Label, AesSpec::AfterStat("percent".into()));
    let built = build(&matrix_percent_spec(mapping)).unwrap();
    let md = built.layers[0].panels[0].as_ref().unwrap();
    assert_eq!(md.label, vec!["7.5%", "85%"]);
}

#[test]
fn percent_after_stat_dot_syntax_and_zero_negative() {
    // ..percent.. is the ..name.. spelling of the same after-stat;
    // 0 and negatives normalize (no "-0%", sign kept for negatives).
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![0.0, 1.0, 2.0])),
        ("y".into(), Column::float(vec![0.0, 0.0, 0.0])),
        ("conf".into(), Column::float(vec![0.0, -0.25, 1.0 / 3.0])),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");
    mapping.set(Aesthetic::Fill, "conf");
    mapping.set(Aesthetic::Label, AesSpec::parse("..percent.."));
    let spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(GeomKind::Matrix))],
        ..PlotSpec::default()
    };
    let built = build(&spec).unwrap();
    let md = built.layers[0].panels[0].as_ref().unwrap();
    assert_eq!(md.label, vec!["0%", "-25%", "33.3%"]);
}

#[test]
fn percent_after_stat_non_finite_renders_nothing() {
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![0.0, 1.0])),
        ("y".into(), Column::float(vec![0.0, 0.0])),
        ("conf".into(), Column::float(vec![f64::NAN, 0.5])),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");
    mapping.set(Aesthetic::Fill, "conf");
    mapping.set(Aesthetic::Label, AesSpec::AfterStat("percent".into()));
    let spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(GeomKind::Matrix))],
        ..PlotSpec::default()
    };
    let built = build(&spec).unwrap();
    let md = built.layers[0].panels[0].as_ref().unwrap();
    assert_eq!(md.label, vec!["", "50%"]);
}

#[test]
fn matrix_numeric_labels_format_values() {
    // aes(label="v") on a numeric column: matrix cells annotate the
    // formatted value; tile cells keep string labels (empty here).
    let built = {
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "gx");
        mapping.set(Aesthetic::Y, "gy");
        mapping.set(Aesthetic::Fill, "v");
        mapping.set(Aesthetic::Label, "v");
        let spec = PlotSpec {
            data: Arc::new(matrix_data()),
            mapping,
            layers: vec![Layer::new(Geom::new(GeomKind::Matrix))],
            ..PlotSpec::default()
        };
        build(&spec).unwrap()
    };
    let md = built.layers[0].panels[0].as_ref().unwrap();
    assert_eq!(md.label, vec!["1", "2", "3", "4"]);

    // The tile geom keeps the historical behavior: numeric label
    // columns render nothing.
    let built = {
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "gx");
        mapping.set(Aesthetic::Y, "gy");
        mapping.set(Aesthetic::Label, "v");
        let spec = PlotSpec {
            data: Arc::new(matrix_data()),
            mapping,
            layers: vec![Layer::new(Geom::new(GeomKind::Tile))],
            ..PlotSpec::default()
        };
        build(&spec).unwrap()
    };
    let md = built.layers[0].panels[0].as_ref().unwrap();
    assert_eq!(md.label, vec!["", "", "", ""]);
}

#[test]
fn built_image_annotation_normalized() {
    // An annotation spanning the full [0,10]x[0,10] domain maps to
    // the full [0,1] normalized panel rectangle (expansion applied).
    let data = table_1_data();
    let mut spec = scatter_spec(data);
    spec.images.push(ImageSpec {
        data: Arc::from(vec![0u8; 4]),
        xmin: 1.0,
        xmax: 9.0,
        ymin: 1.0,
        ymax: 80.0,
    });
    let built = build(&spec).unwrap();
    assert_eq!(built.images.len(), 1);
    let im = &built.images[0];
    assert!((im.x0 - 0.05 / 1.1).abs() < 1e-9);
    assert!((im.x1 - 1.05 / 1.1).abs() < 1e-9);
    assert!((im.y0 - 0.05 / 1.1).abs() < 1e-9);
    assert!((im.y1 - 1.05 / 1.1).abs() < 1e-9);
}
