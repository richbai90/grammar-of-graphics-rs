//! Tests for figure.

use super::*;
use crate::build::PlotLabels;
use crate::data::{Column, Data};
use crate::mapping::{Aesthetic, Mapping};

fn scatter_spec(width: u32, height: u32) -> PlotSpec {
    let mut spec = PlotSpec::default();
    spec.width = width;
    spec.height = height;
    spec
}

/// A scatter spec with a title so subplot text is visible.
fn titled_scatter_spec(width: u32, height: u32) -> PlotSpec {
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(vec![1.0, 2.0, 3.0, 4.0, 5.0])),
        ("y".into(), Column::float(vec![2.0, 1.5, 3.3, 3.0, 4.8])),
    ])
    .unwrap();
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");
    let mut spec = PlotSpec {
        data: std::sync::Arc::new(data),
        mapping,
        layers: vec![crate::layer::Layer::new(crate::geom::Geom::new(
            crate::geom::GeomKind::Point,
        ))],
        ..PlotSpec::default()
    };
    spec.width = width;
    spec.height = height;
    spec.labels = PlotLabels {
        title: Some("Sub".into()),
        ..PlotLabels::default()
    };
    spec
}

#[test]
fn grid_defaults_to_one_row() {
    let fig = FigureSpec {
        plots: vec![scatter_spec(1, 1); 3],
        ..FigureSpec::default()
    };
    assert_eq!(fig.grid(), (3, 1));
    let cells = fig.layout().unwrap();
    assert_eq!(cells.len(), 3);
    // Left to right, top aligned, same size.
    assert!(cells[0].y == cells[1].y && cells[1].y == cells[2].y);
    assert!(cells[0].x < cells[1].x && cells[1].x < cells[2].x);
    assert_eq!(cells[0].w, cells[1].w);
}

#[test]
fn ncol_wraps_into_rows() {
    let fig = FigureSpec {
        plots: vec![scatter_spec(1, 1); 5],
        ncol: Some(2),
        ..FigureSpec::default()
    };
    assert_eq!(fig.grid(), (2, 3));
    let cells = fig.layout().unwrap();
    assert_eq!(cells.len(), 5);
    assert_eq!(cells[0].y, cells[1].y);
    assert!(cells[1].y < cells[2].y);
}

#[test]
fn widths_weight_the_columns() {
    let fig = FigureSpec {
        plots: vec![scatter_spec(1, 1); 2],
        widths: vec![2.0, 1.0],
        ..FigureSpec::default()
    };
    let cells = fig.layout().unwrap();
    let flat = FigureSpec {
        plots: vec![scatter_spec(1, 1); 2],
        ..FigureSpec::default()
    }
    .layout()
    .unwrap();
    let split = flat[1].x - flat[0].x;
    let weighted = cells[1].x - cells[0].x;
    // The wide column takes ~2/3 of the span (minus the gap).
    assert!(
        weighted > split + 100,
        "weighted {weighted} vs flat {split}"
    );
}

#[test]
fn weights_validated() {
    let fig = FigureSpec {
        plots: vec![scatter_spec(1, 1); 2],
        widths: vec![1.0],
        ..FigureSpec::default()
    };
    assert!(fig.layout().is_err());
    let fig = FigureSpec {
        plots: vec![scatter_spec(1, 1); 2],
        heights: vec![1.0, 0.0],
        nrow: Some(2),
        ..FigureSpec::default()
    };
    assert!(fig.layout().is_err());
}

#[test]
fn figure_theme_reaches_subplots() {
    let mut fig = FigureSpec {
        plots: vec![titled_scatter_spec(1, 1); 2],
        ..FigureSpec::default()
    };
    fig.theme = Some(ThemeSpec {
        base_size: 24.0,
        ..ThemeSpec::default()
    });
    let svg = render_figure_svg(&fig, 900, 600, false).unwrap();
    // Subplot titles: 1.5 × 24 = 36 px.
    assert!(
        svg.contains(&format!("font-size=\"{}\"", 36.0 / 1.24)),
        "figure theme must propagate into subplots"
    );
    // Without a figure theme the subplot keeps its own default (18 px
    // title).
    let fig = FigureSpec {
        plots: vec![titled_scatter_spec(1, 1); 2],
        ..FigureSpec::default()
    };
    let svg = render_figure_svg(&fig, 900, 600, false).unwrap();
    assert!(svg.contains(&format!("font-size=\"{}\"", 18.0 / 1.24)));
}

#[test]
fn figure_theme_sizes_the_chrome() {
    let fig = FigureSpec {
        plots: vec![titled_scatter_spec(1, 1); 2],
        title: Some("Fig".into()),
        theme: Some(ThemeSpec {
            base_size: 24.0,
            ..ThemeSpec::default()
        }),
        ..FigureSpec::default()
    };
    let svg = render_figure_svg(&fig, 900, 600, false).unwrap();
    // Figure title at 1.2 × 24 and cells pushed down by the scaled
    // chrome margins.
    assert!(svg.contains("font-size=\"29\""), "figure title 1.2×24");
}

#[test]
fn figure_png_dpi_scales_dims() {
    let fig = FigureSpec {
        plots: vec![titled_scatter_spec(1, 1); 2],
        ..FigureSpec::default()
    };
    let png = render_figure_png(&fig, 900, 600, 300).unwrap();
    let w = u32::from_be_bytes(png[16..20].try_into().unwrap());
    let h = u32::from_be_bytes(png[20..24].try_into().unwrap());
    assert_eq!(w, ((900.0f64 * 300.0 / 96.0).round()) as u32);
    assert_eq!(h, ((600.0f64 * 300.0 / 96.0).round()) as u32);
    // pHYs: 300 dpi in px/m.
    let mut i = 8;
    let mut phys = None;
    while i + 8 <= png.len() {
        let len = u32::from_be_bytes(png[i..i + 4].try_into().unwrap()) as usize;
        if &png[i + 4..i + 8] == b"pHYs" {
            phys = Some((
                u32::from_be_bytes(png[i + 8..i + 12].try_into().unwrap()),
                png[i + 16],
            ));
            break;
        }
        i += 12 + len;
    }
    assert_eq!(phys, Some((11811, 1)));
}

#[test]
fn figure_png_blank_canvas_renders_transparent() {
    // A blanked figure background composites through the figure SVG,
    // so the whole sheet carries real alpha.
    let fig = FigureSpec {
        plots: vec![titled_scatter_spec(450, 300); 2],
        title: Some("Fig".into()),
        theme: Some(ThemeSpec {
            background: Some(crate::theme::ChromeColor::Blank),
            ..ThemeSpec::default()
        }),
        ..FigureSpec::default()
    };
    let png = render_figure_png(&fig, 900, 600, 96).unwrap();
    let color_type = image::load_from_memory(&png).unwrap().color();
    assert_eq!(color_type, image::ColorType::Rgba8, "alpha channel");
    let img = image::load_from_memory(&png).unwrap().to_rgba8();
    let (w, h) = (img.width(), img.height());
    let p = img.get_pixel(1, 1).0;
    assert_eq!(p[3], 0, "figure margin is transparent");
    // Chrome text still draws dark: the figure title sits centered
    // at the top of the canvas (glyph cores rasterize near-opaque).
    let mut opaque_dark = 0;
    for x in (w / 3)..(2 * w / 3) {
        for y in 0..(h / 10) {
            let p = img.get_pixel(x, y).0;
            if p[3] > 200 && p[0] < 120 && p[1] < 120 && p[2] < 120 {
                opaque_dark += 1;
            }
        }
    }
    assert!(opaque_dark > 0, "figure title text is visible");
}

#[test]
fn figure_png_transparent_subplot_composites_over_white() {
    // A subplot with a blanked canvas/panel renders transparent;
    // composited onto the default white figure canvas its empty
    // regions must show white — not the black an alpha-dropping
    // decode would produce.
    let mut transparent = titled_scatter_spec(450, 300);
    transparent.theme = ThemeSpec {
        background: Some(crate::theme::ChromeColor::Blank),
        panel_bg: Some(crate::theme::ChromeColor::Blank),
        ..ThemeSpec::default()
    };
    let fig = FigureSpec {
        plots: vec![transparent, titled_scatter_spec(450, 300)],
        ..FigureSpec::default()
    };
    let png = render_figure_png(&fig, 900, 600, 96).unwrap();
    let img = image::load_from_memory(&png).unwrap().to_rgb8();
    let h = img.height();
    // The outer margin of the white figure canvas.
    let p = img.get_pixel(1, 1).0;
    assert!(p[0] > 250, "figure margin stays white");
    // The first subplot's bottom-left corner (inside its cell, in
    // its blanked canvas' margin band) composites to white.
    let p = img.get_pixel(10, h - 10).0;
    assert!(
        p[0] > 250 && p[1] > 250 && p[2] > 250,
        "transparent subplot region shows the white figure canvas, got {p:?}"
    );
}

#[test]
fn figure_svg_physical_units() {
    let fig = FigureSpec {
        plots: vec![titled_scatter_spec(1, 1); 2],
        ..FigureSpec::default()
    };
    let svg = render_figure_svg(&fig, 900, 600, true).unwrap();
    assert!(svg.contains("width=\"675pt\" height=\"450pt\""));
    assert!(svg.contains("viewBox=\"0 0 900 600\""));
    let logical = render_figure_svg(&fig, 900, 600, false).unwrap();
    assert!(logical.contains("width=\"900\" height=\"600\""));
    assert!(!logical.contains("pt\""));
}

#[test]
fn figure_pdf_is_single_page_at_physical_size() {
    let fig = FigureSpec {
        plots: vec![titled_scatter_spec(1, 1); 2],
        ..FigureSpec::default()
    };
    let pdf = render_figure_pdf(&fig, 900, 600).unwrap();
    assert!(pdf.starts_with(b"%PDF-1."));
    let text = String::from_utf8_lossy(&pdf);
    let pos = text.find("/MediaBox [0 0").expect("pdf MediaBox");
    let mut nums = text[pos + 14..].split_whitespace();
    let w: u32 = nums.next().unwrap().parse().unwrap();
    let h: u32 = nums.next().unwrap().trim_end_matches(']').parse().unwrap();
    // 900×600 px → 675×450 pt = px/96 inch.
    assert_eq!((w, h), (675, 450));
}
