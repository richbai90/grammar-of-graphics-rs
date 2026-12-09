use std::collections::HashMap;

use crate::data::Data;
use crate::error::GogResult;

/// Faceting specification (paper §3.4): which variables split the data
/// into panels and how panels are arranged. Facet layout always happens in
/// a Cartesian coordinate system.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Facet {
    #[default]
    None,
    /// `facet_wrap(vars, ncol)`: panels laid out left-to-right, top-to-bottom.
    Wrap {
        vars: Vec<String>,
        ncol: Option<usize>,
        nrow: Option<usize>,
    },
    /// `facet_grid(rows, cols)`: row variables × col variables matrix.
    Grid {
        rows: Vec<String>,
        cols: Vec<String>,
    },
}

/// One facet panel: a subset of the data plus the label strip values.
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    /// Strip labels, one per facet variable, in facet spec order.
    pub labels: Vec<String>,
    /// Row indices into the source data, in original order.
    pub rows: Vec<u32>,
}

/// Value key of a row for a set of facet variables (None if any missing).
fn key_at(data: &Data, i: usize, vars: &[String]) -> Option<Vec<String>> {
    let mut key = Vec::with_capacity(vars.len());
    for v in vars {
        key.push(data.column(v)?.as_str(i)?.to_string());
    }
    Some(key)
}

/// Collect distinct value tuples in first-appearance order.
fn level_keys(data: &Data, vars: &[String]) -> Vec<Vec<String>> {
    let mut order: Vec<Vec<String>> = Vec::new();
    let mut seen: HashMap<Vec<String>, ()> = HashMap::new();
    for i in 0..data.nrows() {
        if let Some(key) = key_at(data, i, vars)
            && seen.insert(key.clone(), ()).is_none()
        {
            order.push(key);
        }
    }
    order
}

impl Facet {
    pub fn is_none(&self) -> bool {
        matches!(self, Facet::None)
    }

    /// Panel labels of the facet spec (used for strip rendering).
    pub fn variables(&self) -> Vec<String> {
        match self {
            Facet::None => vec![],
            Facet::Wrap { vars, .. } => vars.clone(),
            Facet::Grid { rows, cols } => rows.iter().chain(cols.iter()).cloned().collect(),
        }
    }

    /// Suggested grid dimensions (columns, rows) for layout.
    /// Suggested grid dimensions (columns, rows) for layout. Grids count
    /// distinct LEVEL combinations, not variables.
    pub fn suggested_layout(&self, data: &Data, n_panels: usize) -> (usize, usize) {
        match self {
            Facet::None => (1, 1),
            Facet::Wrap { ncol, nrow, .. } => {
                if let Some(ncol) = ncol.filter(|&c| c > 0) {
                    (
                        ncol.min(n_panels.max(1)),
                        (n_panels + ncol - 1) / ncol.max(1),
                    )
                } else if let Some(nrow) = nrow.filter(|&r| r > 0) {
                    let ncols = (n_panels + nrow - 1) / nrow.max(1);
                    (ncols.max(1), nrow)
                } else {
                    let ncol = (n_panels as f64).sqrt().ceil() as usize;
                    (ncol.max(1), (n_panels + ncol - 1) / ncol.max(1))
                }
            }
            Facet::Grid { rows, cols } => {
                let nrows = level_keys(data, rows).len().max(1);
                let ncols = level_keys(data, cols).len().max(1);
                (ncols, nrows)
            }
        }
    }

    /// Split the data into panels. `Wrap` yields one panel per observed
    /// value combination in first-appearance order; `Grid` yields the full
    /// row×col matrix (including empty panels).
    pub fn split(&self, data: &Data) -> GogResult<Vec<Panel>> {
        match self {
            Facet::None => Ok(vec![Panel {
                labels: vec![],
                rows: (0..data.nrows() as u32).collect(),
            }]),
            Facet::Wrap { vars, .. } => {
                let keys = level_keys(data, vars);
                if keys.is_empty() {
                    return Ok(vec![Panel {
                        labels: vec![],
                        rows: (0..data.nrows() as u32).collect(),
                    }]);
                }
                let mut index: HashMap<&[String], usize> = HashMap::new();
                let mut panels: Vec<Panel> = keys
                    .iter()
                    .map(|k| Panel {
                        labels: k.clone(),
                        rows: Vec::new(),
                    })
                    .collect();
                for (pi, key) in keys.iter().enumerate() {
                    index.insert(key.as_slice(), pi);
                }
                for i in 0..data.nrows() {
                    if let Some(key) = key_at(data, i, vars)
                        && let Some(&pi) = index.get(key.as_slice())
                    {
                        panels[pi].rows.push(i as u32);
                    }
                }
                Ok(panels)
            }
            Facet::Grid { rows, cols } => {
                let row_keys = level_keys(data, rows);
                let col_keys = level_keys(data, cols);
                let nrows = row_keys.len().max(1);
                let ncols = col_keys.len().max(1);
                if row_keys.is_empty() && col_keys.is_empty() {
                    return Ok(vec![Panel {
                        labels: vec![],
                        rows: (0..data.nrows() as u32).collect(),
                    }]);
                }
                // Build the full matrix of panels (grid shows empties).
                let mut panels: Vec<Panel> = Vec::with_capacity(nrows * ncols);
                if row_keys.is_empty() {
                    for c in &col_keys {
                        panels.push(Panel {
                            labels: c.clone(),
                            rows: Vec::new(),
                        });
                    }
                } else if col_keys.is_empty() {
                    for r in &row_keys {
                        panels.push(Panel {
                            labels: r.clone(),
                            rows: Vec::new(),
                        });
                    }
                } else {
                    for r in &row_keys {
                        for c in &col_keys {
                            let mut labels = r.clone();
                            labels.extend(c.clone());
                            panels.push(Panel {
                                labels,
                                rows: Vec::new(),
                            });
                        }
                    }
                }
                // Assign rows to their (row-level, col-level) panel.
                let row_index: HashMap<&[String], usize> = row_keys
                    .iter()
                    .enumerate()
                    .map(|(i, k)| (k.as_slice(), i))
                    .collect();
                let col_index: HashMap<&[String], usize> = col_keys
                    .iter()
                    .enumerate()
                    .map(|(i, k)| (k.as_slice(), i))
                    .collect();
                let assign = |panels: &mut Vec<Panel>, pi: usize| {
                    if let Some(p) = panels.get_mut(pi) {
                        p.rows.push(0); // placeholder, corrected below
                    }
                };
                let _ = assign;
                for i in 0..data.nrows() {
                    let rk = key_at(data, i, rows);
                    let ck = key_at(data, i, cols);
                    let ri = rk.as_deref().and_then(|k| row_index.get(k).copied());
                    let ci = ck.as_deref().and_then(|k| col_index.get(k).copied());
                    match (ri, ci) {
                        (Some(ri), Some(ci)) => {
                            if let Some(p) = panels.get_mut(ri * ncols + ci) {
                                p.rows.push(i as u32);
                            }
                        }
                        (Some(ri), None) => {
                            if col_keys.is_empty()
                                && let Some(p) = panels.get_mut(ri)
                            {
                                p.rows.push(i as u32);
                            }
                        }
                        (None, Some(ci)) => {
                            if row_keys.is_empty()
                                && let Some(p) = panels.get_mut(ci)
                            {
                                p.rows.push(i as u32);
                            }
                        }
                        (None, None) => {}
                    }
                }
                Ok(panels)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Column;

    fn sample_data() -> Data {
        Data::from_columns(vec![
            ("x".into(), Column::float(vec![1.0, 2.0, 3.0, 4.0])),
            (
                "d".into(),
                Column::str(vec!["a".into(), "a".into(), "b".into(), "a".into()]),
            ),
            (
                "e".into(),
                Column::str(vec!["p".into(), "q".into(), "p".into(), "q".into()]),
            ),
        ])
        .unwrap()
    }

    #[test]
    fn no_facet_single_panel() {
        let d = sample_data();
        let panels = Facet::None.split(&d).unwrap();
        assert_eq!(panels.len(), 1);
        assert_eq!(panels[0].rows, vec![0, 1, 2, 3]);
        assert!(panels[0].labels.is_empty());
    }

    #[test]
    fn wrap_splits_in_first_appearance_order() {
        let d = sample_data();
        let panels = Facet::Wrap {
            vars: vec!["d".into()],
            ncol: None,
            nrow: None,
        }
        .split(&d)
        .unwrap();
        assert_eq!(panels.len(), 2);
        assert_eq!(panels[0].labels, vec!["a"]);
        assert_eq!(panels[0].rows, vec![0, 1, 3]);
        assert_eq!(panels[1].labels, vec!["b"]);
        assert_eq!(panels[1].rows, vec![2]);
    }

    #[test]
    fn grid_matrix_includes_empty_panels() {
        let mut d = sample_data();
        d.insert(
            "z",
            crate::data::Column::str(vec!["u".into(), "u".into(), "u".into(), "v".into()]),
        );
        let panels = Facet::Grid {
            rows: vec!["d".into()],
            cols: vec!["z".into()],
        }
        .split(&d)
        .unwrap();
        assert_eq!(panels.len(), 4); // 2 row levels × 2 col levels
        assert_eq!(panels[0].labels, vec!["a", "u"]);
        assert_eq!(panels[0].rows, vec![0, 1]);
        assert_eq!(panels[1].labels, vec!["a", "v"]);
        assert_eq!(panels[1].rows, vec![3]);
        assert_eq!(panels[2].labels, vec!["b", "u"]);
        assert_eq!(panels[2].rows, vec![2]);
        assert_eq!(panels[3].labels, vec!["b", "v"]);
        assert!(panels[3].rows.is_empty()); // empty panel kept in grid
    }

    #[test]
    fn suggested_layout_square() {
        let (ncol, nrow) = Facet::Wrap {
            vars: vec![],
            ncol: None,
            nrow: None,
        }
        .suggested_layout(&Data::new(), 9);
        assert_eq!((ncol, nrow), (3, 3));
    }

    #[test]
    fn suggested_layout_explicit_ncol() {
        let (ncol, nrow) = Facet::Wrap {
            vars: vec![],
            ncol: Some(4),
            nrow: None,
        }
        .suggested_layout(&Data::new(), 9);
        assert_eq!((ncol, nrow), (4, 3));
    }
}
