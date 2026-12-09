use std::collections::HashMap;
use std::sync::Arc;

use arrow_array::{Array, BooleanArray, RecordBatch, StringArray};
use arrow_cast::cast;
use arrow_schema::{DataType, Field, Schema};

use crate::error::{GogError, GogResult};

/// Semantic type of a column, used to pick default scales (paper §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DType {
    /// Numeric values with meaningful order and distance (Float, Int).
    Continuous,
    /// Unordered categories (Str, Bool).
    Discrete,
    /// Categories with a user-specified ordering.
    Ordered,
}

/// A single column of plot data with an explicit missing-value mask.
///
/// Mask entries are `true` where the value is missing. Keeping values and
/// mask in plain `Vec`s gives slice-contiguous access for the hot build and
/// render paths.
#[derive(Debug, Clone, PartialEq)]
pub enum Column {
    /// Continuous 64-bit float values.
    Float(Vec<f64>, Vec<bool>),
    /// 64-bit signed integers. Treated as continuous for scale defaults.
    Int(Vec<i64>, Vec<bool>),
    /// Discrete string categories (shared strings make column clones
    /// and row gathers cheap).
    Str(Vec<Arc<str>>, Vec<bool>),
    /// Discrete boolean categories.
    Bool(Vec<bool>, Vec<bool>),
    /// Ordered categories: dense codes indexing `levels`.
    Ordered(Vec<u32>, Vec<bool>, Vec<String>),
}

impl Column {
    pub fn float(values: impl Into<Vec<f64>>) -> Self {
        let v = values.into();
        let mask = vec![false; v.len()];
        Column::Float(v, mask)
    }

    pub fn int(values: impl Into<Vec<i64>>) -> Self {
        let v = values.into();
        let mask = vec![false; v.len()];
        Column::Int(v, mask)
    }

    pub fn str(values: Vec<String>) -> Self {
        let v: Vec<Arc<str>> = values.into_iter().map(Arc::from).collect();
        let mask = vec![false; v.len()];
        Column::Str(v, mask)
    }

    pub fn len(&self) -> usize {
        match self {
            Column::Float(v, _) => v.len(),
            Column::Int(v, _) => v.len(),
            Column::Str(v, _) => v.len(),
            Column::Bool(v, _) => v.len(),
            Column::Ordered(v, _, _) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn dtype(&self) -> DType {
        match self {
            Column::Float(..) | Column::Int(..) => DType::Continuous,
            Column::Str(..) | Column::Bool(..) => DType::Discrete,
            Column::Ordered(..) => DType::Ordered,
        }
    }

    /// True if row `i` is missing.
    pub fn is_missing(&self, i: usize) -> bool {
        match self {
            Column::Float(_, m) | Column::Int(_, m) | Column::Str(_, m) | Column::Bool(_, m) => {
                m.get(i).copied().unwrap_or(true)
            }
            Column::Ordered(_, m, _) => m.get(i).copied().unwrap_or(true),
        }
    }

    /// Total number of missing entries.
    pub fn n_missing(&self) -> usize {
        match self {
            Column::Float(_, m) | Column::Int(_, m) | Column::Str(_, m) | Column::Bool(_, m) => {
                m.iter().filter(|&&v| v).count()
            }
            Column::Ordered(_, m, _) => m.iter().filter(|&&v| v).count(),
        }
    }

    /// Numeric view for continuous scales. Returns None for missing values
    /// and for non-numeric columns.
    pub fn as_f64(&self, i: usize) -> Option<f64> {
        if self.is_missing(i) {
            return None;
        }
        match self {
            Column::Float(v, _) => Some(v[i]),
            Column::Int(v, _) => Some(v[i] as f64),
            _ => None,
        }
    }

    /// String view for discrete scales.
    pub fn as_str(&self, i: usize) -> Option<&str> {
        if self.is_missing(i) {
            return None;
        }
        match self {
            Column::Str(v, _) => Some(v[i].as_ref()),
            Column::Bool(v, _) => Some(if v[i] { "true" } else { "false" }),
            Column::Ordered(c, _, levels) => levels.get(c[i] as usize).map(String::as_str),
            _ => None,
        }
    }

    /// Dense code view for discrete/ordered scales: index into level table.
    pub fn as_code(&self, i: usize) -> Option<u32> {
        if self.is_missing(i) {
            return None;
        }
        match self {
            Column::Ordered(c, ..) => Some(c[i]),
            Column::Str(..) | Column::Bool(..) => {
                // Callers that need dense codes must first train a discrete
                // scale; this accessor only serves ordered columns directly.
                None
            }
            _ => None,
        }
    }

    /// Ordered column level table.
    pub fn levels(&self) -> Option<&[String]> {
        match self {
            Column::Ordered(_, _, levels) => Some(levels.as_slice()),
            _ => None,
        }
    }

    /// Collect distinct non-missing values in order of first appearance.
    pub fn train_levels(&self) -> Vec<String> {
        let mut levels = Vec::new();
        let mut seen: HashMap<String, usize> = HashMap::new();
        for i in 0..self.len() {
            if let Some(s) = self.as_str(i)
                && !seen.contains_key(s)
            {
                seen.insert(s.to_string(), levels.len());
                levels.push(s.to_string());
            }
        }
        levels
    }

    /// Gather rows by index (used for faceting and per-layer subsets).
    pub fn gather(&self, idx: &[u32]) -> GogResult<Column> {
        let out = match self {
            Column::Float(v, m) => Column::Float(
                idx.iter().map(|&i| v[i as usize]).collect(),
                idx.iter().map(|&i| m[i as usize]).collect(),
            ),
            Column::Int(v, m) => Column::Int(
                idx.iter().map(|&i| v[i as usize]).collect(),
                idx.iter().map(|&i| m[i as usize]).collect(),
            ),
            Column::Str(v, m) => Column::Str(
                idx.iter().map(|&i| v[i as usize].clone()).collect(),
                idx.iter().map(|&i| m[i as usize]).collect(),
            ),
            Column::Bool(v, m) => Column::Bool(
                idx.iter().map(|&i| v[i as usize]).collect(),
                idx.iter().map(|&i| m[i as usize]).collect(),
            ),
            Column::Ordered(c, m, levels) => Column::Ordered(
                idx.iter().map(|&i| c[i as usize]).collect(),
                idx.iter().map(|&i| m[i as usize]).collect(),
                levels.clone(),
            ),
        };
        Ok(out)
    }

    /// Import a single Arrow array, casting to a supported layout first.
    pub fn from_arrow(array: &dyn Array) -> GogResult<Column> {
        let dtype = array.data_type();
        match dtype {
            DataType::Float64 => {
                let a = array
                    .as_any()
                    .downcast_ref::<arrow_array::Float64Array>()
                    .ok_or_else(|| GogError::Data("float64 downcast failed".into()))?;
                Ok(Column::Float(a.values().to_vec(), null_mask(a)))
            }
            DataType::Int64 => {
                let a = array
                    .as_any()
                    .downcast_ref::<arrow_array::Int64Array>()
                    .ok_or_else(|| GogError::Data("int64 downcast failed".into()))?;
                Ok(Column::Int(a.values().to_vec(), null_mask(a)))
            }
            DataType::Utf8 => {
                let a = array
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .ok_or_else(|| GogError::Data("utf8 downcast failed".into()))?;
                let values: Vec<Arc<str>> = (0..a.len()).map(|i| Arc::from(a.value(i))).collect();
                Ok(Column::Str(values, null_mask(a)))
            }
            DataType::Boolean => {
                let a = array
                    .as_any()
                    .downcast_ref::<BooleanArray>()
                    .ok_or_else(|| GogError::Data("boolean downcast failed".into()))?;
                let values: Vec<bool> = (0..a.len()).map(|i| a.value(i)).collect();
                Ok(Column::Bool(values, null_mask(a)))
            }
            _ => Self::from_arrow_casted(array),
        }
    }

    /// Fallback: cast unsupported Arrow layouts to a supported one first.
    fn from_arrow_casted(array: &dyn Array) -> GogResult<Column> {
        let dtype = array.data_type();
        let target = match dtype {
            DataType::Int8
            | DataType::Int16
            | DataType::Int32
            | DataType::UInt8
            | DataType::UInt16
            | DataType::UInt32
            | DataType::UInt64
            | DataType::Float16
            | DataType::Float32
            | DataType::Decimal128(..)
            | DataType::Decimal256(..)
            | DataType::Timestamp(..)
            | DataType::Date32
            | DataType::Date64
            | DataType::Time32(..)
            | DataType::Time64(..) => DataType::Float64,
            DataType::LargeUtf8
            | DataType::Utf8View
            | DataType::Dictionary(..)
            | DataType::Binary
            | DataType::LargeBinary
            | DataType::BinaryView
            | DataType::FixedSizeBinary(..) => DataType::Utf8,
            other => {
                return Err(GogError::Data(format!(
                    "unsupported arrow type {other:?}; expected float, int, string, bool or dictionary"
                )));
            }
        };
        let casted = cast(array, &target)
            .map_err(|e| GogError::Data(format!("arrow cast from {dtype:?} failed: {e}")))?;
        Self::from_arrow(casted.as_ref())
    }
}

fn null_mask<A: Array + ?Sized>(a: &A) -> Vec<bool> {
    match a.nulls() {
        Some(n) => n.iter().map(|valid| !valid).collect(),
        None => vec![false; a.len()],
    }
}

/// Columnar plot data: parallel arrays of names and columns.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Data {
    names: Vec<String>,
    columns: Vec<Column>,
}

impl Data {
    pub fn new() -> Self {
        Data::default()
    }

    pub fn from_columns(columns: Vec<(String, Column)>) -> GogResult<Self> {
        let n = columns.first().map(|(_, c)| c.len()).unwrap_or(0);
        for (name, c) in &columns {
            if c.len() != n {
                return Err(GogError::Data(format!(
                    "column {name:?} has {} rows, expected {n}",
                    c.len()
                )));
            }
        }
        Ok(Data {
            names: columns.iter().map(|(n, _)| n.clone()).collect(),
            columns: columns.into_iter().map(|(_, c)| c).collect(),
        })
    }

    pub fn nrows(&self) -> usize {
        self.columns.first().map(Column::len).unwrap_or(0)
    }

    pub fn ncols(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nrows() == 0
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn columns(&self) -> impl Iterator<Item = (&String, &Column)> {
        self.names.iter().zip(self.columns.iter())
    }

    pub fn column(&self, name: &str) -> Option<&Column> {
        self.names
            .iter()
            .position(|n| n == name)
            .map(|i| &self.columns[i])
    }

    pub fn column_mut(&mut self, name: &str) -> Option<&mut Column> {
        self.names
            .iter()
            .position(|n| n == name)
            .map(|i| &mut self.columns[i])
    }

    /// Insert or replace a column (e.g. a stat-computed variable).
    pub fn insert(&mut self, name: impl Into<String>, column: Column) {
        let name = name.into();
        match self.names.iter().position(|n| *n == name) {
            Some(i) => self.columns[i] = column,
            None => {
                self.names.push(name);
                self.columns.push(column);
            }
        }
    }

    pub fn remove(&mut self, name: &str) -> Option<Column> {
        match self.names.iter().position(|n| n == name) {
            Some(i) => {
                self.names.remove(i);
                Some(self.columns.remove(i))
            }
            None => None,
        }
    }

    /// Gather a row subset (faceting, per-layer data).
    pub fn gather(&self, idx: &[u32]) -> GogResult<Data> {
        if idx.is_empty() {
            return Ok(Data::new());
        }
        let columns = self
            .columns
            .iter()
            .map(|c| c.gather(idx))
            .collect::<GogResult<Vec<_>>>()?;
        Ok(Data {
            names: self.names.clone(),
            columns,
        })
    }

    /// Append the rows of `other` (same column set, order-insensitive).
    pub fn append(&mut self, other: &Data) -> GogResult<()> {
        if other.is_empty() {
            return Ok(());
        }
        if self.is_empty() {
            *self = other.clone();
            return Ok(());
        }
        if self.names.len() != other.names.len() {
            return Err(GogError::Data("batch column count mismatch".into()));
        }
        let mut new_columns = Vec::with_capacity(self.columns.len());
        for (i, name) in self.names.iter().enumerate() {
            let Some(other_col) = other.column(name) else {
                return Err(GogError::Data(format!("batch missing column {name:?}")));
            };
            let mut col =
                std::mem::replace(&mut self.columns[i], Column::Float(Vec::new(), Vec::new()));
            col.extend(other_col)?;
            new_columns.push(col);
        }
        self.columns = new_columns;
        Ok(())
    }

    /// Import a full Arrow record batch.
    pub fn from_record_batch(batch: &RecordBatch) -> GogResult<Data> {
        let schema = batch.schema();
        let mut columns = Vec::with_capacity(schema.fields().len());
        for (field, array) in schema.fields().iter().zip(batch.columns()) {
            if field.data_type() == &DataType::Null {
                return Err(GogError::Data(format!(
                    "column {:?} is all-null; supply a concrete type",
                    field.name()
                )));
            }
            columns.push((field.name().clone(), Column::from_arrow(array.as_ref())?));
        }
        Data::from_columns(columns)
    }

    /// Build an empty batch with the given schema (used for Python fallbacks).
    pub fn empty_batch(schema: Schema) -> RecordBatch {
        RecordBatch::new_empty(std::sync::Arc::new(schema))
    }
}

impl Column {
    /// Append the rows of another column (masks aligned by row).
    pub fn extend(&mut self, other: &Column) -> GogResult<()> {
        match (self, other) {
            (Column::Float(v, m), Column::Float(ov, om)) => {
                v.extend_from_slice(ov);
                m.extend_from_slice(om);
            }
            (Column::Int(v, m), Column::Int(ov, om)) => {
                v.extend_from_slice(ov);
                m.extend_from_slice(om);
            }
            (Column::Str(v, m), Column::Str(ov, om)) => {
                v.extend(ov.iter().cloned());
                m.extend_from_slice(om);
            }
            (Column::Bool(v, m), Column::Bool(ov, om)) => {
                v.extend_from_slice(ov);
                m.extend_from_slice(om);
            }
            (Column::Ordered(c, m, l), Column::Ordered(oc, om, ol)) => {
                if l != ol {
                    return Err(GogError::Data("ordered level tables differ".into()));
                }
                c.extend_from_slice(oc);
                m.extend_from_slice(om);
            }
            _ => {
                return Err(GogError::Data(
                    "cannot append mismatched column types".into(),
                ));
            }
        }
        Ok(())
    }
}

/// Build a simple record batch from typed columns (test helper).
pub fn batch_from_fields(fields: Vec<Field>, arrays: Vec<Box<dyn Array>>) -> RecordBatch {
    RecordBatch::try_new(
        std::sync::Arc::new(Schema::new(fields)),
        arrays.into_iter().map(std::sync::Arc::from).collect(),
    )
    .expect("valid test batch")
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrow_array::{Float64Array, Int32Array, Int64Array, StringArray, new_empty_array};

    fn batch(names: &[&str], cols: Vec<Box<dyn Array>>) -> RecordBatch {
        let fields: Vec<Field> = names
            .iter()
            .zip(cols.iter())
            .map(|(n, a)| Field::new(*n, a.data_type().clone(), true))
            .collect();
        batch_from_fields(fields, cols)
    }

    #[test]
    fn basic_column_ops() {
        let c = Column::Float(vec![1.0, 2.0, f64::NAN], vec![false, false, true]);
        assert_eq!(c.len(), 3);
        assert_eq!(c.dtype(), DType::Continuous);
        assert!(c.is_missing(2));
        assert_eq!(c.n_missing(), 1);
        assert_eq!(c.as_f64(1), Some(2.0));
        assert_eq!(c.as_f64(2), None);
        assert_eq!(c.as_str(0), None);
    }

    #[test]
    fn int_is_continuous() {
        let c = Column::int(vec![1, 2, 3]);
        assert_eq!(c.dtype(), DType::Continuous);
        assert_eq!(c.as_f64(2), Some(3.0));
    }

    #[test]
    fn str_levels_in_first_appearance_order() {
        let c = Column::str(vec!["b".into(), "a".into(), "b".into(), "c".into()]);
        assert_eq!(c.dtype(), DType::Discrete);
        assert_eq!(c.train_levels(), vec!["b", "a", "c"]);
    }

    #[test]
    fn ordered_column_codes() {
        let c = Column::Ordered(
            vec![2, 0, 1],
            vec![false; 3],
            vec!["low".into(), "mid".into(), "high".into()],
        );
        assert_eq!(c.dtype(), DType::Ordered);
        assert_eq!(c.as_str(0), Some("high"));
        assert_eq!(c.as_code(1), Some(0));
        assert_eq!(
            c.levels().map(<[String]>::to_vec),
            Some(vec![
                "low".to_string(),
                "mid".to_string(),
                "high".to_string()
            ])
        );
    }

    #[test]
    fn gather_rows() {
        let c = Column::Float(vec![10.0, 20.0, 30.0, 40.0], vec![false; 4]);
        let g = c.gather(&[3, 0]).unwrap();
        assert_eq!(g, Column::Float(vec![40.0, 10.0], vec![false, false]));
        let s = Column::str(vec!["x".into(), "y".into()]);
        let g2 = s.gather(&[1, 1]).unwrap();
        assert_eq!(g2, Column::str(vec!["y".into(), "y".into()]));
    }

    #[test]
    fn data_insert_and_lookup() {
        let mut d = Data::from_columns(vec![
            ("x".into(), Column::float(vec![1.0, 2.0])),
            ("y".into(), Column::float(vec![3.0, 4.0])),
        ])
        .unwrap();
        assert_eq!(d.nrows(), 2);
        assert_eq!(d.ncols(), 2);
        assert!(d.column("x").is_some());
        assert!(d.column("z").is_none());
        d.insert("count", Column::int(vec![10, 20]));
        assert!(d.column("count").is_some());
        d.insert("x", Column::float(vec![9.0, 9.0]));
        assert_eq!(d.column("x"), Some(&Column::float(vec![9.0, 9.0])));
        assert!(d.remove("y").is_some());
        assert_eq!(d.ncols(), 2);
    }

    #[test]
    fn ragged_columns_rejected() {
        let d = Data::from_columns(vec![
            ("x".into(), Column::float(vec![1.0, 2.0])),
            ("y".into(), Column::float(vec![1.0])),
        ]);
        assert!(d.is_err());
    }

    #[test]
    fn record_batch_roundtrip() {
        let b = batch(
            &["x", "y", "cat", "flag"],
            vec![
                Box::new(Float64Array::from(vec![Some(1.0), None, Some(3.0)])),
                Box::new(Int64Array::from(vec![4, 5, 6])),
                Box::new(StringArray::from(vec![Some("a"), Some("b"), None])),
                Box::new(arrow_array::BooleanArray::from(vec![true, false, true])),
            ],
        );
        let d = Data::from_record_batch(&b).unwrap();
        assert_eq!(d.nrows(), 3);
        let x = d.column("x").unwrap();
        assert!(x.is_missing(1));
        assert_eq!(x.as_f64(0), Some(1.0));
        let y = d.column("y").unwrap();
        assert_eq!(y, &Column::int(vec![4, 5, 6]));
        let cat = d.column("cat").unwrap();
        assert!(cat.is_missing(2));
        assert_eq!(cat.as_str(0), Some("a"));
        assert_eq!(d.column("flag").unwrap().dtype(), DType::Discrete);
    }

    #[test]
    fn record_batch_casts_unsupported_layouts() {
        let b = batch(
            &["i32", "f32", "large", "dict"],
            vec![
                Box::new(Int32Array::from(vec![1, 2, 3])),
                Box::new(arrow_array::Float32Array::from(vec![1.5, 2.5, 3.5])),
                Box::new(arrow_array::LargeStringArray::from(vec!["a", "b", "c"])),
                Box::new(
                    arrow_array::DictionaryArray::<arrow_array::types::Int32Type>::from_iter([
                        "x", "y", "x",
                    ]),
                ),
            ],
        );
        let d = Data::from_record_batch(&b).unwrap();
        assert_eq!(d.column("i32").unwrap().as_f64(1), Some(2.0));
        assert_eq!(d.column("f32").unwrap().as_f64(0), Some(1.5));
        assert_eq!(d.column("large").unwrap().as_str(1), Some("b"));
        let dict = d.column("dict").unwrap();
        assert_eq!(dict.dtype(), DType::Discrete);
        assert_eq!(dict.as_str(2), Some("x"));
    }

    #[test]
    fn all_null_column_rejected() {
        let fields = vec![Field::new("n", DataType::Null, true)];
        let arrays: Vec<Box<dyn Array>> = vec![Box::new(new_empty_array(&DataType::Null))];
        let b = batch_from_fields(fields, arrays);
        assert!(matches!(
            Data::from_record_batch(&b),
            Err(GogError::Data(_))
        ));
    }
}
