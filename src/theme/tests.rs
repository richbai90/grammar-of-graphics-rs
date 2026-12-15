//! Tests for theme.

use super::*;

#[test]
fn defaults_reproduce_historical_px() {
    let t = ThemeSpec::default();
    assert_eq!(t.base_size, 12.0);
    assert_eq!(t.family, "sans-serif");
    assert_eq!(t.title_size(), 18.0);
    assert_eq!(t.axis_title_size(), 13.0);
    assert_eq!(t.axis_text_size(), 11.0);
    assert_eq!(t.strip_text_size(), 11.0);
    assert_eq!(t.legend_title_size(), 12.0);
    assert_eq!(t.legend_text_size(), 11.0);
    assert_eq!(t.colorbar_text_size(), 10.0);
    assert_eq!(t.figure_title_size(), 14.0);
}

#[test]
fn metrics_at_base_twelve() {
    let m = ThemeSpec::default().metrics();
    assert_eq!(m.margin, 18);
    assert_eq!(m.title_h, 34);
    assert_eq!(m.axis_label_h, 26);
    assert_eq!(m.axis_title_h, 30);
    assert_eq!(m.axis_tick_w, 46);
    assert_eq!(m.axis_title_w, 36);
    assert_eq!(m.strip_h, 20);
    assert_eq!(m.panel_gap, 12);
    assert_eq!(m.legend_min_w, 150);
    assert_eq!(m.gap, 12);
}

#[test]
fn metrics_scale_with_base() {
    let m = ThemeSpec {
        base_size: 24.0,
        ..ThemeSpec::default()
    }
    .metrics();
    assert_eq!(m.margin, 36);
    assert_eq!(m.gap, 24);
    assert_eq!(m.legend_min_w, 300);
    let small = ThemeSpec {
        base_size: 1.0,
        ..ThemeSpec::default()
    }
    .metrics();
    // Factor clamped to 0.25.
    assert_eq!(small.margin, ((18.0f64 * 0.25).round()) as u32);
}

#[test]
fn sizes_derive_from_base() {
    let t = ThemeSpec {
        base_size: 24.0,
        ..ThemeSpec::default()
    };
    assert_eq!(t.title_size(), 36.0);
    assert_eq!(t.axis_title_size(), 26.0);
    assert_eq!(t.axis_text_size(), 22.0);
    assert_eq!(t.colorbar_text_size(), 20.0);
    assert_eq!(t.figure_title_size(), 29.0);
}

#[test]
fn overrides_win_and_clamp() {
    let t = ThemeSpec {
        title_size: Some(30.4),
        axis_text_size: Some(0.2),
        ..ThemeSpec::default()
    };
    assert_eq!(t.title_size(), 30.0);
    assert_eq!(t.axis_text_size(), 1.0);
    assert_eq!(t.axis_title_size(), 13.0);
}

#[test]
fn validate_rejects_bad_base() {
    assert!(ThemeSpec::default().validate().is_ok());
    assert!(
        ThemeSpec {
            base_size: 0.0,
            ..ThemeSpec::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        ThemeSpec {
            base_size: -3.0,
            ..ThemeSpec::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        ThemeSpec {
            base_size: f64::NAN,
            ..ThemeSpec::default()
        }
        .validate()
        .is_err()
    );
}

#[test]
fn scaled_multiplies_everything() {
    let t = ThemeSpec {
        base_size: 12.0,
        family: "serif".into(),
        title_size: Some(18.0),
        ..ThemeSpec::default()
    };
    let s = t.scaled(300.0 / 96.0);
    assert_eq!(s.base_size, 12.0 * 300.0 / 96.0);
    assert_eq!(s.family, "serif");
    assert_eq!(s.title_size, Some(18.0 * 300.0 / 96.0));
    assert_eq!(s.axis_title_size, None);
}

#[test]
fn axis_line_size_override_and_scale() {
    let mut t = ThemeSpec::default();
    assert_eq!(t.axis_line_size, None);
    t.axis_line_size = Some(2.5);
    // Overrides are design px: density scaling multiplies them.
    assert_eq!(t.scaled(2.0).axis_line_size, Some(5.0));
    // Zero survives scaling: removal stays removal.
    t.axis_line_size = Some(0.0);
    assert_eq!(t.scaled(3.0).axis_line_size, Some(0.0));
}

#[test]
fn validate_rejects_bad_structural_sizes() {
    for field in [
        "axis_line_size",
        "axis_tick_size",
        "axis_tick_length",
        "tick_label_margin",
        "plot_margin",
        "panel_spacing",
        "grid_size",
    ] {
        for bad in [-1.0, f64::NAN, f64::INFINITY] {
            let mut t = ThemeSpec::default();
            match field {
                "axis_line_size" => t.axis_line_size = Some(bad),
                "axis_tick_size" => t.axis_tick_size = Some(bad),
                "axis_tick_length" => t.axis_tick_length = Some(bad),
                "tick_label_margin" => t.tick_label_margin = Some(bad),
                "plot_margin" => t.plot_margin = Some(bad),
                "panel_spacing" => t.panel_spacing = Some(bad),
                "grid_size" => t.grid_size = Some(bad),
                _ => unreachable!(),
            }
            let err = t.validate().unwrap_err().to_string();
            assert!(
                err.contains(field),
                "validate must name the field {field}: {err}"
            );
        }
    }
}

#[test]
fn structural_size_overrides_flow_into_metrics_and_scale() {
    let mut t = ThemeSpec {
        plot_margin: Some(0.0),
        panel_spacing: Some(24.0),
        ..ThemeSpec::default()
    };
    // Absolute px overrides: 0 is honored (floored historical
    // constants stay ≥ 1 only for the derived values).
    assert_eq!(t.metrics().margin, 0);
    assert_eq!(t.metrics().panel_gap, 24);
    // Defaults are untouched by the other overrides.
    t.plot_margin = None;
    t.panel_spacing = None;
    let d = ThemeSpec::default();
    assert_eq!(t.metrics(), d.metrics());
    // Overrides are design px: density scaling multiplies them.
    t.axis_tick_size = Some(2.0);
    t.axis_tick_length = Some(4.0);
    t.tick_label_margin = Some(8.0);
    t.grid_size = Some(1.0);
    t.plot_margin = Some(9.0);
    t.panel_spacing = Some(3.0);
    let s = t.scaled(2.0);
    assert_eq!(s.axis_tick_size, Some(4.0));
    assert_eq!(s.axis_tick_length, Some(8.0));
    assert_eq!(s.tick_label_margin, Some(16.0));
    assert_eq!(s.plot_margin, Some(18.0));
    assert_eq!(s.panel_spacing, Some(6.0));
    assert_eq!(s.grid_size, Some(2.0));
}

#[test]
fn scaled_by_one_is_identity() {
    let t = ThemeSpec {
        base_size: 9.5,
        legend_text_size: Some(11.3),
        ..ThemeSpec::default()
    };
    assert_eq!(t.scaled(1.0), t);
}

#[test]
fn chrome_defaults_reproduce_historical_colors() {
    let t = ThemeSpec::default();
    let [r, g, b, a] = t.panel_bg().unwrap();
    assert_eq!(
        (r * 255.0, g * 255.0, b * 255.0, a),
        (235.0, 240.0, 245.0, 1.0)
    );
    assert_eq!(t.background(), Some([1.0, 1.0, 1.0, 1.0]));
    assert_eq!(t.grid(), Some([1.0, 1.0, 1.0, 1.0]));
    assert_eq!(t.text(), Some([0.0, 0.0, 0.0, 1.0]));
}

#[test]
fn chrome_colors_parse() {
    let t = ThemeSpec {
        background: Some(ChromeColor::Spec("#101010".into())),
        panel_bg: Some(ChromeColor::Spec("white".into())),
        grid: Some(ChromeColor::Spec("grey25".into())),
        text: Some(ChromeColor::Spec("#FFFFFF".into())),
        ..ThemeSpec::default()
    };
    let [r, _g, _b, _a] = t.background().unwrap();
    assert!((r - 16.0 / 255.0).abs() < 1e-9);
    assert_eq!(t.panel_bg(), Some([1.0, 1.0, 1.0, 1.0]));
    let [gr, gg, _gb, _ga] = t.grid().unwrap();
    assert!((gr - 0.25).abs() < 1e-9 && (gg - 0.25).abs() < 1e-9);
    assert_eq!(t.text(), Some([1.0, 1.0, 1.0, 1.0]));
}

#[test]
fn chrome_blank_removes_elements() {
    let t = ThemeSpec {
        background: Some(ChromeColor::Blank),
        panel_bg: Some(ChromeColor::Blank),
        grid: Some(ChromeColor::Blank),
        text: Some(ChromeColor::Blank),
        ..ThemeSpec::default()
    };
    assert_eq!(t.background(), None);
    assert_eq!(t.panel_bg(), None);
    assert_eq!(t.grid(), None);
    assert_eq!(t.text(), None);
    // Blanked elements validate fine and survive scaling.
    t.validate().unwrap();
    assert_eq!(t.scaled(2.0).grid(), None);
}

#[test]
fn validate_rejects_bad_chrome_colors() {
    for (field, value) in [
        ("background", "#zzz"),
        ("panel_bg", "notacolor"),
        ("grid", "#12345"),
        ("text", "blueberry"),
    ] {
        let t = ThemeSpec {
            background: (field == "background").then(|| ChromeColor::Spec(value.into())),
            panel_bg: (field == "panel_bg").then(|| ChromeColor::Spec(value.into())),
            grid: (field == "grid").then(|| ChromeColor::Spec(value.into())),
            text: (field == "text").then(|| ChromeColor::Spec(value.into())),
            ..ThemeSpec::default()
        };
        let err = t.validate().unwrap_err().to_string();
        assert!(
            err.contains(field),
            "validate must name the field {field}: {err}"
        );
    }
}

#[test]
fn scaled_keeps_chrome_colors() {
    let t = ThemeSpec {
        panel_bg: Some(ChromeColor::Spec("#FF0000".into())),
        ..ThemeSpec::default()
    };
    let s = t.scaled(2.0);
    assert_eq!(s.panel_bg, Some(ChromeColor::Spec("#FF0000".into())));
    let [r, _g, _b, _a] = s.panel_bg().unwrap();
    assert!((r - 1.0).abs() < 1e-9);
}
