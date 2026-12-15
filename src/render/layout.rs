//! Panel, axis, and legend layout measurements.

use super::*;

/// Colorbar width in px: a value ≤ 1.0 is a fraction of the figure width,
/// above 1.0 absolute px (truncated).
pub(super) fn colorbar_width_px(built: &BuiltPlot) -> i32 {
    let w = built.legend.width;
    if w <= 1.0 {
        ((w * built.width as f64).round() as i32).max(1)
    } else {
        (w.trunc() as i32).max(1)
    }
}

/// Colorbar height in px, same dual-unit rule as the width (fraction of
/// the figure height when ≤ 1.0).
pub(super) fn colorbar_height_px(built: &BuiltPlot) -> i32 {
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
pub(super) fn legend_column_w(built: &BuiltPlot) -> u32 {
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
pub(super) fn tick_label_margin_px(theme: &ThemeSpec) -> i32 {
    theme
        .tick_label_margin
        .map(|v| v.round().max(0.0) as i32)
        .unwrap_or(6)
}

/// How much an explicit tick label margin adds to (or removes from)
/// the axis band reservations and the axis title offsets: the
/// historical bands are sized for the 6 px default.
pub(super) fn tick_label_margin_delta(theme: &ThemeSpec) -> i32 {
    tick_label_margin_px(theme) - 6
}

/// Compute the overall layout from the built plot.
pub(super) fn compute_layout(built: &BuiltPlot) -> Vec<PanelRect> {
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
