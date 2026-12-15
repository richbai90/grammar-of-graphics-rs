//! Tests for data.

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
