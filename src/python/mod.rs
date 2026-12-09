//! PyO3 bindings: the fluent Python surface over the pure-Rust core.
//!
//! ```python
//! from gog import ggplot, aes
//! (ggplot(df, aes(x="carat", y="price", color="clarity"))
//!     .geom_point()
//!     .scale_x_log10()
//!     .save("out.png"))
//! ```
use std::sync::Arc;

use arrow_array::ffi_stream::{ArrowArrayStreamReader, FFI_ArrowArrayStream};
use pyo3::exceptions::{PyIOError, PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyBytes, PyCapsule, PyDict, PyFloat, PyInt, PyString};

use crate::build::{ImageSpec, PlotSpec, build, parse_color};
use crate::coord::{Coord, ThetaAxis};
use crate::data::{Column, DType, Data};
use crate::error::GogError;
use crate::facet::Facet;
use crate::geom::{Geom, GeomKind};
use crate::layer::Layer;
use crate::mapping::{AesSpec, Aesthetic, Mapping, Value};
use crate::position::PositionKind;
use crate::scale::{Palette, Scale, ScaleLimits, Transform};
use crate::stat::{StatKind, StatParams};

/// Map crate errors onto Python exception types.
impl From<GogError> for PyErr {
    fn from(e: GogError) -> PyErr {
        match e {
            GogError::Render(msg) => PyRuntimeError::new_err(msg),
            GogError::Data(msg)
            | GogError::Spec(msg)
            | GogError::UnknownVariable(msg)
            | GogError::Scale(msg) => PyValueError::new_err(msg),
        }
    }
}

// ---------------------------------------------------------------------------
// aes()
// ---------------------------------------------------------------------------

/// Marker for a variable computed by a statistic, created by
/// `after_stat("name")`; usable anywhere an aesthetic value is accepted.
#[pyclass(name = "AfterStat")]
#[derive(Clone)]
pub struct PyAfterStat {
    #[pyo3(get)]
    pub name: String,
}

#[pymethods]
impl PyAfterStat {
    /// Return a one-line summary of the spec.
    fn __repr__(&self) -> String {
        format!("after_stat({:?})", self.name)
    }
}

/// Reference a statistic-computed variable in an aesthetic mapping
/// (paper §6.1): `aes(y=after_stat("count"))` maps y to the bin count
/// that `geom_histogram` computes.
#[pyfunction]
pub fn after_stat(name: String) -> PyAfterStat {
    PyAfterStat { name }
}

/// An aesthetic mapping built by `aes()`: positional arguments fill
/// `x` then `y`; keyword arguments name aesthetics directly. String
/// values are column names (or `..name..` after-stat references),
/// numbers and bools become constants, and `after_stat("count")`
/// values reference stat-computed variables.
#[pyclass(name = "aes")]
#[derive(Clone)]
pub struct PyAes {
    pub mapping: Mapping,
}

fn value_to_spec(value: Bound<'_, PyAny>) -> PyResult<AesSpec> {
    if value.is_instance_of::<PyString>() {
        let s: String = value.extract()?;
        return Ok(AesSpec::parse(&s));
    }
    if value.is_instance_of::<PyBool>() {
        let b: bool = value.extract()?;
        return Ok(AesSpec::Const(Value::Bool(b)));
    }
    if value.is_instance_of::<PyInt>() {
        let n: f64 = value.extract()?;
        return Ok(AesSpec::Const(Value::Num(n)));
    }
    if value.is_instance_of::<PyFloat>() {
        let n: f64 = value.extract()?;
        return Ok(AesSpec::Const(Value::Num(n)));
    }
    if value.is_instance_of::<PyAfterStat>() {
        let marker: PyRef<'_, PyAfterStat> = value.extract()?;
        return Ok(AesSpec::AfterStat(marker.name.clone()));
    }
    Err(PyTypeError::new_err(format!(
        "unsupported aesthetic value of type {} in aes(); expected a string, number, bool or after_stat()",
        value.get_type().name()?
    )))
}

/// Layer parameters that are not aesthetics.
struct LayerParams {
    position: PositionKind,
    width: Option<f64>,
    bin_width: Option<f64>,
    bin_height: Option<f64>,
    bins: Option<usize>,
    bandwidth: Option<f64>,
    n: Option<usize>,
    quantiles: Option<Vec<f64>>,
    /// Per-layer data override (Minard-style, paper §5).
    data: Option<Arc<Data>>,
}

fn kwargs_to_layer(
    py: Python<'_>,
    kwargs: Option<&Bound<'_, PyDict>>,
) -> PyResult<(Mapping, LayerParams)> {
    let mut mapping = Mapping::new();
    let mut params = LayerParams {
        position: PositionKind::Identity,
        width: None,
        bin_width: None,
        bin_height: None,
        bins: None,
        bandwidth: None,
        n: None,
        quantiles: None,
        data: None,
    };
    if let Some(kwargs) = kwargs {
        for (key, value) in kwargs.iter() {
            let name: String = key.extract()?;
            match name.as_str() {
                "data" => params.data = Some(Arc::new(py_to_data(&value)?)),
                "position" => {
                    let pos: String = value.extract()?;
                    params.position = match pos.as_str() {
                        "identity" => PositionKind::Identity,
                        "stack" => PositionKind::Stack,
                        "dodge" => PositionKind::Dodge,
                        "jitter" => PositionKind::Jitter,
                        other => {
                            return Err(PyValueError::new_err(format!(
                                "unknown position {other:?}"
                            )));
                        }
                    };
                }
                "width" => params.width = Some(value.extract()?),
                "bin_width" => params.bin_width = Some(value.extract()?),
                "bin_height" => params.bin_height = Some(value.extract()?),
                "bins" => params.bins = Some(value.extract()?),
                "bandwidth" => params.bandwidth = Some(value.extract()?),
                "n" => params.n = Some(value.extract()?),
                // Constant image path for geom_image (the `image=` kwarg
                // naming a column flows through Aesthetic::parse instead).
                "image_path" => {
                    let path: String = value.extract()?;
                    mapping.set(Aesthetic::Image, AesSpec::Const(Value::Str(path)));
                }
                "quantiles" => {
                    params.quantiles = Some(
                        value
                            .try_iter()?
                            .map(|v| v?.extract())
                            .collect::<PyResult<Vec<f64>>>()?,
                    )
                }
                _ => {
                    let aes = Aesthetic::parse(&name).ok_or_else(|| {
                        PyValueError::new_err(format!("unknown aesthetic {name:?} in layer kwargs"))
                    })?;
                    mapping.set(aes, value_to_spec(value.clone())?);
                    let _ = py;
                }
            }
        }
    }
    Ok((mapping, params))
}

#[pymethods]
impl PyAes {
    #[new]
    #[pyo3(signature = (*args, **kwargs))]
    fn new(args: &Bound<'_, PyAny>, kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<Self> {
        let mut mapping = Mapping::new();
        let positional: Vec<Bound<'_, PyAny>> = args.extract()?;
        let names = [Aesthetic::X, Aesthetic::Y];
        for (i, value) in positional.iter().enumerate() {
            if i >= names.len() {
                return Err(PyValueError::new_err(
                    "aes() accepts at most 2 positional arguments (x, y)",
                ));
            }
            mapping.set(names[i], value_to_spec(value.clone())?);
        }
        if let Some(kwargs) = kwargs {
            for (key, value) in kwargs.iter() {
                let name: String = key.extract()?;
                let aes = Aesthetic::parse(&name).ok_or_else(|| {
                    PyValueError::new_err(format!("unknown aesthetic {name:?} in aes()"))
                })?;
                mapping.set(aes, value_to_spec(value.clone())?);
            }
        }
        Ok(PyAes { mapping })
    }

    /// Return a one-line summary of the spec.
    fn __repr__(&self) -> String {
        let parts: Vec<String> = self
            .mapping
            .iter()
            .map(|(aes, spec)| match spec {
                AesSpec::Var(v) => format!("{}={:?}", aes.name(), v),
                AesSpec::AfterStat(v) => format!("{}=after_stat({:?})", aes.name(), v),
                AesSpec::Const(v) => format!("{}={}", aes.name(), v),
            })
            .collect();
        format!("aes({})", parts.join(", "))
    }
}

// ---------------------------------------------------------------------------
// Data conversion
// ---------------------------------------------------------------------------

/// Convert a dict of lists into a Data (fallback path).
fn dict_to_data(dict: &Bound<'_, PyDict>) -> PyResult<Data> {
    let mut columns: Vec<(String, Column)> = Vec::with_capacity(dict.len());
    for (key, value) in dict.iter() {
        let name: String = key.extract()?;
        let list: Vec<Bound<'_, PyAny>> = value.extract()?;
        if list.is_empty() {
            columns.push((name, Column::Float(Vec::new(), Vec::new())));
            continue;
        }
        columns.push((name, list_to_column(&list)?));
    }
    Data::from_columns(columns).map_err(PyErr::from)
}

fn list_to_column(list: &[Bound<'_, PyAny>]) -> PyResult<Column> {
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

/// Accept anything exposing the Arrow C stream interface (polars, pandas
/// ≥ 2.2, pyarrow) or a plain dict of lists.
fn py_to_data(obj: &Bound<'_, PyAny>) -> PyResult<Data> {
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
    Err(PyTypeError::new_err(format!(
        "unsupported data type {}; pass a DataFrame with __arrow_c_stream__ (polars, pandas, pyarrow) or a dict of lists",
        obj.get_type().name()?
    )))
}

// ---------------------------------------------------------------------------
// Plot
// ---------------------------------------------------------------------------

/// A composable plot specification: data + default mapping + layers +
/// scales + facets + coordinates. Every chain method returns a new
/// independent `Plot`, so partial specs stay reusable. Render with
/// `save()`, `png()`, `svg()`, or let Jupyter call `_repr_png_`.
#[pyclass(name = "Plot")]
#[derive(Clone)]
pub struct PyPlot {
    pub spec: PlotSpec,
}

fn aes_to_mapping(aes: &Bound<'_, PyAny>) -> PyResult<Mapping> {
    let aes_obj = aes
        .cast::<PyAes>()
        .map_err(|_| PyTypeError::new_err("mapping must be an aes(...) value"))?;
    Ok(aes_obj.borrow().mapping.clone())
}

fn value_list(v: &Bound<'_, PyAny>) -> PyResult<Vec<Value>> {
    let list: Vec<Bound<'_, PyAny>> = v
        .extract()
        .map_err(|_| PyTypeError::new_err("expected a list of numbers or strings"))?;
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        if item.is_instance_of::<PyString>() {
            out.push(Value::Str(item.extract()?));
        } else {
            let n: f64 = item
                .extract()
                .map_err(|_| PyTypeError::new_err("expected a list of numbers or strings"))?;
            out.push(Value::Num(n));
        }
    }
    Ok(out)
}

fn parse_limits(v: &Bound<'_, PyAny>) -> PyResult<ScaleLimits> {
    let pair: Vec<Bound<'_, PyAny>> = v.extract()?;
    if pair.len() != 2 {
        return Err(PyValueError::new_err("limits must be a (low, high) pair"));
    }
    let lo: f64 = pair[0].extract()?;
    let hi: f64 = pair[1].extract()?;
    Ok(ScaleLimits::Continuous(lo, hi))
}

fn dtype_of(plot_spec: &PlotSpec, aes: Aesthetic) -> DType {
    // Infer from the plot data when available; constant/unknown → default.
    for layer in &plot_spec.layers {
        for (a, aes_spec) in layer.mapping.iter() {
            if a != aes || matches!(aes_spec, AesSpec::Const(_) | AesSpec::AfterStat(_)) {
                continue;
            }
            let name = aes_spec.variable();
            let source = layer
                .data
                .as_ref()
                .map(Arc::as_ref)
                .unwrap_or(&plot_spec.data);
            if let Some(col) = source.column(name) {
                return col.dtype();
            }
        }
    }
    for (a, aes_spec) in plot_spec.mapping.iter() {
        if a != aes || matches!(aes_spec, AesSpec::Const(_) | AesSpec::AfterStat(_)) {
            continue;
        }
        let name = aes_spec.variable();
        if let Some(col) = plot_spec.data.column(name) {
            return col.dtype();
        }
    }
    DType::Continuous
}

/// Find (or create) the scale for an aesthetic, then mutate it in place.
fn with_scale<F>(spec: &mut PlotSpec, aes: Aesthetic, f: F)
where
    F: FnOnce(&mut Scale),
{
    let dtype = dtype_of(spec, aes);
    if let Some(existing) = spec.scales.iter_mut().find(|s| s.aesthetic == aes) {
        f(existing);
    } else {
        let mut s = Scale::default_for(aes, dtype).unwrap_or(Scale::log10(aes));
        f(&mut s);
        spec.scales.push(s);
    }
}

#[pymethods]
impl PyPlot {
    #[new]
    #[pyo3(signature = (data=None, mapping=None))]
    #[doc = "Create a plot from a dataset and a default `aes` mapping; data may be any `__arrow_c_stream__` object or a dict of lists."]
    fn new(data: Option<&Bound<'_, PyAny>>, mapping: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let mut spec = PlotSpec::default();
        if let Some(d) = data {
            spec.data = Arc::new(py_to_data(d)?);
        }
        if let Some(m) = mapping {
            spec.mapping = aes_to_mapping(m)?;
        }
        Ok(PyPlot { spec })
    }

    // -- Layers -------------------------------------------------------------

    #[pyo3(signature = (**kwargs))]
    /// Add a point layer.
    ///
    /// Kwargs name aesthetics (`x=`, `color=`, ...); `data=` overrides the
    /// layer dataset; `position=` may be "identity", "stack", "dodge" or
    /// "jitter".
    fn geom_point(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        self.add_geom(py, GeomKind::Point, kwargs, None)
    }

    #[pyo3(signature = (**kwargs))]
    /// Add a text layer drawing the `label` aesthetic at each position.
    /// `size=` (constant number) sets the font size.
    fn geom_text(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        self.add_geom(py, GeomKind::Text, kwargs, None)
    }

    #[pyo3(signature = (**kwargs))]
    /// Add a path layer connecting rows in data order; paths are split
    /// by the `group` aesthetic.
    fn geom_path(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        self.add_geom(py, GeomKind::Path, kwargs, None)
    }

    #[pyo3(signature = (**kwargs))]
    /// Add a line layer (a path whose points are sorted by x within
    /// each group).
    fn geom_line(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        self.add_geom(py, GeomKind::Line, kwargs, None)
    }

    #[pyo3(signature = (**kwargs))]
    /// Add a filled polygon layer; polygons close per `group`.
    fn geom_polygon(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        self.add_geom(py, GeomKind::Polygon, kwargs, None)
    }

    #[pyo3(signature = (**kwargs))]
    /// Add a bar layer: counts per discrete x level by default (stacked
    /// when a fill/color aesthetic is present), or identity bars when y is
    /// mapped with an identity stat. `width=` sets the slot fraction (1.0
    /// fills the slot, required for full-circle pies).
    fn geom_bar(&self, py: Python<'_>, kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<Py<PyPlot>> {
        // ggplot2's geom_bar stacks by default.
        self.add_geom(py, GeomKind::Bar, kwargs, Some(PositionKind::Stack))
    }

    #[pyo3(signature = (**kwargs))]
    /// Add a histogram layer: bin stat + bar. Parameterize by bin width
    /// (paper §6.1): `bin_width=5`, or `bins=30` (the default), or
    /// `breaks=[...]`. Stacks when a fill aesthetic is present.
    fn geom_histogram(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        self.add_geom(py, GeomKind::Histogram, kwargs, Some(PositionKind::Stack))
    }

    #[pyo3(signature = (**kwargs))]
    /// Add a boxplot layer: per-group five-number summaries with
    /// whiskers, box and median.
    fn geom_boxplot(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        self.add_geom(py, GeomKind::Boxplot, kwargs, None)
    }

    #[pyo3(signature = (**kwargs))]
    /// Add an error-bar layer; requires `ymin`/`ymax` interval columns
    /// (from a stat or after-stat mappings).
    fn geom_errorbar(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        self.add_geom(py, GeomKind::Errorbar, kwargs, None)
    }

    #[pyo3(signature = (**kwargs))]
    /// Add a ribbon (band) layer spanning `ymin` to `ymax`, e.g. a
    /// density curve or confidence band.
    fn geom_ribbon(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        self.add_geom(py, GeomKind::Ribbon, kwargs, None)
    }

    #[pyo3(signature = (**kwargs))]
    /// Add a tile layer: rectangle cells centered at (x, y) with small
    /// gaps (`width=` sets the cell fraction, default 0.9); fill comes
    /// from the fill/color scale. Heatmap geometry (paper §3.1.3).
    fn geom_tile(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        self.add_geom(py, GeomKind::Tile, kwargs, None)
    }

    #[pyo3(signature = (**kwargs))]
    /// Add a raster layer: rectangle cells centered at (x, y) filling
    /// their extents completely (no gaps, width forced to 1.0).
    fn geom_raster(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        self.add_geom(py, GeomKind::Raster, kwargs, None)
    }

    #[pyo3(signature = (**kwargs))]
    /// Add an image-stamp layer: the `image` aesthetic (a column of file
    /// paths) or `image_path=` (a constant path) picks an image per row,
    /// drawn centered at (x, y); `size=` sets the width in px (default
    /// 48), height follows the aspect ratio.
    fn geom_image(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        self.add_geom(py, GeomKind::Image, kwargs, None)
    }

    #[pyo3(signature = (**kwargs))]
    /// Add a point layer with uniform jitter to reduce overplotting;
    /// `amount=` (fraction of the panel) controls the spread.
    fn geom_jitter(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        let (mapping, mut params) = kwargs_to_layer(py, kwargs)?;
        let mut layer = Layer::new(Geom::new(GeomKind::Point));
        layer.mapping = mapping;
        layer.data = params.data.take();
        layer.position = PositionKind::Jitter;
        layer.stat_params = params_to_stat(&params);
        spec.layers.push(layer);
        Py::new(py, PyPlot { spec })
    }

    #[pyo3(signature = (**kwargs))]
    /// Add a density layer: a Gaussian kernel density estimate
    /// (Silverman bandwidth unless `bandwidth=` given; `n=` grid points)
    /// drawn as a filled ribbon.
    fn geom_density(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        let (mapping, mut params) = kwargs_to_layer(py, kwargs)?;
        let mut layer = Layer::new(Geom::new(GeomKind::Ribbon)).with_stat(StatKind::Density);
        layer.mapping = mapping;
        layer.data = params.data.take();
        layer.stat_params = params_to_stat(&params);
        // The ribbon needs ymin/ymax from the density output.
        layer
            .mapping
            .set(Aesthetic::Y, AesSpec::AfterStat("density".into()));
        spec.layers.push(layer);
        Py::new(py, PyPlot { spec })
    }

    #[pyo3(signature = (**kwargs))]
    /// Add a contour layer: isolines of a 2d Gaussian KDE via marching
    /// squares. Needs x and y; `n=` sets the evaluation grid resolution
    /// (default 30).
    fn geom_contour(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        let (mapping, mut params) = kwargs_to_layer(py, kwargs)?;
        let mut layer = Layer::new(Geom::new(GeomKind::Path)).with_stat(StatKind::Contour);
        layer.mapping = mapping;
        layer.data = params.data.take();
        layer.stat_params = params_to_stat(&params);
        spec.layers.push(layer);
        Py::new(py, PyPlot { spec })
    }

    #[pyo3(signature = (**kwargs))]
    /// Add a quantile-quantile layer: sorted sample (the y aesthetic, or
    /// x when y is absent) against theoretical normal quantiles.
    fn stat_qq(&self, py: Python<'_>, kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        let (mapping, mut params) = kwargs_to_layer(py, kwargs)?;
        let mut layer = Layer::new(Geom::new(GeomKind::Point)).with_stat(StatKind::QQ);
        layer.mapping = mapping;
        layer.data = params.data.take();
        layer.stat_params = params_to_stat(&params);
        spec.layers.push(layer);
        Py::new(py, PyPlot { spec })
    }

    #[pyo3(signature = (**kwargs))]
    /// Add quantile-regression lines at `quantiles=[0.25, 0.75]` (the
    /// default), fitted by iteratively reweighted least squares.
    fn stat_quantile(
        &self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        let (mapping, mut params) = kwargs_to_layer(py, kwargs)?;
        let mut layer = Layer::new(Geom::new(GeomKind::Line)).with_stat(StatKind::Quantile);
        layer.mapping = mapping;
        layer.data = params.data.take();
        layer.stat_params = params_to_stat(&params);
        spec.layers.push(layer);
        Py::new(py, PyPlot { spec })
    }

    #[pyo3(signature = (se=None, **kwargs))]
    /// Add a smooth layer: least-squares line of y on x with a standard
    /// error band (`se=False` to hide), evaluated on an `n=`-point grid.
    fn stat_smooth(
        &self,
        py: Python<'_>,
        se: Option<bool>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        let (mapping, mut params) = kwargs_to_layer(py, kwargs)?;
        let mut layer = Layer::new(Geom::new(GeomKind::Line)).with_stat(StatKind::Smooth);
        layer.mapping = mapping;
        layer.position = params.position;
        layer.data = params.data.take();
        // lm is the only smooth method in v1; loess lands in M5.
        layer.stat_params = StatParams {
            se: se.unwrap_or(true),
            ..params_to_stat(&params)
        };
        spec.layers.push(layer);
        Py::new(py, PyPlot { spec })
    }

    #[pyo3(signature = (bin_width=None, bins=None, breaks=None, **kwargs))]
    /// Add an explicit bin + bar layer with `bin_width=`, `bins=` or
    /// `breaks=[...]`; bin widths are resolved on the full data range so
    /// facetted histograms share edges.
    fn stat_bin(
        &self,
        py: Python<'_>,
        bin_width: Option<f64>,
        bins: Option<usize>,
        breaks: Option<&Bound<'_, PyAny>>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        let (mapping, params) = kwargs_to_layer(py, kwargs)?;
        let mut layer = Layer::new(Geom::new(GeomKind::Histogram)).with_stat(StatKind::Bin);
        layer.mapping = mapping;
        layer.position = params.position;
        layer.stat_params = StatParams {
            bin_width: bin_width.or(params.bin_width),
            bins: bins.unwrap_or(params.bins.unwrap_or(30)),
            breaks: breaks.map(extract_breaks).transpose()?,
            ..params_to_stat(&params)
        };
        spec.layers.push(layer);
        Py::new(py, PyPlot { spec })
    }

    #[pyo3(signature = (bins=None, bin_width=None, bin_height=None, **kwargs))]
    /// Add a 2d-binned raster layer: rectangular binning of (x, y)
    /// (paper Table 7: bin2d), one cell per non-empty bin with the count
    /// (or density, via a fill mapping) on the fill scale. Parameterize
    /// with `bins=`, `bin_width=`, `bin_height=`.
    fn stat_bin2d(
        &self,
        py: Python<'_>,
        bins: Option<usize>,
        bin_width: Option<f64>,
        bin_height: Option<f64>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        let (mapping, params) = kwargs_to_layer(py, kwargs)?;
        let mut layer = Layer::new(Geom::new(GeomKind::Raster)).with_stat(StatKind::Bin2d);
        layer.mapping = mapping;
        layer.position = params.position;
        layer.stat_params = StatParams {
            bin_width: bin_width.or(params.bin_width),
            bin_height: bin_height.or(params.bin_height),
            bins: bins.unwrap_or(params.bins.unwrap_or(30)),
            ..params_to_stat(&params)
        };
        spec.layers.push(layer);
        Py::new(py, PyPlot { spec })
    }

    // -- Scales -------------------------------------------------------------

    /// Log10-transform the x domain before statistics (paper §2.2:
    /// scale transformations precede stats).
    fn scale_x_log10(&self, py: Python<'_>) -> PyResult<Py<PyPlot>> {
        self.set_transform(py, Aesthetic::X, Transform::Log10)
    }

    /// Log10-transform the y domain before statistics.
    fn scale_y_log10(&self, py: Python<'_>) -> PyResult<Py<PyPlot>> {
        self.set_transform(py, Aesthetic::Y, Transform::Log10)
    }

    /// Reverse the x axis direction.
    fn scale_x_reverse(&self, py: Python<'_>) -> PyResult<Py<PyPlot>> {
        self.set_transform(py, Aesthetic::X, Transform::Reverse)
    }

    /// Reverse the y axis direction.
    fn scale_y_reverse(&self, py: Python<'_>) -> PyResult<Py<PyPlot>> {
        self.set_transform(py, Aesthetic::Y, Transform::Reverse)
    }

    #[pyo3(signature = (limits=None, breaks=None, labels=None, name=None))]
    /// Configure the x scale: `limits=(lo, hi)` in data space,
    /// `breaks=[...]` and `labels=[...]` for the axis, `name=` for the
    /// title.
    fn scale_x_continuous(
        &self,
        py: Python<'_>,
        limits: Option<&Bound<'_, PyAny>>,
        breaks: Option<&Bound<'_, PyAny>>,
        labels: Option<&Bound<'_, PyAny>>,
        name: Option<String>,
    ) -> PyResult<Py<PyPlot>> {
        self.config_position(py, Aesthetic::X, limits, breaks, labels, name)
    }

    #[pyo3(signature = (limits=None, breaks=None, labels=None, name=None))]
    /// Configure the y scale: `limits=(lo, hi)` in data space,
    /// `breaks=[...]` and `labels=[...]` for the axis, `name=` for the
    /// title.
    fn scale_y_continuous(
        &self,
        py: Python<'_>,
        limits: Option<&Bound<'_, PyAny>>,
        breaks: Option<&Bound<'_, PyAny>>,
        labels: Option<&Bound<'_, PyAny>>,
        name: Option<String>,
    ) -> PyResult<Py<PyPlot>> {
        self.config_position(py, Aesthetic::Y, limits, breaks, labels, name)
    }

    /// Map discrete levels to colors by name, e.g.
    /// `{"a": "red", "b": "#00FF00", "c": "grey50"}`; keyed entries win,
    /// with positional fallback.
    fn scale_color_manual(
        &self,
        py: Python<'_>,
        values: &Bound<'_, PyDict>,
    ) -> PyResult<Py<PyPlot>> {
        self.manual_color(py, Aesthetic::Color, values)
    }

    /// Alias for scale_color_manual.
    fn scale_colour_manual(
        &self,
        py: Python<'_>,
        values: &Bound<'_, PyDict>,
    ) -> PyResult<Py<PyPlot>> {
        self.manual_color(py, Aesthetic::Color, values)
    }

    /// Map discrete fill levels to colors by name.
    fn scale_fill_manual(
        &self,
        py: Python<'_>,
        values: &Bound<'_, PyDict>,
    ) -> PyResult<Py<PyPlot>> {
        self.manual_color(py, Aesthetic::Fill, values)
    }

    #[pyo3(signature = (range, breaks=None, labels=None, limits=None))]
    /// Map a continuous variable to size in px with `range=(min, max)`;
    /// `breaks=`/`labels=` customize the legend, `limits=` clamps the
    /// domain (Minard: scale_size(range=(1, 10))).
    fn scale_size(
        &self,
        py: Python<'_>,
        range: &Bound<'_, PyAny>,
        breaks: Option<&Bound<'_, PyAny>>,
        labels: Option<&Bound<'_, PyAny>>,
        limits: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Py<PyPlot>> {
        let pair: Vec<f64> = range
            .extract()
            .map_err(|_| PyTypeError::new_err("scale_size expects a (min, max) pair"))?;
        if pair.len() != 2 {
            return Err(PyValueError::new_err(
                "scale_size expects a (min, max) pair",
            ));
        }
        let breaks = match breaks {
            Some(b) => Some(value_list(b)?),
            None => None,
        };
        let labels = match labels {
            Some(l) => Some(value_list(l)?),
            None => None,
        };
        let limits = match limits {
            Some(l) => Some(parse_limits(l)?),
            None => None,
        };
        let mut spec = self.spec.clone();
        with_scale(&mut spec, Aesthetic::Size, |s| {
            s.palette = Palette::SizeRange {
                min: pair[0],
                max: pair[1],
            };
            s.breaks = breaks.clone();
            s.labels = labels.clone();
            s.limits = limits;
        });
        Py::new(py, PyPlot { spec })
    }

    // -- Labels -------------------------------------------------------------

    /// Set the x axis title.
    fn xlab(&self, py: Python<'_>, label: String) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        spec.labels.x = Some(label);
        Py::new(py, PyPlot { spec })
    }

    /// Set the y axis title.
    fn ylab(&self, py: Python<'_>, label: String) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        spec.labels.y = Some(label);
        Py::new(py, PyPlot { spec })
    }

    /// Set the plot title.
    fn ggtitle(&self, py: Python<'_>, title: String) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        spec.labels.title = Some(title);
        Py::new(py, PyPlot { spec })
    }

    #[pyo3(signature = (title=None, x=None, y=None))]
    /// Set `title=`, `x=` and `y=` labels in one call.
    fn labs(
        &self,
        py: Python<'_>,
        title: Option<String>,
        x: Option<String>,
        y: Option<String>,
    ) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        if let Some(t) = title {
            spec.labels.title = Some(t);
        }
        if let Some(x) = x {
            spec.labels.x = Some(x);
        }
        if let Some(y) = y {
            spec.labels.y = Some(y);
        }
        Py::new(py, PyPlot { spec })
    }

    // -- Facets & coords ----------------------------------------------------

    #[pyo3(signature = (*vars, ncol=None, nrow=None))]
    /// Facet by one or more variables into panels laid out
    /// left-to-right, top-to-bottom; `ncol=`/`nrow=` shape the grid.
    fn facet_wrap(
        &self,
        py: Python<'_>,
        vars: &Bound<'_, PyAny>,
        ncol: Option<usize>,
        nrow: Option<usize>,
    ) -> PyResult<Py<PyPlot>> {
        let names: Vec<String> = vars
            .try_iter()?
            .map(|v| v?.extract())
            .collect::<PyResult<Vec<_>>>()?;
        if names.is_empty() {
            return Err(PyValueError::new_err(
                "facet_wrap needs at least one variable",
            ));
        }
        let mut spec = self.spec.clone();
        spec.facet = Facet::Wrap {
            vars: names,
            ncol,
            nrow,
        };
        Py::new(py, PyPlot { spec })
    }

    #[pyo3(signature = (rows=None, cols=None))]
    /// Facet into a row × col panel matrix; empty panels are kept.
    /// `rows=`/`cols=` take a variable name or a list of names.
    fn facet_grid(
        &self,
        py: Python<'_>,
        rows: Option<&Bound<'_, PyAny>>,
        cols: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Py<PyPlot>> {
        let to_names = |v: Option<&Bound<'_, PyAny>>| -> PyResult<Vec<String>> {
            match v {
                None => Ok(vec![]),
                Some(x) => {
                    if x.is_instance_of::<PyString>() {
                        Ok(vec![x.extract()?])
                    } else {
                        Ok(x.try_iter()?
                            .map(|i| i?.extract())
                            .collect::<PyResult<Vec<_>>>()?)
                    }
                }
            }
        };
        let rows = to_names(rows)?;
        let cols = to_names(cols)?;
        if rows.is_empty() && cols.is_empty() {
            return Err(PyValueError::new_err(
                "facet_grid needs at least one row or col variable",
            ));
        }
        let mut spec = self.spec.clone();
        spec.facet = Facet::Grid { rows, cols };
        Py::new(py, PyPlot { spec })
    }

    /// Use standard Cartesian coordinates (the default).
    fn coord_cartesian(&self, py: Python<'_>) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        spec.coord = Coord::Cartesian;
        Py::new(py, PyPlot { spec })
    }

    #[pyo3(signature = (log_x=true, log_y=false, base=10.0))]
    /// Apply a log transform at draw time (paper §6.3: the coord
    /// transform is the last step, so straight geoms become curves).
    /// `log_x=`/`log_y=` pick axes, `base=` the logarithm base. For log
    /// ticks prefer scale_x_log10.
    fn coord_log(
        &self,
        py: Python<'_>,
        log_x: bool,
        log_y: bool,
        base: f64,
    ) -> PyResult<Py<PyPlot>> {
        // Draw-time log transform (paper §6.3): applied as the LAST step so
        // straight geoms curve. For log ticks, prefer scale_x_log10().
        if base <= 1.0 {
            return Err(PyValueError::new_err("coord_log base must be > 1"));
        }
        let mut spec = self.spec.clone();
        spec.coord = Coord::SemiLog { log_x, log_y, base };
        Py::new(py, PyPlot { spec })
    }

    #[pyo3(signature = (theta="y", start=0.0, direction=1.0))]
    /// Use polar coordinates (paper §6.2): `theta="y"` maps bar height
    /// to angle (pie charts), `theta="x"` maps it to the radius
    /// (bullseyes); `start=` sets the opening angle in degrees and
    /// `direction=` ±1 the winding.
    fn coord_polar(
        &self,
        py: Python<'_>,
        theta: &str,
        start: f64,
        direction: f64,
    ) -> PyResult<Py<PyPlot>> {
        let theta_axis = match theta {
            "x" => ThetaAxis::X,
            "y" => ThetaAxis::Y,
            other => {
                return Err(PyValueError::new_err(format!(
                    "coord_polar theta must be \"x\" or \"y\", got {other:?}"
                )));
            }
        };
        let mut spec = self.spec.clone();
        spec.coord = Coord::Polar {
            theta: theta_axis,
            start,
            direction: direction.signum(),
            r_min: 0.0,
        };
        Py::new(py, PyPlot { spec })
    }

    // -- Annotations ----------------------------------------------------------

    #[pyo3(signature = (data, xmin, xmax, ymin, ymax))]
    /// Add an image annotation spanning a data-space rectangle: `data` is
    /// encoded image bytes (PNG/JPEG/GIF/BMP), the rectangle corners in
    /// data coordinates. Drawn under every layer in each panel (ggplot2
    /// annotation semantics).
    fn annotate_image(
        &self,
        py: Python<'_>,
        data: Vec<u8>,
        xmin: f64,
        xmax: f64,
        ymin: f64,
        ymax: f64,
    ) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        spec.images.push(ImageSpec {
            data: data.into(),
            xmin,
            xmax,
            ymin,
            ymax,
        });
        Py::new(py, PyPlot { spec })
    }

    // -- Output -------------------------------------------------------------

    #[pyo3(signature = (path, width=800, height=600))]
    /// Render and write to `path`: `.svg` writes SVG, anything else
    /// writes PNG. `width=`/`height=` set the canvas in pixels.
    fn save(&self, py: Python<'_>, path: String, width: u32, height: u32) -> PyResult<()> {
        let spec = self.render_spec(width, height);
        let is_svg = path.ends_with(".svg");
        let path2 = path.clone();
        let bytes = py
            .detach(move || -> Result<Vec<u8>, GogError> {
                let built = build(&spec)?;
                if is_svg {
                    Ok(crate::render::render_svg(&built)?.into_bytes())
                } else {
                    Ok(crate::render::render_png(&built)?)
                }
            })
            .map_err(PyErr::from)?;
        std::fs::write(&path2, bytes)
            .map_err(|e| PyIOError::new_err(format!("write {path}: {e}")))?;
        Ok(())
    }

    #[pyo3(signature = (width=800, height=600))]
    /// Render to PNG bytes at `width=` × `height=` pixels (GIL released).
    fn png<'py>(&self, py: Python<'py>, width: u32, height: u32) -> PyResult<Bound<'py, PyBytes>> {
        let spec = self.render_spec(width, height);
        let bytes = py.detach(move || -> Result<Vec<u8>, GogError> {
            let built = build(&spec)?;
            crate::render::render_png(&built)
        })?;
        Ok(PyBytes::new(py, &bytes))
    }

    #[pyo3(signature = (width=800, height=600))]
    /// Render to an SVG string (GIL released).
    fn svg(&self, py: Python<'_>, width: u32, height: u32) -> PyResult<String> {
        let spec = self.render_spec(width, height);
        let svg = py
            .detach(move || -> Result<String, GogError> {
                let built = build(&spec)?;
                crate::render::render_svg(&built)
            })
            .map_err(PyErr::from)?;
        Ok(svg)
    }

    /// Save to a temp file and open it in a browser (non-Jupyter use).
    /// Render the plot, write it to a temp file and open it in the system
    /// browser (for non-Jupyter use).
    fn show(&self, py: Python<'_>) -> PyResult<()> {
        let bytes: Vec<u8> = self.png(py, 1024, 768)?.as_bytes().to_vec();
        let dir = std::env::temp_dir().join("gog-show");
        std::fs::create_dir_all(&dir).map_err(|e| PyIOError::new_err(e.to_string()))?;
        let path = dir.join(format!("plot-{}.png", std::process::id()));
        std::fs::write(&path, bytes).map_err(|e| PyIOError::new_err(e.to_string()))?;
        if let Ok(webbrowser) = py.import("webbrowser") {
            let url = format!("file://{}", path.display());
            let _ = webbrowser.call_method1("open", (url,));
        } else {
            eprintln!("plot written to {}", path.display());
        }
        Ok(())
    }

    /// Jupyter display hook: PNG bytes.
    fn _repr_png_<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.png(py, 640, 480)
    }

    /// Jupyter display hook: SVG markup.
    fn _repr_svg_(&self, py: Python<'_>) -> PyResult<String> {
        self.svg(py, 640, 480)
    }

    /// Jupyter display hook: inline SVG markup (marimo checks this first).
    fn _repr_html_(&self, py: Python<'_>) -> PyResult<String> {
        self.svg(py, 640, 480)
    }

    #[pyo3(signature = (include=None, exclude=None))]
    /// Rich-display mime bundle: SVG and PNG renditions at 640×480,
    /// filtered by `include`/`exclude` lists of mime strings; falls back
    /// to `text/plain` when nothing survives the filter.
    fn _repr_mimebundle_<'py>(
        &self,
        py: Python<'py>,
        include: Option<Vec<String>>,
        exclude: Option<Vec<String>>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let wanted = |mime: &str| {
            let inc = include
                .as_ref()
                .map(|v| v.iter().any(|m| m.starts_with(mime)))
                .unwrap_or(true);
            let exc = exclude
                .as_ref()
                .map(|v| v.iter().any(|m| m.starts_with(mime)))
                .unwrap_or(false);
            inc && !exc
        };
        let bundle = PyDict::new(py);
        if wanted("image/svg+xml") {
            bundle.set_item("image/svg+xml", self.svg(py, 640, 480)?)?;
        }
        if wanted("image/png") {
            bundle.set_item("image/png", self.png(py, 640, 480)?)?;
        }
        if bundle.is_empty() {
            bundle.set_item("text/plain", self.__repr__())?;
        }
        Ok(bundle)
    }

    /// Return a one-line summary of the spec.
    fn __repr__(&self) -> String {
        format!(
            "<gog.Plot: {} layer(s), {}x{}>",
            self.spec.layers.len(),
            self.spec.width,
            self.spec.height
        )
    }
}

impl PyPlot {
    fn render_spec(&self, width: u32, height: u32) -> PlotSpec {
        let mut spec = self.spec.clone();
        spec.width = width;
        spec.height = height;
        spec
    }

    fn add_geom(
        &self,
        py: Python<'_>,
        kind: GeomKind,
        kwargs: Option<&Bound<'_, PyDict>>,
        default_position: Option<PositionKind>,
    ) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        let (mapping, mut params) = kwargs_to_layer(py, kwargs)?;
        let mut layer = Layer::new(Geom::new(kind));
        layer.mapping = mapping;
        layer.position = match params.position {
            PositionKind::Identity => default_position.unwrap_or(PositionKind::Identity),
            explicit => explicit,
        };
        layer.data = params.data.take();
        if let Some(w) = params.width {
            layer.geom.width = w.clamp(0.0, 1.0);
        }
        layer.stat_params = params_to_stat(&params);
        // Histogram defaults to bar + bin with the paper's 30-bin warning
        // parameterized by bin width (paper §6.1).
        spec.layers.push(layer);
        Py::new(py, PyPlot { spec })
    }

    fn set_transform(
        &self,
        py: Python<'_>,
        aes: Aesthetic,
        transform: Transform,
    ) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        with_scale(&mut spec, aes, |s| s.transform = transform);
        Py::new(py, PyPlot { spec })
    }

    fn config_position(
        &self,
        py: Python<'_>,
        aes: Aesthetic,
        limits: Option<&Bound<'_, PyAny>>,
        breaks: Option<&Bound<'_, PyAny>>,
        labels: Option<&Bound<'_, PyAny>>,
        name: Option<String>,
    ) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        let (breaks, labels) = (
            match breaks {
                Some(b) => Some(value_list(b)?),
                None => None,
            },
            match labels {
                Some(l) => Some(value_list(l)?),
                None => None,
            },
        );
        let lim = match limits {
            Some(l) => Some(parse_limits(l)?),
            None => None,
        };
        with_scale(&mut spec, aes, |s| {
            s.limits = lim;
            s.breaks = breaks.clone();
            s.labels = labels.clone();
            if let Some(n) = &name {
                s.title = Some(n.clone());
            }
        });
        Py::new(py, PyPlot { spec })
    }

    fn manual_color(
        &self,
        py: Python<'_>,
        aes: Aesthetic,
        values: &Bound<'_, PyDict>,
    ) -> PyResult<Py<PyPlot>> {
        let mut vals = Vec::with_capacity(values.len());
        for (key, value) in values.iter() {
            let level: String = key.extract()?;
            let color: String = value.extract()?;
            let rgba = parse_color(&color)?;
            vals.push((level, rgba));
        }
        let mut spec = self.spec.clone();
        with_scale(&mut spec, aes, |s| {
            s.palette = Palette::ManualColors(vals.clone());
        });
        Py::new(py, PyPlot { spec })
    }
}

fn params_to_stat(params: &LayerParams) -> StatParams {
    StatParams {
        bin_width: params.bin_width,
        bin_height: params.bin_height,
        bins: params.bins.unwrap_or(30),
        bandwidth: params.bandwidth,
        n: params.n.unwrap_or(100),
        quantiles: params
            .quantiles
            .clone()
            .unwrap_or_else(|| vec![0.25, 0.5, 0.75]),
        ..StatParams::default()
    }
}

fn extract_breaks(v: &Bound<'_, PyAny>) -> PyResult<Vec<f64>> {
    let list: Vec<Bound<'_, PyAny>> = v
        .extract()
        .map_err(|_| PyTypeError::new_err("breaks must be a list of numbers"))?;
    list.iter().map(|i| i.extract()).collect()
}

// ---------------------------------------------------------------------------
// Module
// ---------------------------------------------------------------------------

/// Rust-accelerated core of `gog`: the composable `Plot` spec, aesthetic
/// mappings (`aes`), and after-stat markers.
#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyPlot>()?;
    m.add_class::<PyAes>()?;
    m.add_class::<PyAfterStat>()?;
    m.add_function(wrap_pyfunction!(after_stat, m)?)?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
