//! Convert Python tabular and image inputs to core data.

use super::*;

// ---------------------------------------------------------------------------
// Data conversion
// ---------------------------------------------------------------------------

/// Convert a dict of columns into a Data (fallback path). Column values may
/// be lists, tuples or array-likes with a ``tolist`` method (numpy arrays,
/// pandas Series, pyarrow arrays) — converted through ``tolist`` so numeric
/// dtypes infer correctly instead of stringifying.
pub(super) fn dict_to_data(dict: &Bound<'_, PyDict>) -> PyResult<Data> {
    let mut columns: Vec<(String, Column)> = Vec::with_capacity(dict.len());
    for (key, value) in dict.iter() {
        let name: String = key.extract()?;
        let value = if value.hasattr("tolist")? {
            value.call_method0("tolist")?
        } else {
            value
        };
        let list: Vec<Bound<'_, PyAny>> = value.extract().map_err(|_| {
            PyTypeError::new_err(format!(
                "column {name:?} must be a list, tuple or 1-D array"
            ))
        })?;
        if list.is_empty() {
            columns.push((name, Column::Float(Vec::new(), Vec::new())));
            continue;
        }
        if list
            .iter()
            .any(|it| it.is_instance_of::<PyList>() || it.is_instance_of::<PyTuple>())
        {
            return Err(PyTypeError::new_err(format!(
                "column {name:?} is nested; flatten it, or pass a 2-D array to geom_raster(image=...)"
            )));
        }
        columns.push((name, list_to_column(&list)?));
    }
    Data::from_columns(columns).map_err(PyErr::from)
}

pub(super) fn list_to_column(list: &[Bound<'_, PyAny>]) -> PyResult<Column> {
    // Type inference with promotion: bools < ints < floats; strings;
    // anything else is stringified. None holes produce masked entries.
    let mut all_bool = true;
    let mut all_int = true;
    let mut all_float = true;
    let mut all_str = true;
    for item in list {
        if item.is_none() {
            continue;
        }
        if !item.is_instance_of::<PyBool>() {
            all_bool = false;
        }
        if !item.is_instance_of::<PyInt>() && !item.is_instance_of::<PyBool>() {
            all_int = false;
        }
        if !item.is_instance_of::<PyInt>()
            && !item.is_instance_of::<PyFloat>()
            && !item.is_instance_of::<PyBool>()
        {
            all_float = false;
        }
        if !item.is_instance_of::<PyString>() {
            all_str = false;
        }
    }
    let n = list.len();
    if all_bool {
        let mut values = Vec::with_capacity(n);
        let mut mask = vec![false; n];
        for (i, item) in list.iter().enumerate() {
            if item.is_none() {
                mask[i] = true;
                values.push(false);
            } else {
                values.push(item.extract::<bool>()?);
            }
        }
        return Ok(Column::Bool(values, mask));
    }
    if all_int {
        let mut values = Vec::with_capacity(n);
        let mut mask = vec![false; n];
        for (i, item) in list.iter().enumerate() {
            if item.is_none() {
                mask[i] = true;
                values.push(0);
            } else {
                values.push(item.extract::<i64>()?);
            }
        }
        return Ok(Column::Int(values, mask));
    }
    if all_float {
        let mut values = Vec::with_capacity(n);
        let mut mask = vec![false; n];
        for (i, item) in list.iter().enumerate() {
            if item.is_none() {
                mask[i] = true;
                values.push(f64::NAN);
            } else {
                values.push(item.extract::<f64>()?);
            }
        }
        return Ok(Column::Float(values, mask));
    }
    if all_str {
        let mut values = Vec::with_capacity(n);
        let mut mask = vec![false; n];
        for (i, item) in list.iter().enumerate() {
            if item.is_none() {
                mask[i] = true;
                values.push(String::new());
            } else {
                values.push(item.extract::<String>()?);
            }
        }
        return Ok(Column::Str(
            values.into_iter().map(Arc::from).collect(),
            mask,
        ));
    }
    // Fallback: stringify everything.
    let mut values = Vec::with_capacity(n);
    let mut mask = vec![false; n];
    for (i, item) in list.iter().enumerate() {
        if item.is_none() {
            mask[i] = true;
            values.push(String::new());
        } else {
            values.push(item.str()?.to_string());
        }
    }
    Ok(Column::Str(
        values.into_iter().map(Arc::from).collect(),
        mask,
    ))
}

/// Shape of a numpy ``ndarray`` (matched by type name so pandas frames and
/// other ``__array__`` objects keep their own paths), or `None` for
/// non-ndarray objects.
pub(super) fn ndarray_shape(obj: &Bound<'_, PyAny>) -> PyResult<Option<Vec<usize>>> {
    if obj.get_type().name()?.to_str()? != "ndarray" {
        return Ok(None);
    }
    let shape = obj.getattr("shape")?;
    Ok(Some(shape.extract().map_err(|_| {
        PyValueError::new_err("invalid ndarray shape attribute")
    })?))
}

/// Interpret a 1-D/2-D ndarray as plot data: 1-D becomes ``index`` (row
/// position 0..n) + ``value`` columns so position geoms plot it
/// matplotlib-style (x = index, y = value); 2-D becomes the image long
/// format (``x`` = column index, ``y`` = row index, ``value`` = intensity)
/// so `geom_raster` renders it the way matplotlib's imshow does.
pub(super) fn ndarray_to_data(obj: &Bound<'_, PyAny>, shape: &[usize]) -> PyResult<Data> {
    match shape.len() {
        1 => {
            let list = obj.call_method0("tolist")?;
            let items: Vec<Bound<'_, PyAny>> = list.extract()?;
            let col = list_to_column(&items)?;
            one_dim_data(col)
        }
        2 => Ok(image_long_data(obj)?.0),
        other => Err(PyTypeError::new_err(format!(
            "unsupported ndarray dimensionality ({other}); a 1-D array becomes \
             \"index\"/\"value\" columns, a 2-D array is treated as an image \
             (x=column, y=row, value=intensity), and 3-D RGB arrays belong in \
             geom_raster(image=...)"
        ))),
    }
}

/// Frame a 1-D array as plot data: ``index`` = row position 0..n (the x
/// matplotlib uses for a bare vector) and ``value`` = the samples.
pub(super) fn one_dim_data(col: Column) -> PyResult<Data> {
    let indices: Vec<f64> = (0..col.len()).map(|i| i as f64).collect();
    Data::from_columns(vec![
        ("index".into(), Column::float(indices)),
        ("value".into(), col),
    ])
    .map_err(PyErr::from)
}

/// Convert a 2-D numeric array (ndarray or nested sequence) into the image
/// long format: one row per pixel with ``x`` = column index, ``y`` = row
/// index (row-major order) and ``value`` = intensity. Returns the data plus
/// `(rows, cols)`.
pub(super) fn image_long_data(obj: &Bound<'_, PyAny>) -> PyResult<(Data, usize, usize)> {
    let flat = if obj.hasattr("tolist")? {
        obj.call_method0("tolist")?
    } else {
        obj.clone()
    };
    let rows: Vec<Vec<f64>> = flat.extract().map_err(|_| {
        PyTypeError::new_err("image data must be a 2-D numeric array (rows × cols) of numbers")
    })?;
    let h = rows.len();
    let w = rows.first().map(Vec::len).unwrap_or(0);
    if rows.iter().any(|r| r.len() != w) {
        return Err(PyValueError::new_err(
            "image data rows must all have the same length",
        ));
    }
    let n = h * w;
    let mut xs = Vec::with_capacity(n);
    let mut ys = Vec::with_capacity(n);
    let mut vs = Vec::with_capacity(n);
    for (i, row) in rows.iter().enumerate() {
        for (j, v) in row.iter().enumerate() {
            xs.push(j as f64);
            ys.push(i as f64);
            vs.push(*v);
        }
    }
    let data = Data::from_columns(vec![
        ("x".into(), Column::float(xs)),
        ("y".into(), Column::float(ys)),
        ("value".into(), Column::float(vs)),
    ])
    .map_err(PyErr::from)?;
    Ok((data, h, w))
}

/// True when the array's numpy dtype is floating point (matplotlib then
/// treats samples as [0, 1] intensities); `None` when there is no dtype.
pub(super) fn dtype_is_float(obj: &Bound<'_, PyAny>) -> Option<bool> {
    let name = obj
        .getattr("dtype")
        .ok()?
        .getattr("name")
        .ok()?
        .extract::<String>()
        .ok()?;
    Some(name.starts_with("float") || name.starts_with("complex"))
}

/// Encode an H×W×3 (RGB) or H×W×4 (RGBA) numeric array as PNG bytes for the
/// image-annotation path. Float arrays are interpreted as [0, 1] intensities
/// (clamped, like matplotlib's imshow); other dtypes are clamped to
/// [0, 255]. `flip` reverses the row order (origin handling).
pub(super) fn image_png_bytes(
    obj: &Bound<'_, PyAny>,
    flip: bool,
) -> PyResult<(Vec<u8>, usize, usize)> {
    let rows: Vec<Vec<Vec<f64>>> = obj
        .call_method0("tolist")?
        .extract()
        .map_err(|_| PyTypeError::new_err("image data must be a numeric array"))?;
    let h = rows.len();
    let w = rows.first().map(Vec::len).unwrap_or(0);
    if h == 0 || w == 0 {
        return Err(PyValueError::new_err("image array is empty"));
    }
    if rows.iter().any(|r| r.len() != w) {
        return Err(PyValueError::new_err(
            "image array rows must all have the same length",
        ));
    }
    let channels = rows[0][0].len();
    if rows
        .iter()
        .flat_map(|r| r.iter())
        .any(|px| px.len() != channels)
    {
        return Err(PyValueError::new_err(
            "image array pixels must all have the same number of channels",
        ));
    }
    if channels != 3 && channels != 4 {
        return Err(PyValueError::new_err(format!(
            "geom_raster image= expects 3 (RGB) or 4 (RGBA) channels per pixel, got {channels}; convert channel order yourself (e.g. cv2.cvtColor BGR→RGB)"
        )));
    }
    // matplotlib semantics: float input is [0, 1] (scaled), integers are
    // [0, 255]. Without a dtype (plain nested lists) fall back to a
    // max-value heuristic.
    let float_input = dtype_is_float(obj).unwrap_or_else(|| {
        let max = rows
            .iter()
            .flat_map(|r| r.iter())
            .flat_map(|px| px.iter())
            .fold(0.0f64, |m, v| m.max(*v));
        max <= 1.0
    });
    let sample = |v: f64| -> u8 {
        if float_input {
            (v.clamp(0.0, 1.0) * 255.0).round() as u8
        } else {
            v.round().clamp(0.0, 255.0) as u8
        }
    };
    let mut img = image::RgbaImage::new(w as u32, h as u32);
    for (i, row) in rows.iter().enumerate() {
        let y = if flip { h - 1 - i } else { i };
        for (j, px) in row.iter().enumerate() {
            let alpha = if channels == 4 { sample(px[3]) } else { 255 };
            img.put_pixel(
                j as u32,
                y as u32,
                image::Rgba([sample(px[0]), sample(px[1]), sample(px[2]), alpha]),
            );
        }
    }
    let mut bytes = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut bytes),
        image::ImageOutputFormat::Png,
    )
    .map_err(|e| PyErr::from(GogError::Render(format!("png encode: {e}"))))?;
    Ok((bytes, h, w))
}

/// Panel domain of an image-style long-format data (columns x, y, value):
/// `(rows, cols)` derived from the maxima, or `None` when absent/empty.
pub(super) fn data_dims(data: &Data) -> Option<(usize, usize)> {
    let (x, y) = (data.column("x")?, data.column("y")?);
    let mut xmax = f64::MIN;
    let mut ymax = f64::MIN;
    for i in 0..data.nrows() {
        if let Some(v) = x.as_f64(i) {
            xmax = xmax.max(v);
        }
        if let Some(v) = y.as_f64(i) {
            ymax = ymax.max(v);
        }
    }
    if !xmax.is_finite() || !ymax.is_finite() {
        return None;
    }
    Some((ymax as usize + 1, xmax as usize + 1))
}

/// Pin the position scales to an image's pixel grid: cell centers span
/// 0..n-1 with half-pixel extents, no expansion, and (for origin="upper")
/// a reversed y axis so row 0 draws at the top like matplotlib's imshow.
pub(super) fn apply_image_scales(spec: &mut PlotSpec, w: usize, h: usize, upper: bool) {
    with_scale(spec, Aesthetic::X, |s| {
        s.limits = Some(ScaleLimits::Continuous(-0.5, w as f64 - 0.5));
        s.expand = (0.0, 0.0);
    });
    with_scale(spec, Aesthetic::Y, |s| {
        s.limits = Some(ScaleLimits::Continuous(-0.5, h as f64 - 0.5));
        s.expand = (0.0, 0.0);
        if upper {
            s.transform = Transform::Reverse;
        }
    });
}

/// Interpret `geom_matrix(labels=...)`: `True` labels cells with the fill
/// (or color) variable, `"percent"` uses the reserved percentage
/// after-stat, and `False`/`None` leaves the mapping untouched.
pub(super) fn resolve_matrix_labels(
    labels: Option<&Bound<'_, PyAny>>,
    mapping: &mut Mapping,
    plot_mapping: &Mapping,
) -> PyResult<()> {
    let Some(labels) = labels else {
        return Ok(());
    };
    if let Ok(flag) = labels.extract::<bool>() {
        if !flag {
            return Ok(());
        }
        // True: annotate each cell with its fill (fallback color) value.
        let source = mapping
            .get(Aesthetic::Fill)
            .or_else(|| plot_mapping.get(Aesthetic::Fill))
            .or_else(|| mapping.get(Aesthetic::Color))
            .or_else(|| plot_mapping.get(Aesthetic::Color))
            .cloned();
        let Some(source) = source else {
            return Err(PyValueError::new_err(
                "geom_matrix(labels=True) needs a fill (or color) aesthetic to annotate",
            ));
        };
        mapping.set(Aesthetic::Label, source);
        return Ok(());
    }
    if let Ok(text) = labels.extract::<String>() {
        if text.eq_ignore_ascii_case("percent") {
            mapping.set(Aesthetic::Label, AesSpec::AfterStat("percent".into()));
            return Ok(());
        }
        return Err(PyValueError::new_err(format!(
            "geom_matrix labels= must be True, False or \"percent\", got {text:?}"
        )));
    }
    Err(PyTypeError::new_err(
        "geom_matrix labels= must be True, False, None or the string \"percent\"",
    ))
}

/// An array-like passed to `geom_raster(image=...)`: a 2-D value array
/// becomes long-format raster data; an H×W×3/4 array becomes PNG bytes
/// for the true-color annotation path.
pub(super) enum ImageInput {
    Gray { data: Data, h: usize, w: usize },
    Rgb { png: Vec<u8>, h: usize, w: usize },
}

/// Classify an image array by shape: ndarray via its `shape` attribute,
/// other array-likes (nested lists/tuples) by attempting 2-D then 3-D
/// extraction. `flip` reverses rows for the bitmap path (origin handling).
pub(super) fn classify_image_input(obj: &Bound<'_, PyAny>, flip: bool) -> PyResult<ImageInput> {
    if let Some(shape) = ndarray_shape(obj)? {
        return match shape.len() {
            2 => image_long_data(obj).map(|(data, h, w)| ImageInput::Gray { data, h, w }),
            3 => image_png_bytes(obj, flip).map(|(png, h, w)| ImageInput::Rgb { png, h, w }),
            other => Err(PyValueError::new_err(format!(
                "geom_raster image= expects a 2-D (grayscale) or 3-D (RGB/RGBA) array, got {other} dimensions"
            ))),
        };
    }
    if let Ok((data, h, w)) = image_long_data(obj) {
        return Ok(ImageInput::Gray { data, h, w });
    }
    if let Ok((png, h, w)) = image_png_bytes(obj, flip) {
        return Ok(ImageInput::Rgb { png, h, w });
    }
    Err(PyTypeError::new_err(
        "geom_raster image= expects a 2-D numeric array or a 3-D (H, W, 3|4) RGB/RGBA array",
    ))
}

/// Top-level Python sequence (list/tuple), symmetric with ndarrays:
/// 1-D becomes ``index``/``value`` columns; a 2-D nested numeric list is
/// treated as an image.
pub(super) fn sequence_to_data(obj: &Bound<'_, PyAny>) -> PyResult<Data> {
    let items: Vec<Bound<'_, PyAny>> = obj.extract()?;
    if items
        .iter()
        .any(|it| it.is_instance_of::<PyList>() || it.is_instance_of::<PyTuple>())
    {
        return Ok(image_long_data(obj)?.0);
    }
    let col = list_to_column(&items)?;
    one_dim_data(col)
}

/// Accept anything exposing the Arrow C stream interface (polars, pandas
/// ≥ 2.2, pyarrow), a plain dict of columns, or an array (ndarray or
/// nested sequence).
pub(super) fn py_to_data(obj: &Bound<'_, PyAny>) -> PyResult<Data> {
    if obj.is_instance_of::<PyDict>() {
        let dict = obj.cast::<PyDict>()?;
        return dict_to_data(dict);
    }
    if obj.hasattr("__arrow_c_stream__")? {
        let stream_obj = obj.call_method0("__arrow_c_stream__")?;
        let capsule = stream_obj.cast_into::<PyCapsule>().map_err(|_| {
            PyTypeError::new_err("__arrow_c_stream__ did not return an arrow capsule")
        })?;
        let ptr = capsule
            .pointer_checked(Some(c"arrow_array_stream"))
            .map_err(|e| PyValueError::new_err(format!("invalid arrow stream capsule: {e}")))?;
        let raw = ptr.as_ptr() as *mut FFI_ArrowArrayStream;
        // SAFETY: the capsule guarantees a valid FFI_ArrowArrayStream; the
        // reader takes ownership (release is idempotent per the C stream
        // interface spec, so capsule destruction stays safe).
        let reader = unsafe { ArrowArrayStreamReader::from_raw(raw) }
            .map_err(|e| PyValueError::new_err(format!("invalid arrow stream: {e}")))?;
        let mut data = Data::new();
        for batch in reader {
            let batch = batch.map_err(|e| PyValueError::new_err(format!("arrow batch: {e}")))?;
            let part = Data::from_record_batch(&batch).map_err(PyErr::from)?;
            data.append(&part).map_err(PyErr::from)?;
        }
        return Ok(data);
    }
    if obj.is_instance_of::<PyList>() || obj.is_instance_of::<PyTuple>() {
        return sequence_to_data(obj);
    }
    if let Some(shape) = ndarray_shape(obj)? {
        return ndarray_to_data(obj, &shape);
    }
    Err(PyTypeError::new_err(format!(
        "unsupported data type {}; pass a DataFrame with __arrow_c_stream__ (polars, pandas, pyarrow), a dict of columns, or a 1-D/2-D array",
        obj.get_type().name()?
    )))
}
