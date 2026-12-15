//! Statistical aggregation transformations.

use super::*;

/// Count observations per discrete x (bar's default stat); grouped by the
/// discrete aesthetics for stacking/coloring.
pub(super) fn compute_count(data: &Data, mapping: &Mapping) -> GogResult<Data> {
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
pub(super) fn compute_unique(data: &Data, mapping: &Mapping) -> GogResult<Data> {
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

pub(super) fn compute_summary(
    params: &StatParams,
    data: &Data,
    mapping: &Mapping,
) -> GogResult<Data> {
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
