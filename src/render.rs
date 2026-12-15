//! Render built plots to SVG, PNG, and PDF.

mod cells;
mod dense_points;
mod guides;
mod marks;
mod output;
mod paths;

use cells::*;
use dense_points::*;
use guides::*;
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

/// Decoded images needed for one `draw_plot` call: per-row geom images
/// keyed by file path, and the decoded annotation images aligned with
/// `BuiltPlot.images`.
struct ImageStore {
    geom: HashMap<String, image::DynamicImage>,
    annotations: Vec<image::DynamicImage>,
}

/// Decode every image the plot will draw once, up front.
fn build_image_store(built: &BuiltPlot) -> GogResult<ImageStore> {
    let mut geom = HashMap::new();
    for layer in &built.layers {
        if layer.geom.kind != crate::geom::GeomKind::Image {
            continue;
        }
        for md in layer.panels.iter().flatten() {
            for path in &md.image {
                if path.is_empty() || geom.contains_key(path) {
                    continue;
                }
                let bytes = std::fs::read(path)
                    .map_err(|e| GogError::Render(format!("image read {path:?}: {e}")))?;
                geom.insert(path.clone(), decode_image(&bytes)?);
            }
        }
    }
    let annotations = built
        .images
        .iter()
        .map(|im| decode_image(&im.data))
        .collect::<GogResult<Vec<_>>>()?;
    Ok(ImageStore { geom, annotations })
}

/// Decode an encoded image (PNG/JPEG/GIF/BMP, auto-detected by content).
fn decode_image(bytes: &[u8]) -> GogResult<image::DynamicImage> {
    image::load_from_memory(bytes).map_err(|e| GogError::Render(format!("image decode: {e}")))
}

/// Resize an image to `w`×`h` and composite it (with layer alpha) over the
/// panel background, producing an RGB buffer for `BitMapElement`.
fn image_to_rgb(
    img: &image::DynamicImage,
    w: u32,
    h: u32,
    alpha: f64,
    bg: [u8; 3],
) -> GogResult<Vec<u8>> {
    let (w, h) = (w.max(1), h.max(1));
    let resized =
        image::imageops::resize(&img.to_rgba8(), w, h, image::imageops::FilterType::Triangle);
    let mut out = Vec::with_capacity((w * h * 3) as usize);
    let a = alpha.clamp(0.0, 1.0);
    for px in resized.pixels() {
        let [r, g, b, pa] = px.0;
        let pa = (pa as f64 / 255.0) * a;
        out.push((r as f64 * pa + bg[0] as f64 * (1.0 - pa)).round() as u8);
        out.push((g as f64 * pa + bg[1] as f64 * (1.0 - pa)).round() as u8);
        out.push((b as f64 * pa + bg[2] as f64 * (1.0 - pa)).round() as u8);
    }
    Ok(out)
}

/// Blit a decoded image into the drawing area at a top-left pixel position.
#[allow(clippy::too_many_arguments)]
fn blit_image<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    img: &image::DynamicImage,
    left: i32,
    top: i32,
    w: u32,
    h: u32,
    alpha: f64,
    bg: [u8; 3],
) -> GogResult<()> {
    let buf = image_to_rgb(img, w, h, alpha, bg)?;
    let elem = BitMapElement::with_owned_buffer((left, top), (w, h), buf)
        .ok_or_else(|| GogError::Render("image buffer size mismatch".into()))?;
    panel.draw(&elem).map_err(backend_err)?;
    Ok(())
}

/// Render a built plot to an SVG string. With `physical`, the root tag
/// carries print units: `width`/`height` in pt (px × 72/96) plus a
/// viewBox in px, so the document renders identically in browsers but
/// embeds at `px/96` inch physical size.
/// Panel pixel rect.
#[derive(Debug, Clone, Copy)]
struct PanelRect {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

/// Colorbar width in px: a value ≤ 1.0 is a fraction of the figure width,
/// above 1.0 absolute px (truncated).
fn colorbar_width_px(built: &BuiltPlot) -> i32 {
    let w = built.legend.width;
    if w <= 1.0 {
        ((w * built.width as f64).round() as i32).max(1)
    } else {
        (w.trunc() as i32).max(1)
    }
}

/// Colorbar height in px, same dual-unit rule as the width (fraction of
/// the figure height when ≤ 1.0).
fn colorbar_height_px(built: &BuiltPlot) -> i32 {
    let h = built.legend.height;
    if h <= 1.0 {
        ((h * built.height as f64).round() as i32).max(20)
    } else {
        (h.trunc() as i32).max(20)
    }
}

/// Width of the legend column reserved beside the panels: zero when there
/// are no legends or the scheme hides them, otherwise the minimum column
/// widened when a custom colorbar width needs more room.
fn legend_column_w(built: &BuiltPlot) -> u32 {
    if built.legends.is_empty() || built.legend.scheme == crate::build::LegendScheme::Hidden {
        return 0;
    }
    built
        .theme
        .metrics()
        .legend_min_w
        .max(colorbar_width_px(built) as u32 + 60)
}

/// Tick label margin in px: the theme override, else the historical
/// 6 px gap between the panel edge and the tick labels.
fn tick_label_margin_px(theme: &ThemeSpec) -> i32 {
    theme
        .tick_label_margin
        .map(|v| v.round().max(0.0) as i32)
        .unwrap_or(6)
}

/// How much an explicit tick label margin adds to (or removes from)
/// the axis band reservations and the axis title offsets: the
/// historical bands are sized for the 6 px default.
fn tick_label_margin_delta(theme: &ThemeSpec) -> i32 {
    tick_label_margin_px(theme) - 6
}

/// Compute the overall layout from the built plot.
fn compute_layout(built: &BuiltPlot) -> Vec<PanelRect> {
    let m = built.theme.metrics();
    let (ncols, nrows) = built.layout;
    let ncols = ncols.max(1);
    let nrows = nrows.max(1);

    let legend_w = legend_column_w(built);

    let title_h = if built.labels.title.is_some() {
        m.title_h
    } else {
        m.margin / 2
    };
    let strip_h = if built.panels.len() > 1 && !built.panels.iter().all(|p| p.labels.is_empty()) {
        m.strip_h
    } else {
        0
    };
    // Axis reservations shrink when there is nothing to draw (empty
    // breaks or blank titles), so narrow canvases keep their panels
    // readable — critical for figure subplot cells.
    let x_ticks = built
        .scales
        .get(Aesthetic::X)
        .map(|s| !guide_breaks(s).is_empty())
        .unwrap_or(false);
    let y_ticks = built
        .scales
        .get(Aesthetic::Y)
        .map(|s| !guide_breaks(s).is_empty())
        .unwrap_or(false);
    let non_empty = |l: &Option<String>| l.as_deref().is_some_and(|t| !t.is_empty());
    let tick_slot = 8;
    let tlm_delta = tick_label_margin_delta(&built.theme);
    let y_band = if y_ticks {
        (m.axis_tick_w as i32 + tlm_delta).max(tick_slot)
    } else {
        tick_slot
    };
    let x_band = if x_ticks {
        (m.axis_label_h as i32 + tlm_delta).max(tick_slot)
    } else {
        tick_slot
    };
    let left = (m.margin as i32 + y_band)
        + if non_empty(&built.labels.y) {
            m.axis_title_w as i32
        } else {
            tick_slot
        }
        + if built.legend.scheme == crate::build::LegendScheme::Left {
            legend_w as i32
        } else {
            0
        };
    let right = built.width as i32
        - m.margin as i32
        - if built.legend.scheme == crate::build::LegendScheme::Left {
            0
        } else {
            legend_w as i32
        };
    let top = m.margin as i32 + title_h as i32;
    let bottom = built.height as i32
        - m.margin as i32
        - x_band
        - if non_empty(&built.labels.x) {
            m.axis_title_h as i32
        } else {
            tick_slot
        };

    let grid_w = (right - left).max(50) as u32;
    // Strip labels take room above the panel rows.
    let grid_h = ((bottom - top) - strip_h as i32).max(50) as u32;
    let pw = ((grid_w - m.panel_gap * (ncols as u32 - 1)) / ncols as u32).max(10);
    let ph = ((grid_h - m.panel_gap * (nrows as u32 - 1)) / nrows as u32).max(10);

    (0..built.panels.len())
        .map(|i| {
            let r = built.panels[i].row as u32;
            let c = built.panels[i].col as u32;
            PanelRect {
                x: left + ((pw + m.panel_gap) * c) as i32,
                y: top + strip_h as i32 + ((ph + m.panel_gap) * r) as i32,
                w: pw,
                h: ph,
            }
        })
        .collect()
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
