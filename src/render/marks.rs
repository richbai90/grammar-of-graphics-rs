//! Rendering for plot marks.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_layer<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    layer: &BuiltLayer,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
    imgs: &ImageStore,
    theme: &ThemeSpec,
    ss: f64,
) -> GogResult<()> {
    let kind = layer.geom.kind;
    match kind {
        crate::geom::GeomKind::Point => draw_points(panel, md, tf, pr, ss)?,
        crate::geom::GeomKind::Text => draw_texts(panel, md, tf, pr, theme)?,
        crate::geom::GeomKind::Path => draw_paths(panel, md, tf, pr, false, ss)?,
        crate::geom::GeomKind::Line => draw_paths(panel, md, tf, pr, true, ss)?,
        crate::geom::GeomKind::Polygon => draw_polygons(panel, md, tf, pr, ss)?,
        // Rectangle-cell renderings (heatmaps, rasters). Dense layers go
        // through an offscreen bitmap so SVG output stays small.
        crate::geom::GeomKind::Tile | crate::geom::GeomKind::Raster => {
            if is_heavy_tile_layer(layer) {
                draw_tiles_offscreen(panel, md, tf, pr, theme)?
            } else {
                draw_tiles(panel, md, tf, pr)?
            }
        }
        // Matrix: full-slot cells plus value annotations drawn centered
        // in each cell (labels survive the heavy bitmap path as text).
        crate::geom::GeomKind::Matrix => {
            if is_heavy_tile_layer(layer) {
                draw_tiles_offscreen(panel, md, tf, pr, theme)?
            } else {
                draw_tiles(panel, md, tf, pr)?
            }
            draw_matrix_labels(panel, md, tf, pr, theme)?;
        }
        crate::geom::GeomKind::Image => draw_images(panel, md, tf, pr, imgs, theme)?,
        // Interval renderings (paper Fig. 6) all read the rect geometry.
        crate::geom::GeomKind::Bar
        | crate::geom::GeomKind::Histogram
        | crate::geom::GeomKind::Boxplot
        | crate::geom::GeomKind::Errorbar
        | crate::geom::GeomKind::Ribbon => draw_intervals(panel, md, tf, pr, kind, ss)?,
    }
    Ok(())
}

pub(super) fn point_color(md: &MappedData, i: usize) -> Rgba {
    md.color.get(i).copied().unwrap_or(GEOM_DEFAULT_COLOR)
}

pub(super) fn point_fill(md: &MappedData, i: usize) -> Rgba {
    if !md.fill.is_empty() {
        md.fill[i]
    } else {
        point_color(md, i)
    }
}

pub(super) fn point_alpha(md: &MappedData, i: usize) -> f64 {
    md.alpha.get(i).copied().unwrap_or(1.0).clamp(0.0, 1.0)
}

pub(super) fn point_size(md: &MappedData, i: usize) -> f64 {
    md.size.get(i).copied().unwrap_or(3.5)
}

pub(super) fn with_alpha(c: Rgba, a: f64) -> Rgba {
    [c[0], c[1], c[2], c[3] * a]
}

pub(super) fn draw_points<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
    ss: f64,
) -> GogResult<()> {
    for i in 0..md.len() {
        if md.x[i].is_nan() || md.y[i].is_nan() {
            continue;
        }
        let (x, y) = tf.point(md.x[i], md.y[i], pr);
        let size = point_size(md, i).max(0.5);
        let color = rgb(with_alpha(point_color(md, i), point_alpha(md, i)));
        let fill = rgb(with_alpha(point_fill(md, i), point_alpha(md, i)));
        let shape = md.shape.get(i).copied().unwrap_or(MarkerShape::Circle);
        draw_glyph(panel, x, y, size, shape, color, fill, ss)?;
    }
    Ok(())
}

/// Draw one point glyph.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_glyph<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    x: i32,
    y: i32,
    r: f64,
    shape: MarkerShape,
    color: RGBAColor,
    fill: RGBAColor,
    ss: f64,
) -> GogResult<()> {
    let r = r.max(1.0) as i32;
    // Filled glyph when fill alpha > 0, outline otherwise.
    let style = if fill.3 > 0.0 {
        style_fill(fill)
    } else {
        style_stroke(color, stroke_w(1, ss))
    };
    match shape {
        MarkerShape::Square => panel
            .draw(&Rectangle::new([(x - r, y - r), (x + r, y + r)], style))
            .map_err(backend_err)?,
        MarkerShape::Triangle => panel
            .draw(&Polygon::new(
                vec![(x, y - 2 * r), (x - r, y + r), (x + r, y + r)],
                style,
            ))
            .map_err(backend_err)?,
        MarkerShape::Diamond => panel
            .draw(&Polygon::new(
                vec![(x, y - 2 * r), (x + r, y), (x, y + 2 * r), (x - r, y)],
                style,
            ))
            .map_err(backend_err)?,
        MarkerShape::Cross => panel
            .draw(&PathElement::new(
                vec![
                    (x - r, y - r),
                    (x + r, y + r),
                    (x + r, y - r),
                    (x - r, y + r),
                ],
                style_stroke(color, stroke_w(2, ss)),
            ))
            .map_err(backend_err)?,
        MarkerShape::Star => {
            let pts: Vec<(i32, i32)> = (0..10)
                .map(|k| {
                    let ang = -std::f64::consts::FRAC_PI_2 + k as f64 * std::f64::consts::PI / 5.0;
                    let rad = if k % 2 == 0 { r as f64 * 2.0 } else { r as f64 };
                    (x as f64 + rad * ang.cos(), y as f64 - rad * ang.sin())
                })
                .map(|(fx, fy)| (fx as i32, fy as i32))
                .collect();
            panel.draw(&Polygon::new(pts, style)).map_err(backend_err)?;
        }
        // Default glyph: circle.
        MarkerShape::Circle => panel
            .draw(&Circle::new((x, y), r.max(1), style))
            .map_err(backend_err)?,
    }
    Ok(())
}

pub(super) fn draw_texts<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
    theme: &ThemeSpec,
) -> GogResult<()> {
    for i in 0..md.len() {
        if md.x[i].is_nan() || md.y[i].is_nan() {
            continue;
        }
        let label = md.label.get(i).cloned().unwrap_or_default();
        if label.is_empty() {
            continue;
        }
        let (x, y) = tf.point(md.x[i], md.y[i], pr);
        // Explicit size= wins; otherwise the label defaults to the
        // theme's axis text size.
        let size = match md.size.get(i) {
            Some(&s) => (s.max(4.0) * 3.0) as u32,
            None => theme.axis_text_size() as u32,
        };
        let tc = rgb(point_color(md, i));
        let style = (theme.family.as_str(), size)
            .into_text_style(&panel.dim_in_pixel())
            .pos(Pos::new(HPos::Center, VPos::Center))
            .color(&tc);
        panel
            .draw(&Text::new(label, (x, y), style))
            .map_err(backend_err)?;
    }
    Ok(())
}

/// Matrix cell annotations: the label aesthetic drawn centered in each
/// cell, colored for contrast against the cell fill (white on dark
/// fills, black on light ones) so numbers stay readable on any palette.
/// The font shrinks with the cell so dense matrices keep labels inside
/// their cells.
pub(super) fn draw_matrix_labels<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
    theme: &ThemeSpec,
) -> GogResult<()> {
    if !md.label.iter().any(|l| !l.is_empty()) {
        return Ok(());
    }
    for i in 0..md.len() {
        let label = md.label.get(i).cloned().unwrap_or_default();
        if label.is_empty() || md.x[i].is_nan() || md.y[i].is_nan() {
            continue;
        }
        let (x, y) = tf.point(md.x[i], md.y[i], pr);
        // Shrink toward the cell extent: a label must fit inside its
        // cell, so the cell's smaller pixel dimension bounds the size.
        let size = match md.rects.get(i) {
            Some(r) => {
                let cw = (r.x1 - r.x0).abs() * pr.w as f64;
                let ch = (r.y1 - r.y0).abs() * pr.h as f64;
                let fit = 0.6 * cw.min(ch);
                theme.axis_text_size().min(fit).max(4.0) as u32
            }
            None => theme.axis_text_size() as u32,
        };
        let tc = rgb(contrast_text_color(point_fill(md, i)));
        let style = (theme.family.as_str(), size)
            .into_text_style(&panel.dim_in_pixel())
            .pos(Pos::new(HPos::Center, VPos::Center))
            .color(&tc);
        panel
            .draw(&Text::new(label, (x, y), style))
            .map_err(backend_err)?;
    }
    Ok(())
}

/// Text color that reads on top of a fill: alpha-blend the fill against
/// white (the SVG background behind opaque strokes) and pick white text
/// on dark cells, black on light ones.
pub(super) fn contrast_text_color(c: Rgba) -> Rgba {
    let blend = |ch: f64| ch * c[3] + (1.0 - c[3]);
    let luminance = 0.299 * blend(c[0]) + 0.587 * blend(c[1]) + 0.114 * blend(c[2]);
    if luminance > 0.5 {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        [1.0, 1.0, 1.0, 1.0]
    }
}
