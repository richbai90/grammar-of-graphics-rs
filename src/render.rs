//! Render built plots to SVG, PNG, and PDF.

mod cells;
mod dense_points;
mod guides;
mod images;
mod layout;
mod marks;
mod output;
mod paths;

use cells::*;
use dense_points::*;
use guides::*;
use images::*;
use layout::*;
use marks::*;
pub(crate) use output::{
    canvas_is_transparent, encode_png, rasterize_png, render_png_at, svg_to_pdf,
};
pub use output::{render_pdf, render_png, render_svg};
use paths::*;

use std::collections::HashMap;

use plotters::coord::Shift;
use plotters::element::BitMapElement;
use plotters::prelude::*;
use plotters::style::text_anchor::{HPos, Pos, VPos};

use crate::build::{BuiltLayer, BuiltPlot, Legend, LegendEntry, MappedData};
use crate::coord::{Coord, ThetaAxis};
use crate::error::{GogError, GogResult};
use crate::facet::Facet;
use crate::mapping::Aesthetic;
use crate::scale::{LineType, MarkerShape, Rgba, guide_breaks};
#[cfg(test)]
use crate::theme::ChromeColor;
use crate::theme::ThemeSpec;

/// Reference density: a dpi of 96 reproduces today's output exactly.
const REF_DPI: f64 = 96.0;

/// Scale a hardcoded stroke width by the plot's stroke scale, clamped to
/// ≥ 1 px.
fn stroke_w(w: u32, scale: f64) -> u32 {
    ((w as f64 * scale).round().max(1.0)) as u32
}

/// Scale a pixel dimension, rejecting overflow (dpi² pixel growth is
/// bounded by the dpi cap in the bindings).
fn scale_dim(v: u32, scale: f64) -> GogResult<u32> {
    let out = v as f64 * scale;
    if !out.is_finite() || out > u32::MAX as f64 {
        return Err(GogError::Spec(format!(
            "scaled canvas dimension overflows: {v} × {scale}"
        )));
    }
    Ok((out.round().max(1.0)) as u32)
}

/// Resolve the theme's panel background as an sRGB triple for the
/// offscreen RGB buffers (image blits, dense tile rasterization).
/// A blanked or fully transparent panel fill resolves to white in RGB
/// buffers (they cannot represent transparency; SVG output skips the
/// fill entirely).
fn panel_bg_rgb(theme: &ThemeSpec) -> [u8; 3] {
    let [r, g, b, _] = theme
        .panel_bg()
        .map(|c| if c[3] <= 0.0 { [1.0, 1.0, 1.0, 1.0] } else { c })
        .unwrap_or([1.0, 1.0, 1.0, 1.0]);
    [
        (r * 255.0).round() as u8,
        (g * 255.0).round() as u8,
        (b * 255.0).round() as u8,
    ]
}
const GEOM_DEFAULT_COLOR: Rgba = [0.35, 0.35, 0.35, 1.0];

/// The historical canvas color; opaque bitmap renders (the RGB backend
/// cannot represent transparency) fall back to it for a blanked or fully
/// transparent background. Transparent-canvas PNGs render through the
/// SVG instead and never reach the fallback.
const CANVAS_WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];

fn rgb(c: Rgba) -> RGBAColor {
    RGBAColor(
        (c[0] * 255.0) as u8,
        (c[1] * 255.0) as u8,
        (c[2] * 255.0) as u8,
        c[3],
    )
}

fn style_fill(c: RGBAColor) -> ShapeStyle {
    ShapeStyle {
        color: c,
        filled: true,
        stroke_width: 1,
    }
}

fn style_stroke(c: RGBAColor, w: u32) -> ShapeStyle {
    ShapeStyle {
        color: c,
        filled: false,
        stroke_width: w,
    }
}

/// Panel pixel rect.
#[derive(Debug, Clone, Copy)]
struct PanelRect {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

/// Points beyond this threshold use the manual pixel fast path on the
/// bitmap backend (plotters' per-element cost dominates for huge scatters).
const HEAVY_POINTS: usize = 100_000;

fn draw_plot<DB: DrawingBackend>(
    root: &DrawingArea<DB, Shift>,
    built: &BuiltPlot,
    skip_heavy_points: bool,
    opaque_canvas: bool,
) -> GogResult<()> {
    // Canvas behind the margins and axis chrome (theme `background`).
    // A blanked background leaves SVG transparent, but an opaque bitmap
    // buffer starts black, so it must fill white — otherwise black axis
    // text and ticks vanish into the canvas (PNG has no alpha channel).
    // A fully transparent background color resolves the same way.
    let canvas = built
        .theme
        .background()
        .map(|c| {
            if opaque_canvas && c[3] <= 0.0 {
                CANVAS_WHITE
            } else {
                c
            }
        })
        .or_else(|| opaque_canvas.then_some(CANVAS_WHITE));
    if let Some(bg) = canvas {
        root.fill(&rgb(bg)).map_err(backend_err)?;
    }

    let theme = &built.theme;
    let family = theme.family.as_str();
    let m = theme.metrics();
    let text_c = rgb(theme.text().unwrap_or([0.0, 0.0, 0.0, 0.0])); // blanked text renders transparent
    let panels = compute_layout(built);
    let imgs = build_image_store(built)?;

    // Title.
    if let Some(title) = &built.labels.title {
        let style = (family, theme.title_size())
            .into_text_style(&root.dim_in_pixel())
            .pos(Pos::new(HPos::Center, VPos::Top))
            .color(&text_c);
        root.draw(&Text::new(
            title.clone(),
            ((root.dim_in_pixel().0 as i32) / 2, m.margin as i32),
            style,
        ))
        .map_err(backend_err)?;
    }

    // Panels: background + grid + geoms, drawn in absolute coordinates.
    for (pi, pr) in panels.iter().enumerate() {
        draw_panel(root, built, pi, pr, skip_heavy_points, opaque_canvas, &imgs)?;
    }

    // Facet strip labels: grid puts column labels on top and row labels on
    // the right (ggplot2 style); wrap joins all labels above the panel.
    if built.panels.len() > 1 {
        let (row_vars, col_vars) = match &built.facet {
            Facet::Grid { rows, cols } => (rows.len(), cols.len()),
            _ => (0, 0),
        };
        let is_grid = row_vars > 0 || col_vars > 0;
        for (pi, pr) in panels.iter().enumerate() {
            let labels = &built.panels[pi].labels;
            if labels.is_empty() {
                continue;
            }
            if is_grid && row_vars > 0 && col_vars > 0 && labels.len() >= 2 {
                // Labels are ordered [row..., col...].
                let (row_labels, col_labels) = labels.split_at(row_vars.min(labels.len()));
                let col_style = (family, theme.strip_text_size())
                    .into_text_style(&root.dim_in_pixel())
                    .pos(Pos::new(HPos::Center, VPos::Bottom))
                    .color(&text_c);
                root.draw(&Text::new(
                    col_labels.join(" "),
                    (pr.x + (pr.w as i32) / 2, pr.y - 2),
                    col_style,
                ))
                .map_err(backend_err)?;
                let row_style = (family, theme.strip_text_size())
                    .into_text_style(&root.dim_in_pixel())
                    .pos(Pos::new(HPos::Left, VPos::Center))
                    .color(&text_c);
                root.draw(&Text::new(
                    row_labels.join(" "),
                    (pr.x + pr.w as i32 + 4, pr.y + (pr.h as i32) / 2),
                    row_style,
                ))
                .map_err(backend_err)?;
            } else {
                let style = (family, theme.strip_text_size())
                    .into_text_style(&root.dim_in_pixel())
                    .pos(Pos::new(HPos::Center, VPos::Bottom))
                    .color(&text_c);
                root.draw(&Text::new(
                    labels.join(" "),
                    (pr.x + (pr.w as i32) / 2, pr.y - 2),
                    style,
                ))
                .map_err(backend_err)?;
            }
        }
    }

    draw_axes(root, built, &panels)?;

    if !built.legends.is_empty() {
        draw_legends(root, built)?;
    }

    Ok(())
}

fn draw_panel<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    built: &BuiltPlot,
    pi: usize,
    pr: &PanelRect,
    skip_heavy_points: bool,
    opaque_canvas: bool,
    imgs: &ImageStore,
) -> GogResult<()> {
    let ss = built.stroke_scale;
    // Panel background (theme `panel_bg`); blanked themes skip the fill.
    // On opaque bitmaps a fully transparent fill is skipped too — the
    // canvas below shows through, which is what transparency means there
    // (plotters' bitmap fill ignores alpha and would paint black).
    let panel_fill = built
        .theme
        .panel_bg()
        .filter(|c| !(opaque_canvas && c[3] <= 0.0));
    if let Some(bg) = panel_fill {
        panel
            .draw(&Rectangle::new(
                [(pr.x, pr.y), (pr.x + pr.w as i32, pr.y + pr.h as i32)],
                style_fill(rgb(bg)),
            ))
            .map_err(backend_err)?;
    }

    // Grid lines from scale breaks (theme `grid`; white on the grey
    // panel by default). A blanked grid draws nothing, and so does a
    // zero `grid_size` (the theme's gridline thickness override; unset
    // keeps the historical 1 px stroke at the render density).
    let grid_w = match built.theme.grid_size {
        Some(v) => v.round().max(0.0) as u32,
        None => stroke_w(1, ss),
    };
    let grid = (grid_w > 0)
        .then(|| built.theme.grid().map(|c| style_stroke(rgb(c), grid_w)))
        .flatten();
    if let Some(grid) = grid {
        for (aes, vertical) in [(Aesthetic::X, true), (Aesthetic::Y, false)] {
            if let Some(scale) = built.scales.get(aes) {
                for brk in guide_breaks(scale) {
                    let off = (brk.pos * if vertical { pr.w } else { pr.h } as f64) as i32;
                    if vertical {
                        let x = pr.x + off;
                        panel
                            .draw(&Rectangle::new(
                                [(x, pr.y), (x + grid_w as i32, pr.y + pr.h as i32)],
                                grid,
                            ))
                            .map_err(backend_err)?;
                    } else {
                        let y = pr.y + pr.h as i32 - off;
                        panel
                            .draw(&Rectangle::new(
                                [(pr.x, y), (pr.x + pr.w as i32, y + grid_w as i32)],
                                grid,
                            ))
                            .map_err(backend_err)?;
                    }
                }
            }
        }
    }

    let tf = panel_transform(built, pr);
    // Image annotations sit under every layer (ggplot2 annotation
    // semantics: annotation_raster below the data).
    if !built.images.is_empty() {
        for (im, img) in built.images.iter().zip(&imgs.annotations) {
            let (ax0, ay0) = tf.point(im.x0, im.y0, pr);
            let (ax1, ay1) = tf.point(im.x1, im.y1, pr);
            let (left, right) = (ax0.min(ax1), ax0.max(ax1));
            let (top, bot) = (ay0.min(ay1), ay0.max(ay1));
            blit_image(
                panel,
                img,
                left,
                top,
                (right - left).max(1) as u32,
                (bot - top).max(1) as u32,
                1.0,
                panel_bg_rgb(&built.theme),
            )?;
        }
    }
    for (li, layer) in built.layers.iter().enumerate() {
        if skip_heavy_points && is_heavy_layer(built, li) {
            continue;
        }
        if let Some(md) = layer.panels.get(pi).and_then(|p| p.as_ref()) {
            draw_layer(panel, layer, md, &tf, pr, imgs, &built.theme, ss)?;
        }
    }
    Ok(())
}

/// Coordinate mapping for a panel: normalized units → pixel offsets inside
/// the panel rect. Polar coords reshape positions AND geoms (paper §3.3);
/// the semi-log coord applies a log transform at DRAW time (paper §6.3:
/// "transformations with the coord system occur as the very last step, and
/// they affect the geoms: a straight line becomes a curve").
#[derive(Debug, Clone, Copy)]
enum PanelTransform {
    Cartesian,
    Polar {
        theta_is_x: bool,
        start: f64,
        direction: f64,
    },
    /// Draw-time log on one or both axes: normalized position p recovers
    /// the data value v = lo + p·span, then re-normalizes through log(v).
    LogCartesian {
        log_x: bool,
        log_y: bool,
        lo_lin_x: f64,
        span_lin_x: f64,
        lo_log_x: f64,
        span_log_x: f64,
        lo_lin_y: f64,
        span_lin_y: f64,
        lo_log_y: f64,
        span_log_y: f64,
    },
}

fn panel_transform(built: &BuiltPlot, _pr: &PanelRect) -> PanelTransform {
    match built.coord {
        Coord::Cartesian => PanelTransform::Cartesian,
        Coord::Polar {
            theta,
            start,
            direction,
            ..
        } => PanelTransform::Polar {
            theta_is_x: theta == ThetaAxis::X,
            start: start.to_radians(),
            direction,
        },
        Coord::SemiLog { log_x, log_y, base } => {
            let lb = base.ln();
            let (lo_x, hi_x) = built
                .scales
                .get(Aesthetic::X)
                .map(|s| s.range())
                .unwrap_or((0.0, 1.0));
            let (lo_y, hi_y) = built
                .scales
                .get(Aesthetic::Y)
                .map(|s| s.range())
                .unwrap_or((0.0, 1.0));
            let loggable_x = log_x && lo_x > 0.0 && hi_x > lo_x;
            let loggable_y = log_y && lo_y > 0.0 && hi_y > lo_y;
            PanelTransform::LogCartesian {
                log_x,
                log_y,
                lo_lin_x: lo_x,
                span_lin_x: hi_x - lo_x,
                lo_log_x: if loggable_x { lb } else { 0.0 },
                span_log_x: if loggable_x { hi_x.ln() - lb } else { 1.0 },
                lo_lin_y: lo_y,
                span_lin_y: hi_y - lo_y,
                lo_log_y: if loggable_y { lb } else { 0.0 },
                span_log_y: if loggable_y { hi_y.ln() - lb } else { 1.0 },
            }
        }
    }
}

impl PanelTransform {
    /// Normalized panel units → absolute pixel coordinates (screen space,
    /// y down), inside `pr`.
    fn point(&self, nx: f64, ny: f64, pr: &PanelRect) -> (i32, i32) {
        let (w, h) = (pr.w, pr.h);
        match self {
            PanelTransform::Cartesian => (
                pr.x + (nx * w as f64) as i32,
                pr.y + h as i32 - (ny * h as f64) as i32,
            ),
            PanelTransform::Polar {
                theta_is_x,
                start,
                direction,
            } => {
                let (tp, rp) = if *theta_is_x { (nx, ny) } else { (ny, nx) };
                let theta = *start + *direction * tp * std::f64::consts::TAU;
                let r = rp * (w.min(h) as f64) / 2.0;
                let cx = pr.x as f64 + w as f64 / 2.0;
                let cy = pr.y as f64 + h as f64 / 2.0;
                ((cx + r * theta.cos()) as i32, (cy - r * theta.sin()) as i32)
            }
            PanelTransform::LogCartesian {
                log_x,
                log_y,
                lo_lin_x,
                span_lin_x,
                lo_log_x,
                span_log_x,
                lo_lin_y,
                span_lin_y,
                lo_log_y,
                span_log_y,
            } => {
                let mx = if *log_x && *span_lin_x > 0.0 {
                    let v = lo_lin_x + nx * span_lin_x;
                    if v > 0.0 {
                        ((v.ln() - lo_log_x) / span_log_x).clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                } else {
                    nx
                };
                let my = if *log_y && *span_lin_y > 0.0 {
                    let v = lo_lin_y + ny * span_lin_y;
                    if v > 0.0 {
                        ((v.ln() - lo_log_y) / span_log_y).clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                } else {
                    ny
                };
                (
                    pr.x + (mx * w as f64) as i32,
                    pr.y + h as i32 - (my * h as f64) as i32,
                )
            }
        }
    }

    fn is_polar(&self) -> bool {
        matches!(self, PanelTransform::Polar { .. })
    }
}

fn backend_err(e: impl std::fmt::Display) -> GogError {
    GogError::Render(format!("{e}"))
}

#[cfg(test)]
mod tests;
