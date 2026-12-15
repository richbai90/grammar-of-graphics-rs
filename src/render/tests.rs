//! Rendering regression tests.

use super::*;
use crate::build::{PlotLabels, PlotSpec, build};
use crate::data::{Column, Data};
use crate::geom::Geom;
use crate::layer::Layer;
use crate::mapping::{Aesthetic, Mapping, Value};
use std::sync::Arc;

fn scatter_spec() -> PlotSpec {
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![1.0, 2.0, 3.0, 4.0, 5.0])),
        ("y".into(), Column::float(vec![2.0, 1.5, 3.3, 3.0, 4.8])),
        (
            "g".into(),
            Column::str(vec![
                "a".into(),
                "a".into(),
                "b".into(),
                "b".into(),
                "a".into(),
            ]),
        ),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");
    PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(crate::geom::GeomKind::Point))],
        ..PlotSpec::default()
    }
}

#[test]
fn svg_scatter_renders_elements() {
    let built = build(&scatter_spec()).unwrap();
    let svg = render_svg(&built, false).unwrap();
    assert!(svg.contains("<svg"));
    assert!(svg.contains("circle"));
    // Axis tick labels present (1..5 nice breaks).
    assert!(svg.contains("text"));
}

fn text_content(svg: &str, needle: &str) -> bool {
    // plotters writes text content on its own line: ">\ng\n</text>".
    svg.contains(&format!(">\n{needle}\n</text>"))
}

#[test]
fn png_scatter_is_valid_png() {
    let built = build(&scatter_spec()).unwrap();
    let png = render_png(&built, 96).unwrap();
    // PNG magic + IHDR.
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    assert!(png.len() > 1000);
}

#[test]
fn png_blank_background_still_shows_axes() {
    // A blanked background renders as a transparent RGBA PNG (the
    // plot rasterizes through its SVG, which carries the alpha) and
    // the axis chrome still draws opaque on top of it.
    let mut spec = scatter_spec();
    spec.theme.background = Some(ChromeColor::Blank);
    let built = build(&spec).unwrap();
    let png = render_png(&built, 96).unwrap();
    let color_type = image::load_from_memory(&png).unwrap().color();
    assert_eq!(
        color_type,
        image::ColorType::Rgba8,
        "a blanked canvas encodes an alpha channel"
    );
    let img = image::load_from_memory(&png).unwrap().to_rgba8();
    let (w, h) = (img.width(), img.height());
    // Canvas corners are fully transparent.
    let transparent = |x: u32, y: u32| {
        let p = img.get_pixel(x, y).0;
        p[3] == 0
    };
    assert!(transparent(1, 1), "top-left canvas pixel is transparent");
    assert!(
        transparent(w - 2, h - 2),
        "bottom-right canvas pixel is transparent"
    );
    // Axis chrome is visible: dark pixels exist below the panels (x
    // tick labels + axis title) and in the left margin (y tick
    // marks). The SVG rasterizer anti-aliases thin marks, so the
    // threshold accepts partial-coverage pixels rather than only
    // fully opaque ones. Layout at base 12: margin 18, axis title
    // 30, tick labels 26, tick marks 46.
    let dark_text = |band: (u32, u32, u32, u32), label: &str| {
        for y in band.1..band.3 {
            for x in band.0..band.2 {
                let p = img.get_pixel(x, y).0;
                if p[3] > 120 && p[0] < 120 && p[1] < 120 && p[2] < 120 {
                    return;
                }
            }
        }
        panic!("no opaque dark axis text found in the {label} band");
    };
    let metrics = built.theme.metrics();
    let title_end = h - metrics.margin; // axis title band ends at the margin
    let labels_start = h - metrics.margin - metrics.axis_title_h - metrics.axis_label_h;
    dark_text((0, labels_start, w, title_end), "x tick/label band");
    // The left margin strip holds y tick marks and labels.
    dark_text((0, 0, metrics.axis_tick_w, h), "left tick strip");
    // The dark theme (background color set) keeps its dark canvas.
    let mut spec = scatter_spec();
    spec.theme.background = Some(ChromeColor::Spec("#101010".into()));
    let img = image::load_from_memory(&render_png(&build(&spec).unwrap(), 96).unwrap())
        .unwrap()
        .to_rgb8();
    let p = img.get_pixel(1, 1).0;
    assert!(p[0] < 30, "dark background canvas renders dark");
}

#[test]
fn png_transparent_canvas_with_white_panel() {
    // The notebook scenario: a blanked canvas over a white panel —
    // the margins stay transparent while the panel renders opaque
    // white, so the figure floats over any document background.
    let mut spec = scatter_spec();
    spec.theme.background = Some(ChromeColor::Blank);
    spec.theme.panel_bg = Some(ChromeColor::Spec("#FFFFFF".into()));
    let built = build(&spec).unwrap();
    let png = render_png(&built, 96).unwrap();
    let img = image::load_from_memory(&png).unwrap().to_rgba8();
    let (w, h) = (img.width(), img.height());
    let p = img.get_pixel(1, 1).0;
    assert_eq!(p[3], 0, "canvas margin is transparent");
    // The panel occupies most of the canvas: fully opaque white
    // pixels must exist in quantity.
    let mut white = 0;
    let mut transparent = 0;
    for y in 0..h {
        for x in 0..w {
            let p = img.get_pixel(x, y).0;
            if p[3] == 0 {
                transparent += 1;
            } else if p[3] == 255 && p[0] == 255 && p[1] == 255 && p[2] == 255 {
                white += 1;
            }
        }
    }
    assert!(transparent > (w * h) / 20, "margins are transparent");
    assert!(white > (w * h) / 20, "panel renders opaque white");
}

#[test]
fn png_opaque_canvas_keeps_the_rgb_fast_path() {
    // The default theme keeps the historical opaque RGB pipeline.
    let built = build(&scatter_spec()).unwrap();
    let png = render_png(&built, 96).unwrap();
    let img = image::load_from_memory(&png).unwrap();
    assert_eq!(img.color(), image::ColorType::Rgb8);
    let img = img.to_rgb8();
    let p = img.get_pixel(1, 1).0;
    assert!(p[0] > 250 && p[1] > 250 && p[2] > 250, "white canvas");
}

#[test]
fn svg_tick_marks_render_on_both_axes() {
    // Tick marks are small filled chrome-colored dashes: x ticks hang
    // below the panel edge, y ticks stick out left of it. They must
    // stay visible on any background (a zero-width stroked rect —
    // the old x-tick form — renders as an invisible hairline).
    let built = build(&scatter_spec()).unwrap();
    let svg = render_svg(&built, false).unwrap();
    let count_marks = |w_max: u32, h_max: u32| -> usize {
        let mut n = 0;
        for chunk in svg.split("<rect").skip(1) {
            let tag = chunk.split("/>").next().unwrap_or("");
            let attr = |name: &str| -> Option<u32> {
                let i = tag.find(name)?;
                let rest = &tag[i + name.len()..];
                let rest = rest.trim_start_matches(['=', '"']);
                let end = rest.find('"')?;
                rest[..end].parse::<u32>().ok()
            };
            let (Some(w), Some(h)) = (attr("width=\""), attr("height=\"")) else {
                continue;
            };
            if w <= w_max && h <= h_max && tag.contains("fill=\"#000000\"") {
                n += 1;
            }
        }
        n
    };
    // x ticks: ~2 wide × 4 tall; y ticks: ~4 wide × 2 tall.
    assert!(
        count_marks(3, 5) >= 3,
        "expected x-axis tick marks in the SVG"
    );
    assert!(
        count_marks(5, 3) >= 3,
        "expected y-axis tick marks in the SVG"
    );
}

#[test]
fn svg_axis_lines_render_on_both_axes() {
    // The axis "spines": a 1px line along the bottom panel edge and
    // one along the left edge, in the chrome text color (black by
    // default) — visible even on a white/transparent background.
    let built = build(&scatter_spec()).unwrap();
    let svg = render_svg(&built, false).unwrap();
    let long_black = |horizontal: bool| -> bool {
        for chunk in svg.split("<rect").skip(1) {
            let tag = chunk.split("/>").next().unwrap_or("");
            if !tag.contains("fill=\"#000000\"") {
                continue;
            }
            let num = |name: &str| -> Option<u32> {
                let i = tag.find(name)?;
                let rest = tag[i + name.len()..].trim_start_matches(['=', '"']);
                let end = rest.find('"')?;
                rest[..end].parse::<u32>().ok()
            };
            let (Some(w), Some(h)) = (num("width=\""), num("height=\"")) else {
                continue;
            };
            if horizontal && h <= 2 && w >= 50 {
                return true;
            }
            if !horizontal && w <= 2 && h >= 50 {
                return true;
            }
        }
        false
    };
    assert!(long_black(true), "no x axis line (long thin black rect)");
    assert!(long_black(false), "no y axis line (tall thin black rect)");
}

/// The axis bars in an SVG: (width, height) of every long thin black
/// rect (one per spine; tick marks are short and excluded).
fn axis_bars(svg: &str) -> Vec<(u32, u32)> {
    let mut bars = Vec::new();
    for chunk in svg.split("<rect").skip(1) {
        let tag = chunk.split("/>").next().unwrap_or("");
        if !tag.contains("fill=\"#000000\"") {
            continue;
        }
        let num = |name: &str| -> Option<u32> {
            let i = tag.find(name)?;
            let rest = tag[i + name.len()..].trim_start_matches(['=', '"']);
            let end = rest.find('"')?;
            rest[..end].parse::<u32>().ok()
        };
        let (Some(w), Some(h)) = (num("width=\""), num("height=\"")) else {
            continue;
        };
        if (h <= 8 && w >= 50) || (w <= 8 && h >= 50) {
            bars.push((w, h));
        }
    }
    bars
}

#[test]
fn svg_theme_axis_line_size_zero_removes_bars() {
    let mut spec = scatter_spec();
    spec.theme.axis_line_size = Some(0.0);
    let built = build(&spec).unwrap();
    let svg = render_svg(&built, false).unwrap();
    assert!(
        axis_bars(&svg).is_empty(),
        "axis_line_size=0 must remove the axis bars: {svg}"
    );
}

#[test]
fn svg_theme_axis_line_size_sets_thickness() {
    let mut spec = scatter_spec();
    spec.theme.axis_line_size = Some(3.0);
    let built = build(&spec).unwrap();
    let svg = render_svg(&built, false).unwrap();
    let bars = axis_bars(&svg);
    assert!(
        bars.iter()
            .any(|&(w, h)| (h == 3 && w >= 50) || (w == 3 && h >= 50)),
        "axis_line_size=3 must draw 3px bars, got {bars:?}"
    );
}

/// Filled black tick marks: (width, height) pairs — small black
/// rects (the bars are long, gridlines are white strokes).
fn tick_marks(svg: &str) -> Vec<(u32, u32)> {
    let mut ticks = Vec::new();
    for chunk in svg.split("<rect").skip(1) {
        let tag = chunk.split("/>").next().unwrap_or("");
        if !tag.contains("fill=\"#000000\"") {
            continue;
        }
        let num = |name: &str| -> Option<u32> {
            let i = tag.find(name)?;
            let rest = tag[i + name.len()..].trim_start_matches(['=', '"']);
            let end = rest.find('"')?;
            rest[..end].parse::<u32>().ok()
        };
        let (Some(w), Some(h)) = (num("width=\""), num("height=\"")) else {
            continue;
        };
        if w <= 8 && h <= 8 {
            ticks.push((w, h));
        }
    }
    ticks
}

#[test]
fn svg_theme_tick_size_and_length() {
    // Zero thickness (or zero length) removes the tick marks.
    for zero_field in ["axis_tick_size", "axis_tick_length"] {
        let mut spec = scatter_spec();
        match zero_field {
            "axis_tick_size" => spec.theme.axis_tick_size = Some(0.0),
            _ => spec.theme.axis_tick_length = Some(0.0),
        }
        let built = build(&spec).unwrap();
        let svg = render_svg(&built, false).unwrap();
        assert!(
            tick_marks(&svg).is_empty(),
            "{zero_field}=0 must remove the tick marks: {svg}"
        );
    }
    // A 5px tick thickness renders 5px-thick marks.
    let mut spec = scatter_spec();
    spec.theme.axis_tick_size = Some(5.0);
    let built = build(&spec).unwrap();
    let svg = render_svg(&built, false).unwrap();
    assert!(
        tick_marks(&svg)
            .iter()
            .any(|&(w, h)| (w, h) == (5, 4) || (w, h) == (4, 5)),
        "axis_tick_size=5 must draw 5px-thick marks"
    );
}

/// The panel background rect (w, h).
fn panel_rect(svg: &str) -> (u32, u32) {
    for chunk in svg.split("<rect").skip(1) {
        let tag = chunk.split("/>").next().unwrap_or("");
        if !tag.contains("fill=\"#EBF0F5\"") {
            continue;
        }
        let num = |name: &str| -> Option<u32> {
            let i = tag.find(name)?;
            let rest = tag[i + name.len()..].trim_start_matches(['=', '"']);
            let end = rest.find('"')?;
            rest[..end].parse::<u32>().ok()
        };
        if let (Some(w), Some(h)) = (num("width=\""), num("height=\"")) {
            if w > 100 && h > 100 {
                return (w, h);
            }
        }
    }
    (0, 0)
}

#[test]
fn svg_theme_plot_margin_reserves_padding() {
    let default = panel_rect(&render_svg(&build(&scatter_spec()).unwrap(), false).unwrap());
    let mut spec = scatter_spec();
    spec.theme.plot_margin = Some(40.0);
    let padded = panel_rect(&render_svg(&build(&spec).unwrap(), false).unwrap());
    assert!(
        padded.0 < default.0 && padded.1 < default.1,
        "plot_margin=40 must shrink the panel on both axes: {default:?} -> {padded:?}"
    );
}

#[test]
fn svg_theme_tick_label_margin_reserves_band() {
    let default = panel_rect(&render_svg(&build(&scatter_spec()).unwrap(), false).unwrap());
    // Both axis bands grow by the margin delta (6 -> 20): the panel
    // loses 14px of extent on both axes (the scatter has ticks on
    // both).
    let mut spec = scatter_spec();
    spec.theme.tick_label_margin = Some(20.0);
    let shifted = panel_rect(&render_svg(&build(&spec).unwrap(), false).unwrap());
    assert_eq!(
        shifted,
        (default.0 - 14, default.1 - 14),
        "both axis bands must grow by the tick label margin delta"
    );
}

#[test]
fn svg_theme_grid_size() {
    // Zero thickness removes the gridlines (white strokes).
    let mut spec = scatter_spec();
    spec.theme.grid_size = Some(0.0);
    let built = build(&spec).unwrap();
    let svg = render_svg(&built, false).unwrap();
    assert!(
        !svg.contains("stroke=\"#FFFFFF\""),
        "grid_size=0 must remove the gridlines: {svg}"
    );
    // Default keeps them.
    let built = build(&scatter_spec()).unwrap();
    let svg = render_svg(&built, false).unwrap();
    assert!(svg.contains("stroke=\"#FFFFFF\""));
}

#[test]
fn svg_colored_points_and_legend() {
    let mut spec = scatter_spec();
    spec.mapping.set(Aesthetic::Color, "g");
    let built = build(&spec).unwrap();
    let svg = render_svg(&built, false).unwrap();
    assert!(svg.contains("<svg"));
    // Legend title from the variable name.
    assert!(text_content(&svg, "g"));
}

#[test]
fn svg_bar_identity() {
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
        layers: vec![
            Layer::new(Geom::new(crate::geom::GeomKind::Bar))
                .with_stat(crate::stat::StatKind::Identity),
        ],
        ..PlotSpec::default()
    };
    let built = build(&spec).unwrap();
    let svg = render_svg(&built, false).unwrap();
    assert!(svg.contains("rect"));
}

#[test]
fn svg_faceted_two_panels() {
    let mut spec = scatter_spec();
    spec.mapping.set(Aesthetic::Color, "g");
    spec.facet = crate::facet::Facet::Wrap {
        vars: vec!["g".into()],
        ncol: Some(2),
        nrow: None,
    };
    let built = build(&spec).unwrap();
    let svg = render_svg(&built, false).unwrap();
    // Strip labels for the two levels.
    assert!(text_content(&svg, "a"));
    assert!(text_content(&svg, "b"));
}

#[test]
fn svg_polar_pie_shape() {
    // Stacked pie comes in M4; here verify polar point transform works.
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![0.0, 0.25, 0.5])),
        ("y".into(), Column::float(vec![0.5, 0.8, 1.0])),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");
    let spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(crate::geom::GeomKind::Point))],
        coord: crate::coord::Coord::polar_y(),
        ..PlotSpec::default()
    };
    let built = build(&spec).unwrap();
    let svg = render_svg(&built, false).unwrap();
    assert!(svg.contains("circle"));
    assert!(svg.contains("<svg"));
}

#[test]
fn title_and_labels_appear() {
    let mut spec = scatter_spec();
    spec.labels = PlotLabels {
        title: Some("Test Title".into()),
        x: Some("Custom X".into()),
        y: Some("Custom Y".into()),
    };
    let built = build(&spec).unwrap();
    let svg = render_svg(&built, false).unwrap();
    assert!(text_content(&svg, "Test Title"));
    assert!(text_content(&svg, "Custom X"));
    assert!(text_content(&svg, "Custom Y"));
}

#[test]
fn text_geom_renders_labels() {
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![1.0, 2.0])),
        ("y".into(), Column::float(vec![2.0, 3.0])),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");
    mapping.set(Aesthetic::Label, Value::Str("Kowno".into()));
    let spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(crate::geom::GeomKind::Text))],
        ..PlotSpec::default()
    };
    let built = build(&spec).unwrap();
    let svg = render_svg(&built, false).unwrap();
    assert!(text_content(&svg, "Kowno"));
}

/// A tiny 2x2 PNG for the image-geom tests.
fn tiny_png() -> Vec<u8> {
    let img = image::RgbImage::from_pixel(2, 2, image::Rgb([200, 30, 30]));
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageOutputFormat::Png,
        )
        .unwrap();
    bytes
}

fn raster_spec() -> PlotSpec {
    // A 2x2 categorical grid with a continuous fill (heatmap shape).
    let data = Data::from_columns(vec![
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
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "gx");
    mapping.set(Aesthetic::Y, "gy");
    mapping.set(Aesthetic::Fill, "v");
    PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(crate::geom::GeomKind::Raster))],
        ..PlotSpec::default()
    }
}

#[test]
fn svg_raster_renders_rect_cells() {
    let built = build(&raster_spec()).unwrap();
    let svg = render_svg(&built, false).unwrap();
    assert!(svg.contains("<svg"));
    assert!(svg.contains("<rect"));
}

#[test]
fn png_raster_is_valid_png() {
    let built = build(&raster_spec()).unwrap();
    let png = render_png(&built, 96).unwrap();
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
}

#[test]
fn svg_annotate_image_embeds_image() {
    let mut spec = scatter_spec();
    spec.images.push(crate::build::ImageSpec {
        data: tiny_png().into(),
        xmin: 1.0,
        xmax: 9.0,
        ymin: 1.0,
        ymax: 80.0,
    });
    let built = build(&spec).unwrap();
    let svg = render_svg(&built, false).unwrap();
    // plotters-svg with its image feature embeds the bitmap directly.
    assert!(svg.contains("<image"));
}

#[test]
fn png_annotate_image_is_valid_png() {
    let mut spec = scatter_spec();
    spec.images.push(crate::build::ImageSpec {
        data: tiny_png().into(),
        xmin: 1.0,
        xmax: 9.0,
        ymin: 1.0,
        ymax: 80.0,
    });
    let built = build(&spec).unwrap();
    let png = render_png(&built, 96).unwrap();
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
}

/// Decoded IHDR width/height of a PNG byte buffer.
fn png_dims(png: &[u8]) -> (u32, u32) {
    // IHDR starts at byte 16; width and height are big-endian u32s.
    let w = u32::from_be_bytes(png[16..20].try_into().unwrap());
    let h = u32::from_be_bytes(png[20..24].try_into().unwrap());
    (w, h)
}

/// PDF page size in pt from the `/MediaBox [0 0 W H]` entry.
fn pdf_page_pt(pdf: &[u8]) -> (u32, u32) {
    let text = String::from_utf8_lossy(pdf);
    let pos = text
        .find("/MediaBox [0 0")
        .unwrap_or_else(|| panic!("pdf has no MediaBox: {text}"));
    let mut nums = text[pos + 14..].split_whitespace();
    let w = nums.next().unwrap().parse::<u32>().unwrap();
    let h = nums.next().unwrap().trim_end_matches(']').parse().unwrap();
    (w, h)
}

#[test]
fn pdf_is_single_page_at_physical_size() {
    let mut spec = scatter_spec();
    spec.width = 800;
    spec.height = 600;
    let built = build(&spec).unwrap();
    let pdf = render_pdf(&built).unwrap();
    assert!(pdf.starts_with(b"%PDF-1."));
    assert!(pdf.windows(5).any(|w| w == b"%%EOF"));
    // 800×600 px at the 96 dpi reference → 600×450 pt = px/96 inch.
    assert_eq!(pdf_page_pt(&pdf), (600, 450));
    let mut small_spec = scatter_spec();
    small_spec.width = 400;
    small_spec.height = 300;
    let small = render_pdf(&build(&small_spec).unwrap()).unwrap();
    assert_eq!(pdf_page_pt(&small), (300, 225));
}

/// Extract the pHYs chunk's pixels-per-unit values, if present.
fn png_phys(png: &[u8]) -> Option<(u32, u32, u8)> {
    let mut i = 8;
    while i + 8 <= png.len() {
        let len = u32::from_be_bytes(png[i..i + 4].try_into().unwrap()) as usize;
        let kind = &png[i + 4..i + 8];
        if kind == b"pHYs" {
            let x = u32::from_be_bytes(png[i + 8..i + 12].try_into().unwrap());
            let y = u32::from_be_bytes(png[i + 12..i + 16].try_into().unwrap());
            return Some((x, y, png[i + 16]));
        }
        i += 12 + len;
    }
    None
}

#[test]
fn png_default_dpi_keeps_dims() {
    let built = build(&scatter_spec()).unwrap();
    let png = render_png(&built, 96).unwrap();
    assert_eq!(png_dims(&png), (built.width, built.height));
    // 96 dpi → 3780 px per meter (96 × 39.3701).
    assert_eq!(png_phys(&png), Some((3780, 3780, 1)));
}

#[test]
fn png_dpi_scales_dims_and_physical_size_stays() {
    let built = build(&scatter_spec()).unwrap();
    let png96 = render_png(&built, 96).unwrap();
    let png300 = render_png(&built, 300).unwrap();
    let (w96, _h96) = png_dims(&png96);
    let (w300, h300) = png_dims(&png300);
    assert_eq!(w300, ((built.width as f64) * 300.0 / 96.0).round() as u32);
    assert_eq!(h300, ((built.height as f64) * 300.0 / 96.0).round() as u32);
    // Physical size is unchanged: w/dpi must agree.
    assert!(
        ((w300 as f64 / 300.0) - (w96 as f64 / 96.0)).abs() < 1e-6,
        "physical width drifted"
    );
    assert_eq!(png_phys(&png300), Some((11811, 11811, 1)));
}

#[test]
fn png_dpi_zero_is_rejected() {
    let built = build(&scatter_spec()).unwrap();
    assert!(render_png(&built, 0).is_err());
}

/// plotters-svg writes font-size as the plotters px size ÷ 1.24.
fn svg_font_size(px: f64) -> String {
    format!("font-size=\"{}\"", px / 1.24)
}

#[test]
fn theme_changes_svg_font_sizes() {
    let mut spec = scatter_spec();
    spec.labels = PlotLabels {
        title: Some("T".into()),
        x: Some("X".into()),
        y: Some("Y".into()),
    };
    spec.theme.base_size = 24.0;
    let built = build(&spec).unwrap();
    let svg = render_svg(&built, false).unwrap();
    assert!(svg.contains(&svg_font_size(36.0)), "title 1.5×24");
    assert!(svg.contains(&svg_font_size(22.0)), "ticks 0.9×24");
    assert!(svg.contains(&svg_font_size(26.0)), "axis title 1.1×24");
    // Family override reaches the SVG too.
    let mut spec2 = spec.clone();
    spec2.theme.family = "serif".into();
    let built2 = build(&spec2).unwrap();
    let svg2 = render_svg(&built2, false).unwrap();
    assert!(svg2.contains("font-family=\"serif\""));
}

#[test]
fn svg_physical_units_tag_root() {
    let built = build(&scatter_spec()).unwrap();
    let svg = render_svg(&built, true).unwrap();
    let wpt = built.width as f64 * 0.75;
    let hpt = built.height as f64 * 0.75;
    assert!(
        svg.contains(&format!("width=\"{wpt}pt\" height=\"{hpt}pt\"")),
        "physical root tag missing: {}",
        &svg[..svg.find('>').unwrap_or(0) + 1]
    );
    assert!(svg.contains(&format!("viewBox=\"0 0 {} {}\"", built.width, built.height)));
    // Logical output stays plain px.
    let logical = render_svg(&built, false).unwrap();
    assert!(logical.contains(&format!(
        "width=\"{}\" height=\"{}\"",
        built.width, built.height
    )));
}

#[test]
fn geom_text_default_follows_theme() {
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![1.0, 2.0])),
        ("y".into(), Column::float(vec![2.0, 3.0])),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");
    mapping.set(Aesthetic::Label, Value::Str("hi".into()));
    let mut spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(crate::geom::GeomKind::Text))],
        ..PlotSpec::default()
    };
    let built = build(&spec).unwrap();
    let svg = render_svg(&built, false).unwrap();
    assert!(svg.contains(&svg_font_size(11.0)));
    spec.theme.base_size = 20.0;
    let built = build(&spec).unwrap();
    let svg = render_svg(&built, false).unwrap();
    assert!(svg.contains(&svg_font_size(18.0)));
}

#[test]
fn explicit_geom_text_size_wins() {
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![1.0])),
        ("y".into(), Column::float(vec![2.0])),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");
    mapping.set(Aesthetic::Label, Value::Str("hi".into()));
    mapping.set(Aesthetic::Size, Value::Num(5.0));
    let spec = PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(Geom::new(crate::geom::GeomKind::Text))],
        ..PlotSpec::default()
    };
    let built = build(&spec).unwrap();
    let svg = render_svg(&built, false).unwrap();
    // Explicit size 5 → 5*3 = 15 px, untouched by the theme default.
    assert!(svg.contains(&svg_font_size(15.0)));
}

#[test]
fn glyph_stamp_matches_draw_glyph_geometry() {
    // Circle keeps rounded corners; square fills its bounding box.
    let circle = glyph_stamp(MarkerShape::Circle, 3.0, 0);
    let square = glyph_stamp(MarkerShape::Square, 3.0, 0);
    assert!(!circle.contains(&(3, 3)));
    assert!(circle.contains(&(3, 0)));
    assert!(square.contains(&(3, 3)) && square.contains(&(-3, -3)));
    assert_eq!(square.len(), 7 * 7);
    // Triangle: single top vertex at (0, -2r), full base at (±r, r).
    let tri = glyph_stamp(MarkerShape::Triangle, 3.0, 0);
    assert!(tri.contains(&(0, -6)) && !tri.contains(&(1, -6)));
    assert!(tri.contains(&(-3, 3)) && tri.contains(&(3, 3)));
    // Diamond: single-pixel vertical tips, horizontal tips at ±r.
    let dia = glyph_stamp(MarkerShape::Diamond, 3.0, 0);
    assert!(dia.contains(&(0, -6)) && dia.contains(&(0, 6)));
    assert!(!dia.contains(&(1, -6)) && !dia.contains(&(3, 1)));
    assert!(dia.contains(&(3, 0)));
    // Star: draw_glyph's first vertex points down (screen coords), so
    // the bottom spike holds (0, 5) while (1, 5) and the region above
    // the upper spikes stay empty.
    let star = glyph_stamp(MarkerShape::Star, 3.0, 0);
    assert!(star.contains(&(0, 5)));
    assert!(!star.contains(&(1, 5)));
    assert!(!star.contains(&(0, -5)));
    assert!(!star.iter().any(|&(dx, dy)| dx.abs() > 6 || dy.abs() > 6));
    // Cross: stroked polyline — on-arm pixels filled, off-arm empty.
    let cross = glyph_stamp(MarkerShape::Cross, 3.0, 2);
    assert!(cross.contains(&(0, 0)) && cross.contains(&(2, 2)) && cross.contains(&(3, 0)));
    assert!(!cross.contains(&(0, 2)));
    // Stroked (non-filled) square is a 1px boundary ring, not a body.
    let ring = glyph_stamp(MarkerShape::Square, 3.0, 1);
    assert!(ring.contains(&(3, 3)) && !ring.contains(&(2, 2)));
    assert_eq!(ring.len(), 4 * 7 - 4);
}
