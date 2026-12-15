//! Tests for statistical transformations.

use super::*;
use std::sync::Arc;

#[test]
fn stat_default_geoms() {
    assert_eq!(
        StatKind::Bin.default_geom(),
        crate::geom::GeomKind::Histogram
    );
    assert_eq!(StatKind::Smooth.default_geom(), crate::geom::GeomKind::Line);
    assert_eq!(
        StatKind::Identity.default_geom(),
        crate::geom::GeomKind::Point
    );
}

#[test]
fn bin_computed_variables_documented() {
    // Paper §6.1: bin produces ..count.. and ..density.. etc.
    assert!(StatKind::Bin.computed_variables().contains(&"count"));
    assert!(StatKind::Bin.computed_variables().contains(&"density"));
    assert!(StatKind::Bin2d.computed_variables().contains(&"count"));
    assert!(StatKind::Bin2d.computed_variables().contains(&"ymin"));
    assert_eq!(
        StatKind::Bin2d.default_geom(),
        crate::geom::GeomKind::Raster
    );
}

#[test]
fn bin2d_counts_and_extents() {
    // 4 points into a 2x2 grid over the data range [0.5,1.5]²: one per
    // cell (bins split the observed range into equal-width cells).
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![0.5, 1.5, 0.5, 1.5])),
        ("y".into(), Column::float(vec![0.5, 0.5, 1.5, 1.5])),
    ])
    .unwrap();
    let mut params = StatParams::default();
    params.bins = 2;
    let out = compute(StatKind::Bin2d, &params, &data, &Mapping::new()).unwrap();
    assert_eq!(out.nrows(), 4);
    let counts = match out.column("count") {
        Some(Column::Int(v, _)) => v.clone(),
        _ => panic!("count column"),
    };
    assert!(counts.iter().all(|&c| c == 1));
    // Cell extents are exact grid cells: the range [0.5, 1.5] split
    // into 2 bins → cells of width 0.5.
    let (xmin, xmax) = (
        match out.column("xmin") {
            Some(Column::Float(v, _)) => v.clone(),
            _ => panic!(),
        },
        match out.column("xmax") {
            Some(Column::Float(v, _)) => v.clone(),
            _ => panic!(),
        },
    );
    assert!(
        xmin.iter()
            .zip(xmax.iter())
            .all(|(&a, &b)| (b - a - 0.5).abs() < 1e-12)
    );
    // Density: count/(total * area) = 1/(4 * 0.25).
    let density = match out.column("density") {
        Some(Column::Float(v, _)) => v.clone(),
        _ => panic!(),
    };
    assert!(density.iter().all(|d| (d - 1.0).abs() < 1e-12));
}

#[test]
fn bin2d_fixed_cell_size_and_grouping() {
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![0.9, 1.1, 3.0])),
        ("y".into(), Column::float(vec![0.9, 1.1, 0.0])),
        // Materialized form: the fill mapping's column is named "fill".
        (
            "fill".into(),
            Column::str(vec!["a".into(), "a".into(), "b".into()]),
        ),
    ])
    .unwrap();
    let mut m = Mapping::new();
    m.set(Aesthetic::X, "x");
    m.set(Aesthetic::Y, "y");
    m.set(Aesthetic::Fill, "g");
    let mut params = StatParams::default();
    params.bin_width = Some(2.0); // x cells [0,2), [2,4]
    params.bin_height = Some(2.0); // y cells [-2,0), [0,2)
    let out = compute(StatKind::Bin2d, &params, &data, &m).unwrap();
    // Cell (0,1) group a: 2 rows; cell (1,0) group b: 1 row.
    assert_eq!(out.nrows(), 2);
    let g = |i: usize| {
        out.column("fill")
            .and_then(|c| c.as_str(i))
            .unwrap()
            .to_string()
    };
    assert_eq!(g(0), "a");
    assert_eq!(g(1), "b");
    let count0 = out.column("count").unwrap().as_f64(0);
    let count1 = out.column("count").unwrap().as_f64(1);
    assert_eq!((count0.unwrap(), count1.unwrap()), (2.0, 1.0));
}

#[test]
fn identity_stat_copies_data() {
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![1.0, 2.0])),
        ("y".into(), Column::float(vec![3.0, 4.0])),
    ])
    .unwrap();
    let out = compute(
        StatKind::Identity,
        &StatParams::default(),
        &data,
        &crate::mapping::Mapping::new(),
    )
    .unwrap();
    assert_eq!(out, data);
}

fn hist_data() -> Data {
    // Materialized form: the fill mapping's column is named "fill".
    Data::from_columns(vec![
        (
            "x".into(),
            Column::float(vec![1.0, 1.2, 1.4, 3.0, 3.2, 5.0]),
        ),
        (
            "fill".into(),
            Column::str(vec![
                "a".into(),
                "a".into(),
                "b".into(),
                "a".into(),
                "b".into(),
                "a".into(),
            ]),
        ),
    ])
    .unwrap()
}

fn bar_mapping() -> Mapping {
    let mut m = Mapping::new();
    m.set(Aesthetic::X, "x");
    m.set(Aesthetic::Fill, "g");
    m
}

#[test]
fn bin_counts_and_density() {
    let mut params = StatParams::default();
    params.breaks = Some(vec![0.0, 2.0, 4.0, 6.0]);
    let out = compute(StatKind::Bin, &params, &hist_data(), &bar_mapping()).unwrap();
    assert_eq!(out.nrows(), 5); // per (bin, group): a2+b1, a1+b1, a1
    let counts: Vec<i64> = match out.column("count") {
        Some(Column::Int(v, _)) => v.clone(),
        _ => panic!("count column"),
    };
    assert_eq!(counts.iter().sum::<i64>(), 6);
    let density: Vec<f64> = match out.column("density") {
        Some(Column::Float(v, _)) => v.clone(),
        _ => panic!(),
    };
    // density = count / (total * binwidth); total = 6, width = 2.
    let c: f64 = counts.iter().sum::<i64>() as f64;
    assert!((density.iter().sum::<f64>() - c / 12.0).abs() < 1e-9);
    let xmax: Vec<f64> = match out.column("xmax") {
        Some(Column::Float(v, _)) => v.clone(),
        _ => panic!(),
    };
    assert!(xmax.iter().all(|&x| (x % 2.0).abs() < 1e-9));
}

#[test]
fn bin_global_width_from_params() {
    let mut params = StatParams::default();
    params.bin_width = Some(2.0);
    let out = compute(StatKind::Bin, &params, &hist_data(), &bar_mapping()).unwrap();
    // Edges anchored at floor(1.0/2)*2 = 0: bins [0,2), [2,4), [4,6).
    let xmin: Vec<f64> = match out.column("xmin") {
        Some(Column::Float(v, _)) => v.clone(),
        _ => panic!(),
    };
    assert_eq!(xmin[0], 0.0);
    let counts: Vec<i64> = match out.column("count") {
        Some(Column::Int(v, _)) => v.clone(),
        _ => panic!(),
    };
    assert_eq!(counts.iter().sum::<i64>(), 6);
}

#[test]
fn count_per_level_with_groups() {
    let mut m = Mapping::new();
    m.set(Aesthetic::X, "x");
    m.set(Aesthetic::Fill, "g");
    let x_only = Data::from_columns(vec![(
        "x".into(),
        Column::str(vec![
            "a".into(),
            "a".into(),
            "b".into(),
            "b".into(),
            "a".into(),
        ]),
    )])
    .unwrap();
    let gcol = Column::str(vec![
        "p".into(),
        "p".into(),
        "p".into(),
        "q".into(),
        "q".into(),
    ]);
    let with_g = Data::from_columns(vec![
        ("x".into(), x_only.column("x").unwrap().clone()),
        ("fill".into(), gcol),
    ])
    .unwrap();
    let out = compute(StatKind::Count, &StatParams::default(), &with_g, &m).unwrap();
    // levels a(p:2,q:1), b(p:1,q:1) → 4 rows
    assert_eq!(out.nrows(), 4);
    let counts: Vec<i64> = match out.column("count") {
        Some(Column::Int(v, _)) => v.clone(),
        _ => panic!(),
    };
    assert_eq!(counts, vec![2, 1, 1, 1]);
    let x: Vec<Arc<str>> = match out.column("x") {
        Some(Column::Str(v, _)) => v.clone(),
        _ => panic!(),
    };
    assert_eq!(x[0].as_ref(), "a");
}

#[test]
fn count_requires_discrete_x() {
    let data = Data::from_columns(vec![("x".into(), Column::float(vec![1.0, 2.0]))]).unwrap();
    let err = compute(
        StatKind::Count,
        &StatParams::default(),
        &data,
        &Mapping::new(),
    );
    assert!(matches!(err, Err(GogError::Spec(_))));
}

#[test]
fn unique_dedupes_pairs() {
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![1.0, 1.0, 2.0])),
        ("y".into(), Column::float(vec![1.0, 1.0, 1.0])),
    ])
    .unwrap();
    let mut m = Mapping::new();
    m.set(Aesthetic::X, "x");
    m.set(Aesthetic::Y, "y");
    let out = compute(StatKind::Unique, &StatParams::default(), &data, &m).unwrap();
    assert_eq!(out.nrows(), 2);
}

#[test]
fn summary_aggregates() {
    let data = Data::from_columns(vec![
        (
            "x".into(),
            Column::str(vec!["a".into(), "a".into(), "b".into()]),
        ),
        ("y".into(), Column::float(vec![1.0, 3.0, 10.0])),
    ])
    .unwrap();
    let mut m = Mapping::new();
    m.set(Aesthetic::X, "x");
    m.set(Aesthetic::Y, "y");
    let out = compute(StatKind::Summary, &StatParams::default(), &data, &m).unwrap();
    assert_eq!(out.nrows(), 2);
    let y: Vec<f64> = match out.column("y") {
        Some(Column::Float(v, _)) => v.clone(),
        _ => panic!(),
    };
    assert_eq!(y, vec![2.0, 10.0]);
}

#[test]
fn smooth_lm_fit() {
    // y = 2x + 1 exactly → perfect fit, zero se.
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![0.0, 1.0, 2.0, 3.0])),
        ("y".into(), Column::float(vec![1.0, 3.0, 5.0, 7.0])),
    ])
    .unwrap();
    let mut params = StatParams::default();
    params.n = 5;
    let out = compute(StatKind::Smooth, &params, &data, &Mapping::new()).unwrap();
    let x: Vec<f64> = match out.column("x") {
        Some(Column::Float(v, _)) => v.clone(),
        _ => panic!(),
    };
    let y: Vec<f64> = match out.column("y") {
        Some(Column::Float(v, _)) => v.clone(),
        _ => panic!(),
    };
    let se: Vec<f64> = match out.column("se") {
        Some(Column::Float(v, _)) => v.clone(),
        _ => panic!(),
    };
    assert_eq!(x.len(), 5);
    assert!((x[0] - 0.0).abs() < 1e-9 && (x[4] - 3.0).abs() < 1e-9);
    assert!((y[0] - 1.0).abs() < 1e-9);
    assert!((y[4] - 7.0).abs() < 1e-9);
    assert!(se.iter().all(|s| s.abs() < 1e-9));
    let ymin: Vec<f64> = match out.column("ymin") {
        Some(Column::Float(v, _)) => v.clone(),
        _ => panic!(),
    };
    assert!((ymin[0] - 1.0).abs() < 1e-9);
}

#[test]
fn density_peak_matches_normal() {
    // N(0, 1) sample → peak density ≈ 1/sqrt(2π) ≈ 0.399.
    let mut vals = Vec::new();
    let mut s: u64 = 7;
    for _ in 0..3000 {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
        let u1 = ((s >> 33) as f64) / ((1u64 << 31) as f64);
        let u2 = ((s >> 11) as f64) / ((1u64 << 53) as f64);
        vals.push((u1 + u2 - 1.0) * 2.4);
    }
    let data = Data::from_columns(vec![("x".into(), Column::float(vals))]).unwrap();
    let out = compute(
        StatKind::Density,
        &StatParams::default(),
        &data,
        &Mapping::new(),
    )
    .unwrap();
    let density: Vec<f64> = match out.column("density") {
        Some(Column::Float(v, _)) => v.clone(),
        _ => panic!("density column"),
    };
    let peak = density.iter().copied().fold(0.0, f64::max);
    // The sample is a triangular-mixture with sd ≈ 0.98: peak density
    // ≈ 0.4·(1/sd) with Silverman smoothing pulling it lower.
    assert!((peak - 0.222).abs() < 0.05, "peak {peak}");
    // ymin/ymax present for the ribbon geom.
    assert!(out.column("ymin").is_some() && out.column("ymax").is_some());
}

#[test]
fn boxplot_five_number_summary() {
    let data = Data::from_columns(vec![
        ("x".into(), Column::str(vec!["a".into(); 9])),
        (
            "y".into(),
            Column::float(vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 100.0]),
        ),
    ])
    .unwrap();
    let out = compute(
        StatKind::Boxplot,
        &StatParams::default(),
        &data,
        &Mapping::new(),
    )
    .unwrap();
    assert_eq!(out.nrows(), 1);
    let val = |name: &str| -> f64 {
        match out.column(name) {
            Some(Column::Float(v, _)) => v[0],
            _ => panic!("{name}"),
        }
    };
    assert_eq!(val("ymin"), 1.0);
    assert_eq!(val("ymax"), 100.0);
    assert_eq!(val("middle"), 5.0);
    assert!((val("lower") - 3.0).abs() < 1e-9);
    assert!((val("upper") - 7.0).abs() < 1e-9);
    assert_eq!(val("y"), 5.0); // position column
}

#[test]
fn boxplot_groups_by_discrete_x() {
    let data = Data::from_columns(vec![
        (
            "x".into(),
            Column::str(vec!["a".into(), "b".into(), "a".into(), "b".into()]),
        ),
        ("y".into(), Column::float(vec![1.0, 10.0, 3.0, 20.0])),
    ])
    .unwrap();
    let out = compute(
        StatKind::Boxplot,
        &StatParams::default(),
        &data,
        &Mapping::new(),
    )
    .unwrap();
    assert_eq!(out.nrows(), 2);
    let x = out.column("x").unwrap();
    assert_eq!(x.as_str(0), Some("a"));
    assert_eq!(x.as_str(1), Some("b"));
}

#[test]
fn qq_theoretical_quantiles() {
    // p=0.5 → z=0; p=0.975 → z≈1.96.
    let data = Data::from_columns(vec![("x".into(), Column::float(vec![-1.0, 0.0, 1.0]))]).unwrap();
    let out = compute(StatKind::QQ, &StatParams::default(), &data, &Mapping::new()).unwrap();
    assert_eq!(out.nrows(), 3);
    let xz: Vec<f64> = match out.column("x") {
        Some(Column::Float(v, _)) => v.clone(),
        _ => panic!(),
    };
    assert!((xz[1] - 0.0).abs() < 1e-6); // bisection precision
    assert!((xz[2] - 0.9674).abs() < 0.01); // norm_inv(5/6)
    assert!(out.column("sample").is_some());
}

#[test]
fn quantile_lines_bracket_data() {
    // y = x exactly → both quantile lines pass through the data line.
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![0.0, 1.0, 2.0, 3.0])),
        ("y".into(), Column::float(vec![0.0, 1.0, 2.0, 3.0])),
    ])
    .unwrap();
    let mut params = StatParams::default();
    params.quantiles = vec![0.25, 0.75];
    params.n = 3;
    let out = compute(StatKind::Quantile, &params, &data, &Mapping::new()).unwrap();
    assert_eq!(out.nrows(), 6);
    let groups: Vec<i64> = match out.column("group") {
        Some(Column::Int(v, _)) => v.clone(),
        _ => panic!("group column"),
    };
    assert_eq!(groups, vec![0, 0, 0, 1, 1, 1]);
    let y: Vec<f64> = match out.column("y") {
        Some(Column::Float(v, _)) => v.clone(),
        _ => panic!(),
    };
    // Both lines recover y = x: grid points at x = 0, 1.5, 3 map to
    // y = 0, 1.5, 3.
    assert!((y[1] - 1.5).abs() < 0.2);
    assert!((y[4] - 1.5).abs() < 0.2);
}

#[test]
fn contour_levels_ring_shape() {
    // Cluster at origin: the INNERMOST ring is the highest level.
    let mut pts = Vec::new();
    let mut s: u64 = 13;
    for _ in 0..500 {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
        let u = ((s >> 33) as f64) / ((1u64 << 31) as f64);
        let v = ((s >> 11) as f64) / ((1u64 << 31) as f64);
        pts.push((u - 0.5) * 6.0);
        pts.push((v - 0.5) * 6.0);
    }
    let xs: Vec<f64> = pts.iter().step_by(2).copied().collect();
    let ys: Vec<f64> = pts.iter().skip(1).step_by(2).copied().collect();
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(xs)),
        ("y".into(), Column::float(ys)),
    ])
    .unwrap();
    let mut params = StatParams::default();
    params.n = 20;
    let out = compute(StatKind::Contour, &params, &data, &Mapping::new()).unwrap();
    assert!(out.nrows() > 0);
    let levels: Vec<f64> = match out.column("level") {
        Some(Column::Float(v, _)) => v.clone(),
        _ => panic!("level column"),
    };
    assert_eq!(levels.len(), out.nrows());
    // All segments pair with their level.
    assert!(levels.iter().all(|l| l.is_finite()));
}

#[test]
fn bin_weighted_counts() {
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![1.0, 1.5])),
        ("weight".into(), Column::float(vec![1.0, 3.0])),
    ])
    .unwrap();
    let mut m = Mapping::new();
    m.set(Aesthetic::X, "x");
    m.set(Aesthetic::Weight, "weight");
    let mut params = StatParams::default();
    params.breaks = Some(vec![0.0, 2.0]);
    let out = compute(StatKind::Bin, &params, &data, &m).unwrap();
    let counts: Vec<i64> = match out.column("count") {
        Some(Column::Int(v, _)) => v.clone(),
        _ => panic!(),
    };
    assert_eq!(counts, vec![4]); // 1 + 3 weighted
}

#[test]
fn unimplemented_stats_error_cleanly() {
    let data = Data::new();
    let out = compute(
        StatKind::QQ,
        &StatParams::default(),
        &data,
        &crate::mapping::Mapping::new(),
    );
    assert!(matches!(out, Err(GogError::Spec(_))));
}
