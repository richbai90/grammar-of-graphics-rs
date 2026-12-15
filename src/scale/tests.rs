//! Tests for scale training, mapping, and guides.

use super::*;

fn continuous_scale() -> Scale {
    Scale::default_for(Aesthetic::X, DType::Continuous).unwrap()
}

#[test]
fn transforms_roundtrip() {
    for t in [
        Transform::Identity,
        Transform::Log10,
        Transform::Ln,
        Transform::Sqrt,
        Transform::Reverse,
    ] {
        for v in [1.0, 2.5, 100.0, 0.5] {
            let tv = t.apply(v);
            assert!((t.inverse(tv) - v).abs() < 1e-9, "{t:?} {v}");
        }
    }
    assert_eq!(Transform::Log10.apply(100.0), 2.0);
    assert_eq!(Transform::Sqrt.apply(9.0), 3.0);
}

#[test]
fn continuous_train_and_map() {
    let mut s = continuous_scale();
    for v in [10.0, 0.0, 100.0, 50.0] {
        s.train_continuous(s.transform_value(v));
    }
    assert_eq!(s.range(), (0.0, 100.0));
    // Expansion (0.05, 0.05): total span 110.
    assert!((s.map_continuous(0.0) - 5.0 / 110.0).abs() < 1e-12);
    assert!((s.map_continuous(50.0) - 0.5).abs() < 1e-12);
    assert!((s.map_continuous(100.0) - 105.0 / 110.0).abs() < 1e-12);
    assert_eq!(s.map_continuous(-5.0), 0.0); // clamped
}

#[test]
fn log10_scale_maps_multiplicatively() {
    let mut s = Scale::log10(Aesthetic::X);
    assert_eq!(s.transform_value(100.0), 2.0);
    s.train_continuous(s.transform_value(1.0));
    s.train_continuous(s.transform_value(100.0));
    assert_eq!(s.range(), (0.0, 2.0));
    assert!((s.map_continuous(s.transform_value(10.0)) - 0.5).abs() < 1e-9);
}

#[test]
fn discrete_levels_train_in_first_appearance_order() {
    let mut s = Scale::default_for(Aesthetic::Color, DType::Discrete).unwrap();
    for l in ["b", "a", "b", "c"] {
        s.train_level(l);
    }
    assert_eq!(
        s.level_table(),
        &["b".to_string(), "a".to_string(), "c".to_string()]
    );
    assert_eq!(s.level_index("c"), Some(2));
    // Position math on an x-position scale, which carries expansion.
    let mut x = Scale::default_for(Aesthetic::X, DType::Discrete).unwrap();
    for l in ["b", "a", "c"] {
        x.train_level(l);
    }
    // slots = 3 * 2.2 = 6.6; center of level 1 = (1.8 + 1.5) / 6.6
    assert!((x.map_level_pos("a").unwrap() - (1.8 + 1.5) / 6.6).abs() < 1e-12);
    // Bar left edges at slot boundaries.
    assert!((x.map_level_lo("b").unwrap() - 1.8 / 6.6).abs() < 1e-12);
    assert!((x.discrete_slot_width() - 1.0 / 6.6).abs() < 1e-12);
}

#[test]
fn ordered_levels_fixed() {
    let mut s = Scale::default_for(Aesthetic::X, DType::Ordered).unwrap();
    s.train_ordered(&["low".into(), "high".into()]);
    s.train_level("high"); // re-training must not reorder
    assert_eq!(s.level_table(), &["low".to_string(), "high".to_string()]);
}

#[test]
fn continuous_color_gradient_endpoints() {
    let mut s = Scale::default_for(Aesthetic::Color, DType::Continuous).unwrap();
    s.trained = Some((0.0, 1.0));
    let lo = s.map_color(0.0).unwrap();
    let hi = s.map_color(1.0).unwrap();
    // Endpoints round-trip through HCL within small error.
    assert!((lo[2] - 0.263).abs() < 0.02);
    assert!((hi[2] - 0.969).abs() < 0.02);
    let mid = s.map_color(0.5).unwrap();
    assert!(mid[2] > lo[2] && mid[2] < hi[2]);
}

#[test]
fn discrete_hues_differ() {
    let mut s = Scale::default_for(Aesthetic::Color, DType::Discrete).unwrap();
    s.train_level("a");
    s.train_level("b");
    s.train_level("c");
    let ca = s.map_color_level("a").unwrap();
    let cb = s.map_color_level("b").unwrap();
    assert_ne!(ca, cb);
    // Hue path 15°→345°: first is warm, last is magenta-ish; strong
    // green-channel difference separates them.
    assert!((ca[1] - cb[1]).abs() > 0.1);
}

#[test]
fn many_levels_vary_luminance() {
    let mut s = Scale::default_for(Aesthetic::Color, DType::Discrete).unwrap();
    for i in 0..12 {
        s.train_level(&format!("l{i}"));
    }
    let first = s.map_color_level("l0").unwrap();
    let last = s.map_color_level("l11").unwrap();
    assert!(first[2] < 0.35); // dark start
    assert!(last[2] > 0.9); // bright end
}

#[test]
fn manual_color_scale() {
    let mut s = Scale::default_for(Aesthetic::Color, DType::Discrete).unwrap();
    s.palette = Palette::ManualColors(vec![
        ("A".into(), [0.0, 0.5, 0.5, 1.0]),
        ("R".into(), [0.8, 0.0, 0.0, 1.0]),
    ]);
    s.train_level("R");
    s.train_level("A");
    assert_eq!(s.map_color_level("A").unwrap(), [0.0, 0.5, 0.5, 1.0]);
}

#[test]
fn size_range_mapping() {
    let mut s = Scale::default_for(Aesthetic::Size, DType::Continuous).unwrap();
    s.palette = Palette::SizeRange {
        min: 1.0,
        max: 10.0,
    };
    s.trained = Some((0.0, 300000.0));
    assert!((s.map_size(0.0) - 1.0).abs() < 1e-12);
    assert!((s.map_size(300000.0) - 10.0).abs() < 1e-12);
    assert!((s.map_size(150000.0) - 5.5).abs() < 1e-12);
}

#[test]
fn shape_scale_rejects_continuous() {
    assert!(Scale::default_for(Aesthetic::Shape, DType::Continuous).is_err());
    assert!(Scale::default_for(Aesthetic::Linetype, DType::Continuous).is_err());
}

#[test]
fn marker_shape_parse_reports_valid_names() {
    assert_eq!(MarkerShape::parse("diamond").unwrap(), MarkerShape::Diamond);
    let err = MarkerShape::parse("cirlce").unwrap_err().to_string();
    assert!(err.contains("valid shapes are"), "{err}");
    assert!(err.contains("star"), "{err}");
}

#[test]
fn linetype_parse_and_dash_patterns() {
    assert_eq!(LineType::parse("dashdot").unwrap(), LineType::DashDot);
    assert_eq!(LineType::Solid.dash_pattern(), [1.0, 0.0, 0.0, 0.0]);
    assert_eq!(LineType::Dashed.dash_pattern(), [4.0, 2.0, 0.0, 0.0]);
    assert!(
        LineType::parse("dashes")
            .unwrap_err()
            .to_string()
            .contains("valid linetypes are")
    );
}

#[test]
fn nice_breaks_pretty() {
    let b = nice_breaks(0.0, 200.0, 5);
    assert_eq!(b, vec![0.0, 50.0, 100.0, 150.0, 200.0]);
    let b = nice_breaks(2.0, 9.0, 5);
    assert_eq!(b, vec![2.0, 4.0, 6.0, 8.0]);
    let b = nice_breaks(0.1, 1.0, 5);
    assert_eq!(b, vec![0.2, 0.4, 0.6, 0.8, 1.0]);
}

#[test]
fn number_formatting() {
    assert_eq!(format_number(200.0), "200");
    assert_eq!(format_number(0.5), "0.5");
    assert_eq!(format_number(1234567.0), "1,234,567");
    assert_eq!(format_number(-3500.0), "-3,500");
    assert_eq!(format_number(0.0), "0");
}

#[test]
fn guide_breaks_continuous() {
    let mut s = continuous_scale();
    s.trained = Some((0.0, 300.0));
    let breaks = guide_breaks(&s);
    let labels: Vec<String> = breaks.iter().map(|b| b.label.clone()).collect();
    assert_eq!(labels, vec!["0", "100", "200", "300"]);
    assert!((breaks[0].pos - 5.0 / 110.0).abs() < 1e-12);
    assert!((breaks[3].pos - 105.0 / 110.0).abs() < 1e-12);
}

#[test]
fn guide_breaks_discrete() {
    let mut s = Scale::default_for(Aesthetic::X, DType::Discrete).unwrap();
    s.train_level("a");
    s.train_level("b");
    let breaks = guide_breaks(&s);
    assert_eq!(
        breaks.iter().map(|b| b.label.as_str()).collect::<Vec<_>>(),
        vec!["a", "b"]
    );
    // n = 2, e_lo = 0.6 → slots = 4.4; centers at (1.2 + i + 0.5) / 4.4.
    assert!((breaks[0].pos - 1.7 / 4.4).abs() < 1e-12);
    assert!((breaks[1].pos - 2.7 / 4.4).abs() < 1e-12);
}

#[test]
fn explicit_labels_align_with_breaks() {
    let mut s = continuous_scale();
    s.limits = Some(ScaleLimits::Continuous(0.0, 3e5));
    s.trained = Some((0.0, 300.0));
    s.breaks = Some(vec![Value::Num(1e5), Value::Num(2e5), Value::Num(3e5)]);
    s.labels = Some(vec![
        Value::Str("100,000".into()),
        Value::Str("200,000".into()),
        Value::Str("300,000".into()),
    ]);
    let breaks = guide_breaks(&s);
    assert_eq!(
        breaks.iter().map(|b| b.label.as_str()).collect::<Vec<_>>(),
        vec!["100,000", "200,000", "300,000"]
    );
    assert_eq!(breaks.len(), 3);
    // (1e5 + 3e5*0.05) / (3e5 * 1.1)
    assert!((breaks[0].pos - 115000.0 / 330000.0).abs() < 1e-9);
}

#[test]
fn reverse_transform_trains_in_negated_space() {
    let mut s = continuous_scale();
    s.transform = Transform::Reverse;
    s.train_continuous(s.transform_value(100.0));
    s.train_continuous(s.transform_value(0.0));
    assert_eq!(s.range(), (-100.0, 0.0));
    assert!((s.map_continuous(s.transform_value(50.0)) - 0.5).abs() < 1e-12);
    // Guide inverse recovers the original value.
    assert!((s.inverse_transform(s.map_continuous(s.transform_value(75.0))) - 75.0).abs() < 1e-9);
}

#[test]
fn limits_override_training() {
    let mut s = continuous_scale();
    s.limits = Some(ScaleLimits::Continuous(10.0, 50.0));
    s.train_continuous(100.0);
    assert_eq!(s.range(), (10.0, 50.0));
}

#[test]
fn reverse_with_limits_keeps_low_values_at_top() {
    // ggplot2 semantics: scale_y_reverse puts LOW data values at the
    // top of the panel, with or without explicit limits. The transformed
    // limits pair is descending, so range() must reorder it.
    let mut s = continuous_scale();
    s.transform = Transform::Reverse;
    s.limits = Some(ScaleLimits::Continuous(0.0, 100.0));
    assert_eq!(s.range(), (-100.0, 0.0));
    let (t_lo, t_mid, t_hi) = (
        s.map_continuous(s.transform_value(0.0)),
        s.map_continuous(s.transform_value(50.0)),
        s.map_continuous(s.transform_value(100.0)),
    );
    assert!(t_lo > t_mid && t_mid > t_hi, "low values map higher up");
    assert!((t_mid - 0.5).abs() < 1e-12);
}

#[test]
fn untrained_defaults() {
    let s = continuous_scale();
    assert!(s.untrained());
    assert_eq!(s.range(), (0.0, 1.0));
}

#[test]
fn named_scheme_endpoints_and_interp() {
    let viridis = Palette::named("viridis").expect("viridis exists");
    let start = viridis.color_at(0.0);
    let end = viridis.color_at(1.0);
    // Endpoints match the canonical matplotlib colors within the
    // registry's LUT rounding (f32, 8-bit samples).
    let near = |a: f64, hex: u32, ch: usize| {
        (a - ((hex >> (16 - 8 * ch)) & 0xff) as f64 / 255.0).abs() < 3.0 / 255.0
    };
    assert!(near(start[0], 0x440154, 0) && near(start[2], 0x440154, 2));
    assert!(near(end[0], 0xfde725, 0) && near(end[1], 0xfde725, 1));
    // The ramp is non-monotonic per channel (viridis red dips
    // mid-ramp); assert the green channel rises and the midpoint is
    // distinct from both endpoints.
    let mid = viridis.color_at(0.5);
    assert!(start[1] < mid[1] && mid[1] < end[1]);
    assert_ne!(mid, start);
    assert_ne!(mid, end);
    // Unknown schemes are rejected; Crameri maps resolve by name;
    // discrete sampling works.
    assert!(Palette::named("jet").is_none());
    assert!(Palette::named("batlow").is_some());
    assert!(Scale::scheme(Aesthetic::Fill, "jet").is_err());
    let c = Scale::scheme(Aesthetic::Fill, "viridis").unwrap();
    let a = c.palette.color_at_index(0, 3, "a").unwrap();
    let b = c.palette.color_at_index(2, 3, "c").unwrap();
    assert!(a[0] < b[0], "viridis gets greener along the ramp");
}

#[test]
fn full_registry_schemes_and_palettes() {
    // The whole prismatica registry is reachable: 308 continuous
    // schemes, every name enumerated case-insensitively, and
    // mixed-case/separator variants resolve identically.
    let schemes = Palette::available_schemes();
    assert!(schemes.len() >= 300, "full registry, got {}", schemes.len());
    assert!(schemes.contains(&"viridis"));
    assert!(schemes.contains(&"batlow"));
    assert!(schemes.contains(&"CET-C1"));
    assert!(schemes.contains(&"haline"));
    assert!(schemes.contains(&"GMT_ocean"));
    assert!(
        schemes
            .windows(2)
            .all(|w| w[0].to_lowercase() <= w[1].to_lowercase())
    );
    let canonical = Palette::named("batlowK").expect("mixed-case canonical name resolves");
    assert_eq!(
        canonical,
        Palette::named("batlowk").expect("lowercase variant resolves"),
        "lookup is case-insensitive"
    );
    assert_eq!(Palette::named("Bat-low"), Palette::named("batlow"));

    // Discrete qualitative palettes cycle through their fixed
    // colors; enumeration lists them and categorical scales use
    // them.
    let palettes = Palette::available_palettes();
    assert!(palettes.contains(&"Set1"));
    assert!(palettes.contains(&"Tableau10"));
    let set1 = Palette::named_palette("set1").expect("case-insensitive palette lookup");
    let first = set1.color_at_index(0, 10, "a").unwrap();
    assert_ne!(
        first,
        set1.color_at_index(1, 10, "b").unwrap(),
        "Set1 has ≥ 2 distinct colors"
    );
    // Set1 has 9 colors: index 9 wraps back to the first (prismatica
    // get() semantics, so excess levels cycle the palette).
    assert_eq!(
        set1.color_at_index(9, 10, "wrap").unwrap(),
        first,
        "categorical palette wraps around"
    );
    let scale = Scale::scheme(Aesthetic::Color, "Tableau10").unwrap();
    scale
        .palette
        .color_at_index(0, 2, "a")
        .expect("categorical scale resolves colors");
    // Continuous positions step through the palette (never black).
    let t0 = set1.color_at(0.0);
    let t1 = set1.color_at(1.0);
    assert_ne!(t0, [0.0, 0.0, 0.0, 1.0]);
    assert_ne!(t0, t1);
    // The unified lookup resolves both collections through either
    // entry point: a qualitative-kind colormap name comes back as
    // Categorical (exact colors), a diverging colormap as Stops
    // (interpolated ramp beats its discrete class-palette duplicate).
    assert!(matches!(
        Palette::named("Set1"),
        Some(Palette::Categorical(_))
    ));
    assert!(matches!(Palette::named("RdBu"), Some(Palette::Stops(_))));
    // Unknown names error with the full list of both collections
    // attached.
    let err = Scale::scheme(Aesthetic::Fill, "jet")
        .unwrap_err()
        .to_string();
    assert!(err.contains("batlow") && err.contains("viridis"));
    let err = Scale::scheme(Aesthetic::Color, "nope")
        .unwrap_err()
        .to_string();
    assert!(err.contains("Set1") && err.contains("Tableau10"));
}

#[test]
fn schemes_by_kind_partition_the_registry() {
    // The groups are an exact partition of the scheme list: every name
    // appears exactly once across the groups, nothing extra, nothing
    // missing (this is the metadata the Python `gog.colors` enums are
    // generated from).
    let groups = Palette::schemes_by_kind();
    assert!(groups.len() >= 4, "core kinds present: {:?}", groups);
    assert!(!groups.iter().any(|(k, _)| *k == "other"));
    let mut all: Vec<&str> = groups.iter().flat_map(|(_, n)| n.iter().copied()).collect();
    all.sort_by_key(|n| n.to_lowercase());
    assert_eq!(all, Palette::available_schemes());
    // Within-group ordering matches the enumeration's contract.
    for (_, names) in &groups {
        assert!(
            names
                .windows(2)
                .all(|w| w[0].to_lowercase() <= w[1].to_lowercase()),
            "group sorted case-insensitively"
        );
    }
    // Kind anchors from the registry's own metadata (Moreland's
    // coolwarm is canonically named `smooth-cool-warm`).
    let has = |key: &str, name: &str| groups.iter().any(|(k, n)| *k == key && n.contains(&name));
    assert!(has("sequential", "viridis") && has("sequential", "batlow"));
    assert!(has("diverging", "RdBu") && has("diverging", "smooth-cool-warm"));
    assert!(has("cyclic", "twilight") && has("cyclic", "romaO"));
    assert!(has("multi_sequential", "oleron"));
    // Cyclic/qualitative names never leak into the sequential group.
    assert!(!has("sequential", "twilight") && !has("sequential", "romaO"));
}

#[test]
fn label_for_falls_back_to_formatting() {
    let mut s = continuous_scale();
    s.trained = Some((0.0, 300.0));
    s.breaks = Some(vec![Value::Num(50.0), Value::Num(150.0)]);
    s.labels = Some(vec![Value::Str("fifty".into())]);
    let b = vec![s.transform.apply(50.0), s.transform.apply(150.0)];
    assert_eq!(label_for(&s, &b, 0), "fifty");
    assert_eq!(label_for(&s, &b, 1), "150");
}
