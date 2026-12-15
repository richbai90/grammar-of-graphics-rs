//! Statistical distribution transformations.

use super::*;

/// Smoothed conditional mean (Table 7): least-squares line with optional
/// standard-error band, evaluated on an `n`-point grid over the panel's x
/// range (Fig. 13 of the paper).
pub(super) fn compute_smooth(params: &StatParams, data: &Data) -> GogResult<Data> {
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
pub(super) fn compute_density(params: &StatParams, data: &Data) -> GogResult<Data> {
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
pub(super) fn compute_boxplot(data: &Data, _mapping: &Mapping) -> GogResult<Data> {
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
pub(super) fn compute_qq(data: &Data) -> GogResult<Data> {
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
pub(super) fn compute_quantile(params: &StatParams, data: &Data) -> GogResult<Data> {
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
