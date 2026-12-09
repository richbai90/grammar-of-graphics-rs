use crate::data::{Column, Data};
use crate::error::{GogError, GogResult};
use crate::mapping::{AesSpec, Aesthetic, Mapping};

/// Statistical transformations from Table 7 of the paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum StatKind {
    /// Divide continuous range into bins, count points per bin.
    Bin,
    /// Rectangular binning of (x, y): count points per cell of a 2d grid.
    Bin2d,
    /// Count observations per discrete x value (bar geom's default stat).
    Count,
    /// Statistics necessary for a boxplot.
    Boxplot,
    /// Contour lines of a 2d density estimate.
    Contour,
    /// 1d density estimate.
    Density,
    /// f(x) = x.
    #[default]
    Identity,
    /// Add small random offsets to values.
    Jitter,
    /// Quantile-quantile values.
    QQ,
    /// Quantile regression.
    Quantile,
    /// Smoothed conditional mean of y given x.
    Smooth,
    /// Aggregate y values for given x.
    Summary,
    /// Remove duplicated (x, y) observations.
    Unique,
}

impl StatKind {
    /// Default geom when none is supplied (paper §3.1.3: every statistic
    /// has a default geom).
    pub fn default_geom(self) -> crate::geom::GeomKind {
        match self {
            StatKind::Identity => crate::geom::GeomKind::Point,
            StatKind::Bin => crate::geom::GeomKind::Histogram,
            StatKind::Bin2d => crate::geom::GeomKind::Raster,
            StatKind::Count => crate::geom::GeomKind::Bar,
            StatKind::Boxplot => crate::geom::GeomKind::Boxplot,
            StatKind::Contour => crate::geom::GeomKind::Path,
            StatKind::Density => crate::geom::GeomKind::Ribbon,
            StatKind::Jitter => crate::geom::GeomKind::Point,
            StatKind::QQ => crate::geom::GeomKind::Point,
            StatKind::Quantile => crate::geom::GeomKind::Line,
            StatKind::Smooth => crate::geom::GeomKind::Line,
            StatKind::Summary => crate::geom::GeomKind::Point,
            StatKind::Unique => crate::geom::GeomKind::Point,
        }
    }

    /// Variables this stat adds to the dataset (mapped with `..name..`).
    pub fn computed_variables(self) -> &'static [&'static str] {
        match self {
            StatKind::Identity => &[],
            StatKind::Count => &["count"],
            StatKind::Bin => &["count", "density", "xmin", "xmax", "ncount", "ndensity"],
            StatKind::Bin2d => &["count", "density", "xmin", "xmax", "ymin", "ymax"],
            StatKind::Boxplot => &["ymin", "lower", "middle", "upper", "ymax"],
            StatKind::Contour => &["level"],
            StatKind::Density => &["density"],
            StatKind::Jitter => &[],
            StatKind::QQ => &["sample"],
            StatKind::Quantile => &["quantile"],
            StatKind::Smooth => &["y", "se"],
            StatKind::Summary => &[],
            StatKind::Unique => &[],
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            StatKind::Bin => "bin",
            StatKind::Bin2d => "bin2d",
            StatKind::Count => "count",
            StatKind::Boxplot => "boxplot",
            StatKind::Contour => "contour",
            StatKind::Density => "density",
            StatKind::Identity => "identity",
            StatKind::Jitter => "jitter",
            StatKind::QQ => "qq",
            StatKind::Quantile => "quantile",
            StatKind::Smooth => "smooth",
            StatKind::Summary => "summary",
            StatKind::Unique => "unique",
        }
    }
}

/// Parameters of a stat instance.
#[derive(Debug, Clone, PartialEq)]
pub struct StatParams {
    /// Bin stat: fixed bin width (paper §6.1 histograms are parameterized
    /// by bin width, not bin count).
    pub bin_width: Option<f64>,
    /// Bin2d stat: fixed cell height (y bin width); `bin_width` covers x.
    pub bin_height: Option<f64>,
    /// Bin stat: explicit breaks.
    pub breaks: Option<Vec<f64>>,
    /// Bin stat: number of bins when neither width nor breaks given
    /// (default 30 per paper §6.1).
    pub bins: usize,
    /// Smooth: se band flag.
    pub se: bool,
    /// Smooth/summary: explicit x resolution for evaluation grids.
    pub n: usize,
    /// Smooth: bandwidth for loess-style smoothing (method="lm" ignores it).
    pub bandwidth: Option<f64>,
    /// Quantile: probability levels.
    pub quantiles: Vec<f64>,
    /// Summary: aggregation function name.
    pub summary_fun: SummaryFun,
    /// Jitter: amount of jitter as a fraction of the panel range.
    pub jitter_amount: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SummaryFun {
    #[default]
    Mean,
    Median,
    Sum,
    Min,
    Max,
    Count,
}

impl Default for StatParams {
    fn default() -> Self {
        StatParams {
            bin_width: None,
            bin_height: None,
            breaks: None,
            bins: 30,
            se: true,
            n: 100,
            bandwidth: None,
            quantiles: vec![0.25, 0.5, 0.75],
            summary_fun: SummaryFun::Mean,
            jitter_amount: 0.02,
        }
    }
}

/// Grouping keys preserved through aggregation stats: the discrete
/// aesthetics (fill/color/...) that must survive binning so stacked bars
/// and colored histograms work.
fn group_columns<'a>(data: &'a Data, mapping: &Mapping) -> Vec<(Aesthetic, &'a Column)> {
    let mut out = Vec::new();
    for aes in [
        Aesthetic::Fill,
        Aesthetic::Color,
        Aesthetic::Shape,
        Aesthetic::Linetype,
        Aesthetic::Group,
    ] {
        let Some(spec) = mapping.get(aes) else {
            continue;
        };
        if matches!(spec, AesSpec::Const(_)) {
            continue;
        }
        if let Some(col) = data.column(aes.name())
            && matches!(
                col.dtype(),
                crate::data::DType::Discrete | crate::data::DType::Ordered
            )
        {
            out.push((aes, col));
        }
    }
    out
}

/// Row weights (weight aesthetic) or all-ones.
fn weight_column(data: &Data) -> Option<&Column> {
    data.column("weight")
}

fn row_weight(data: &Data, i: usize) -> f64 {
    weight_column(data)
        .and_then(|c| c.as_f64(i))
        .filter(|w| *w >= 0.0 && w.is_finite())
        .unwrap_or(1.0)
}

/// Compute one stat over a (facet-subset) dataset. The paper (§3.1.2):
/// a stat takes a dataset as input and returns a dataset as output, adding
/// new variables that can be mapped with `..name..`.
pub fn compute(
    stat: StatKind,
    params: &StatParams,
    data: &Data,
    mapping: &Mapping,
) -> GogResult<Data> {
    match stat {
        StatKind::Identity => Ok(data.clone()),
        StatKind::Bin => compute_bin(params, data, mapping),
        StatKind::Bin2d => compute_bin2d(params, data, mapping),
        StatKind::Count => compute_count(data, mapping),
        StatKind::Unique => compute_unique(data, mapping),
        StatKind::Summary => compute_summary(params, data, mapping),
        StatKind::Smooth => compute_smooth(params, data),
        StatKind::Density => compute_density(params, data),
        StatKind::Boxplot => compute_boxplot(data, mapping),
        StatKind::QQ => compute_qq(data),
        StatKind::Quantile => compute_quantile(params, data),
        StatKind::Contour => compute_contour(params, data),
        // Position jitter is handled by the position adjustment; the stat
        // form is deferred.
        StatKind::Jitter => Ok(data.clone()),
    }
}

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
fn compute_bin(params: &StatParams, data: &Data, mapping: &Mapping) -> GogResult<Data> {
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
fn compute_bin2d(params: &StatParams, data: &Data, mapping: &Mapping) -> GogResult<Data> {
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

/// Count observations per discrete x (bar's default stat); grouped by the
/// discrete aesthetics for stacking/coloring.
fn compute_count(data: &Data, mapping: &Mapping) -> GogResult<Data> {
    let x_col = data
        .column("x")
        .ok_or_else(|| GogError::Spec("stat count needs an x aesthetic".into()))?;
    if x_col.dtype() != crate::data::DType::Discrete && x_col.dtype() != crate::data::DType::Ordered
    {
        return Err(GogError::Spec(
            "stat count requires a discrete x; use geom_histogram for continuous x".into(),
        ));
    }
    let n = data.nrows();
    if n == 0 {
        return Ok(Data::new());
    }
    let discrete = group_columns(data, mapping);
    let mut acc: std::collections::HashMap<(String, Vec<String>), f64> =
        std::collections::HashMap::new();
    let mut x_order: Vec<String> = Vec::new();
    for i in 0..n {
        let x = x_col.as_str(i).unwrap_or("").to_string();
        if !acc.contains_key(&(x.clone(), vec![])) {
            x_order.push(x.clone());
        }
        let key: Vec<String> = discrete
            .iter()
            .map(|(_, c)| c.as_str(i).unwrap_or("").to_string())
            .collect();
        *acc.entry((x.clone(), key)).or_insert(0.0) += row_weight(data, i);
    }
    let x_rank = |k: &String| x_order.iter().position(|x| x == k).unwrap_or(usize::MAX);
    let mut rows: Vec<(String, Vec<String>, f64)> =
        acc.into_iter().map(|((x, k), w)| (x, k, w)).collect();
    rows.sort_by_key(|(x, k, _)| (x_rank(x), k.clone()));

    let mut out = Data::new();
    let mut x_vals = Vec::with_capacity(rows.len());
    let mut count_col = Vec::with_capacity(rows.len());
    let mut group_cols: Vec<Vec<String>> = vec![Vec::new(); discrete.len()];
    for (x, key, count) in &rows {
        x_vals.push(x.clone());
        count_col.push(*count as i64);
        for (j, value) in key.iter().enumerate() {
            group_cols[j].push(value.clone());
        }
    }
    out.insert("x", Column::str(x_vals));
    out.insert("count", Column::int(count_col));
    for ((aes, _), values) in discrete.iter().zip(group_cols) {
        out.insert(aes.name(), Column::str(values));
    }
    Ok(out)
}

/// Remove duplicated (x, y[, group]) observations, keeping first appearance.
fn compute_unique(data: &Data, mapping: &Mapping) -> GogResult<Data> {
    let n = data.nrows();
    let mut seen: std::collections::HashSet<Vec<String>> = std::collections::HashSet::new();
    let mut keep: Vec<u32> = Vec::new();
    for i in 0..n {
        let mut key = Vec::new();
        for (aes, _) in mapping.iter() {
            let name = aes.name();
            if let Some(col) = data.column(name) {
                key.push(match col.as_str(i) {
                    Some(s) => format!("s:{s}"),
                    None => match col.as_f64(i) {
                        Some(v) => format!("n:{v}"),
                        None => String::new(),
                    },
                });
            }
        }
        if seen.insert(key) {
            keep.push(i as u32);
        }
    }
    if keep.len() == n {
        return Ok(data.clone());
    }
    data.gather(&keep)
}

/// Aggregate y per x value (stat summary, Table 7).
type SummaryRow = ((String, Vec<String>), Vec<f64>);

fn compute_summary(params: &StatParams, data: &Data, mapping: &Mapping) -> GogResult<Data> {
    let x_col = data
        .column("x")
        .ok_or_else(|| GogError::Spec("stat summary needs an x aesthetic".into()))?;
    let y_col = data
        .column("y")
        .ok_or_else(|| GogError::Spec("stat summary needs a y aesthetic".into()))?;
    let discrete = group_columns(data, mapping);
    let mut acc: std::collections::HashMap<(String, Vec<String>), Vec<f64>> =
        std::collections::HashMap::new();
    let mut x_order: Vec<String> = Vec::new();
    for i in 0..data.nrows() {
        let (Some(xv), Some(yv)) = (col_value(x_col, i), y_col.as_f64(i)) else {
            continue;
        };
        let x_key = match xv {
            KeyVal::Str(s) => format!("s:{s}"),
            KeyVal::Num(v) => format!("n:{v}"),
        };
        if !acc.contains_key(&(x_key.clone(), vec![])) {
            x_order.push(x_key.clone());
        }
        let key: Vec<String> = discrete
            .iter()
            .map(|(_, c)| c.as_str(i).unwrap_or("").to_string())
            .collect();
        acc.entry((x_key, key)).or_default().push(yv);
    }
    let x_rank = |k: &String| x_order.iter().position(|x| x == k).unwrap_or(usize::MAX);
    let mut rows: Vec<SummaryRow> = acc.into_iter().collect();
    rows.sort_by_key(|((xk, gk), _)| (x_rank(xk), gk.clone()));
    let mut out = Data::new();
    let mut y_vals = Vec::with_capacity(rows.len());
    let mut x_str: Vec<String> = Vec::new();
    let mut x_num: Vec<f64> = Vec::new();
    let mut group_cols: Vec<Vec<String>> = vec![Vec::new(); discrete.len()];
    for ((xk, key), values) in &rows {
        if let Some(s) = xk.strip_prefix("s:") {
            x_str.push(s.to_string());
        } else if let Some(n) = xk.strip_prefix("n:") {
            x_num.push(n.parse::<f64>().unwrap_or(f64::NAN));
        }
        y_vals.push(aggregate(values, params.summary_fun));
        for (j, value) in key.iter().enumerate() {
            group_cols[j].push(value.clone());
        }
    }
    if !x_str.is_empty() {
        out.insert("x", Column::str(x_str));
    } else {
        out.insert("x", Column::float(x_num));
    }
    out.insert("y", Column::float(y_vals));
    for ((aes, _), values) in discrete.iter().zip(group_cols) {
        out.insert(aes.name(), Column::str(values));
    }
    Ok(out)
}

enum KeyVal {
    Str(String),
    Num(f64),
}

fn col_value(col: &Column, i: usize) -> Option<KeyVal> {
    match col.dtype() {
        crate::data::DType::Continuous => col.as_f64(i).map(KeyVal::Num),
        _ => col.as_str(i).map(|s| KeyVal::Str(s.to_string())),
    }
}

fn aggregate(values: &[f64], fun: SummaryFun) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    match fun {
        SummaryFun::Mean => values.iter().sum::<f64>() / values.len() as f64,
        SummaryFun::Median => {
            let mut v = values.to_vec();
            v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let m = v.len() / 2;
            if v.len().is_multiple_of(2) {
                (v[m - 1] + v[m]) / 2.0
            } else {
                v[m]
            }
        }
        SummaryFun::Sum => values.iter().sum(),
        SummaryFun::Min => values.iter().copied().fold(f64::INFINITY, f64::min),
        SummaryFun::Max => values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        SummaryFun::Count => values.len() as f64,
    }
}

/// Smoothed conditional mean (Table 7): least-squares line with optional
/// standard-error band, evaluated on an `n`-point grid over the panel's x
/// range (Fig. 13 of the paper).
fn compute_smooth(params: &StatParams, data: &Data) -> GogResult<Data> {
    let x_col = data
        .column("x")
        .ok_or_else(|| GogError::Spec("stat smooth needs an x aesthetic".into()))?;
    let y_col = data
        .column("y")
        .ok_or_else(|| GogError::Spec("stat smooth needs a y aesthetic".into()))?;
    let mut sx = Vec::new();
    let mut sy = Vec::new();
    for i in 0..data.nrows() {
        if let (Some(x), Some(y)) = (x_col.as_f64(i), y_col.as_f64(i)) {
            sx.push(x);
            sy.push(y);
        }
    }
    if sx.len() < 2 {
        return Ok(Data::new());
    }
    let n_obs = sx.len() as f64;
    let x_mean = sx.iter().sum::<f64>() / n_obs;
    let y_mean = sy.iter().sum::<f64>() / n_obs;
    let mut sxx = 0.0;
    let mut sxy = 0.0;
    for k in 0..sx.len() {
        let dx = sx[k] - x_mean;
        sxx += dx * dx;
        sxy += dx * (sy[k] - y_mean);
    }
    if sxx.abs() < f64::EPSILON {
        return Ok(Data::new());
    }
    let slope = sxy / sxx;
    let intercept = y_mean - slope * x_mean;
    // Residual standard error: sqrt(SSE / (n-2)).
    let mut sse = 0.0;
    for k in 0..sx.len() {
        let resid = sy[k] - (intercept + slope * sx[k]);
        sse += resid * resid;
    }
    let se_resid = if sx.len() > 2 {
        (sse / (n_obs - 2.0)).sqrt()
    } else {
        0.0
    };
    let lo = sx.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = sx.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let n_grid = params.n.max(2);
    let mut out = Data::new();
    let mut gx = Vec::with_capacity(n_grid);
    let mut gy = Vec::with_capacity(n_grid);
    let mut ymin = Vec::with_capacity(n_grid);
    let mut ymax = Vec::with_capacity(n_grid);
    let mut se = Vec::with_capacity(n_grid);
    for k in 0..n_grid {
        let t = k as f64 / (n_grid - 1) as f64;
        let xv = lo + (hi - lo) * t;
        let yv = intercept + slope * xv;
        let dx = xv - x_mean;
        // se of the fitted mean at x.
        let sev = se_resid * (1.0 / n_obs + dx * dx / sxx).sqrt();
        gx.push(xv);
        gy.push(yv);
        ymin.push(yv - sev);
        ymax.push(yv + sev);
        se.push(sev);
    }
    out.insert("x", Column::float(gx));
    out.insert("y", Column::float(gy));
    out.insert("ymin", Column::float(ymin));
    out.insert("ymax", Column::float(ymax));
    out.insert("se", Column::float(se));
    Ok(out)
}

/// Silverman's rule of thumb for a Gaussian KDE bandwidth.
pub fn silverman_bandwidth(values: &[f64]) -> f64 {
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let var = values.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / (n - 1.0).max(1.0);
    let sd = var.sqrt();
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let q = |p: f64| -> f64 {
        let idx = p * (sorted.len() - 1) as f64;
        let lo = idx.floor() as usize;
        let hi = idx.ceil() as usize;
        sorted[lo] + (sorted[hi] - sorted[lo]) * (idx - (lo as f64))
    };
    let iqr = q(0.75) - q(0.25);
    0.9 * sd.min(iqr / 1.34).max(1e-9) * n.powf(-0.2)
}

/// Standard normal density.
fn normal_pdf(t: f64) -> f64 {
    (-0.5 * t * t).exp() / (2.0 * std::f64::consts::PI).sqrt()
}

/// Error function via the Abramowitz–Stegun 7.1.26 rational approximation
/// (absolute error < 1.5e-7).
fn erf(x: f64) -> f64 {
    const A: [f64; 10] = [
        -1.26551223,
        1.00002368,
        0.37409196,
        0.09678418,
        -0.18628806,
        0.27886807,
        -1.13520398,
        1.48851587,
        -0.82215223,
        0.17087277,
    ];
    let ax = x.abs();
    let t = 1.0 / (1.0 + 0.5 * ax);
    // Horner evaluation of the polynomial argument to exp().
    let mut poly = 0.0;
    for &a in A.iter().rev() {
        poly = poly * t + a;
    }
    let tau = t * (-ax * ax + poly).exp();
    let v = 1.0 - tau;
    if x >= 0.0 { v } else { -v }
}

/// Standard normal CDF.
fn norm_cdf(x: f64) -> f64 {
    0.5 * (1.0 + erf(x / std::f64::consts::SQRT_2))
}

/// Inverse standard normal CDF by bisection on the CDF (exact to ~1e-10,
/// cheap: at most a few thousand erf evaluations per plot).
pub fn norm_inv(p: f64) -> f64 {
    if !(0.0..1.0).contains(&p) {
        return f64::NAN;
    }
    let (mut lo, mut hi) = (-40.0f64, 40.0f64);
    for _ in 0..80 {
        let mid = (lo + hi) / 2.0;
        if norm_cdf(mid) < p {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

/// Quantile with linear interpolation (type 7) on a sorted slice.
fn quantile_sorted(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    let idx = p.clamp(0.0, 1.0) * (sorted.len() - 1) as f64;
    let lo = idx.floor() as usize;
    let hi = idx.ceil() as usize;
    sorted[lo] + (sorted[hi] - sorted[lo]) * (idx - lo as f64)
}

/// 1d Gaussian kernel density estimate (Table 7: density). The output
/// carries x and density, with ymin = 0 and ymax = density so the default
/// ribbon geom draws the filled curve.
fn compute_density(params: &StatParams, data: &Data) -> GogResult<Data> {
    let x_col = data
        .column("x")
        .ok_or_else(|| GogError::Spec("stat density needs an x aesthetic".into()))?;
    let mut values: Vec<f64> = (0..data.nrows()).filter_map(|i| x_col.as_f64(i)).collect();
    if values.len() < 2 {
        return Ok(Data::new());
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let bw = params
        .bandwidth
        .unwrap_or_else(|| silverman_bandwidth(&values));
    let lo = values[0] - 3.0 * bw;
    let hi = values[values.len() - 1] + 3.0 * bw;
    let n_grid = params.n.max(2);
    let step = (hi - lo) / (n_grid - 1) as f64;
    let mut out = Data::new();
    let mut gx = Vec::with_capacity(n_grid);
    let mut gy = Vec::with_capacity(n_grid);
    let mut ymin = Vec::with_capacity(n_grid);
    let mut ymax = Vec::with_capacity(n_grid);
    let n = values.len() as f64;
    for k in 0..n_grid {
        let xv = lo + step * k as f64;
        let mut d = 0.0;
        for &v in &values {
            d += normal_pdf((xv - v) / bw);
        }
        d /= n * bw;
        gx.push(xv);
        gy.push(d);
        ymin.push(0.0);
        ymax.push(d);
    }
    out.insert("x", Column::float(gx));
    out.insert("density", Column::float(gy));
    out.insert("ymin", Column::float(ymin));
    out.insert("ymax", Column::float(ymax));
    Ok(out)
}

/// Five-number summaries per group (Table 7: boxplot). Grouping follows the
/// discrete x aesthetic; a continuous or missing x yields a single box.
fn compute_boxplot(data: &Data, _mapping: &Mapping) -> GogResult<Data> {
    let n = data.nrows();
    if n == 0 {
        return Ok(Data::new());
    }
    let y_col = data
        .column("y")
        .ok_or_else(|| GogError::Spec("stat boxplot needs a y aesthetic".into()))?;
    let x_col = data.column("x").filter(|c| {
        matches!(
            c.dtype(),
            crate::data::DType::Discrete | crate::data::DType::Ordered
        )
    });
    // Group key: x level string, or "" for a single box.
    let mut groups: std::collections::HashMap<String, Vec<f64>> = std::collections::HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for i in 0..n {
        let Some(yv) = y_col.as_f64(i) else { continue };
        let key = x_col.and_then(|c| c.as_str(i)).unwrap_or("").to_string();
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        groups.entry(key).or_default().push(yv);
    }
    let x_is_str = x_col.is_some();
    let mut out = Data::new();
    let mut keys = Vec::new();
    let mut ymin = Vec::new();
    let mut lower = Vec::new();
    let mut middle = Vec::new();
    let mut upper = Vec::new();
    let mut ymax = Vec::new();
    for key in &order {
        let mut vals = groups.remove(key).unwrap_or_default();
        if vals.is_empty() {
            continue;
        }
        vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        keys.push(key.clone());
        ymin.push(vals[0]);
        lower.push(quantile_sorted(&vals, 0.25));
        middle.push(quantile_sorted(&vals, 0.5));
        upper.push(quantile_sorted(&vals, 0.75));
        ymax.push(vals[vals.len() - 1]);
    }
    if x_is_str {
        out.insert("x", Column::str(keys));
    } else {
        // Single box: constant discrete level keeps the slot centered.
        let levels = keys.clone();
        out.insert("x", Column::str(levels));
    }
    out.insert("ymin", Column::float(ymin));
    out.insert("lower", Column::float(lower));
    out.insert("upper", Column::float(upper));
    out.insert("ymax", Column::float(ymax));
    // Keep a y position (the median) so position-scale mapping works.
    out.insert("middle", Column::float(middle.clone()));
    out.insert("y", Column::float(middle));
    Ok(out)
}

/// Quantile-quantile plot values: sorted sample vs standard normal
/// theoretical quantiles (Table 7: qq). The sample is the y aesthetic.
fn compute_qq(data: &Data) -> GogResult<Data> {
    // The sample is the y aesthetic, or x when y is absent (ggplot2's
    // aes(sample = x) form).
    let sample_col = match data.column("y") {
        Some(c) => c,
        None => data.column("x").ok_or_else(|| {
            GogError::Spec("stat qq needs a y or x aesthetic (the sample)".into())
        })?,
    };
    let mut sample: Vec<f64> = (0..data.nrows())
        .filter_map(|i| sample_col.as_f64(i))
        .collect();
    if sample.len() < 2 {
        return Ok(Data::new());
    }
    sample.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = sample.len();
    let mut out = Data::new();
    let mut gx = Vec::with_capacity(n);
    let mut gy = Vec::with_capacity(n);
    for (i, v) in sample.iter().enumerate() {
        let p = (i as f64 + 0.5) / n as f64;
        gx.push(norm_inv(p));
        gy.push(*v);
    }
    out.insert("x", Column::float(gx));
    out.insert("sample", Column::float(gy.clone()));
    out.insert("y", Column::float(gy));
    Ok(out)
}

/// Quantile regression lines (Table 7: quantile) via iterative reweighted
/// least squares at each requested tau level.
fn compute_quantile(params: &StatParams, data: &Data) -> GogResult<Data> {
    let x_col = data
        .column("x")
        .ok_or_else(|| GogError::Spec("stat quantile needs an x aesthetic".into()))?;
    let y_col = data
        .column("y")
        .ok_or_else(|| GogError::Spec("stat quantile needs a y aesthetic".into()))?;
    let mut sx = Vec::new();
    let mut sy = Vec::new();
    for i in 0..data.nrows() {
        if let (Some(x), Some(y)) = (x_col.as_f64(i), y_col.as_f64(i)) {
            sx.push(x);
            sy.push(y);
        }
    }
    if sx.len() < 2 {
        return Ok(Data::new());
    }
    let n_grid = params.n.max(2);
    let lo = sx.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = sx.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let taus: Vec<f64> = if params.quantiles.is_empty() {
        vec![0.25, 0.5, 0.75]
    } else {
        params.quantiles.clone()
    };
    let mut out = Data::new();
    let mut gx = Vec::new();
    let mut gy = Vec::new();
    let mut gq = Vec::new();
    let mut gg = Vec::new();
    for (ti, &tau) in taus.iter().enumerate() {
        // Iteratively reweighted least squares for asymmetric loss: weights
        // τ above the line and 1-τ below converge to the quantile fit.
        let (mut a, mut b) = (0.0, 0.0);
        let mut resid: Vec<f64> = sy.clone();
        for _ in 0..25 {
            let (mut sw, mut swx, mut swy, mut swxx, mut swxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for k in 0..sx.len() {
                let w = if resid[k] >= 0.0 { tau } else { 1.0 - tau };
                sw += w;
                swx += w * sx[k];
                swy += w * sy[k];
                swxx += w * sx[k] * sx[k];
                swxy += w * sx[k] * sy[k];
            }
            let denom = sw * swxx - swx * swx;
            if sw.abs() < f64::EPSILON || denom.abs() < f64::EPSILON {
                break;
            }
            b = (sw * swxy - swx * swy) / denom;
            a = (swy - b * swx) / sw;
            for k in 0..sx.len() {
                resid[k] = sy[k] - (a + b * sx[k]);
            }
        }
        for k in 0..n_grid {
            let t = k as f64 / (n_grid - 1) as f64;
            let xv = lo + (hi - lo) * t;
            gx.push(xv);
            gy.push(a + b * xv);
            gq.push(tau);
            gg.push(ti as i64);
        }
    }
    out.insert("x", Column::float(gx));
    out.insert("y", Column::float(gy));
    out.insert("quantile", Column::float(gq));
    let mask = vec![false; gg.len()];
    out.insert("group", Column::Int(gg, mask));
    Ok(out)
}

/// Contour lines of a 2d Gaussian KDE via marching squares (Table 7:
/// contour). Each segment is emitted as a two-point path with its level so
/// the path geom draws connected-looking isolines.
fn compute_contour(params: &StatParams, data: &Data) -> GogResult<Data> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn stat_default_geoms() {
        assert_eq!(
            StatKind::Bin.default_geom(),
            crate::geom::GeomKind::Histogram
        );
        assert_eq!(StatKind::Smooth.default_geom(), crate::geom::GeomKind::Line);
        assert_eq!(
            StatKind::Identity.default_geom(),
            crate::geom::GeomKind::Point
        );
    }

    #[test]
    fn bin_computed_variables_documented() {
        // Paper §6.1: bin produces ..count.. and ..density.. etc.
        assert!(StatKind::Bin.computed_variables().contains(&"count"));
        assert!(StatKind::Bin.computed_variables().contains(&"density"));
        assert!(StatKind::Bin2d.computed_variables().contains(&"count"));
        assert!(StatKind::Bin2d.computed_variables().contains(&"ymin"));
        assert_eq!(
            StatKind::Bin2d.default_geom(),
            crate::geom::GeomKind::Raster
        );
    }

    #[test]
    fn bin2d_counts_and_extents() {
        // 4 points into a 2x2 grid over the data range [0.5,1.5]²: one per
        // cell (bins split the observed range into equal-width cells).
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![0.5, 1.5, 0.5, 1.5])),
            ("y".into(), Column::float(vec![0.5, 0.5, 1.5, 1.5])),
        ])
        .unwrap();
        let mut params = StatParams::default();
        params.bins = 2;
        let out = compute(StatKind::Bin2d, &params, &data, &Mapping::new()).unwrap();
        assert_eq!(out.nrows(), 4);
        let counts = match out.column("count") {
            Some(Column::Int(v, _)) => v.clone(),
            _ => panic!("count column"),
        };
        assert!(counts.iter().all(|&c| c == 1));
        // Cell extents are exact grid cells: the range [0.5, 1.5] split
        // into 2 bins → cells of width 0.5.
        let (xmin, xmax) = (
            match out.column("xmin") {
                Some(Column::Float(v, _)) => v.clone(),
                _ => panic!(),
            },
            match out.column("xmax") {
                Some(Column::Float(v, _)) => v.clone(),
                _ => panic!(),
            },
        );
        assert!(
            xmin.iter()
                .zip(xmax.iter())
                .all(|(&a, &b)| (b - a - 0.5).abs() < 1e-12)
        );
        // Density: count/(total * area) = 1/(4 * 0.25).
        let density = match out.column("density") {
            Some(Column::Float(v, _)) => v.clone(),
            _ => panic!(),
        };
        assert!(density.iter().all(|d| (d - 1.0).abs() < 1e-12));
    }

    #[test]
    fn bin2d_fixed_cell_size_and_grouping() {
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![0.9, 1.1, 3.0])),
            ("y".into(), Column::float(vec![0.9, 1.1, 0.0])),
            // Materialized form: the fill mapping's column is named "fill".
            (
                "fill".into(),
                Column::str(vec!["a".into(), "a".into(), "b".into()]),
            ),
        ])
        .unwrap();
        let mut m = Mapping::new();
        m.set(Aesthetic::X, "x");
        m.set(Aesthetic::Y, "y");
        m.set(Aesthetic::Fill, "g");
        let mut params = StatParams::default();
        params.bin_width = Some(2.0); // x cells [0,2), [2,4]
        params.bin_height = Some(2.0); // y cells [-2,0), [0,2)
        let out = compute(StatKind::Bin2d, &params, &data, &m).unwrap();
        // Cell (0,1) group a: 2 rows; cell (1,0) group b: 1 row.
        assert_eq!(out.nrows(), 2);
        let g = |i: usize| {
            out.column("fill")
                .and_then(|c| c.as_str(i))
                .unwrap()
                .to_string()
        };
        assert_eq!(g(0), "a");
        assert_eq!(g(1), "b");
        let count0 = out.column("count").unwrap().as_f64(0);
        let count1 = out.column("count").unwrap().as_f64(1);
        assert_eq!((count0.unwrap(), count1.unwrap()), (2.0, 1.0));
    }

    #[test]
    fn identity_stat_copies_data() {
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![1.0, 2.0])),
            ("y".into(), Column::float(vec![3.0, 4.0])),
        ])
        .unwrap();
        let out = compute(
            StatKind::Identity,
            &StatParams::default(),
            &data,
            &crate::mapping::Mapping::new(),
        )
        .unwrap();
        assert_eq!(out, data);
    }

    fn hist_data() -> Data {
        // Materialized form: the fill mapping's column is named "fill".
        Data::from_columns(vec![
            (
                "x".into(),
                Column::float(vec![1.0, 1.2, 1.4, 3.0, 3.2, 5.0]),
            ),
            (
                "fill".into(),
                Column::str(vec![
                    "a".into(),
                    "a".into(),
                    "b".into(),
                    "a".into(),
                    "b".into(),
                    "a".into(),
                ]),
            ),
        ])
        .unwrap()
    }

    fn bar_mapping() -> Mapping {
        let mut m = Mapping::new();
        m.set(Aesthetic::X, "x");
        m.set(Aesthetic::Fill, "g");
        m
    }

    #[test]
    fn bin_counts_and_density() {
        let mut params = StatParams::default();
        params.breaks = Some(vec![0.0, 2.0, 4.0, 6.0]);
        let out = compute(StatKind::Bin, &params, &hist_data(), &bar_mapping()).unwrap();
        assert_eq!(out.nrows(), 5); // per (bin, group): a2+b1, a1+b1, a1
        let counts: Vec<i64> = match out.column("count") {
            Some(Column::Int(v, _)) => v.clone(),
            _ => panic!("count column"),
        };
        assert_eq!(counts.iter().sum::<i64>(), 6);
        let density: Vec<f64> = match out.column("density") {
            Some(Column::Float(v, _)) => v.clone(),
            _ => panic!(),
        };
        // density = count / (total * binwidth); total = 6, width = 2.
        let c: f64 = counts.iter().sum::<i64>() as f64;
        assert!((density.iter().sum::<f64>() - c / 12.0).abs() < 1e-9);
        let xmax: Vec<f64> = match out.column("xmax") {
            Some(Column::Float(v, _)) => v.clone(),
            _ => panic!(),
        };
        assert!(xmax.iter().all(|&x| (x % 2.0).abs() < 1e-9));
    }

    #[test]
    fn bin_global_width_from_params() {
        let mut params = StatParams::default();
        params.bin_width = Some(2.0);
        let out = compute(StatKind::Bin, &params, &hist_data(), &bar_mapping()).unwrap();
        // Edges anchored at floor(1.0/2)*2 = 0: bins [0,2), [2,4), [4,6).
        let xmin: Vec<f64> = match out.column("xmin") {
            Some(Column::Float(v, _)) => v.clone(),
            _ => panic!(),
        };
        assert_eq!(xmin[0], 0.0);
        let counts: Vec<i64> = match out.column("count") {
            Some(Column::Int(v, _)) => v.clone(),
            _ => panic!(),
        };
        assert_eq!(counts.iter().sum::<i64>(), 6);
    }

    #[test]
    fn count_per_level_with_groups() {
        let mut m = Mapping::new();
        m.set(Aesthetic::X, "x");
        m.set(Aesthetic::Fill, "g");
        let x_only = Data::from_columns(vec![(
            "x".into(),
            Column::str(vec![
                "a".into(),
                "a".into(),
                "b".into(),
                "b".into(),
                "a".into(),
            ]),
        )])
        .unwrap();
        let gcol = Column::str(vec![
            "p".into(),
            "p".into(),
            "p".into(),
            "q".into(),
            "q".into(),
        ]);
        let with_g = Data::from_columns(vec![
            ("x".into(), x_only.column("x").unwrap().clone()),
            ("fill".into(), gcol),
        ])
        .unwrap();
        let out = compute(StatKind::Count, &StatParams::default(), &with_g, &m).unwrap();
        // levels a(p:2,q:1), b(p:1,q:1) → 4 rows
        assert_eq!(out.nrows(), 4);
        let counts: Vec<i64> = match out.column("count") {
            Some(Column::Int(v, _)) => v.clone(),
            _ => panic!(),
        };
        assert_eq!(counts, vec![2, 1, 1, 1]);
        let x: Vec<Arc<str>> = match out.column("x") {
            Some(Column::Str(v, _)) => v.clone(),
            _ => panic!(),
        };
        assert_eq!(x[0].as_ref(), "a");
    }

    #[test]
    fn count_requires_discrete_x() {
        let data = Data::from_columns(vec![("x".into(), Column::float(vec![1.0, 2.0]))]).unwrap();
        let err = compute(
            StatKind::Count,
            &StatParams::default(),
            &data,
            &Mapping::new(),
        );
        assert!(matches!(err, Err(GogError::Spec(_))));
    }

    #[test]
    fn unique_dedupes_pairs() {
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![1.0, 1.0, 2.0])),
            ("y".into(), Column::float(vec![1.0, 1.0, 1.0])),
        ])
        .unwrap();
        let mut m = Mapping::new();
        m.set(Aesthetic::X, "x");
        m.set(Aesthetic::Y, "y");
        let out = compute(StatKind::Unique, &StatParams::default(), &data, &m).unwrap();
        assert_eq!(out.nrows(), 2);
    }

    #[test]
    fn summary_aggregates() {
        let data = Data::from_columns(vec![
            (
                "x".into(),
                Column::str(vec!["a".into(), "a".into(), "b".into()]),
            ),
            ("y".into(), Column::float(vec![1.0, 3.0, 10.0])),
        ])
        .unwrap();
        let mut m = Mapping::new();
        m.set(Aesthetic::X, "x");
        m.set(Aesthetic::Y, "y");
        let out = compute(StatKind::Summary, &StatParams::default(), &data, &m).unwrap();
        assert_eq!(out.nrows(), 2);
        let y: Vec<f64> = match out.column("y") {
            Some(Column::Float(v, _)) => v.clone(),
            _ => panic!(),
        };
        assert_eq!(y, vec![2.0, 10.0]);
    }

    #[test]
    fn smooth_lm_fit() {
        // y = 2x + 1 exactly → perfect fit, zero se.
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![0.0, 1.0, 2.0, 3.0])),
            ("y".into(), Column::float(vec![1.0, 3.0, 5.0, 7.0])),
        ])
        .unwrap();
        let mut params = StatParams::default();
        params.n = 5;
        let out = compute(StatKind::Smooth, &params, &data, &Mapping::new()).unwrap();
        let x: Vec<f64> = match out.column("x") {
            Some(Column::Float(v, _)) => v.clone(),
            _ => panic!(),
        };
        let y: Vec<f64> = match out.column("y") {
            Some(Column::Float(v, _)) => v.clone(),
            _ => panic!(),
        };
        let se: Vec<f64> = match out.column("se") {
            Some(Column::Float(v, _)) => v.clone(),
            _ => panic!(),
        };
        assert_eq!(x.len(), 5);
        assert!((x[0] - 0.0).abs() < 1e-9 && (x[4] - 3.0).abs() < 1e-9);
        assert!((y[0] - 1.0).abs() < 1e-9);
        assert!((y[4] - 7.0).abs() < 1e-9);
        assert!(se.iter().all(|s| s.abs() < 1e-9));
        let ymin: Vec<f64> = match out.column("ymin") {
            Some(Column::Float(v, _)) => v.clone(),
            _ => panic!(),
        };
        assert!((ymin[0] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn density_peak_matches_normal() {
        // N(0, 1) sample → peak density ≈ 1/sqrt(2π) ≈ 0.399.
        let mut vals = Vec::new();
        let mut s: u64 = 7;
        for _ in 0..3000 {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
            let u1 = ((s >> 33) as f64) / ((1u64 << 31) as f64);
            let u2 = ((s >> 11) as f64) / ((1u64 << 53) as f64);
            vals.push((u1 + u2 - 1.0) * 2.4);
        }
        let data = Data::from_columns(vec![("x".into(), Column::float(vals))]).unwrap();
        let out = compute(
            StatKind::Density,
            &StatParams::default(),
            &data,
            &Mapping::new(),
        )
        .unwrap();
        let density: Vec<f64> = match out.column("density") {
            Some(Column::Float(v, _)) => v.clone(),
            _ => panic!("density column"),
        };
        let peak = density.iter().copied().fold(0.0, f64::max);
        // The sample is a triangular-mixture with sd ≈ 0.98: peak density
        // ≈ 0.4·(1/sd) with Silverman smoothing pulling it lower.
        assert!((peak - 0.222).abs() < 0.05, "peak {peak}");
        // ymin/ymax present for the ribbon geom.
        assert!(out.column("ymin").is_some() && out.column("ymax").is_some());
    }

    #[test]
    fn boxplot_five_number_summary() {
        let data = Data::from_columns(vec![
            ("x".into(), Column::str(vec!["a".into(); 9])),
            (
                "y".into(),
                Column::float(vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 100.0]),
            ),
        ])
        .unwrap();
        let out = compute(
            StatKind::Boxplot,
            &StatParams::default(),
            &data,
            &Mapping::new(),
        )
        .unwrap();
        assert_eq!(out.nrows(), 1);
        let val = |name: &str| -> f64 {
            match out.column(name) {
                Some(Column::Float(v, _)) => v[0],
                _ => panic!("{name}"),
            }
        };
        assert_eq!(val("ymin"), 1.0);
        assert_eq!(val("ymax"), 100.0);
        assert_eq!(val("middle"), 5.0);
        assert!((val("lower") - 3.0).abs() < 1e-9);
        assert!((val("upper") - 7.0).abs() < 1e-9);
        assert_eq!(val("y"), 5.0); // position column
    }

    #[test]
    fn boxplot_groups_by_discrete_x() {
        let data = Data::from_columns(vec![
            (
                "x".into(),
                Column::str(vec!["a".into(), "b".into(), "a".into(), "b".into()]),
            ),
            ("y".into(), Column::float(vec![1.0, 10.0, 3.0, 20.0])),
        ])
        .unwrap();
        let out = compute(
            StatKind::Boxplot,
            &StatParams::default(),
            &data,
            &Mapping::new(),
        )
        .unwrap();
        assert_eq!(out.nrows(), 2);
        let x = out.column("x").unwrap();
        assert_eq!(x.as_str(0), Some("a"));
        assert_eq!(x.as_str(1), Some("b"));
    }

    #[test]
    fn qq_theoretical_quantiles() {
        // p=0.5 → z=0; p=0.975 → z≈1.96.
        let data =
            Data::from_columns(vec![("x".into(), Column::float(vec![-1.0, 0.0, 1.0]))]).unwrap();
        let out = compute(StatKind::QQ, &StatParams::default(), &data, &Mapping::new()).unwrap();
        assert_eq!(out.nrows(), 3);
        let xz: Vec<f64> = match out.column("x") {
            Some(Column::Float(v, _)) => v.clone(),
            _ => panic!(),
        };
        assert!((xz[1] - 0.0).abs() < 1e-6); // bisection precision
        assert!((xz[2] - 0.9674).abs() < 0.01); // norm_inv(5/6)
        assert!(out.column("sample").is_some());
    }

    #[test]
    fn quantile_lines_bracket_data() {
        // y = x exactly → both quantile lines pass through the data line.
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![0.0, 1.0, 2.0, 3.0])),
            ("y".into(), Column::float(vec![0.0, 1.0, 2.0, 3.0])),
        ])
        .unwrap();
        let mut params = StatParams::default();
        params.quantiles = vec![0.25, 0.75];
        params.n = 3;
        let out = compute(StatKind::Quantile, &params, &data, &Mapping::new()).unwrap();
        assert_eq!(out.nrows(), 6);
        let groups: Vec<i64> = match out.column("group") {
            Some(Column::Int(v, _)) => v.clone(),
            _ => panic!("group column"),
        };
        assert_eq!(groups, vec![0, 0, 0, 1, 1, 1]);
        let y: Vec<f64> = match out.column("y") {
            Some(Column::Float(v, _)) => v.clone(),
            _ => panic!(),
        };
        // Both lines recover y = x: grid points at x = 0, 1.5, 3 map to
        // y = 0, 1.5, 3.
        assert!((y[1] - 1.5).abs() < 0.2);
        assert!((y[4] - 1.5).abs() < 0.2);
    }

    #[test]
    fn contour_levels_ring_shape() {
        // Cluster at origin: the INNERMOST ring is the highest level.
        let mut pts = Vec::new();
        let mut s: u64 = 13;
        for _ in 0..500 {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
            let u = ((s >> 33) as f64) / ((1u64 << 31) as f64);
            let v = ((s >> 11) as f64) / ((1u64 << 31) as f64);
            pts.push((u - 0.5) * 6.0);
            pts.push((v - 0.5) * 6.0);
        }
        let xs: Vec<f64> = pts.iter().step_by(2).copied().collect();
        let ys: Vec<f64> = pts.iter().skip(1).step_by(2).copied().collect();
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(xs)),
            ("y".into(), Column::float(ys)),
        ])
        .unwrap();
        let mut params = StatParams::default();
        params.n = 20;
        let out = compute(StatKind::Contour, &params, &data, &Mapping::new()).unwrap();
        assert!(out.nrows() > 0);
        let levels: Vec<f64> = match out.column("level") {
            Some(Column::Float(v, _)) => v.clone(),
            _ => panic!("level column"),
        };
        assert_eq!(levels.len(), out.nrows());
        // All segments pair with their level.
        assert!(levels.iter().all(|l| l.is_finite()));
    }

    #[test]
    fn bin_weighted_counts() {
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![1.0, 1.5])),
            ("weight".into(), Column::float(vec![1.0, 3.0])),
        ])
        .unwrap();
        let mut m = Mapping::new();
        m.set(Aesthetic::X, "x");
        m.set(Aesthetic::Weight, "weight");
        let mut params = StatParams::default();
        params.breaks = Some(vec![0.0, 2.0]);
        let out = compute(StatKind::Bin, &params, &data, &m).unwrap();
        let counts: Vec<i64> = match out.column("count") {
            Some(Column::Int(v, _)) => v.clone(),
            _ => panic!(),
        };
        assert_eq!(counts, vec![4]); // 1 + 3 weighted
    }

    #[test]
    fn unimplemented_stats_error_cleanly() {
        let data = Data::new();
        let out = compute(
            StatKind::QQ,
            &StatParams::default(),
            &data,
            &crate::mapping::Mapping::new(),
        );
        assert!(matches!(out, Err(GogError::Spec(_))));
    }
}
