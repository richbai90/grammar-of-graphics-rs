//! Statistical contour transformations.

use super::*;

/// Contour lines of a 2d Gaussian KDE via marching squares (Table 7:
/// contour). Each segment is emitted as a two-point path with its level so
/// the path geom draws connected-looking isolines.
pub(super) fn compute_contour(params: &StatParams, data: &Data) -> GogResult<Data> {
    let x_col = data
        .column("x")
        .ok_or_else(|| GogError::Spec("stat contour needs an x aesthetic".into()))?;
    let y_col = data
        .column("y")
        .ok_or_else(|| GogError::Spec("stat contour needs a y aesthetic".into()))?;
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for i in 0..data.nrows() {
        if let (Some(x), Some(y)) = (x_col.as_f64(i), y_col.as_f64(i)) {
            xs.push(x);
            ys.push(y);
        }
    }
    if xs.len() < 3 {
        return Ok(Data::new());
    }
    let hwx = silverman_bandwidth(&xs);
    let hwy = silverman_bandwidth(&ys);
    let g = params.n.clamp(8, 100);
    let lo_x = xs.iter().copied().fold(f64::INFINITY, f64::min);
    let hi_x = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let lo_y = ys.iter().copied().fold(f64::INFINITY, f64::min);
    let hi_y = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span_x = (hi_x - lo_x).max(1e-9);
    let span_y = (hi_y - lo_y).max(1e-9);
    // KDE evaluated on a g×g grid.
    let n = xs.len() as f64;
    let norm = 1.0 / (n * 2.0 * std::f64::consts::PI * hwx * hwy);
    let mut grid = vec![0.0f64; g * g];
    for gy_i in 0..g {
        let py = lo_y + span_y * gy_i as f64 / (g - 1) as f64;
        for gx_i in 0..g {
            let px = lo_x + span_x * gx_i as f64 / (g - 1) as f64;
            let mut acc = 0.0;
            for k in 0..xs.len() {
                let dx = (px - xs[k]) / hwx;
                let dy = (py - ys[k]) / hwy;
                acc += (-0.5 * (dx * dx + dy * dy)).exp();
            }
            grid[gy_i * g + gx_i] = acc * norm;
        }
    }
    // Levels at even density quantiles (of the SORTED density values).
    let n_levels = 5;
    let mut sorted = grid.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut levels: Vec<f64> = Vec::with_capacity(n_levels);
    for k in 1..=n_levels {
        let idx = ((k as f64 / (n_levels + 1) as f64) * (sorted.len() - 1) as f64) as usize;
        levels.push(sorted[idx]);
    }
    let cell_x = span_x / (g - 1) as f64;
    let cell_y = span_y / (g - 1) as f64;
    let mut out = Data::new();
    let mut cx = Vec::new();
    let mut cy = Vec::new();
    let mut cl = Vec::new();
    let mut group_ids: Vec<u32> = Vec::new();
    let mut next_group: u32 = 0;
    for &level in &levels {
        for gy_i in 0..g - 1 {
            for gx_i in 0..g - 1 {
                let v00 = grid[gy_i * g + gx_i];
                let v10 = grid[gy_i * g + gx_i + 1];
                let v01 = grid[(gy_i + 1) * g + gx_i];
                let v11 = grid[(gy_i + 1) * g + gx_i + 1];
                // Corner codes relative to the level.
                let c = |v: f64| v >= level;
                let code = (c(v00) as u8) << 3
                    | (c(v10) as u8) << 2
                    | (c(v11) as u8) << 1
                    | (c(v01) as u8);
                if code == 0 || code == 15 {
                    continue;
                }
                // Edge interpolation helper.
                let x0 = lo_x + cell_x * gx_i as f64;
                let y0 = lo_y + cell_y * gy_i as f64;
                let lerp = |a: f64, b: f64| -> f64 {
                    let d = b - a;
                    if d.abs() < f64::EPSILON {
                        0.5
                    } else {
                        ((level - a) / d).clamp(0.0, 1.0)
                    }
                };
                let bottom = (x0 + cell_x * lerp(v00, v10), y0);
                let top = (x0 + cell_x * lerp(v01, v11), y0 + cell_y);
                let left = (x0, y0 + cell_y * lerp(v00, v01));
                let right = (x0 + cell_x, y0 + cell_y * lerp(v10, v11));
                let segs: Vec<((f64, f64), (f64, f64))> = match code {
                    // Corner bits: v00=8 (x0,y0), v10=4 (x0+cx,y0), v11=2
                    // (x0+cx,y0+cy), v01=1 (x0,y0+cy). Edges: AB=bottom, DC=top,
                    // AC=left, BD=right.
                    1 | 14 => vec![(left, top)],
                    2 | 13 => vec![(top, right)],
                    3 | 12 => vec![(left, right)],
                    4 | 11 => vec![(bottom, right)],
                    5 => vec![(bottom, left), (top, right)],
                    6 | 9 => vec![(bottom, top)],
                    7 | 8 => vec![(left, bottom)],
                    10 => vec![(bottom, right), (top, left)],
                    _ => vec![],
                };
                for (a, b) in segs {
                    cx.push(a.0);
                    cy.push(a.1);
                    cx.push(b.0);
                    cy.push(b.1);
                    cl.push(level);
                    cl.push(level);
                    group_ids.push(next_group);
                    group_ids.push(next_group);
                    next_group += 1;
                }
            }
        }
    }
    out.insert("x", Column::float(cx));
    out.insert("y", Column::float(cy));
    out.insert("level", Column::float(cl));
    // Store the segment ids as the group aesthetic so path rendering
    // connects only within a segment.
    out.insert(
        "group",
        Column::Int(
            group_ids.iter().map(|&g| g as i64).collect(),
            vec![false; group_ids.len()],
        ),
    );
    Ok(out)
}
