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
mod tests;
