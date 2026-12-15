//! Statistical binning transformations.

use super::*;

/// Aggregate input rows by (bin index, group levels), emitting one row per
/// (bin, group) in bin order.
fn aggregate_rows(
    data: &Data,
    bins: Option<&[f64]>, // bin RIGHT edges, ascending
    discrete: &[(Aesthetic, &Column)],
) -> GogResult<Vec<(usize, Vec<String>, f64)>> {
    // (bin idx, group key) → accumulated weight/count
    let mut acc: std::collections::HashMap<(usize, Vec<String>), f64> =
        std::collections::HashMap::new();
    let n = data.nrows();
    for i in 0..n {
        let key: Vec<String> = discrete
            .iter()
            .map(|(_, c)| c.as_str(i).unwrap_or("").to_string())
            .collect();
        let bin = if let Some(edges) = bins {
            match x_bin(data, i, edges) {
                Some(b) => b,
                None => continue, // outside breaks
            }
        } else {
            0
        };
        let w = row_weight(data, i);
        *acc.entry((bin, key.clone())).or_insert(0.0) += w;
    }
    let mut rows: Vec<(usize, Vec<String>, f64)> =
        acc.into_iter().map(|((b, k), w)| (b, k, w)).collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    Ok(rows)
}

/// Bin index for row `i` given ascending bin EDGES (left..right pairs);
/// values outside the edges return None (dropped).
fn x_bin(data: &Data, i: usize, edges: &[f64]) -> Option<usize> {
    let v = data.column("x")?.as_f64(i)?;
    if v < edges[0] {
        return None;
    }
    let right_edges = &edges[1..];
    match right_edges.binary_search_by(|e| e.partial_cmp(&v).unwrap_or(std::cmp::Ordering::Less)) {
        Ok(k) => Some(k),
        Err(k) if k < right_edges.len() => Some(k),
        _ => None,
    }
}

/// Paper §6.1: binning is parameterized by bin width (resolved globally in
/// build.rs), with `..count..`, `..density..`, `..xmin..`, `..xmax..`,
/// `..ncount..`, `..ndensity..` as computed variables. Weighted rows sum
/// weights instead of counting.
pub(super) fn compute_bin(params: &StatParams, data: &Data, mapping: &Mapping) -> GogResult<Data> {
    let x_col = data
        .column("x")
        .ok_or_else(|| GogError::Spec("stat bin needs an x aesthetic".into()))?;
    let n = data.nrows();
    if n == 0 {
        return Ok(Data::new());
    }
    // Bin edges in the (already scale-transformed) x space.
    let edges: (Vec<f64>, usize) = match &params.breaks {
        Some(bs) if bs.len() >= 2 => {
            let mut e = bs.clone();
            e.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            (e.clone(), e.len() - 1)
        }
        _ => {
            let width = params.bin_width.ok_or_else(|| {
                GogError::Spec("stat bin needs bin_width or breaks (resolved globally)".into())
            })?;
            if width <= 0.0 || !width.is_finite() {
                return Err(GogError::Spec("bin width must be positive".into()));
            }
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for i in 0..n {
                if let Some(v) = x_col.as_f64(i) {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            if !lo.is_finite() {
                return Ok(Data::new());
            }
            let start = (lo / width).floor() * width;
            let end = hi;
            let k_max = ((end - start) / width).ceil() as usize + 1;
            let e: Vec<f64> = (0..=k_max).map(|k| start + k as f64 * width).collect();
            (e, k_max)
        }
    };
    let (edges, _n_bins) = edges;
    let discrete = group_columns(data, mapping);
    let rows = aggregate_rows(data, Some(&edges), &discrete)?;

    // Emit output: x (mid), xmin, xmax, count, density, ncount, ndensity,
    // plus preserved group level columns.
    let mut out = Data::new();
    let total_weight: f64 = (0..n).map(|i| row_weight(data, i)).sum();
    let max_count = rows.iter().map(|r| r.2).fold(0.0, f64::max);
    let mut count_col = Vec::with_capacity(rows.len());
    let mut density_col = Vec::with_capacity(rows.len());
    let mut ncount_col = Vec::with_capacity(rows.len());
    let mut ndensity_col = Vec::with_capacity(rows.len());
    let mut x_mid = Vec::with_capacity(rows.len());
    let mut xmin_col = Vec::with_capacity(rows.len());
    let mut xmax_col = Vec::with_capacity(rows.len());
    let mut group_cols: Vec<Vec<String>> = vec![Vec::new(); discrete.len()];
    for (bin, key, count) in &rows {
        let lo = edges[*bin];
        let hi = edges[*bin + 1];
        let width = hi - lo;
        x_mid.push((lo + hi) / 2.0);
        xmin_col.push(lo);
        xmax_col.push(hi);
        count_col.push(*count as i64);
        density_col.push(if width > 0.0 {
            count / (total_weight * width)
        } else {
            0.0
        });
        ncount_col.push(if max_count > 0.0 {
            count / max_count
        } else {
            0.0
        });
        ndensity_col.push(if max_count > 0.0 {
            (if width > 0.0 {
                count / (total_weight * width)
            } else {
                0.0
            }) / (max_count / (total_weight * width).max(f64::MIN_POSITIVE))
        } else {
            0.0
        });
        for (j, value) in key.iter().enumerate() {
            group_cols[j].push(value.clone());
        }
    }
    out.insert("x", Column::float(x_mid));
    out.insert("xmin", Column::float(xmin_col));
    out.insert("xmax", Column::float(xmax_col));
    out.insert("count", Column::int(count_col));
    out.insert("density", Column::float(density_col));
    out.insert("ncount", Column::float(ncount_col));
    out.insert("ndensity", Column::float(ndensity_col));
    for ((aes, _), values) in discrete.iter().zip(group_cols) {
        out.insert(aes.name(), Column::str(values));
    }
    Ok(out)
}

/// Ascending cell EDGES covering `[lo, hi]` for one axis of the 2d bin:
/// `bins` equal-width cells, or cells of `width` anchored at a multiple of
/// the width (mirrors the 1d bin resolution).
fn axis_edges(lo: f64, hi: f64, width: Option<f64>, bins: usize) -> GogResult<Vec<f64>> {
    if let Some(w) = width.filter(|w| w.is_finite() && *w > 0.0) {
        let start = (lo / w).floor() * w;
        let k = ((hi - start) / w).ceil() as usize + 1;
        return Ok((0..=k).map(|k| start + k as f64 * w).collect());
    }
    if !lo.is_finite() || !hi.is_finite() {
        return Ok(vec![lo, hi.max(lo + 1.0)]);
    }
    let n = bins.max(1);
    let step = if hi > lo { (hi - lo) / n as f64 } else { 1.0 };
    Ok((0..=n).map(|k| lo + k as f64 * step).collect())
}

/// Cell index of `v` given ascending edges `[e0..en]` (half-open, last cell
/// closed); `None` outside the grid.
fn edge_bin(v: f64, edges: &[f64]) -> Option<usize> {
    if edges.len() < 2 || v < edges[0] || v > edges[edges.len() - 1] {
        return None;
    }
    let right = &edges[1..];
    match right.binary_search_by(|e| e.partial_cmp(&v).unwrap_or(std::cmp::Ordering::Less)) {
        Ok(k) => Some(k),
        Err(k) if k < right.len() => Some(k),
        _ => None,
    }
}

/// Rectangular binning of (x, y) (Table 7's bin in two dimensions): count
/// (and density) per cell of a regular grid, one output row per non-empty
/// `(cell, group)` — the overplotting remedy the paper suggests (§7:
/// "color each point by the local density"). Emits x/y cell centers plus
/// xmin/xmax/ymin/ymax cell extents so the tile/raster geoms draw exact
/// cells without inferring the grid.
pub(super) fn compute_bin2d(
    params: &StatParams,
    data: &Data,
    mapping: &Mapping,
) -> GogResult<Data> {
    let x_col = data
        .column("x")
        .ok_or_else(|| GogError::Spec("stat bin2d needs an x aesthetic".into()))?;
    let y_col = data
        .column("y")
        .ok_or_else(|| GogError::Spec("stat bin2d needs a y aesthetic".into()))?;
    let n = data.nrows();
    if n == 0 {
        return Ok(Data::new());
    }
    let (mut lo_x, mut hi_x) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut lo_y, mut hi_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for i in 0..n {
        if let (Some(x), Some(y)) = (x_col.as_f64(i), y_col.as_f64(i)) {
            lo_x = lo_x.min(x);
            hi_x = hi_x.max(x);
            lo_y = lo_y.min(y);
            hi_y = hi_y.max(y);
        }
    }
    if !lo_x.is_finite() || !lo_y.is_finite() {
        return Ok(Data::new());
    }
    let xe = axis_edges(lo_x, hi_x, params.bin_width, params.bins)?;
    let ye = axis_edges(lo_y, hi_y, params.bin_height, params.bins)?;
    let discrete = group_columns(data, mapping);

    // (cell ×, cell y, group key) → accumulated weight.
    let mut acc: std::collections::HashMap<(usize, usize, Vec<String>), f64> =
        std::collections::HashMap::new();
    let mut group_total: std::collections::HashMap<Vec<String>, f64> =
        std::collections::HashMap::new();
    for i in 0..n {
        let (Some(x), Some(y)) = (x_col.as_f64(i), y_col.as_f64(i)) else {
            continue;
        };
        let (Some(ix), Some(iy)) = (edge_bin(x, &xe), edge_bin(y, &ye)) else {
            continue;
        };
        let key: Vec<String> = discrete
            .iter()
            .map(|(_, c)| c.as_str(i).unwrap_or("").to_string())
            .collect();
        let w = row_weight(data, i);
        *acc.entry((ix, iy, key.clone())).or_insert(0.0) += w;
        *group_total.entry(key).or_insert(0.0) += w;
    }
    let mut rows: Vec<((usize, usize), Vec<String>, f64)> = acc
        .into_iter()
        .map(|((x, y, k), w)| ((x, y), k, w))
        .collect();
    rows.sort_by(|a, b| {
        a.0.0
            .cmp(&b.0.0)
            .then(a.0.1.cmp(&b.0.1))
            .then_with(|| a.1.cmp(&b.1))
    });

    let mut out = Data::new();
    let mut xs = Vec::with_capacity(rows.len());
    let mut ys = Vec::with_capacity(rows.len());
    let mut xmin = Vec::with_capacity(rows.len());
    let mut xmax = Vec::with_capacity(rows.len());
    let mut ymin = Vec::with_capacity(rows.len());
    let mut ymax = Vec::with_capacity(rows.len());
    let mut count_col = Vec::with_capacity(rows.len());
    let mut density_col = Vec::with_capacity(rows.len());
    let mut group_cols: Vec<Vec<String>> = vec![Vec::new(); discrete.len()];
    for ((ix, iy), key, count) in &rows {
        let (xlo, xhi) = (xe[*ix], xe[*ix + 1]);
        let (ylo, yhi) = (ye[*iy], ye[*iy + 1]);
        let area = (xhi - xlo) * (yhi - ylo);
        let total = group_total.get(key).copied().unwrap_or(0.0);
        xs.push((xlo + xhi) / 2.0);
        ys.push((ylo + yhi) / 2.0);
        xmin.push(xlo);
        xmax.push(xhi);
        ymin.push(ylo);
        ymax.push(yhi);
        count_col.push(*count as i64);
        density_col.push(if area > 0.0 && total > 0.0 {
            count / (total * area)
        } else {
            0.0
        });
        for (j, value) in key.iter().enumerate() {
            group_cols[j].push(value.clone());
        }
    }
    out.insert("x", Column::float(xs));
    out.insert("y", Column::float(ys));
    out.insert("xmin", Column::float(xmin));
    out.insert("xmax", Column::float(xmax));
    out.insert("ymin", Column::float(ymin));
    out.insert("ymax", Column::float(ymax));
    out.insert("count", Column::int(count_col));
    out.insert("density", Column::float(density_col));
    for ((aes, _), values) in discrete.iter().zip(group_cols) {
        out.insert(aes.name(), Column::str(values));
    }
    Ok(out)
}
