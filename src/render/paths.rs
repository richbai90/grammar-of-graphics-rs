//! Rendering for plot paths.

use super::*;

/// Path segments: points split by group; `sort_x` turns path into line.
pub(super) fn draw_paths<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
    sort_x: bool,
    ss: f64,
) -> GogResult<()> {
    // Smooth layers carry an se band as rects: draw it under the line
    // (paper Fig. 13).
    if !md.rects.is_empty() {
        for rect in &md.rects {
            let (x0, y0) = tf.point(rect.x0, rect.y0, pr);
            let (x1, y1) = tf.point(rect.x1, rect.y1, pr);
            let c = if md.fill.is_empty() {
                point_color(md, 0)
            } else {
                md.fill[0]
            };
            let band = with_alpha(c, 0.25);
            panel
                .draw(&Rectangle::new(
                    [(x0.min(x1), y0.min(y1)), (x0.max(x1), y0.max(y1))],
                    style_fill(rgb(band)),
                ))
                .map_err(backend_err)?;
        }
    }
    let mut groups: std::collections::HashMap<u32, Vec<usize>> = std::collections::HashMap::new();
    for (i, g) in md.group.iter().enumerate() {
        groups.entry(*g).or_default().push(i);
    }
    let mut groups: Vec<(u32, Vec<usize>)> = groups.into_iter().collect();
    groups.sort_by_key(|(g, _)| *g);
    for (_, idxs) in groups {
        let mut idxs = idxs;
        if sort_x {
            idxs.sort_by(|&a, &b| {
                md.x[a]
                    .partial_cmp(&md.x[b])
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        if idxs.len() < 2 {
            continue;
        }
        let pts: Vec<(i32, i32)> = idxs
            .iter()
            .filter_map(|&i| {
                if md.x[i].is_nan() || md.y[i].is_nan() {
                    return None;
                }
                Some(tf.point(md.x[i], md.y[i], pr))
            })
            .collect();
        if pts.len() < 2 {
            continue;
        }
        let color_varies =
            !md.color.is_empty() && (1..idxs.len()).any(|k| md.color[idxs[k]] != md.color[idxs[0]]);
        if color_varies {
            for k in 1..idxs.len() {
                let c = rgb(with_alpha(
                    point_color(md, idxs[k]),
                    point_alpha(md, idxs[k]),
                ));
                panel
                    .draw(&PathElement::new(
                        vec![pts[k - 1], pts[k]],
                        style_stroke(c, stroke_w(2, ss)),
                    ))
                    .map_err(backend_err)?;
            }
        } else {
            let c = rgb(with_alpha(
                point_color(md, idxs[0]),
                point_alpha(md, idxs[0]),
            ));
            let lt = md.linetype.first().copied().unwrap_or(LineType::Solid);
            panel
                .draw(&PathElement::new(
                    pts,
                    style_stroke(dash_color(lt, c), stroke_w(2, ss)),
                ))
                .map_err(backend_err)?;
        }
    }
    Ok(())
}

/// plotters has no native dash patterns on Path; emulate non-solid
/// linetypes by lowering alpha and draw solid strokes otherwise.
pub(super) fn dash_color(lt: LineType, c: RGBAColor) -> RGBAColor {
    match lt {
        LineType::Solid => c,
        _ => RGBAColor(c.0, c.1, c.2, c.3 * 0.8),
    }
}

pub(super) fn draw_polygons<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
    ss: f64,
) -> GogResult<()> {
    let mut groups: std::collections::HashMap<u32, Vec<usize>> = std::collections::HashMap::new();
    for (i, g) in md.group.iter().enumerate() {
        groups.entry(*g).or_default().push(i);
    }
    let mut groups: Vec<(u32, Vec<usize>)> = groups.into_iter().collect();
    groups.sort_by_key(|(g, _)| *g);
    for (_, idxs) in groups {
        let pts: Vec<(i32, i32)> = idxs
            .iter()
            .filter_map(|&i| {
                if md.x[i].is_nan() || md.y[i].is_nan() {
                    return None;
                }
                Some(tf.point(md.x[i], md.y[i], pr))
            })
            .collect();
        if pts.len() < 3 {
            continue;
        }
        let fill = rgb(with_alpha(
            point_fill(md, idxs[0]),
            point_alpha(md, idxs[0]),
        ));
        let stroke = rgb(with_alpha(
            point_color(md, idxs[0]),
            point_alpha(md, idxs[0]),
        ));
        panel
            .draw(&Polygon::new(
                pts,
                ShapeStyle {
                    color: fill,
                    filled: true,
                    stroke_width: stroke_w(1, ss),
                },
            ))
            .map_err(backend_err)?;
        let _ = stroke;
    }
    Ok(())
}

/// Interval geoms (paper Fig. 6): bar, boxplot, error bar, ribbon — all
/// read the rect geometry produced by build.
pub(super) fn draw_intervals<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
    kind: crate::geom::GeomKind,
    ss: f64,
) -> GogResult<()> {
    for i in 0..md.len().min(md.rects.len()) {
        let rect = &md.rects[i];
        // Clamp into the panel (stack totals could exceed trained range).
        let clamped = crate::build::Rect {
            x0: rect.x0.clamp(0.0, 1.0),
            x1: rect.x1.clamp(0.0, 1.0),
            y0: rect.y0.clamp(0.0, 1.0),
            y1: rect.y1.clamp(0.0, 1.0),
        };
        let rect = &clamped;
        let fill = rgb(with_alpha(point_fill(md, i), point_alpha(md, i)));
        let color = rgb(with_alpha(point_color(md, i), point_alpha(md, i)));
        if kind == crate::geom::GeomKind::Errorbar {
            // Thin vertical line with caps.
            let (x0, y0) = tf.point((rect.x0 + rect.x1) / 2.0, rect.y0, pr);
            let (x1, y1) = tf.point((rect.x0 + rect.x1) / 2.0, rect.y1, pr);
            let (top, bot) = (y0.min(y1), y0.max(y1));
            panel
                .draw(&PathElement::new(
                    vec![(x0, top), (x1, bot)],
                    style_stroke(color, stroke_w(1, ss)),
                ))
                .map_err(backend_err)?;
            for cy in [top, bot] {
                panel
                    .draw(&Rectangle::new(
                        [(x0 - 5, cy), (x0 + 5, cy + 1)],
                        style_fill(color),
                    ))
                    .map_err(backend_err)?;
            }
            continue;
        }
        if tf.is_polar() {
            draw_polar_rect(panel, md, tf, i, pr, fill, color, ss)?;
            continue;
        }
        let (x0, y0) = tf.point(rect.x0, rect.y0, pr);
        let (x1, y1) = tf.point(rect.x1, rect.y1, pr);
        let (left, right) = (x0.min(x1), x0.max(x1));
        let (top, bot) = (y0.min(y1), y0.max(y1));
        if kind == crate::geom::GeomKind::Boxplot {
            let (by0, by1) = md.box_bounds.get(i).copied().unwrap_or((rect.y0, rect.y1));
            let (bt, bb) = tf.point((rect.x0 + rect.x1) / 2.0, by0, pr);
            let (_, bb2) = tf.point((rect.x0 + rect.x1) / 2.0, by1, pr);
            draw_boxplot(
                panel,
                left,
                top,
                right,
                bot,
                bt.min(bb2).max(top),
                bb.max(bb2).min(bot),
                fill,
                color,
                ss,
            )?;
        } else if kind == crate::geom::GeomKind::Ribbon {
            // Ribbon: fill only, no stroke.
            panel
                .draw(&Rectangle::new(
                    [(left, top), (right, bot)],
                    style_fill(fill),
                ))
                .map_err(backend_err)?;
        } else {
            // Bar: filled rect with outline.
            panel
                .draw(&Rectangle::new(
                    [(left, top), (right, bot)],
                    style_fill(fill),
                ))
                .map_err(backend_err)?;
            panel
                .draw(&Rectangle::new(
                    [(left, top), (right, bot)],
                    style_stroke(color, stroke_w(1, ss)),
                ))
                .map_err(backend_err)?;
        }
    }
    Ok(())
}
