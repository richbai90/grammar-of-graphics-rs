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
use crate::render::{LEGEND_MIN_W, render_png, render_svg};

/// Layout metrics shared with the renderer (px).
const MARGIN: u32 = 18;
const TITLE_H: u32 = 34;
const GAP: u32 = 12;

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
        }
    }
}

impl FigureSpec {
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
        let (ncols, nrows) = self.grid();
        let (w, h) = (self.width.max(1), self.height.max(1));
        let title_h = if self.title.is_some() {
            TITLE_H
        } else {
            MARGIN / 2
        };
        let legend_w = if self.gather.is_empty() {
            0
        } else {
            LEGEND_MIN_W
        };
        let inner_w =
            (w as i64 - 2 * MARGIN as i64 - legend_w as i64 - GAP as i64 * (ncols as i64 - 1))
                .max(ncols as i64 * 10);
        let inner_h = (h as i64 - MARGIN as i64 - title_h as i64 - GAP as i64 * (nrows as i64 - 1))
            .max(nrows as i64 * 10);

        let col_w = distribute(inner_w, ncols, &self.widths, "widths")?;
        let row_h = distribute(inner_h, nrows, &self.heights, "heights")?;

        let mut cells = Vec::with_capacity(self.plots.len());
        let mut x = MARGIN as i64;
        let mut col_acc = Vec::with_capacity(ncols);
        for cw in &col_w {
            col_acc.push((x, *cw));
            x += cw + GAP as i64;
        }
        let mut y = MARGIN as i64 + title_h as i64;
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
            y += rh + GAP as i64;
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
fn legend_carrier(legends: Vec<Legend>, width: u32, height: u32) -> BuiltPlot {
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

/// Render the figure to an SVG document: one `<g translate>` per subplot,
/// each subplot re-laid-out at its cell size so text stays crisp.
pub fn render_figure_svg(spec: &FigureSpec, width: u32, height: u32) -> GogResult<String> {
    let fig = FigureSpec {
        width,
        height,
        ..spec.clone()
    };
    let cells = fig.layout()?;
    let title_h = if fig.title.is_some() {
        TITLE_H
    } else {
        MARGIN / 2
    };
    let mut built = Vec::with_capacity(fig.plots.len());
    for (i, (plot, cell)) in fig.plots.iter().zip(&cells).enumerate() {
        let mut sub = plot.clone();
        sub.width = cell.w;
        sub.height = cell.h;
        let b = build(&sub).map_err(|e| GogError::Spec(format!("subplot {}: {e}", i + 1)))?;
        built.push(b);
    }
    let collected = gather_legends(&mut built, &fig.gather)?;
    let mut body = String::with_capacity(256 * 1024);
    for (b, cell) in built.iter().zip(&cells) {
        let svg = render_svg(b)?;
        body.push_str(&format!(
            r#"<g transform="translate({},{})">{}</g>"#,
            cell.x,
            cell.y,
            svg_inner(&svg)?
        ));
    }
    if !collected.is_empty() {
        let col_x = width - MARGIN - LEGEND_MIN_W;
        let col_y = MARGIN + title_h;
        let col_h = height.saturating_sub(MARGIN + title_h + MARGIN).max(40);
        let carrier = legend_carrier(collected, LEGEND_MIN_W, col_h);
        let svg = render_svg(&carrier)?;
        body.push_str(&format!(
            r#"<g transform="translate({},{})">{}</g>"#,
            col_x,
            col_y,
            svg_inner(&svg)?
        ));
    }
    if let Some(title) = &fig.title {
        let x = width / 2;
        let y = MARGIN + 4;
        body.push_str(&format!(
            r##"<text x="{x}" y="{y}" text-anchor="middle" font-family="sans-serif" font-size="14" opacity="1" fill="#000000" stroke="none">{}</text>"##,
            escape_xml(title)
        ));
    }
    Ok(format!(
        r#"<svg width="{width}" height="{height}" xmlns="http://www.w3.org/2000/svg">{body}</svg>"#
    ))
}

/// Render the figure to PNG bytes: each subplot rasterized at its cell
/// size and composited onto a white canvas.
pub fn render_figure_png(spec: &FigureSpec, width: u32, height: u32) -> GogResult<Vec<u8>> {
    let fig = FigureSpec {
        width,
        height,
        ..spec.clone()
    };
    let cells = fig.layout()?;
    let (w, h) = (width.max(1) as usize, height.max(1) as usize);
    let title_h = if fig.title.is_some() {
        TITLE_H
    } else {
        MARGIN / 2
    };
    let mut canvas = vec![255u8; w * h * 3];
    let mut built = Vec::with_capacity(fig.plots.len());
    for (i, (plot, cell)) in fig.plots.iter().zip(&cells).enumerate() {
        let mut sub = plot.clone();
        sub.width = cell.w;
        sub.height = cell.h;
        let b = build(&sub).map_err(|e| GogError::Spec(format!("subplot {}: {e}", i + 1)))?;
        built.push(b);
    }
    let collected = gather_legends(&mut built, &fig.gather)?;
    for (b, cell) in built.iter().zip(&cells) {
        let png = render_png(b)?;
        let img = image::load_from_memory(&png)
            .map(|i| i.to_rgb8())
            .map_err(|e| GogError::Render(format!("subplot decode: {e}")))?;
        if img.width() != cell.w || img.height() != cell.h {
            return Err(GogError::Render(
                "subplot rendered at unexpected size".into(),
            ));
        }
        blit_rgb(
            &mut canvas,
            w,
            img.as_raw(),
            cell.x as usize,
            cell.y as usize,
            cell.w as usize,
        );
    }
    if !collected.is_empty() {
        let col_x = width - MARGIN - LEGEND_MIN_W;
        let col_y = MARGIN + title_h;
        let col_h = height.saturating_sub(MARGIN + title_h + MARGIN).max(40);
        let carrier = legend_carrier(collected, LEGEND_MIN_W, col_h);
        let png = render_png(&carrier)?;
        let img = image::load_from_memory(&png)
            .map(|i| i.to_rgb8())
            .map_err(|e| GogError::Render(format!("legend decode: {e}")))?;
        blit_rgb(
            &mut canvas,
            w,
            img.as_raw(),
            col_x as usize,
            col_y as usize,
            LEGEND_MIN_W as usize,
        );
    }
    if let Some(title) = &fig.title {
        let mut buf = std::mem::take(&mut canvas);
        {
            let root = BitMapBackend::with_buffer(&mut buf, (width.max(1), height.max(1)))
                .into_drawing_area();
            let style = ("sans-serif", 14).into_text_style(&root).color(&BLACK);
            root.draw(&Text::new(
                title.clone(),
                ((width as i32) / 2, MARGIN as i32 + 10),
                style,
            ))
            .map_err(|e| GogError::Render(format!("figure title: {e}")))?;
        }
        canvas = buf;
    }
    let img = image::RgbImage::from_raw(width.max(1), height.max(1), canvas)
        .ok_or_else(|| GogError::Render("figure buffer size mismatch".into()))?;
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageOutputFormat::Png,
        )
        .map_err(|e| GogError::Render(format!("png encode: {e}")))?;
    Ok(bytes)
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Copy an RGB raster into the figure canvas at a top-left offset.
fn blit_rgb(canvas: &mut [u8], canvas_w: usize, rgb: &[u8], x: usize, y: usize, w: usize) {
    let h = rgb.len() / (w * 3);
    for row in 0..h {
        let src = row * w * 3;
        let dst = ((y + row) * canvas_w + x) * 3;
        canvas[dst..dst + w * 3].copy_from_slice(&rgb[src..src + w * 3]);
    }
}

const BLACK: RGBAColor = RGBAColor(0, 0, 0, 1.0);

#[cfg(test)]
mod tests {
    use super::*;

    fn scatter_spec(width: u32, height: u32) -> PlotSpec {
        let mut spec = PlotSpec::default();
        spec.width = width;
        spec.height = height;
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
}
