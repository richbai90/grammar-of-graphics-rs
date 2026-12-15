//! Figure composition: independent plots arranged on one canvas.
//!
//! A subplot is a complete [`PlotSpec`]; composition sits one level above
//! the grammar — each subplot builds through the ordinary pipeline
//! (unchanged), then the figure layout places the rendered documents in a
//! grid. In grammar terms facets partition one graph; a figure juxtaposes
//! finished graphs.

use plotters::prelude::*;

use crate::build::{BuiltPlot, Legend, LegendSpec, PlotLabels, PlotSpec, ScaleSet, build};
use crate::coord::Coord;
use crate::error::{GogError, GogResult};
use crate::facet::Facet;
use crate::mapping::Aesthetic;
use crate::render::{canvas_is_transparent, encode_png, rasterize_png, render_png_at, render_svg};
use crate::theme::{Metrics, ThemeSpec};

/// Reference density: a dpi of 96 reproduces today's output exactly.
const REF_DPI: f64 = 96.0;

/// Scale a pixel dimension, rejecting overflow.
fn scale_dim(v: u32, scale: f64) -> GogResult<u32> {
    let out = v as f64 * scale;
    if !out.is_finite() || out > u32::MAX as f64 {
        return Err(GogError::Spec(format!(
            "scaled canvas dimension overflows: {v} × {scale}"
        )));
    }
    Ok((out.round().max(1.0)) as u32)
}

/// px → pt at the 96 dpi reference (0.75 pt per px).
fn pt_size(px: u32) -> f64 {
    px as f64 * 3.0 / 4.0
}

/// One subplot's place in the figure: cell origin and size in px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// A composed figure: independent plots laid out in a rows × cols grid.
#[derive(Debug, Clone)]
pub struct FigureSpec {
    pub plots: Vec<PlotSpec>,
    /// Columns per row; `None` lays all plots in one row.
    pub ncol: Option<usize>,
    /// Rows; `None` derives from `ncol` and the plot count.
    pub nrow: Option<usize>,
    /// Relative column widths (default: equal). Length must match the
    /// column count.
    pub widths: Vec<f64>,
    /// Relative row heights (default: equal). Length must match the row
    /// count.
    pub heights: Vec<f64>,
    /// Non-position aesthetics whose legends are collected into one
    /// unified figure-level legend. All subplots must carry an identical
    /// scale for each gathered aesthetic — mismatching scales are an
    /// error, never normalized.
    pub gather: Vec<Aesthetic>,
    pub title: Option<String>,
    pub width: u32,
    pub height: u32,
    /// Figure-level theme (patchwork `& theme()` semantics): when set it
    /// applies to the figure chrome *and* every subplot; `None` leaves
    /// each subplot its own theme and uses the default for the chrome.
    pub theme: Option<ThemeSpec>,
}

impl Default for FigureSpec {
    fn default() -> Self {
        FigureSpec {
            plots: Vec::new(),
            ncol: None,
            nrow: None,
            widths: Vec::new(),
            heights: Vec::new(),
            gather: Vec::new(),
            title: None,
            width: 900,
            height: 600,
            theme: None,
        }
    }
}

impl FigureSpec {
    /// The theme driving the figure chrome (title, margins, gaps,
    /// legend column): the configured figure theme, else the default.
    fn chrome_theme(&self) -> ThemeSpec {
        self.theme.clone().unwrap_or_default()
    }

    /// Resolved (columns, rows) of the cell grid.
    pub fn grid(&self) -> (usize, usize) {
        let n = self.plots.len().max(1);
        match (self.ncol, self.nrow) {
            (Some(c), Some(r)) => (c.max(1), r.max(1)),
            (Some(c), None) => (c.max(1), n.div_ceil(c.max(1))),
            (None, Some(r)) => (n.div_ceil(r.max(1)), r.max(1)),
            (None, None) => (n, 1),
        }
    }

    /// Cell rectangles on the figure canvas (row-major, one per plot;
    /// empty grid positions are omitted). When legends are gathered the
    /// cells leave room for a unified legend column on the right.
    pub fn layout(&self) -> GogResult<Vec<CellRect>> {
        self.layout_with(self.chrome_theme().metrics())
    }

    /// Layout against explicit chrome metrics (dpi rendering passes the
    /// scaled theme's metrics).
    fn layout_with(&self, m: Metrics) -> GogResult<Vec<CellRect>> {
        let (ncols, nrows) = self.grid();
        let (w, h) = (self.width.max(1), self.height.max(1));
        let title_h = if self.title.is_some() {
            m.title_h
        } else {
            m.margin / 2
        };
        let legend_w = if self.gather.is_empty() {
            0
        } else {
            m.legend_min_w
        };
        let inner_w =
            (w as i64 - 2 * m.margin as i64 - legend_w as i64 - m.gap as i64 * (ncols as i64 - 1))
                .max(ncols as i64 * 10);
        let inner_h =
            (h as i64 - m.margin as i64 - title_h as i64 - m.gap as i64 * (nrows as i64 - 1))
                .max(nrows as i64 * 10);

        let col_w = distribute(inner_w, ncols, &self.widths, "widths")?;
        let row_h = distribute(inner_h, nrows, &self.heights, "heights")?;

        let mut cells = Vec::with_capacity(self.plots.len());
        let mut x = m.margin as i64;
        let mut col_acc = Vec::with_capacity(ncols);
        for cw in &col_w {
            col_acc.push((x, *cw));
            x += cw + m.gap as i64;
        }
        let mut y = m.margin as i64 + title_h as i64;
        'rows: for rh in &row_h {
            for (cx, cw) in &col_acc {
                if cells.len() == self.plots.len() {
                    break 'rows;
                }
                cells.push(CellRect {
                    x: *cx as u32,
                    y: y as u32,
                    w: *cw as u32,
                    h: *rh as u32,
                });
            }
            y += rh + m.gap as i64;
        }
        Ok(cells)
    }
}

/// Split `total` px into `n` shares weighted by `weights` (equal when
/// empty), each at least 10 px.
fn distribute(total: i64, n: usize, weights: &[f64], what: &str) -> GogResult<Vec<i64>> {
    if !weights.is_empty() && weights.len() != n {
        return Err(GogError::Spec(format!(
            "figure {what} needs one value per column/row ({n}); got {}",
            weights.len()
        )));
    }
    let positive = |v: &f64| v.is_finite() && *v > 0.0;
    if !weights.iter().all(positive) {
        return Err(GogError::Spec(format!(
            "figure {what} must all be positive numbers"
        )));
    }
    let raw: Vec<f64> = if weights.is_empty() {
        vec![1.0; n]
    } else {
        weights.to_vec()
    };
    let sum: f64 = raw.iter().sum();
    let min = 10.0f64.min(total as f64 / n.max(1) as f64);
    let free = (total as f64 - min * n as f64).max(0.0);
    let mut out: Vec<i64> = raw
        .iter()
        .map(|w| (min + free * (w / sum)) as i64)
        .collect();
    // Distribute rounding remainder to the first cells.
    let mut assigned: i64 = out.iter().sum();
    let mut i = 0;
    while assigned < total {
        out[i % n] += 1;
        assigned += 1;
        i += 1;
    }
    Ok(out)
}

/// Relative tolerance for gathered-scale comparison: values within this
/// fraction of the larger magnitude (at least 1.0) count as equal, so
/// floating point noise between identical pipelines never blocks
/// gathering.
const GATHER_EPS: f64 = 1e-9;

fn values_close(a: f64, b: f64) -> bool {
    (a - b).abs() <= GATHER_EPS * a.abs().max(b.abs()).max(1.0)
}

fn rgba_close(a: &crate::scale::Rgba, b: &crate::scale::Rgba) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| values_close(*x, *y))
}

fn stops_close(a: &[(f64, crate::scale::Rgba)], b: &[(f64, crate::scale::Rgba)]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|((p1, c1), (p2, c2))| values_close(*p1, *p2) && rgba_close(c1, c2))
}

/// Continuous legends match when everything but the labels is equal and
/// the domain endpoints agree within floating point tolerance (the labels
/// are textual renderings of those endpoints and may still differ);
/// discrete legends must match exactly.
fn legends_equivalent(a: &Legend, b: &Legend) -> bool {
    match (a, b) {
        (
            Legend::Continuous {
                title: t1,
                geom: g1,
                low: l1,
                high: h1,
                stops: s1,
                min_val: lo1,
                max_val: hi1,
                ..
            },
            Legend::Continuous {
                title: t2,
                geom: g2,
                low: l2,
                high: h2,
                stops: s2,
                min_val: lo2,
                max_val: hi2,
                ..
            },
        ) => {
            t1 == t2
                && g1 == g2
                && rgba_close(l1, l2)
                && rgba_close(h1, h2)
                && stops_close(s1, s2)
                && values_close(*lo1, *lo2)
                && values_close(*hi1, *hi2)
        }
        _ => a == b,
    }
}

/// Collect one legend per gathered aesthetic from the subplots, requiring
/// the scales to match within floating point tolerance — gathered scales
/// are never normalized. The gathered legends are removed from the
/// subplots (the figure draws a single unified column).
fn gather_legends(built: &mut [BuiltPlot], gather: &[Aesthetic]) -> GogResult<Vec<Legend>> {
    let mut collected = Vec::with_capacity(gather.len());
    for aes in gather {
        let name = aes.name();
        let reference = built
            .first()
            .and_then(|b| b.legends.iter().find(|l| l.aesthetic() == *aes))
            .cloned();
        let Some(reference) = reference else {
            return Err(GogError::Spec(format!(
                "figure cannot gather {name}: subplot 1 has no {name} scale"
            )));
        };
        for (i, b) in built.iter().enumerate().skip(1) {
            let Some(legend) = b.legends.iter().find(|l| l.aesthetic() == *aes) else {
                return Err(GogError::Spec(format!(
                    "figure cannot gather {name}: subplot {} has no {name} scale",
                    i + 1
                )));
            };
            if !legends_equivalent(legend, &reference) {
                return Err(GogError::Spec(format!(
                    "figure cannot gather {name}: subplot {}'s scale differs from subplot 1's \
                     (limits, breaks, labels, palette and trained range must match within \
                     floating point tolerance; gathered scales are never normalized)",
                    i + 1
                )));
            }
        }
        collected.push(reference);
    }
    for b in built.iter_mut() {
        b.legends.retain(|l| !gather.contains(&l.aesthetic()));
    }
    Ok(collected)
}

/// A synthesized empty plot carrying only the unified legends, rendered
/// as the figure's legend column (reusing the full legend machinery).
fn legend_carrier(legends: Vec<Legend>, width: u32, height: u32, theme: ThemeSpec) -> BuiltPlot {
    BuiltPlot {
        panels: Vec::new(),
        layout: (1, 1),
        layers: Vec::new(),
        scales: ScaleSet::default(),
        legends,
        coord: Coord::Cartesian,
        facet: Facet::None,
        labels: PlotLabels::default(),
        legend: LegendSpec::default(),
        images: Vec::new(),
        width,
        height,
        theme,
        stroke_scale: 1.0,
    }
}

/// Extract a child document's inner markup: everything between its root
/// tag and the closing `</svg>`.
fn svg_inner(svg: &str) -> GogResult<&str> {
    let open = svg
        .find('>')
        .ok_or_else(|| GogError::Render("malformed svg".into()))?;
    let close = svg
        .rfind("</svg>")
        .ok_or_else(|| GogError::Render("malformed svg".into()))?;
    Ok(&svg[open + 1..close])
}

/// Render the figure to PDF bytes (vector): the composed SVG document is
/// converted with `svg2pdf` at the 96 dpi reference, so the page size is
/// `px/96` inch and every subplot stays true vector with selectable
/// text. There is no dpi knob — PDF is resolution-independent.
pub fn render_figure_pdf(spec: &FigureSpec, width: u32, height: u32) -> GogResult<Vec<u8>> {
    let svg = render_figure_svg(spec, width, height, false)?;
    crate::render::svg_to_pdf(&svg)
}

/// Effective subplot theme: a figure theme overrides every subplot
/// (patchwork `& theme()` semantics); without one each subplot keeps its
/// own. `scale` applies the dpi density.
fn effective_sub_theme(
    fig_theme: &Option<ThemeSpec>,
    sub_theme: &ThemeSpec,
    scale: f64,
) -> ThemeSpec {
    fig_theme
        .clone()
        .unwrap_or_else(|| sub_theme.clone())
        .scaled(scale)
}

/// Render the figure to an SVG document: one `<g translate>` per subplot,
/// each subplot re-laid-out at its cell size so text stays crisp. With
/// `physical` the root carries pt units plus a px viewBox.
/// The shared figure prelude: the scaled chrome theme, layout cells, the
/// built subplots (dims, themes and stroke scales already scaled) and
/// the legends gathered out of them. The SVG composition and the PNG
/// assembly both derive from one set of parts so the outputs stay in
/// sync.
struct FigureParts {
    chrome: ThemeSpec,
    m: Metrics,
    cells: Vec<CellRect>,
    title_h: u32,
    built: Vec<BuiltPlot>,
    collected: Vec<Legend>,
}

/// Build [`FigureParts`] at `scale` (the dpi density; 1.0 for vector
/// output): dims are final, every subplot is laid out at its cell size,
/// themed and built, and the gathered legends are removed from them.
fn figure_parts(spec: &FigureSpec, width: u32, height: u32, scale: f64) -> GogResult<FigureParts> {
    let fig = FigureSpec {
        width,
        height,
        ..spec.clone()
    };
    // Chrome (and legend column): the figure theme or the default,
    // scaled for the density.
    let chrome = spec.theme.clone().unwrap_or_default().scaled(scale);
    let m = chrome.metrics();
    let cells = fig.layout_with(m)?;
    let title_h = if fig.title.is_some() {
        m.title_h
    } else {
        m.margin / 2
    };
    let mut built = Vec::with_capacity(fig.plots.len());
    for (i, (plot, cell)) in fig.plots.iter().zip(&cells).enumerate() {
        let mut sub = plot.clone();
        sub.width = cell.w;
        sub.height = cell.h;
        sub.theme = effective_sub_theme(&spec.theme, &plot.theme, scale);
        let mut b = build(&sub).map_err(|e| GogError::Spec(format!("subplot {}: {e}", i + 1)))?;
        b.stroke_scale = scale;
        built.push(b);
    }
    let collected = gather_legends(&mut built, &fig.gather)?;
    Ok(FigureParts {
        chrome,
        m,
        cells,
        title_h,
        built,
        collected,
    })
}

/// Compose the built subplots, the gathered legend column and the figure
/// title into one SVG document (`physical` tags the root with pt print
/// units).
fn compose_figure_svg(
    parts: FigureParts,
    spec: &FigureSpec,
    width: u32,
    height: u32,
    physical: bool,
) -> GogResult<String> {
    let m = parts.m;
    let title_h = parts.title_h;
    let mut body = String::with_capacity(256 * 1024);
    for (b, cell) in parts.built.iter().zip(&parts.cells) {
        let svg = render_svg(b, false)?;
        body.push_str(&format!(
            r#"<g transform="translate({},{})">{}</g>"#,
            cell.x,
            cell.y,
            svg_inner(&svg)?
        ));
    }
    if !parts.collected.is_empty() {
        let col_x = width.saturating_sub(m.margin + m.legend_min_w);
        let col_y = m.margin + title_h;
        let col_h = height.saturating_sub(m.margin + title_h + m.margin).max(40);
        let carrier = legend_carrier(parts.collected, m.legend_min_w, col_h, parts.chrome.clone());
        let svg = render_svg(&carrier, false)?;
        body.push_str(&format!(
            r#"<g transform="translate({},{})">{}</g>"#,
            col_x,
            col_y,
            svg_inner(&svg)?
        ));
    }
    if let Some(title) = &spec.title {
        let x = width / 2;
        let y = m.margin + 4;
        body.push_str(&format!(
            r##"<text x="{x}" y="{y}" text-anchor="middle" font-family="{}" font-size="{}" opacity="1" fill="#000000" stroke="none">{}</text>"##,
            parts.chrome.family,
            parts.chrome.figure_title_size(),
            escape_xml(title)
        ));
    }
    if physical {
        Ok(format!(
            r#"<svg width="{wpt}pt" height="{hpt}pt" viewBox="0 0 {width} {height}" xmlns="http://www.w3.org/2000/svg">{body}</svg>"#,
            wpt = pt_size(width),
            hpt = pt_size(height),
        ))
    } else {
        Ok(format!(
            r#"<svg width="{width}" height="{height}" xmlns="http://www.w3.org/2000/svg">{body}</svg>"#
        ))
    }
}

pub fn render_figure_svg(
    spec: &FigureSpec,
    width: u32,
    height: u32,
    physical: bool,
) -> GogResult<String> {
    let parts = figure_parts(spec, width, height, 1.0)?;
    compose_figure_svg(parts, spec, width, height, physical)
}

/// Render the figure to PNG bytes at `dpi` raster density: figure dims,
/// chrome and every subplot's theme scale by dpi/96 first, then cells
/// derive from the scaled dims and subplots render at their (already
/// scaled) cell sizes.
pub fn render_figure_png(
    spec: &FigureSpec,
    width: u32,
    height: u32,
    dpi: u32,
) -> GogResult<Vec<u8>> {
    if dpi == 0 {
        return Err(GogError::Spec("dpi must be positive".into()));
    }
    let scale = dpi as f64 / REF_DPI;
    let w = scale_dim(width.max(1), scale)?;
    let h = scale_dim(height.max(1), scale)?;
    let parts = figure_parts(spec, w, h, scale)?;
    // A blanked figure canvas renders through the composed SVG — the
    // same document the notebook display shows — because the composite
    // bitmap pipeline below paints an opaque white sheet and the RGB
    // blits cannot carry subplot transparency.
    if canvas_is_transparent(&parts.chrome) {
        let svg = compose_figure_svg(parts, spec, w, h, false)?;
        return rasterize_png(&svg, w, h, dpi);
    }
    let mut canvas = vec![255u8; w as usize * h as usize * 3];
    for (b, cell) in parts.built.iter().zip(&parts.cells) {
        let png = render_png_at(b, dpi)?;
        let img = image::load_from_memory(&png)
            .map(|i| i.to_rgba8())
            .map_err(|e| GogError::Render(format!("subplot decode: {e}")))?;
        if img.width() != cell.w || img.height() != cell.h {
            return Err(GogError::Render(
                "subplot rendered at unexpected size".into(),
            ));
        }
        blit_rgba(
            &mut canvas,
            w as usize,
            img.as_raw(),
            cell.x as usize,
            cell.y as usize,
            cell.w as usize,
        );
    }
    if !parts.collected.is_empty() {
        let col_x = w.saturating_sub(parts.m.margin + parts.m.legend_min_w);
        let col_y = parts.m.margin + parts.title_h;
        let col_h = h
            .saturating_sub(parts.m.margin + parts.title_h + parts.m.margin)
            .max(40);
        let carrier = legend_carrier(
            parts.collected,
            parts.m.legend_min_w,
            col_h,
            parts.chrome.clone(),
        );
        let png = render_png_at(&carrier, dpi)?;
        let img = image::load_from_memory(&png)
            .map(|i| i.to_rgba8())
            .map_err(|e| GogError::Render(format!("legend decode: {e}")))?;
        blit_rgba(
            &mut canvas,
            w as usize,
            img.as_raw(),
            col_x as usize,
            col_y as usize,
            parts.m.legend_min_w as usize,
        );
    }
    if let Some(title) = &spec.title {
        let mut buf = std::mem::take(&mut canvas);
        {
            let root =
                BitMapBackend::with_buffer(&mut buf, (w.max(1), h.max(1))).into_drawing_area();
            let style = (
                parts.chrome.family.as_str(),
                parts.chrome.figure_title_size(),
            )
                .into_text_style(&root)
                .color(&BLACK);
            root.draw(&Text::new(
                title.clone(),
                ((w as i32) / 2, parts.m.margin as i32 + 10),
                style,
            ))
            .map_err(|e| GogError::Render(format!("figure title: {e}")))?;
        }
        canvas = buf;
    }
    encode_png(canvas, w, h, dpi)
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Composite an RGBA raster over the opaque figure canvas at a top-left
/// offset: a subplot with a blanked canvas renders with transparent
/// margins (alpha 0 shows the canvas beneath) and its content composites
/// with straight alpha.
fn blit_rgba(canvas: &mut [u8], canvas_w: usize, rgba: &[u8], x: usize, y: usize, w: usize) {
    let h = rgba.len() / (w * 4);
    for row in 0..h {
        for col in 0..w {
            let s = (row * w + col) * 4;
            let a = rgba[s + 3] as u16;
            let d = ((y + row) * canvas_w + x + col) * 3;
            if a == 255 {
                canvas[d..d + 3].copy_from_slice(&rgba[s..s + 3]);
            } else if a > 0 {
                let ia = 255 - a;
                for c in 0..3 {
                    canvas[d + c] =
                        ((rgba[s + c] as u16 * a + canvas[d + c] as u16 * ia + 127) / 255) as u8;
                }
            }
        }
    }
}

const BLACK: RGBAColor = RGBAColor(0, 0, 0, 1.0);

#[cfg(test)]
mod tests;
