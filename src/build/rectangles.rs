//! Plot rectangles preparation.

use super::*;

/// Interval geometry in normalized units for bar/histogram/boxplot etc.
/// Inferred cell spacing for one axis of a tile/raster layer: the sorted
/// unique mapped values plus cell edges at midpoints, extended half a step
/// at the boundary (paper §3.1.3: rectangles centered on data points).
struct CellGrid {
    values: Vec<f64>,
    edges: Vec<f64>,
}

impl CellGrid {
    /// Cell extent around a value; an unknown value collapses to a point.
    fn span_of(&self, v: f64) -> (f64, f64) {
        match self
            .values
            .binary_search_by(|p| p.partial_cmp(&v).unwrap_or(std::cmp::Ordering::Equal))
        {
            Ok(k) => (self.edges[k], self.edges[k + 1]),
            Err(_) => (v, v),
        }
    }
}

/// Build a cell grid from mapped (normalized) positions: dedup finite
/// values, edges at midpoints with half-step extension at the boundaries.
fn cell_edges(values: &[f64]) -> CellGrid {
    let mut vs: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    vs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    vs.dedup();
    let n = vs.len();
    if n == 0 {
        return CellGrid {
            values: vs,
            edges: Vec::new(),
        };
    }
    if n == 1 {
        let v = vs[0];
        return CellGrid {
            values: vs,
            edges: vec![v - 0.5, v + 0.5],
        };
    }
    let mut edges = Vec::with_capacity(n + 1);
    edges.push(vs[0] - (vs[1] - vs[0]) / 2.0);
    for i in 1..n {
        edges.push((vs[i - 1] + vs[i]) / 2.0);
    }
    edges.push(vs[n - 1] + (vs[n - 1] - vs[n - 2]) / 2.0);
    CellGrid { values: vs, edges }
}

/// Resolve one axis extent of a tile/raster cell, in priority order:
/// stat-computed `xmin`/`xmax` (mapped through the position scale), a
/// discrete slot of `width * frac` centered on the slot center, an
/// inferred grid span shrunk to `frac` around its midpoint, else a point
/// cell at the mapped center.
#[allow(clippy::too_many_arguments)]
fn cell_span(
    scale: &Scale,
    lo_col: Option<&Column>,
    hi_col: Option<&Column>,
    i: usize,
    center: f64,
    slot_width: Option<f64>,
    grid: Option<&CellGrid>,
    frac: f64,
) -> (f64, f64) {
    if let (Some(a), Some(b)) = (lo_col, hi_col)
        && let (Some(lo), Some(hi)) = (a.as_f64(i), b.as_f64(i))
    {
        let (m0, m1) = (scale.map_continuous(lo), scale.map_continuous(hi));
        return (m0.min(m1), m0.max(m1));
    }
    if let Some(w) = slot_width {
        let half = w * frac / 2.0;
        return (center - half, center + half);
    }
    if let Some(g) = grid {
        let (lo, hi) = g.span_of(center);
        if hi > lo {
            let mid = (lo + hi) / 2.0;
            let half = (hi - lo) * frac / 2.0;
            return (mid - half, mid + half);
        }
    }
    (center, center)
}

/// Cell rectangles for the tile/raster geoms: rectangles centered at the
/// mapped (x, y) whose extents come from stat cell bounds, discrete slot
/// widths, or inferred grid spacing (paper §3.1.3).
pub(super) fn build_cell_rects(
    work: &LayerWork,
    out: &Data,
    scales: &ScaleSet,
    md: &mut MappedData,
) -> GogResult<()> {
    let n = md.len();
    if n == 0 {
        return Ok(());
    }
    let kind = work.layer.geom.kind;
    let frac = if kind == crate::geom::GeomKind::Raster {
        1.0
    } else {
        work.layer.geom.width
    };
    let xs = scales
        .get(Aesthetic::X)
        .ok_or_else(|| GogError::Scale("no x scale for tile geom".into()))?;
    let ys = scales
        .get(Aesthetic::Y)
        .ok_or_else(|| GogError::Scale("no y scale for tile geom".into()))?;
    let xmin = out.column("xmin");
    let xmax = out.column("xmax");
    let ymin = out.column("ymin");
    let ymax = out.column("ymax");

    // Slot widths only make sense on discrete position scales; inferred
    // grids only when there is neither a stat extent nor a slot (i.e.
    // continuous positions with no binning).
    let x_slot = (xs.kind != DomainKind::Continuous).then(|| xs.discrete_slot_width());
    let y_slot = (ys.kind != DomainKind::Continuous).then(|| ys.discrete_slot_width());
    let x_grid = if xmin.is_none() && xmax.is_none() && x_slot.is_none() {
        Some(cell_edges(&md.x))
    } else {
        None
    };
    let y_grid = if ymin.is_none() && ymax.is_none() && y_slot.is_none() {
        Some(cell_edges(&md.y))
    } else {
        None
    };

    md.rects.clear();
    // Indexing multiple aligned per-row arrays; clippy's range-loop lint
    // doesn't fit here.
    #[allow(clippy::needless_range_loop)]
    for i in 0..n {
        let (x0, x1) = cell_span(xs, xmin, xmax, i, md.x[i], x_slot, x_grid.as_ref(), frac);
        let (y0, y1) = cell_span(ys, ymin, ymax, i, md.y[i], y_slot, y_grid.as_ref(), frac);
        md.rects.push(Rect {
            x0: x0.min(x1),
            x1: x0.max(x1),
            y0: y0.min(y1),
            y1: y0.max(y1),
        });
    }
    Ok(())
}

pub(super) fn build_rects(
    work: &LayerWork,
    out: &Data,
    scales: &ScaleSet,
    md: &mut MappedData,
) -> GogResult<()> {
    let n = md.len();
    let mut rects = Vec::with_capacity(n);
    let mut box_bounds: Vec<(f64, f64)> = Vec::with_capacity(n);
    let n_md = md.len();
    let is_boxplot = work.layer.geom.kind == crate::geom::GeomKind::Boxplot;
    let xs = scales
        .get(Aesthetic::X)
        .ok_or_else(|| GogError::Scale("no x scale for interval geom".into()))?;
    let ys = scales
        .get(Aesthetic::Y)
        .ok_or_else(|| GogError::Scale("no y scale for interval geom".into()))?;

    // Errorbar/boxplot/ribbon need interval bounds from a stat; bars may
    // fall back to the baseline..y value.
    let kind = work.layer.geom.kind;
    if matches!(
        kind,
        crate::geom::GeomKind::Errorbar
            | crate::geom::GeomKind::Boxplot
            | crate::geom::GeomKind::Ribbon
    ) && (out.column("ymin").is_none() || out.column("ymax").is_none())
    {
        return Err(GogError::Spec(format!(
            "geom {} requires ymin/ymax; map ..ymin../..ymax.. or use a stat that computes them",
            kind.name()
        )));
    }

    // x edges: prefer stat-computed xmin/xmax (binning), else discrete slots
    // (bars), else constant-width around x.
    let xmin = out.column("xmin");
    let xmax = out.column("xmax");
    // For smooth bands (ymin/ymax on a continuous x): half-step edges from
    // the mapped grid positions.
    let band_x = xs.kind == DomainKind::Continuous && xmin.is_none();
    let mut x_edges: Vec<(f64, f64)> = Vec::with_capacity(n);
    if band_x && n > 0 {
        let step = md.x[n - 1] - md.x[0];
        let half = if n > 1 {
            step / (n - 1) as f64 / 2.0
        } else {
            0.5
        };
        x_edges =
            md.x.iter()
                .enumerate()
                .map(|(i, &xi)| {
                    let lo = if i == 0 {
                        xi - half
                    } else {
                        (xi + md.x[i - 1]) / 2.0
                    };
                    let hi = if i == n - 1 {
                        xi + half
                    } else {
                        (xi + md.x[i + 1]) / 2.0
                    };
                    (lo, hi)
                })
                .collect();
    }
    // Indexing multiple aligned per-row arrays; clippy's range-loop lint
    // doesn't fit here.
    #[allow(clippy::needless_range_loop)]
    for i in 0..n {
        let x0 = if band_x {
            let (lo_edge, hi_edge) = x_edges[i];
            (lo_edge)..=(hi_edge)
        } else {
            match (xmin, xmax) {
                (Some(a), Some(b)) => {
                    let lo = a.as_f64(i).unwrap_or(0.0);
                    let hi = b.as_f64(i).unwrap_or(0.0);
                    xs.map_continuous(lo)..=xs.map_continuous(hi)
                }
                _ => match work.mapping.get(Aesthetic::X) {
                    Some(AesSpec::Const(Value::Str(s))) => {
                        let lo = xs
                            .map_level_lo(s)
                            .ok_or_else(|| GogError::Scale("untrained slot".into()))?;
                        let w = xs.discrete_slot_width();
                        let half = (w * (1.0 - work.layer.geom.width)) / 2.0;
                        (lo + half)..=(lo + w - half)
                    }
                    _ => {
                        // Discrete x position: slot edges.
                        let x = md.x[i];
                        let w = 1.0 / xs.discrete_slots();
                        let half = (w * (1.0 - work.layer.geom.width)) / 2.0;
                        (x - w / 2.0 + half)..=(x + w / 2.0 - half)
                    }
                },
            }
        };
        // y edges: ymin/ymax for boxplot/errorbar/ribbon stats, else value
        // and the baseline 0.
        let (y0, y1) = match (out.column("ymin"), out.column("ymax")) {
            (Some(a), Some(b)) => {
                let lo = a.as_f64(i).unwrap_or(0.0);
                let hi = b.as_f64(i).unwrap_or(0.0);
                let (m0, m1) = (ys.map_continuous(lo), ys.map_continuous(hi));
                (m0.min(m1), m0.max(m1))
            }
            _ => {
                let yv = md.y[i];
                let base = baseline_pos(ys);
                (base.min(yv), base.max(yv))
            }
        };
        rects.push(Rect {
            x0: *x0.start(),
            x1: *x0.end(),
            y0,
            y1,
        });
        if is_boxplot {
            let (lo_b, hi_b) = match (out.column("lower"), out.column("upper")) {
                (Some(a), Some(b)) => {
                    let lo = a.as_f64(i).unwrap_or(0.0);
                    let hi = b.as_f64(i).unwrap_or(0.0);
                    let (m0, m1) = (ys.map_continuous(lo), ys.map_continuous(hi));
                    (m0.min(m1), m0.max(m1))
                }
                _ => (y0, y1),
            };
            box_bounds.push((lo_b, hi_b));
        }
    }
    md.box_bounds = box_bounds;
    md.rects = rects;
    let _ = n_md;
    Ok(())
}

/// Normalized position of the bar baseline (value 0, clamped into panel).
fn baseline_pos(ys: &Scale) -> f64 {
    if ys.kind == DomainKind::Continuous {
        let zero = ys.transform.apply(0.0);
        if zero.is_finite() {
            return ys.map_continuous(zero);
        }
    }
    0.0
}

/// Position adjustments (paper §3.1.4) applied to mapped data. Identity is
/// a no-op; jitter adds uniform noise; stack/dodge act on interval rects
/// and are wired in M3.
pub(super) fn apply_position(layer: &Layer, md: &mut MappedData) -> GogResult<()> {
    match layer.position {
        PositionKind::Identity => Ok(()),
        PositionKind::Jitter => {
            // Uniform jitter in normalized units (amount is a fraction of
            // the panel; default 0.02). Deterministic seed per layer.
            let mut rng = crate::position::JitterRng::new(0x9E3779B97F4A7C15);
            let amount = layer.stat_params.jitter_amount;
            for v in md.x.iter_mut() {
                *v += rng.next_unit() * 2.0 * amount - amount;
                *v = v.clamp(0.0, 1.0);
            }
            for v in md.y.iter_mut() {
                *v += rng.next_unit() * 2.0 * amount - amount;
                *v = v.clamp(0.0, 1.0);
            }
            Ok(())
        }
        PositionKind::Stack => stack_bars(md),
        PositionKind::Dodge => dodge_bars(md),
    }
}

/// Stack overlapping bars on top of each other, bottom-up in level order.
/// Heights are offsets in normalized units, which stays exact for linear
/// position scales (paper §3.1.4).
fn stack_bars(md: &mut MappedData) -> GogResult<()> {
    if md.rects.is_empty() {
        return Ok(());
    }
    let base = md.rects.iter().map(|r| r.y0).fold(f64::INFINITY, f64::min);
    let base = if base.is_finite() { base } else { 0.0 };
    // Group rect indices by x slot.
    let mut slots: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, r) in md.rects.iter().enumerate() {
        slots.entry(r.x0.to_bits()).or_default().push(i);
    }
    let mut slot_keys: Vec<u64> = slots.keys().copied().collect();
    slot_keys.sort_unstable();
    for key in slot_keys {
        let mut idxs = slots.remove(&key).unwrap_or_default();
        idxs.sort_by_key(|&i| md.group[i]);
        let mut running = base;
        for i in idxs {
            let height = md.rects[i].y1 - md.rects[i].y0;
            md.rects[i].y0 = running;
            md.rects[i].y1 = running + height;
            md.y[i] = (md.rects[i].y0 + md.rects[i].y1) / 2.0;
            running = md.rects[i].y1;
        }
    }
    Ok(())
}

/// Place overlapping bars side by side within their slot, ordered by group.
fn dodge_bars(md: &mut MappedData) -> GogResult<()> {
    if md.rects.is_empty() {
        return Ok(());
    }
    let mut slots: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, r) in md.rects.iter().enumerate() {
        slots.entry(r.x0.to_bits()).or_default().push(i);
    }
    let slot_keys: Vec<u64> = slots.keys().copied().collect();
    for key in slot_keys {
        let mut idxs = slots.remove(&key).unwrap_or_default();
        idxs.sort_by_key(|&i| md.group[i]);
        let lo = md.rects[idxs[0]].x0;
        let hi = md.rects[idxs[0]].x1;
        let span = hi - lo;
        let n = idxs.len().max(1) as f64;
        let sub = span / n;
        for (k, &i) in idxs.iter().enumerate() {
            let x0 = lo + sub * k as f64;
            let x1 = x0 + sub;
            md.rects[i].x0 = x0;
            md.rects[i].x1 = x1;
            md.x[i] = (x0 + x1) / 2.0;
        }
    }
    Ok(())
}
