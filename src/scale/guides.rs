//! Axis and legend break generation.

use super::{DomainKind, Scale};
use crate::mapping::Value;

/// One axis/legend tick: a normalized panel position and its label.
#[derive(Debug, Clone, PartialEq)]
pub struct GuideBreak {
    pub pos: f64,
    pub label: String,
}

/// Guide breaks for this scale: normalized positions + labels, ready for
/// the renderer (axes for position scales, legend keys otherwise).
pub fn guide_breaks(scale: &Scale) -> Vec<GuideBreak> {
    match scale.kind {
        DomainKind::Continuous => {
            let (lo, hi) = scale.range();
            let raw = match &scale.breaks {
                Some(bs) => bs
                    .iter()
                    .filter_map(|b| match b {
                        Value::Num(n) => Some(scale.transform.apply(*n)),
                        Value::Str(s) => s.parse::<f64>().ok().map(|v| scale.transform.apply(v)),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
                None => nice_breaks(lo, hi, 5),
            };
            let breaks: Vec<f64> = raw
                .into_iter()
                .filter(|&b| b >= lo - f64::EPSILON && b <= hi + f64::EPSILON)
                .collect();
            breaks
                .iter()
                .enumerate()
                .map(|(i, &b)| GuideBreak {
                    pos: scale.map_continuous(b),
                    label: label_for(scale, &breaks, i),
                })
                .collect()
        }
        DomainKind::Discrete | DomainKind::Ordered => {
            let levels = scale.level_table().to_vec();
            levels
                .iter()
                .filter_map(|level| {
                    scale.map_level_pos(level).map(|pos| GuideBreak {
                        pos,
                        label: level.clone(),
                    })
                })
                .collect()
        }
    }
}

/// Labels, handling user-supplied alignment with breaks.
pub(super) fn label_for(scale: &Scale, breaks: &[f64], i: usize) -> String {
    match &scale.labels {
        Some(ls) => match ls.get(i) {
            Some(Value::Str(s)) => s.clone(),
            Some(Value::Num(n)) => format_number(*n),
            _ => format_number(scale.transform.inverse(breaks[i])),
        },
        None => format_number(scale.transform.inverse(breaks[i])),
    }
}

/// Nice axis breaks spanning `[lo, hi]` with roughly `target` ticks
/// (pretty ticks at 1/2/5 × 10^k steps).
pub fn nice_breaks(lo: f64, hi: f64, target: usize) -> Vec<f64> {
    if !lo.is_finite() || !hi.is_finite() || hi <= lo {
        return vec![lo];
    }
    let span = hi - lo;
    let raw = span / target.max(1) as f64;
    let e = raw.log10().floor();
    let mag = 10f64.powf(e);
    let norm = raw / mag;
    let mant: i64 = if norm <= 1.0 {
        1
    } else if norm <= 2.0 {
        2
    } else if norm <= 5.0 {
        5
    } else {
        10
    };
    let step = mant as f64 * mag;
    if !step.is_finite() || step <= 0.0 {
        return vec![lo];
    }
    let i0 = (lo / step).ceil() as i64;
    let i1 = (hi / step).floor() as i64;
    let mut out = Vec::new();
    for k in i0..=i1 {
        // Snap to the decimal grid so accumulated FP error never shows up
        // in tick labels.
        let v = k as f64 * step;
        let snapped: f64 = format!("{v:.12}").parse().unwrap_or(v);
        out.push(if snapped == 0.0 { 0.0 } else { snapped });
    }
    if out.is_empty() {
        out.push(lo);
    }
    out
}

/// Format a number for axis labels: shortest round-trip decimal, with
/// thousands separators for large magnitudes (paper §5 uses comma labels).
pub fn format_number(v: f64) -> String {
    if !v.is_finite() {
        return "NA".into();
    }
    let formatted = format!("{v}");
    add_commas(&formatted)
}

fn add_commas(s: &str) -> String {
    let integral_only = !s.contains('.');
    let is_number = s.parse::<f64>().is_ok();
    if integral_only && is_number && s.len() > 3 {
        let (sign, digits) = match s.strip_prefix('-') {
            Some(rest) => ("-", rest),
            None => ("", s),
        };
        let mut out = String::with_capacity(s.len() + 3);
        out.push_str(sign);
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(c);
        }
        out
    } else {
        s.to_string()
    }
}
