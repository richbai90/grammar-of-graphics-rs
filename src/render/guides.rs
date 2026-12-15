//! Rendering for plot guides.

use super::*;

/// Axes: tick marks + labels on the outer edges (shared across panels,
/// ggplot2 style), axis titles.
pub(super) fn draw_axes<DB: DrawingBackend>(
    root: &DrawingArea<DB, Shift>,
    built: &BuiltPlot,
    panels: &[PanelRect],
) -> GogResult<()> {
    if panels.is_empty() {
        return Ok(());
    }
    let theme = &built.theme;
    let family = theme.family.as_str();
    let m = theme.metrics();
    let text_c = rgb(theme.text().unwrap_or([0.0, 0.0, 0.0, 0.0])); // blanked text renders transparent
    let ss = built.stroke_scale;
    // Tick marks share the chrome text color; blanked text removes them.
    // `axis_tick_length`/`axis_tick_size` override the length and
    // thickness in px (either 0 removes the marks); unset keeps the
    // historical 4 px length and 2 px stroke at the render density.
    let tick_len = match theme.axis_tick_length {
        Some(v) => v.round().max(0.0) as i32,
        None => 4,
    };
    let tick_w = match theme.axis_tick_size {
        Some(v) => v.round().max(0.0) as i32,
        None => stroke_w(2, ss).max(1) as i32,
    };
    let tlm = tick_label_margin_px(theme);
    let tlm_delta = tick_label_margin_delta(theme);
    let tick = (tick_len > 0 && tick_w > 0)
        .then(|| theme.text().map(|c| style_fill(rgb(c))))
        .flatten();
    let max_y = panels
        .iter()
        .map(|p| p.y + p.h as i32)
        .fold(i32::MIN, i32::max);
    let min_y = panels.iter().map(|p| p.y).fold(i32::MAX, i32::min);
    let max_x = panels
        .iter()
        .map(|p| p.x + p.w as i32)
        .fold(i32::MIN, i32::max);
    let min_x = panels.iter().map(|p| p.x).fold(i32::MAX, i32::min);

    let (ncols, _) = built.layout;
    let ncols = ncols.max(1);
    let pw = panels.first().map(|p| p.w).unwrap_or(0) + m.panel_gap;
    let mut columns: Vec<PanelRect> = Vec::new();
    for c in 0..ncols {
        let cx = panels.first().map(|p| p.x).unwrap_or(0) + ((pw * c as u32) as i32);
        if let Some(p) = panels
            .iter()
            .find(|p| p.x == cx && p.y + p.h as i32 == max_y)
        {
            columns.push(*p);
        }
    }
    // Axis lines along the outer panel edges (bottom edge for x, left
    // edge for y) in the chrome text color — the structural spines that
    // keep the axes readable on any panel or canvas background. Polar
    // coordinates map the axes onto the circle, so they draw no straight
    // lines. The theme's `axis_line_size` sets the bar thickness (0
    // removes the bars); unset keeps the historical 1 px stroke at the
    // render density (an explicit override is already density-scaled
    // through `ThemeSpec::scaled`).
    if !matches!(built.coord, Coord::Polar { .. }) {
        let bar_w = match theme.axis_line_size {
            Some(w) => w.round().max(0.0) as i32,
            None => stroke_w(1, ss).max(1) as i32,
        };
        if bar_w > 0
            && let Some(line) = theme.text().map(|c| style_fill(rgb(c)))
        {
            for col in &columns {
                root.draw(&Rectangle::new(
                    [(col.x, max_y), (col.x + col.w as i32, max_y + bar_w)],
                    line,
                ))
                .map_err(backend_err)?;
            }
            for p in panels.iter().filter(|p| p.x == min_x) {
                root.draw(&Rectangle::new(
                    [(min_x - bar_w, p.y), (min_x, p.y + p.h as i32)],
                    line,
                ))
                .map_err(backend_err)?;
            }
        }
    }

    if let Some(xscale) = built.scales.get(Aesthetic::X) {
        for col in &columns {
            for brk in guide_breaks(xscale) {
                let x = col.x + (brk.pos * col.w as f64) as i32;
                let style = (family, theme.axis_text_size())
                    .into_text_style(root)
                    .pos(Pos::new(HPos::Center, VPos::Top))
                    .color(&text_c);
                root.draw(&Text::new(brk.label, (x, max_y + tlm), style))
                    .map_err(backend_err)?;
                // Tick mark: a small filled dash extending below the
                // panel edge (a stroked zero-width rect renders as an
                // invisible hairline in browsers).
                if let Some(tick) = &tick {
                    root.draw(&Rectangle::new(
                        [
                            (x - tick_w / 2, max_y),
                            (x - tick_w / 2 + tick_w, max_y + tick_len),
                        ],
                        *tick,
                    ))
                    .map_err(backend_err)?;
                }
            }
        }
        if let Some(title) = &built.labels.x {
            let style = (family, theme.axis_title_size())
                .into_text_style(root)
                .pos(Pos::new(HPos::Center, VPos::Top))
                .color(&text_c);
            root.draw(&Text::new(
                title.clone(),
                (
                    (min_x + max_x) / 2,
                    max_y + m.axis_label_h as i32 + tlm_delta,
                ),
                style,
            ))
            .map_err(backend_err)?;
        }
    }

    if let Some(yscale) = built.scales.get(Aesthetic::Y) {
        if let Some(row) = panels.iter().find(|p| p.x == min_x) {
            for brk in guide_breaks(yscale) {
                let y = row.y + row.h as i32 - (brk.pos * row.h as f64) as i32;
                let style = (family, theme.axis_text_size())
                    .into_text_style(root)
                    .pos(Pos::new(HPos::Right, VPos::Center))
                    .color(&text_c);
                root.draw(&Text::new(brk.label, (min_x - tlm, y), style))
                    .map_err(backend_err)?;
                // Tick mark: a small filled dash extending left of the
                // panel edge (the y axis drew no marks before).
                if let Some(tick) = &tick {
                    root.draw(&Rectangle::new(
                        [
                            (min_x - tick_len, y - tick_w / 2),
                            (min_x, y - tick_w / 2 + tick_w),
                        ],
                        *tick,
                    ))
                    .map_err(backend_err)?;
                }
            }
        }
        if let Some(title) = &built.labels.y {
            let style = (family, theme.axis_title_size())
                .into_text_style(root)
                .pos(Pos::new(HPos::Center, VPos::Center))
                .color(&text_c);
            root.draw(&Text::new(
                title.clone(),
                (
                    min_x - m.axis_tick_w as i32 - 10 - tlm_delta,
                    (min_y + max_y) / 2,
                ),
                style,
            ))
            .map_err(backend_err)?;
        }
    }
    Ok(())
}

/// Legends on the right (paper Fig. 7: keys respond to geoms).
pub(super) fn draw_legends<DB: DrawingBackend>(
    root: &DrawingArea<DB, Shift>,
    built: &BuiltPlot,
) -> GogResult<()> {
    if built.legend.scheme == crate::build::LegendScheme::Hidden {
        return Ok(());
    }
    let theme = &built.theme;
    let family = theme.family.as_str();
    let m = theme.metrics();
    let text_c = rgb(theme.text().unwrap_or([0.0, 0.0, 0.0, 0.0])); // blanked text renders transparent
    let total_w = root.dim_in_pixel().0 as i32;
    let x0 = match built.legend.scheme {
        crate::build::LegendScheme::Left => m.margin as i32 + 4,
        _ => total_w - legend_column_w(built) as i32 + 12,
    };
    let mut y = m.margin as i32 + m.title_h as i32;
    // Discrete legends stack from the top of the legend column.
    for legend in &built.legends {
        if let Legend::Discrete {
            title,
            geom,
            entries,
            ..
        } = legend
        {
            let style = (family, theme.legend_title_size())
                .into_text_style(root)
                .pos(Pos::new(HPos::Left, VPos::Top))
                .color(&text_c);
            root.draw(&Text::new(title.clone(), (x0, y), style))
                .map_err(backend_err)?;
            y += 20;
            for entry in entries {
                draw_legend_key(
                    root,
                    theme,
                    built.stroke_scale,
                    *geom,
                    x0 + 10,
                    y + 8,
                    entry,
                )?;
                let style = (family, theme.legend_text_size())
                    .into_text_style(root)
                    .pos(Pos::new(HPos::Left, VPos::Center))
                    .color(&text_c);
                root.draw(&Text::new(entry.label.clone(), (x0 + 28, y + 8), style))
                    .map_err(backend_err)?;
                y += 20;
            }
            y += 14;
        }
    }
    // Continuous legends (colorbars) share the vertical band over the
    // panel area. With a single colorbar the bar height is the configured
    // fraction of the total figure height, centered on the panel and
    // clamped into the panel span; multiple colorbars split the panel
    // span into slots.
    let continuous: Vec<&Legend> = built
        .legends
        .iter()
        .filter(|l| matches!(l, Legend::Continuous { .. }))
        .collect();
    if continuous.is_empty() {
        return Ok(());
    }
    let panels = compute_layout(built);
    let (panel_top, panel_bottom) = if panels.is_empty() {
        (
            m.margin as i32 + m.title_h as i32,
            built.height as i32 - m.margin as i32,
        )
    } else {
        (
            panels.iter().map(|p| p.y).fold(i32::MAX, i32::min),
            panels
                .iter()
                .map(|p| p.y + p.h as i32)
                .fold(i32::MIN, i32::max),
        )
    };
    let span = (panel_bottom - panel_top).max(60);
    let slot_h = span / continuous.len() as i32;
    let bar_w = colorbar_width_px(built);
    for (ci, legend) in continuous.iter().enumerate() {
        let Legend::Continuous {
            title,
            low,
            high,
            stops,
            min_label,
            max_label,
            ..
        } = legend
        else {
            continue;
        };
        let slot_top = panel_top + ci as i32 * slot_h;
        let slot_bot = if ci + 1 == continuous.len() {
            panel_top + span
        } else {
            slot_top + slot_h
        };
        let (bar_top, bar_bot, title_y) = if continuous.len() == 1 {
            let want = colorbar_height_px(built);
            let center = (panel_top + panel_bottom) / 2;
            let top = (center - want / 2).max(panel_top);
            let bot = (top + want).min(panel_bottom);
            if bot - top >= 20 {
                (top, bot, (top - 16).max(2))
            } else {
                (slot_top + 18, slot_bot - 2, slot_top)
            }
        } else {
            (slot_top + 18, slot_bot - 2, slot_top)
        };
        let style = (family, theme.legend_title_size())
            .into_text_style(root)
            .pos(Pos::new(HPos::Left, VPos::Top))
            .color(&text_c);
        root.draw(&Text::new(title.clone(), (x0, title_y), style))
            .map_err(backend_err)?;
        let bar_x = x0 + 10;
        for k in 0..bar_bot - bar_top {
            let t = k as f64 / (bar_bot - bar_top - 1).max(1) as f64;
            // Named schemes sample their multi-stop ramp; plain gradients
            // interpolate the two endpoints linearly in RGB.
            let c = if stops.is_empty() {
                lerp_color(*low, *high, t)
            } else {
                crate::scale::stops_at(stops, t)
            };
            root.draw(&Rectangle::new(
                [
                    (bar_x, bar_top + (bar_bot - bar_top) - 1 - k),
                    (bar_x + bar_w, bar_top + (bar_bot - bar_top) - k),
                ],
                style_fill(rgb(c)),
            ))
            .map_err(backend_err)?;
        }
        let cbs = theme.colorbar_text_size();
        let style_max = (family, cbs)
            .into_text_style(&root.dim_in_pixel())
            .pos(Pos::new(HPos::Left, VPos::Center))
            .color(&text_c);
        root.draw(&Text::new(
            max_label.clone(),
            (bar_x + bar_w + 4, bar_top + 5),
            style_max,
        ))
        .map_err(backend_err)?;
        let style_min = (family, cbs)
            .into_text_style(&root.dim_in_pixel())
            .pos(Pos::new(HPos::Left, VPos::Center))
            .color(&text_c);
        root.draw(&Text::new(
            min_label.clone(),
            (bar_x + bar_w + 4, bar_bot - 5),
            style_min,
        ))
        .map_err(backend_err)?;
    }
    Ok(())
}

pub(super) fn lerp_color(low: Rgba, high: Rgba, t: f64) -> Rgba {
    [
        low[0] + (high[0] - low[0]) * t,
        low[1] + (high[1] - low[1]) * t,
        low[2] + (high[2] - low[2]) * t,
        1.0,
    ]
}

/// Legend key glyph responding to the geom kind (paper Fig. 7).
pub(super) fn draw_legend_key<DB: DrawingBackend>(
    root: &DrawingArea<DB, Shift>,
    theme: &ThemeSpec,
    ss: f64,
    geom: crate::geom::GeomKind,
    x: i32,
    y: i32,
    entry: &LegendEntry,
) -> GogResult<()> {
    let color = rgb(entry.color);
    let fill = rgb(entry.fill);
    match geom {
        crate::geom::GeomKind::Text => {
            let style = (theme.family.as_str(), theme.legend_text_size())
                .into_text_style(root)
                .pos(Pos::new(HPos::Center, VPos::Center))
                .color(&color);
            root.draw(&Text::new("a".to_string(), (x + 4, y), style))
                .map_err(backend_err)?;
        }
        crate::geom::GeomKind::Path | crate::geom::GeomKind::Line => {
            root.draw(&PathElement::new(
                vec![(x - 6, y), (x + 10, y)],
                style_stroke(color, stroke_w(2, ss)),
            ))
            .map_err(backend_err)?;
        }
        crate::geom::GeomKind::Bar
        | crate::geom::GeomKind::Histogram
        | crate::geom::GeomKind::Tile
        | crate::geom::GeomKind::Raster
        | crate::geom::GeomKind::Matrix => {
            root.draw(&Rectangle::new(
                [(x - 6, y - 6), (x + 10, y + 6)],
                style_fill(fill),
            ))
            .map_err(backend_err)?;
            root.draw(&Rectangle::new(
                [(x - 6, y - 6), (x + 10, y + 6)],
                style_stroke(color, stroke_w(1, ss)),
            ))
            .map_err(backend_err)?;
        }
        crate::geom::GeomKind::Image => {
            root.draw(&Rectangle::new(
                [(x - 6, y - 5), (x + 10, y + 5)],
                style_fill(fill),
            ))
            .map_err(backend_err)?;
        }
        crate::geom::GeomKind::Polygon | crate::geom::GeomKind::Ribbon => {
            root.draw(&Rectangle::new(
                [(x - 6, y - 5), (x + 10, y + 5)],
                style_fill(fill),
            ))
            .map_err(backend_err)?;
        }
        crate::geom::GeomKind::Errorbar | crate::geom::GeomKind::Boxplot => {
            root.draw(&PathElement::new(
                vec![(x + 2, y - 6), (x + 2, y + 6)],
                style_stroke(color, stroke_w(1, ss)),
            ))
            .map_err(backend_err)?;
        }
        _ => {
            // Fixed-size key glyph regardless of mapped size.
            draw_glyph_named(root, x + 4, y, 5, entry.shape, color, fill, ss)?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_glyph_named<DB: DrawingBackend>(
    root: &DrawingArea<DB, Shift>,
    x: i32,
    y: i32,
    r: i32,
    shape: MarkerShape,
    color: RGBAColor,
    fill: RGBAColor,
    ss: f64,
) -> GogResult<()> {
    let style = style_fill(fill);
    let outline = style_stroke(color, stroke_w(1, ss));
    match shape {
        MarkerShape::Square => {
            root.draw(&Rectangle::new([(x - r, y - r), (x + r, y + r)], style))
                .map_err(backend_err)?;
            root.draw(&Rectangle::new([(x - r, y - r), (x + r, y + r)], outline))
                .map_err(backend_err)?;
        }
        MarkerShape::Triangle => {
            let pts = vec![(x, y - 2 * r), (x - r, y + r), (x + r, y + r)];
            root.draw(&Polygon::new(pts.clone(), style))
                .map_err(backend_err)?;
            let mut o = pts;
            o.push(o[0]);
            root.draw(&PathElement::new(o, outline))
                .map_err(backend_err)?;
        }
        MarkerShape::Diamond => {
            let pts = vec![(x, y - 2 * r), (x + r, y), (x, y + 2 * r), (x - r, y)];
            root.draw(&Polygon::new(pts.clone(), style))
                .map_err(backend_err)?;
            let mut o = pts;
            o.push(o[0]);
            root.draw(&PathElement::new(o, outline))
                .map_err(backend_err)?;
        }
        MarkerShape::Cross => root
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
            root.draw(&Polygon::new(pts.clone(), style))
                .map_err(backend_err)?;
            let mut o = pts;
            o.push(o[0]);
            root.draw(&PathElement::new(o, outline))
                .map_err(backend_err)?;
        }
        MarkerShape::Circle => root
            .draw(&Circle::new((x, y), r, style))
            .map_err(backend_err)?,
    }
    Ok(())
}
