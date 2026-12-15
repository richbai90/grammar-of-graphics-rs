//! PyO3 bindings: the fluent Python surface over the pure-Rust core.
//!
//! ```python
//! from gog import ggplot, aes
//! (ggplot(df, aes(x="carat", y="price", color="clarity"))
//!     .geom_point()
//!     .scale_x_log10()
//!     .save("out.png"))
//! ```
use std::collections::BTreeMap;
use std::sync::Arc;

use arrow_array::ffi_stream::{ArrowArrayStreamReader, FFI_ArrowArrayStream};
use pyo3::exceptions::{PyIOError, PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyBytes, PyCapsule, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple};

use crate::build::{BuiltPlot, ImageSpec, LegendScheme, PlotSpec, build};
use crate::coord::{Coord, ThetaAxis};

/// Notebook display: cap on the SVG rendition handed to frontends. A
/// dense plot carries one DOM node per mark (a 100k-point scatter ≈
/// 9 MB of SVG that browsers parse for seconds); above this size the
/// mime bundle serves the compact PNG instead (crisp vector display
/// stays available via `plot.svg()` or by excluding `image/png`).
const SVG_MIME_LIMIT: usize = 1_500_000;
/// Rough serialized SVG bytes per mark, used to decide the fallback
/// without rendering the SVG first.
const SVG_BYTES_PER_MARK: usize = 96;

/// Estimate the serialized SVG byte size of a built plot: each mark is
/// one DOM node of roughly `SVG_BYTES_PER_MARK` bytes in the backend
/// output. The display hooks use this to fall back to PNG for dense
/// plots without paying the SVG serialization first.
fn svg_size_estimate(built: &BuiltPlot) -> usize {
    let marks: usize = built
        .layers
        .iter()
        .map(|l| {
            l.panels
                .iter()
                .flatten()
                .map(|md| md.x.len().max(md.y.len()))
                .sum::<usize>()
        })
        .sum();
    marks * SVG_BYTES_PER_MARK + 4096
}

/// Standard base64 (RFC 4648, padded) for PNG data URLs in the display
/// hooks, without adding an encoding dependency.
fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}
use crate::data::{Column, DType, Data};
use crate::error::GogError;
use crate::facet::Facet;
use crate::figure::{FigureSpec, render_figure_pdf, render_figure_png, render_figure_svg};
use crate::geom::{Geom, GeomKind};
use crate::layer::Layer;
use crate::mapping::{AesSpec, Aesthetic, Mapping, Value};
use crate::position::PositionKind;
use crate::scale::{LineType, MarkerShape, Palette, Rgba, Scale, ScaleLimits, Transform};
use crate::stat::{StatKind, StatParams};
use crate::theme::{ChromeColor, ThemeSpec};

/// Maximum raster density: pixels grow dpi², so this bounds memory.
const MAX_DPI: u32 = 9600;

/// Validate an optional dpi parameter (positive, ≤ [`MAX_DPI`]).
fn check_dpi(dpi: Option<u32>) -> PyResult<()> {
    match dpi {
        None => Ok(()),
        Some(0) => Err(PyValueError::new_err("dpi must be positive")),
        Some(d) if d > MAX_DPI => Err(PyValueError::new_err(format!(
            "dpi must be at most {MAX_DPI} (pixels grow with dpi²)"
        ))),
        Some(_) => Ok(()),
    }
}

/// Canonical `#RRGGBB(AA)` hex string from a Python sequence of 3–4
/// numbers (an RGBA value): floats must lie in [0, 1]; ints in [0, 255]
/// are scaled from the CSS convention (bools rejected).
fn py_rgba_hex(field: &str, value: &Bound<'_, PyAny>) -> PyResult<String> {
    let items: Vec<Bound<'_, PyAny>> = value.try_iter()?.collect::<PyResult<_>>()?;
    if items.len() != 3 && items.len() != 4 {
        return Err(PyValueError::new_err(format!(
            "{field} as an RGBA value takes 3 or 4 numbers, got {}",
            items.len()
        )));
    }
    let mut out = Vec::with_capacity(4);
    for item in &items {
        if item.is_instance_of::<PyBool>() {
            return Err(PyValueError::new_err(format!(
                "{field}: color components must be numbers, not bools"
            )));
        }
        let channel = if let Ok(n) = item.extract::<i64>() {
            if !(0..=255).contains(&n) {
                return Err(PyValueError::new_err(format!(
                    "{field}: integer color components must be in 0..=255, got {n}"
                )));
            }
            n as f64 / 255.0
        } else {
            let f = item.extract::<f64>().map_err(|_| {
                PyValueError::new_err(format!("{field}: color components must be numbers"))
            })?;
            if !(0.0..=1.0).contains(&f) {
                return Err(PyValueError::new_err(format!(
                    "{field}: float color components must be in 0.0..=1.0, got {f}"
                )));
            }
            f
        };
        out.push(channel);
    }
    let to8 = |f: f64| (f * 255.0).round() as u8;
    let hex = if out.len() == 3 || out.last() == Some(&1.0) {
        format!("#{:02X}{:02X}{:02X}", to8(out[0]), to8(out[1]), to8(out[2]))
    } else {
        format!(
            "#{:02X}{:02X}{:02X}{:02X}",
            to8(out[0]),
            to8(out[1]),
            to8(out[2]),
            to8(out[3])
        )
    };
    Ok(hex)
}

/// A concrete color from any accepted spec: a color string (hex, greyNN,
/// name) or an RGBA value sequence. Python `None` is rejected here (it
/// blanks whole theme elements, which a per-level color cannot).
fn py_color_rgba(field: &str, value: &Bound<'_, PyAny>) -> PyResult<Rgba> {
    if value.is_none() {
        return Err(PyValueError::new_err(format!(
            "{field}: None blanks a theme element; manual colors need a concrete value"
        )));
    }
    let spec = match value.extract::<String>() {
        Ok(s) => s,
        Err(_) => py_rgba_hex(field, value)?,
    };
    crate::build::parse_color(&spec).map_err(|e| PyValueError::new_err(format!("{field}: {e}")))
}

/// One theme element's color setting: Python `None` (or "none"/"blank")
/// blanks the element; a color string or RGBA value sets the color.
/// One theme element's color setting: Python `None` (or "none"/"blank")
/// blanks the element; a color string or RGBA value sets the color.
fn py_chrome_color(field: &str, value: &Bound<'_, PyAny>) -> PyResult<Option<ChromeColor>> {
    if value.is_none() {
        return Ok(Some(ChromeColor::Blank));
    }
    if let Ok(s) = value.extract::<String>() {
        let lower = s.trim().to_lowercase();
        if lower == "none" || lower == "blank" {
            return Ok(Some(ChromeColor::Blank));
        }
        crate::build::parse_color(&s)
            .map_err(|e| PyValueError::new_err(format!("theme {field}: {e}")))?;
        return Ok(Some(ChromeColor::Spec(s)));
    }
    Ok(Some(ChromeColor::Spec(py_rgba_hex(
        &format!("theme {field}"),
        value,
    )?)))
}

/// An optional theme color parameter (omitted = unspecified).
fn chrome_opt(field: &str, value: Option<&Bound<'_, PyAny>>) -> PyResult<Option<ChromeColor>> {
    match value {
        None => Ok(None),
        Some(v) => py_chrome_color(field, v),
    }
}

/// The raw color setting for a getter: `None` (unset), `"none"`
/// (blanked), or the spec string.
fn chrome_setting(setting: &Option<ChromeColor>) -> Option<String> {
    match setting {
        None => None,
        Some(ChromeColor::Blank) => Some("none".into()),
        Some(ChromeColor::Spec(s)) => Some(s.clone()),
    }
}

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

/// Marker glyph for the ``shape`` aesthetic: a closed, discoverable
/// set. `aes(shape=Shape.Triangle)` is a constant glyph (validated at
/// build); a plain string such as `aes(shape="cyl")` maps a column
/// whose levels cycle through the whole set.
#[pyclass(name = "Shape")]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PyShape {
    Circle,
    Square,
    Triangle,
    Cross,
    Diamond,
    Star,
}

#[pymethods]
impl PyShape {
    /// Canonical glyph name.
    #[getter]
    fn value(&self) -> &'static str {
        self.core().as_str()
    }

    /// Return a one-line summary of the spec.
    fn __repr__(&self) -> String {
        format!("Shape.{}", self.core().as_str())
    }
}

impl PyShape {
    fn core(self) -> MarkerShape {
        match self {
            PyShape::Circle => MarkerShape::Circle,
            PyShape::Square => MarkerShape::Square,
            PyShape::Triangle => MarkerShape::Triangle,
            PyShape::Cross => MarkerShape::Cross,
            PyShape::Diamond => MarkerShape::Diamond,
            PyShape::Star => MarkerShape::Star,
        }
    }
}

/// Dash style for the ``linetype`` aesthetic: a closed, discoverable
/// set used like [`PyShape`] — a member is a constant style, a plain
/// string maps a column whose levels cycle through the whole set.
#[pyclass(name = "LineType")]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PyLineType {
    Solid,
    Dashed,
    Dotted,
    DashDot,
    LongDash,
    TwoDash,
}

#[pymethods]
impl PyLineType {
    /// Canonical style name.
    #[getter]
    fn value(&self) -> &'static str {
        self.core().as_str()
    }

    /// Return a one-line summary of the spec.
    fn __repr__(&self) -> String {
        format!("LineType.{}", self.core().as_str())
    }
}

impl PyLineType {
    fn core(self) -> LineType {
        match self {
            PyLineType::Solid => LineType::Solid,
            PyLineType::Dashed => LineType::Dashed,
            PyLineType::Dotted => LineType::Dotted,
            PyLineType::DashDot => LineType::DashDot,
            PyLineType::LongDash => LineType::LongDash,
            PyLineType::TwoDash => LineType::TwoDash,
        }
    }
}

/// Position adjustment for a layer: `geom_bar(position=Position.Stack)`
/// or the equivalent string `"stack"`.
#[pyclass(name = "Position")]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PyPosition {
    Identity,
    Stack,
    Dodge,
    Jitter,
}

#[pymethods]
impl PyPosition {
    /// Canonical adjustment name.
    #[getter]
    fn value(&self) -> &'static str {
        match self {
            PyPosition::Identity => "identity",
            PyPosition::Stack => "stack",
            PyPosition::Dodge => "dodge",
            PyPosition::Jitter => "jitter",
        }
    }

    /// Return a one-line summary of the spec.
    fn __repr__(&self) -> String {
        format!("Position.{}", self.value())
    }
}

impl PyPosition {
    fn core(self) -> PositionKind {
        match self {
            PyPosition::Identity => PositionKind::Identity,
            PyPosition::Stack => PositionKind::Stack,
            PyPosition::Dodge => PositionKind::Dodge,
            PyPosition::Jitter => PositionKind::Jitter,
        }
    }
}

/// Every continuous color scheme name usable with `scale_color_cmap`,
/// `scale_fill_cmap`, and `colorbar(scheme=)`, sorted case-insensitively.
#[pyfunction]
pub fn available_schemes() -> Vec<String> {
    Palette::available_schemes()
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// Every qualitative palette name usable with `scale_color_brewer` and
/// `scale_fill_brewer`, sorted case-insensitively.
#[pyfunction]
pub fn available_palettes() -> Vec<String> {
    Palette::available_palettes()
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// Every continuous colormap name grouped by the registry's own
/// classification: keys are `sequential`, `diverging`, `cyclic`,
/// `multi_sequential` and `qualitative`, values are the scheme names sorted
/// case-insensitively. The groups partition `available_schemes()` exactly
/// and back the `gog.colors` enums.
#[pyfunction]
pub fn available_schemes_by_kind() -> BTreeMap<&'static str, Vec<&'static str>> {
    Palette::schemes_by_kind().into_iter().collect()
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

/// An aesthetic constant: for the color/fill aesthetics a 3–4-number
/// sequence is an RGBA value (canonicalized to hex so the core's
/// `Value::Str` pipeline parses it); everything else flows through
/// `value_to_spec` unchanged.
fn const_spec(aes: Aesthetic, value: &Bound<'_, PyAny>) -> PyResult<AesSpec> {
    if matches!(aes, Aesthetic::Color | Aesthetic::Fill)
        && !value.is_instance_of::<PyString>()
        && value.try_iter().is_ok()
    {
        return Ok(AesSpec::Const(Value::Str(py_rgba_hex(aes.name(), value)?)));
    }
    // Closed-set aesthetics: an enum member is a validated constant
    // glyph/style; plain strings keep mapping columns (as everywhere
    // else in aes()).
    if matches!(aes, Aesthetic::Shape) && value.is_instance_of::<PyShape>() {
        let member: PyRef<'_, PyShape> = value.extract()?;
        return Ok(AesSpec::Const(Value::Str(
            member.core().as_str().to_string(),
        )));
    }
    if matches!(aes, Aesthetic::Linetype) && value.is_instance_of::<PyLineType>() {
        let member: PyRef<'_, PyLineType> = value.extract()?;
        return Ok(AesSpec::Const(Value::Str(
            member.core().as_str().to_string(),
        )));
    }
    value_to_spec(value.clone())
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
                    if value.is_instance_of::<PyPosition>() {
                        let member: PyRef<'_, PyPosition> = value.extract()?;
                        params.position = member.core();
                    } else {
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
                    mapping.set(aes, const_spec(aes, &value)?);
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
                mapping.set(aes, const_spec(aes, &value)?);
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

/// Convert a dict of columns into a Data (fallback path). Column values may
/// be lists, tuples or array-likes with a ``tolist`` method (numpy arrays,
/// pandas Series, pyarrow arrays) — converted through ``tolist`` so numeric
/// dtypes infer correctly instead of stringifying.
fn dict_to_data(dict: &Bound<'_, PyDict>) -> PyResult<Data> {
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

/// Shape of a numpy ``ndarray`` (matched by type name so pandas frames and
/// other ``__array__`` objects keep their own paths), or `None` for
/// non-ndarray objects.
fn ndarray_shape(obj: &Bound<'_, PyAny>) -> PyResult<Option<Vec<usize>>> {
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
fn ndarray_to_data(obj: &Bound<'_, PyAny>, shape: &[usize]) -> PyResult<Data> {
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
fn one_dim_data(col: Column) -> PyResult<Data> {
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
fn image_long_data(obj: &Bound<'_, PyAny>) -> PyResult<(Data, usize, usize)> {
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
fn dtype_is_float(obj: &Bound<'_, PyAny>) -> Option<bool> {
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
fn image_png_bytes(obj: &Bound<'_, PyAny>, flip: bool) -> PyResult<(Vec<u8>, usize, usize)> {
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
fn data_dims(data: &Data) -> Option<(usize, usize)> {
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
fn apply_image_scales(spec: &mut PlotSpec, w: usize, h: usize, upper: bool) {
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
fn resolve_matrix_labels(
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
enum ImageInput {
    Gray { data: Data, h: usize, w: usize },
    Rgb { png: Vec<u8>, h: usize, w: usize },
}

/// Classify an image array by shape: ndarray via its `shape` attribute,
/// other array-likes (nested lists/tuples) by attempting 2-D then 3-D
/// extraction. `flip` reverses rows for the bitmap path (origin handling).
fn classify_image_input(obj: &Bound<'_, PyAny>, flip: bool) -> PyResult<ImageInput> {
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
fn sequence_to_data(obj: &Bound<'_, PyAny>) -> PyResult<Data> {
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

// ---------------------------------------------------------------------------
// Theme
// ---------------------------------------------------------------------------

/// Apply partial theme options onto a theme: unspecified fields keep
/// their current values. Chrome colors (`background`, `panel_bg`, `grid`,
/// `text`) arrive as parsed [`ChromeColor`] settings (a color spec or
/// blank); bad values already failed in `py_chrome_color` at chain time.
#[allow(clippy::too_many_arguments)]
fn apply_theme_opts(
    theme: &mut ThemeSpec,
    base_size: Option<f64>,
    family: Option<String>,
    title_size: Option<f64>,
    axis_title_size: Option<f64>,
    axis_text_size: Option<f64>,
    strip_text_size: Option<f64>,
    legend_title_size: Option<f64>,
    legend_text_size: Option<f64>,
    axis_line_size: Option<f64>,
    axis_tick_size: Option<f64>,
    axis_tick_length: Option<f64>,
    tick_label_margin: Option<f64>,
    plot_margin: Option<f64>,
    panel_spacing: Option<f64>,
    grid_size: Option<f64>,
    background: Option<ChromeColor>,
    panel_bg: Option<ChromeColor>,
    grid: Option<ChromeColor>,
    text: Option<ChromeColor>,
) -> PyResult<()> {
    if let Some(v) = base_size {
        theme.base_size = v;
    }
    if let Some(v) = family {
        theme.family = v;
    }
    if title_size.is_some() {
        theme.title_size = title_size;
    }
    if axis_title_size.is_some() {
        theme.axis_title_size = axis_title_size;
    }
    if axis_text_size.is_some() {
        theme.axis_text_size = axis_text_size;
    }
    if strip_text_size.is_some() {
        theme.strip_text_size = strip_text_size;
    }
    if legend_title_size.is_some() {
        theme.legend_title_size = legend_title_size;
    }
    if legend_text_size.is_some() {
        theme.legend_text_size = legend_text_size;
    }
    if axis_line_size.is_some() {
        theme.axis_line_size = axis_line_size;
    }
    if axis_tick_size.is_some() {
        theme.axis_tick_size = axis_tick_size;
    }
    if axis_tick_length.is_some() {
        theme.axis_tick_length = axis_tick_length;
    }
    if tick_label_margin.is_some() {
        theme.tick_label_margin = tick_label_margin;
    }
    if plot_margin.is_some() {
        theme.plot_margin = plot_margin;
    }
    if panel_spacing.is_some() {
        theme.panel_spacing = panel_spacing;
    }
    if grid_size.is_some() {
        theme.grid_size = grid_size;
    }
    for (color, slot) in [
        (&background, &mut theme.background),
        (&panel_bg, &mut theme.panel_bg),
        (&grid, &mut theme.grid),
        (&text, &mut theme.text),
    ] {
        if let Some(setting) = color {
            *slot = Some(setting.clone());
        }
    }
    Ok(())
}

/// A theme: one base size derives every font size and layout metric
/// (ggplot2 `theme_gray` style), with optional per-element overrides in
/// px. Unspecified fields keep their current values.
#[pyclass(name = "Theme")]
#[derive(Clone)]
pub struct PyTheme {
    pub spec: ThemeSpec,
}

#[pymethods]
impl PyTheme {
    #[new]
    #[pyo3(signature = (
        base_size=None,
        family=None,
        title_size=None,
        axis_title_size=None,
        axis_text_size=None,
        strip_text_size=None,
        legend_title_size=None,
        legend_text_size=None,
        axis_line_size=None,
        axis_tick_size=None,
        axis_tick_length=None,
        tick_label_margin=None,
        plot_margin=None,
        panel_spacing=None,
        grid_size=None,
        background=None,
        panel_bg=None,
        grid=None,
        text=None,
    ))]
    #[doc = "Create a theme: `base_size=` derives all sizes (default 12 px @ 96 dpi); per-element overrides (`title_size=`, `axis_title_size=`, `axis_text_size=`, `strip_text_size=`, `legend_title_size=`, `legend_text_size=`) are px values that win over the derived sizes; the structural sizes set chrome geometry in px — `axis_line_size=` axis bar (spine) thickness (0 removes the bars), `axis_tick_size=`/`axis_tick_length=` tick mark thickness/length (0 removes the marks), `tick_label_margin=` gap between the panel edge and the tick labels, `plot_margin=` outer padding around the whole plot, `panel_spacing=` gap between facet panels, `grid_size=` gridline thickness (0 removes the gridlines); `family=` sets the font family. Chrome colors (`background=` canvas, `panel_bg=` panel fill, `grid=` gridlines, `text=` chrome text) are color specs (hex like `#RRGGBB`/`#RRGGBBAA`, `greyNN`, a common color name, or an RGBA value — a 3/4-number sequence with floats in 0..=1 or ints in 0..=255); `None` (or the string \"none\") blanks the element (no gridlines, transparent panel/canvas, invisible text)."]
    #[allow(clippy::too_many_arguments)]
    fn new(
        base_size: Option<f64>,
        family: Option<String>,
        title_size: Option<f64>,
        axis_title_size: Option<f64>,
        axis_text_size: Option<f64>,
        strip_text_size: Option<f64>,
        legend_title_size: Option<f64>,
        legend_text_size: Option<f64>,
        axis_line_size: Option<f64>,
        axis_tick_size: Option<f64>,
        axis_tick_length: Option<f64>,
        tick_label_margin: Option<f64>,
        plot_margin: Option<f64>,
        panel_spacing: Option<f64>,
        grid_size: Option<f64>,
        background: Option<&Bound<'_, PyAny>>,
        panel_bg: Option<&Bound<'_, PyAny>>,
        grid: Option<&Bound<'_, PyAny>>,
        text: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let mut spec = ThemeSpec::default();
        apply_theme_opts(
            &mut spec,
            base_size,
            family,
            title_size,
            axis_title_size,
            axis_text_size,
            strip_text_size,
            legend_title_size,
            legend_text_size,
            axis_line_size,
            axis_tick_size,
            axis_tick_length,
            tick_label_margin,
            plot_margin,
            panel_spacing,
            grid_size,
            chrome_opt("background", background)?,
            chrome_opt("panel_bg", panel_bg)?,
            chrome_opt("grid", grid)?,
            chrome_opt("text", text)?,
        )?;
        spec.validate().map_err(PyErr::from)?;
        Ok(PyTheme { spec })
    }

    #[getter]
    fn base_size(&self) -> f64 {
        self.spec.base_size
    }

    #[getter]
    fn family(&self) -> &str {
        &self.spec.family
    }

    #[getter]
    fn title_size(&self) -> Option<f64> {
        self.spec.title_size
    }

    #[getter]
    fn axis_title_size(&self) -> Option<f64> {
        self.spec.axis_title_size
    }

    #[getter]
    fn axis_text_size(&self) -> Option<f64> {
        self.spec.axis_text_size
    }

    #[getter]
    fn strip_text_size(&self) -> Option<f64> {
        self.spec.strip_text_size
    }

    #[getter]
    fn legend_title_size(&self) -> Option<f64> {
        self.spec.legend_title_size
    }

    #[getter]
    fn legend_text_size(&self) -> Option<f64> {
        self.spec.legend_text_size
    }

    /// The axis bar (spine) thickness override in px (None = derived).
    #[getter]
    fn axis_line_size(&self) -> Option<f64> {
        self.spec.axis_line_size
    }

    /// The tick mark thickness override in px (None = historical 2 px).
    #[getter]
    fn axis_tick_size(&self) -> Option<f64> {
        self.spec.axis_tick_size
    }

    /// The tick mark length override in px (None = historical 4 px).
    #[getter]
    fn axis_tick_length(&self) -> Option<f64> {
        self.spec.axis_tick_length
    }

    /// The panel-edge-to-tick-label gap override in px (None = 6 px).
    #[getter]
    fn tick_label_margin(&self) -> Option<f64> {
        self.spec.tick_label_margin
    }

    /// The outer plot padding override in px (None = derived margin).
    #[getter]
    fn plot_margin(&self) -> Option<f64> {
        self.spec.plot_margin
    }

    /// The facet panel gap override in px (None = 12 px).
    #[getter]
    fn panel_spacing(&self) -> Option<f64> {
        self.spec.panel_spacing
    }

    /// The gridline thickness override in px (None = historical 1 px).
    #[getter]
    fn grid_size(&self) -> Option<f64> {
        self.spec.grid_size
    }

    #[getter]
    fn background(&self) -> Option<String> {
        chrome_setting(&self.spec.background)
    }

    #[getter]
    fn panel_bg(&self) -> Option<String> {
        chrome_setting(&self.spec.panel_bg)
    }

    #[getter]
    fn grid(&self) -> Option<String> {
        chrome_setting(&self.spec.grid)
    }

    #[getter]
    fn text(&self) -> Option<String> {
        chrome_setting(&self.spec.text)
    }

    /// Return a one-line summary of the theme.
    fn __repr__(&self) -> String {
        format!(
            "<gog.Theme: base_size={}, family={:?}, chrome=({},{},{},{})>",
            self.spec.base_size,
            self.spec.family,
            chrome_setting(&self.spec.background).unwrap_or_else(|| "default".into()),
            chrome_setting(&self.spec.panel_bg).unwrap_or_else(|| "default".into()),
            chrome_setting(&self.spec.grid).unwrap_or_else(|| "default".into()),
            chrome_setting(&self.spec.text).unwrap_or_else(|| "default".into())
        )
    }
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
    #[doc = "Create a plot from a dataset and a default `aes` mapping; data may be any `__arrow_c_stream__` object, a dict of columns (1-D arrays accepted), or a 1-D/2-D ndarray. A 1-D ndarray or list plots as x = row index, y = value (unless aesthetics are mapped explicitly)."]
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

    #[pyo3(signature = (image=None, origin=None, **kwargs))]
    /// Add a raster layer: rectangle cells centered at (x, y) filling
    /// their extents completely (no gaps, width forced to 1.0).
    ///
    /// Pass a 2-D numeric array as `image=` to render it the way
    /// matplotlib's imshow does: x = column index, y = row index (row 0 at
    /// the top for the default `origin="upper"`), value on the fill scale,
    /// and the position scales pinned to the pixel grid with no expansion.
    /// A 3-D (H, W, 3|4) array renders as a true RGB(A) image (float
    /// channels are [0, 1] intensities, like imshow). With no position
    /// aesthetics mapped and image-style plot data (columns `x`, `y`,
    /// `value` — e.g. `ggplot(two_d_array)`), the mapping and image
    /// geometry are applied automatically.
    fn geom_raster(
        &self,
        py: Python<'_>,
        image: Option<&Bound<'_, PyAny>>,
        origin: Option<String>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        let upper = match origin.as_deref() {
            None | Some("upper") => true,
            Some("lower") => false,
            Some(other) => {
                return Err(PyValueError::new_err(format!(
                    "origin must be \"upper\" or \"lower\", got {other:?}"
                )));
            }
        };
        if let Some(img) = image {
            // The bitmap path anchors its first row at the top mapped
            // corner; without the reversed scale that corner is data-max,
            // so origin="lower" needs a row flip before encoding.
            return match classify_image_input(img, !upper)? {
                ImageInput::Gray { data, h, w } => {
                    self.add_image_raster(py, data, h, w, upper, kwargs)
                }
                ImageInput::Rgb { png, h, w } => {
                    self.add_image_annotation(py, png, h, w, upper, kwargs)
                }
            };
        }
        let mut spec = self.spec.clone();
        let (mut mapping, mut params) = kwargs_to_layer(py, kwargs)?;
        let mut layer = Layer::new(Geom::new(GeomKind::Raster));
        // Image-style data (columns x/y/value — e.g. ggplot(two_d_array))
        // with no position mapping: map and frame it automatically.
        let mut image_dims = None;
        if mapping.get(Aesthetic::X).is_none()
            && mapping.get(Aesthetic::Y).is_none()
            && params.data.is_none()
            && self.spec.data.column("x").is_some()
            && self.spec.data.column("y").is_some()
            && self.spec.data.column("value").is_some()
            && let Some((h, w)) = data_dims(&self.spec.data)
        {
            mapping.set(Aesthetic::X, "x");
            mapping.set(Aesthetic::Y, "y");
            if mapping.get(Aesthetic::Fill).is_none() {
                mapping.set(Aesthetic::Fill, "value");
            }
            image_dims = Some((h, w));
        }
        layer.mapping = mapping;
        layer.position = params.position;
        layer.data = params.data.take();
        if let Some(w) = params.width {
            layer.geom.width = w.clamp(0.0, 1.0);
        }
        layer.stat_params = params_to_stat(&params);
        // Fail at chain time with guidance instead of a cryptic
        // "missing x aesthetic" at render time. Position aesthetics may
        // come from the layer kwargs or the plot-default aes().
        let has_x =
            layer.mapping.get(Aesthetic::X).is_some() || spec.mapping.get(Aesthetic::X).is_some();
        let has_y =
            layer.mapping.get(Aesthetic::Y).is_some() || spec.mapping.get(Aesthetic::Y).is_some();
        if !has_x && !has_y {
            let message = if spec.data.is_empty() {
                "geom_raster needs x and y aesthetics, an image= array, or image-shaped data \
                 (columns x/y/value — e.g. ggplot(two_d_array)); this plot has no data \
                 (ggplot() was called without data, e.g. a None image)"
                    .to_string()
            } else {
                let columns: Vec<&str> = spec.data.names().iter().map(String::as_str).collect();
                format!(
                    "geom_raster needs x and y aesthetics, an image= array, or image-shaped data \
                     (columns x/y/value — e.g. ggplot(two_d_array)); this plot's data has columns [{}]",
                    columns.join(", ")
                )
            };
            return Err(PyValueError::new_err(message));
        }
        spec.layers.push(layer);
        if let Some((h, w)) = image_dims {
            apply_image_scales(&mut spec, w, h, upper);
        }
        Py::new(py, PyPlot { spec })
    }

    #[pyo3(signature = (labels=None, **kwargs))]
    /// Add a matrix layer: contiguous full-slot cells for confidence
    /// matrices, cross-correlations and other gridded value displays
    /// (rows on y, columns on x, value on the fill/color scale).
    ///
    /// With image-style plot data (columns `x`, `y`, `value` — e.g.
    /// `ggplot(matrix_2d)`), the mapping is applied automatically. Pass
    /// `labels=True` to annotate each cell with its fill variable's
    /// value, or `labels="percent"` for the percentage form — the
    /// reserved `after_stat("percent")` reference, which any
    /// `aes(label=...)` can use directly (0.075 → "7.5%").
    fn geom_matrix(
        &self,
        py: Python<'_>,
        labels: Option<&Bound<'_, PyAny>>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        let (mut mapping, mut params) = kwargs_to_layer(py, kwargs)?;
        let mut layer = Layer::new(Geom::new(GeomKind::Matrix));
        // Image-style data (columns x/y/value — e.g. ggplot(matrix_2d))
        // with no position mapping: map and frame it automatically with
        // natural y orientation (row 0 at the bottom, unlike raster's
        // imshow flip).
        let mut image_dims = None;
        if mapping.get(Aesthetic::X).is_none()
            && mapping.get(Aesthetic::Y).is_none()
            && params.data.is_none()
            && self.spec.data.column("x").is_some()
            && self.spec.data.column("y").is_some()
            && self.spec.data.column("value").is_some()
            && let Some((h, w)) = data_dims(&self.spec.data)
        {
            mapping.set(Aesthetic::X, "x");
            mapping.set(Aesthetic::Y, "y");
            if mapping.get(Aesthetic::Fill).is_none() {
                mapping.set(Aesthetic::Fill, "value");
            }
            image_dims = Some((h, w));
        }
        resolve_matrix_labels(labels, &mut mapping, &self.spec.mapping)?;
        layer.mapping = mapping;
        layer.position = params.position;
        layer.data = params.data.take();
        if let Some(w) = params.width {
            layer.geom.width = w.clamp(0.0, 1.0);
        }
        layer.stat_params = params_to_stat(&params);
        // Fail at chain time with guidance instead of a cryptic
        // "missing x aesthetic" at render time. Position aesthetics may
        // come from the layer kwargs or the plot-default aes().
        let has_x =
            layer.mapping.get(Aesthetic::X).is_some() || spec.mapping.get(Aesthetic::X).is_some();
        let has_y =
            layer.mapping.get(Aesthetic::Y).is_some() || spec.mapping.get(Aesthetic::Y).is_some();
        if !has_x && !has_y {
            let message = if spec.data.is_empty() {
                "geom_matrix needs x and y aesthetics or image-shaped data (columns x/y/value — \
                 e.g. ggplot(two_d_array)); this plot has no data (ggplot() was called without \
                 data)"
                    .to_string()
            } else {
                let columns: Vec<&str> = spec.data.names().iter().map(String::as_str).collect();
                format!(
                    "geom_matrix needs x and y aesthetics or image-shaped data (columns x/y/value \
                     — e.g. ggplot(two_d_array)); this plot's data has columns [{}]",
                    columns.join(", ")
                )
            };
            return Err(PyValueError::new_err(message));
        }
        spec.layers.push(layer);
        if let Some((h, w)) = image_dims {
            apply_image_scales(&mut spec, w, h, false);
        }
        Py::new(py, PyPlot { spec })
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

    #[pyo3(signature = (position=None, scheme=None, height=None, width=None))]
    /// Configure the colorbar (continuous legend): `position=` "right"
    /// (default), "left", or "none" (hide all legends); `scheme=` any of
    /// the registry's color schemes for the fill aesthetic — equivalent to
    /// `scale_fill_cmap` (see `gog.available_schemes()`); `height=` and
    /// `width=` take dual-unit values: a value ≤ 1.0 is a fraction of the
    /// total figure height (resp. width), a value > 1.0 is absolute
    /// pixels (truncated). Defaults: height 1.0 (full panel height),
    /// width 18 px.
    fn colorbar(
        &self,
        py: Python<'_>,
        position: Option<String>,
        scheme: Option<String>,
        height: Option<f64>,
        width: Option<f64>,
    ) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        if let Some(p) = position.as_deref() {
            spec.legend.scheme = match p {
                "right" => LegendScheme::Right,
                "left" => LegendScheme::Left,
                "none" => LegendScheme::Hidden,
                other => {
                    return Err(PyValueError::new_err(format!(
                        "colorbar position must be \"right\", \"left\" or \"none\", got {other:?}"
                    )));
                }
            };
        }
        if let Some(name) = scheme.as_deref() {
            let palette = Palette::named(name)
                .ok_or_else(|| PyValueError::new_err(crate::scale::unknown_scheme(name)))?;
            with_scale(&mut spec, Aesthetic::Fill, |s| {
                s.palette = palette.clone();
            });
        }
        let positive = |v: f64, what: &str| {
            if v.is_finite() && v > 0.0 {
                Ok(v)
            } else {
                Err(PyValueError::new_err(format!(
                    "colorbar {what} must be positive (a fraction ≤ 1.0 or pixels > 1.0)"
                )))
            }
        };
        if let Some(h) = height {
            spec.legend.height = positive(h, "height")?;
        }
        if let Some(w) = width {
            spec.legend.width = positive(w, "width")?;
        }
        Py::new(py, PyPlot { spec })
    }

    #[pyo3(signature = (name))]
    /// Map the fill aesthetic through a named multi-stop color scheme —
    /// any of the registry's schemes (see `gog.available_schemes()`).
    fn scale_fill_cmap(&self, py: Python<'_>, name: String) -> PyResult<Py<PyPlot>> {
        self.with_cmap(py, Aesthetic::Fill, &name)
    }

    #[pyo3(signature = (name))]
    /// Map the color aesthetic through a named multi-stop color scheme
    /// (see `scale_fill_cmap`).
    fn scale_color_cmap(&self, py: Python<'_>, name: String) -> PyResult<Py<PyPlot>> {
        self.with_cmap(py, Aesthetic::Color, &name)
    }

    #[pyo3(signature = (name))]
    /// Map the fill aesthetic through a named scheme from the full
    /// registry: continuous colormaps (viridis, batlow, RdBu, ...; see
    /// `gog.available_schemes()`) become multi-stop ramps and
    /// qualitative palettes (Set1, Tableau10, ...; see
    /// `gog.available_palettes()`) become fixed categorical colors
    /// (cycled for excess levels). The domain kind stays data-driven,
    /// so a ramp on discrete data samples evenly and a palette on
    /// continuous data steps through its colors.
    fn scale_fill_scheme(&self, py: Python<'_>, name: String) -> PyResult<Py<PyPlot>> {
        self.with_cmap(py, Aesthetic::Fill, &name)
    }

    #[pyo3(signature = (name))]
    /// Map the color aesthetic through a named scheme (see
    /// `scale_fill_scheme`).
    fn scale_color_scheme(&self, py: Python<'_>, name: String) -> PyResult<Py<PyPlot>> {
        self.with_cmap(py, Aesthetic::Color, &name)
    }

    #[pyo3(signature = (name))]
    /// Map the fill aesthetic through a named qualitative palette
    /// (ColorBrewer Set1/Set2/Dark2/..., D3 Tableau10; see
    /// `gog.available_palettes()`), cycling colors for excess levels.
    fn scale_fill_brewer(&self, py: Python<'_>, name: String) -> PyResult<Py<PyPlot>> {
        self.with_brewer(py, Aesthetic::Fill, &name)
    }

    #[pyo3(signature = (name))]
    /// Map the color aesthetic through a named qualitative palette
    /// (see `scale_fill_brewer`).
    fn scale_color_brewer(&self, py: Python<'_>, name: String) -> PyResult<Py<PyPlot>> {
        self.with_brewer(py, Aesthetic::Color, &name)
    }

    #[pyo3(signature = (limits=None, breaks=None, labels=None, name=None))]
    /// Configure the fill scale: `limits=(lo, hi)` in data space (e.g.
    /// matching value ranges across figure subplots so their scales can
    /// be gathered), `breaks=`/`labels=` customize the legend, `name=`
    /// sets the legend title.
    fn scale_fill_continuous(
        &self,
        py: Python<'_>,
        limits: Option<&Bound<'_, PyAny>>,
        breaks: Option<&Bound<'_, PyAny>>,
        labels: Option<&Bound<'_, PyAny>>,
        name: Option<String>,
    ) -> PyResult<Py<PyPlot>> {
        self.config_position(py, Aesthetic::Fill, limits, breaks, labels, name)
    }

    #[pyo3(signature = (limits=None, breaks=None, labels=None, name=None))]
    /// Configure the color scale (see `scale_fill_continuous`).
    fn scale_color_continuous(
        &self,
        py: Python<'_>,
        limits: Option<&Bound<'_, PyAny>>,
        breaks: Option<&Bound<'_, PyAny>>,
        labels: Option<&Bound<'_, PyAny>>,
        name: Option<String>,
    ) -> PyResult<Py<PyPlot>> {
        self.config_position(py, Aesthetic::Color, limits, breaks, labels, name)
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

    // -- Theme ---------------------------------------------------------------

    #[pyo3(signature = (
        base_size=None,
        family=None,
        title_size=None,
        axis_title_size=None,
        axis_text_size=None,
        strip_text_size=None,
        legend_title_size=None,
        legend_text_size=None,
        axis_line_size=None,
        axis_tick_size=None,
        axis_tick_length=None,
        tick_label_margin=None,
        plot_margin=None,
        panel_spacing=None,
        grid_size=None,
        background=None,
        panel_bg=None,
        grid=None,
        text=None,
    ))]
    #[allow(clippy::too_many_arguments)]
    /// Set the plot theme (chainable): one `base_size=` derives every font
    /// size and layout metric; per-element overrides in px win over the
    /// derived sizes; the structural sizes set chrome geometry in px —
    /// `axis_line_size=` axis bar (spine) thickness (0 removes the bars),
    /// `axis_tick_size=`/`axis_tick_length=` tick mark thickness/length (0
    /// removes the marks), `tick_label_margin=` gap between the panel edge
    /// and the tick labels, `plot_margin=` outer padding around the whole
    /// plot, `panel_spacing=` gap between facet panels, `grid_size=`
    /// gridline thickness (0 removes the gridlines); chrome colors
    /// (`background=`, `panel_bg=`, `grid=`, `text=`) are color specs
    /// (hex, `greyNN`, or common names); other unspecified fields keep
    /// their current values.
    fn theme(
        &self,
        py: Python<'_>,
        base_size: Option<f64>,
        family: Option<String>,
        title_size: Option<f64>,
        axis_title_size: Option<f64>,
        axis_text_size: Option<f64>,
        strip_text_size: Option<f64>,
        legend_title_size: Option<f64>,
        legend_text_size: Option<f64>,
        axis_line_size: Option<f64>,
        axis_tick_size: Option<f64>,
        axis_tick_length: Option<f64>,
        tick_label_margin: Option<f64>,
        plot_margin: Option<f64>,
        panel_spacing: Option<f64>,
        grid_size: Option<f64>,
        background: Option<&Bound<'_, PyAny>>,
        panel_bg: Option<&Bound<'_, PyAny>>,
        grid: Option<&Bound<'_, PyAny>>,
        text: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        apply_theme_opts(
            &mut spec.theme,
            base_size,
            family,
            title_size,
            axis_title_size,
            axis_text_size,
            strip_text_size,
            legend_title_size,
            legend_text_size,
            axis_line_size,
            axis_tick_size,
            axis_tick_length,
            tick_label_margin,
            plot_margin,
            panel_spacing,
            grid_size,
            chrome_opt("background", background)?,
            chrome_opt("panel_bg", panel_bg)?,
            chrome_opt("grid", grid)?,
            chrome_opt("text", text)?,
        )?;
        spec.theme.validate().map_err(PyErr::from)?;
        let _ = py;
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

    #[pyo3(signature = (path, width=None, height=None, dpi=None, physical=false))]
    /// Render and write to `path`: `.svg` writes SVG, `.pdf` writes
    /// vector PDF (page size `px/96` inch, no dpi knob), anything else
    /// writes PNG. `width=`/`height=` set the canvas in px at the 96 dpi
    /// reference (None = the plot's configured size); `physical=` tags
    /// the SVG root with pt print units; `dpi=` sets the PNG raster
    /// density (pixels, text and layout scale by dpi/96, physical size
    /// stays px/96 inch; max 9600).
    fn save(
        &self,
        py: Python<'_>,
        path: String,
        width: Option<u32>,
        height: Option<u32>,
        dpi: Option<u32>,
        physical: bool,
    ) -> PyResult<()> {
        check_dpi(dpi)?;
        if width == Some(0) || height == Some(0) {
            return Err(PyValueError::new_err("width/height must be positive"));
        }
        let spec = self.render_spec(width, height);
        let is_svg = path.ends_with(".svg");
        let is_pdf = path.ends_with(".pdf");
        let path2 = path.clone();
        let bytes = py
            .detach(move || -> Result<Vec<u8>, GogError> {
                let built = build(&spec)?;
                if is_svg {
                    Ok(crate::render::render_svg(&built, physical)?.into_bytes())
                } else if is_pdf {
                    crate::render::render_pdf(&built)
                } else {
                    crate::render::render_png(&built, dpi.unwrap_or(96))
                }
            })
            .map_err(PyErr::from)?;
        std::fs::write(&path2, bytes)
            .map_err(|e| PyIOError::new_err(format!("write {path}: {e}")))?;
        Ok(())
    }

    #[pyo3(signature = (width=None, height=None))]
    /// Render to vector PDF bytes (single page, `px/96` inch; text stays
    /// embedded as selectable glyphs; see `save` for the size
    /// semantics). The GIL is released during rendering.
    fn pdf<'py>(
        &self,
        py: Python<'py>,
        width: Option<u32>,
        height: Option<u32>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        if width == Some(0) || height == Some(0) {
            return Err(PyValueError::new_err("width/height must be positive"));
        }
        let spec = self.render_spec(width, height);
        let bytes = py.detach(move || -> Result<Vec<u8>, GogError> {
            let built = build(&spec)?;
            crate::render::render_pdf(&built)
        })?;
        Ok(PyBytes::new(py, &bytes))
    }

    #[pyo3(signature = (width=None, height=None, dpi=None))]
    /// Render to PNG bytes at `width=` × `height=` px (None = the plot's
    /// configured size) and `dpi=` raster density (default 96; pixels,
    /// text and layout scale by dpi/96; max 9600). The GIL is released
    /// during rendering.
    fn png<'py>(
        &self,
        py: Python<'py>,
        width: Option<u32>,
        height: Option<u32>,
        dpi: Option<u32>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        check_dpi(dpi)?;
        if width == Some(0) || height == Some(0) {
            return Err(PyValueError::new_err("width/height must be positive"));
        }
        let spec = self.render_spec(width, height);
        let bytes = py.detach(move || -> Result<Vec<u8>, GogError> {
            let built = build(&spec)?;
            crate::render::render_png(&built, dpi.unwrap_or(96))
        })?;
        Ok(PyBytes::new(py, &bytes))
    }

    #[pyo3(signature = (width=None, height=None, physical=false))]
    /// Render to an SVG string at `width=` × `height=` px (None = the
    /// plot's configured size); `physical=` tags the root with pt print
    /// units (px × 72/96) so the document embeds at px/96 inch. The GIL
    /// is released during rendering.
    fn svg(
        &self,
        py: Python<'_>,
        width: Option<u32>,
        height: Option<u32>,
        physical: bool,
    ) -> PyResult<String> {
        if width == Some(0) || height == Some(0) {
            return Err(PyValueError::new_err("width/height must be positive"));
        }
        let spec = self.render_spec(width, height);
        let svg = py
            .detach(move || -> Result<String, GogError> {
                let built = build(&spec)?;
                crate::render::render_svg(&built, physical)
            })
            .map_err(PyErr::from)?;
        Ok(svg)
    }

    /// Save to a temp file and open it in a browser (non-Jupyter use).
    /// Render the plot, write it to a temp file and open it in the system
    /// browser (for non-Jupyter use).
    fn show(&self, py: Python<'_>) -> PyResult<()> {
        let bytes: Vec<u8> = self
            .png(py, Some(1024), Some(768), None)?
            .as_bytes()
            .to_vec();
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

    /// Jupyter display hook: PNG bytes (logical size, no dpi scaling).
    fn _repr_png_<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.png(py, Some(640), Some(480), None)
    }

    /// Jupyter display hook: SVG markup (logical size).
    fn _repr_svg_(&self, py: Python<'_>) -> PyResult<String> {
        self.svg(py, Some(640), Some(480), false)
    }

    /// Jupyter display hook: inline SVG markup (marimo checks this
    /// first). Dense plots embed the compact PNG as a data URL instead —
    /// a 100k-mark SVG is ~9 MB that browsers parse for seconds, while
    /// the PNG is ~50 KB and instant.
    fn _repr_html_(&self, py: Python<'_>) -> PyResult<String> {
        let spec = self.render_spec(Some(640), Some(480));
        let html = py
            .detach(move || -> Result<String, GogError> {
                let built = build(&spec)?;
                if svg_size_estimate(&built) <= SVG_MIME_LIMIT {
                    return crate::render::render_svg(&built, false);
                }
                let png = crate::render::render_png(&built, 96)?;
                Ok(format!(
                    "<img src=\"data:image/png;base64,{}\" width=\"{}\" height=\"{}\"/>",
                    base64_encode(&png),
                    built.width,
                    built.height
                ))
            })
            .map_err(PyErr::from)?;
        Ok(html)
    }

    #[pyo3(signature = (include=None, exclude=None))]
    /// Rich-display mime bundle: SVG and PNG renditions at 640×480,
    /// filtered by `include`/`exclude` lists of mime strings; falls back
    /// to `text/plain` when nothing survives the filter. Dense plots
    /// (many marks — the serialized SVG would exceed the display size
    /// cap) serve only the compact PNG, so notebook frontends never
    /// parse megabyte-scale SVGs; exclude `image/png` or call `svg()`
    /// explicitly to force the vector rendition.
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
        let svg_wanted = wanted("image/svg+xml");
        let png_wanted = wanted("image/png");
        let bundle = PyDict::new(py);
        // Build once and estimate the serialized SVG size: a dense plot
        // carries one DOM node per mark (a 100k-point scatter ≈ 9 MB of
        // SVG that notebook frontends parse for seconds), so above the
        // limit the bundle serves only the compact PNG (~50 KB).
        let spec = self.render_spec(Some(640), Some(480));
        let (svg, png) = py
            .detach(
                move || -> Result<(Option<String>, Option<Vec<u8>>), GogError> {
                    let built = build(&spec)?;
                    let svg_too_dense = svg_size_estimate(&built) > SVG_MIME_LIMIT;
                    // A caller that excluded the PNG asked for SVG explicitly
                    // (e.g. `include=["image/svg+xml"]`), so keep serving it.
                    let serve_svg = svg_wanted && (!svg_too_dense || !png_wanted);
                    let svg = if serve_svg {
                        Some(crate::render::render_svg(&built, false)?)
                    } else {
                        None
                    };
                    let png = if png_wanted {
                        Some(crate::render::render_png(&built, 96)?)
                    } else {
                        None
                    };
                    Ok((svg, png))
                },
            )
            .map_err(PyErr::from)?;
        if let Some(s) = svg {
            bundle.set_item("image/svg+xml", s)?;
        }
        if let Some(p) = png {
            bundle.set_item("image/png", p)?;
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
    /// Spec for a render: the plot's configured canvas, overridden per
    /// call when `width`/`height` are given.
    fn render_spec(&self, width: Option<u32>, height: Option<u32>) -> PlotSpec {
        let mut spec = self.spec.clone();
        if let Some(w) = width {
            spec.width = w;
        }
        if let Some(h) = height {
            spec.height = h;
        }
        spec
    }

    /// Set a named color scheme on an aesthetic's scale
    /// (`scale_fill_cmap` / `scale_color_cmap` / `colorbar(scheme=)`).
    fn with_cmap(&self, py: Python<'_>, aes: Aesthetic, name: &str) -> PyResult<Py<PyPlot>> {
        let palette = Palette::named(name)
            .ok_or_else(|| PyValueError::new_err(crate::scale::unknown_scheme(name)))?;
        let mut spec = self.spec.clone();
        with_scale(&mut spec, aes, |s| s.palette = palette.clone());
        Py::new(py, PyPlot { spec })
    }

    /// Set a named qualitative palette on a color/fill scale
    /// (`scale_color_brewer` / `scale_fill_brewer`). The domain kind stays
    /// data-driven, as with `with_cmap`.
    fn with_brewer(&self, py: Python<'_>, aes: Aesthetic, name: &str) -> PyResult<Py<PyPlot>> {
        let palette = Palette::named_palette(name)
            .ok_or_else(|| PyValueError::new_err(crate::scale::unknown_scheme(name)))?;
        let mut spec = self.spec.clone();
        with_scale(&mut spec, aes, |s| s.palette = palette.clone());
        Py::new(py, PyPlot { spec })
    }

    /// Layer path for `geom_raster(image=<2-D array>)`: long-format data
    /// on the layer, auto-mapped x/y/fill unless the user mapped their own
    /// aesthetics, and image geometry (pinned pixel grid, reversed y for
    /// origin="upper") on the scales.
    fn add_image_raster(
        &self,
        py: Python<'_>,
        data: Data,
        h: usize,
        w: usize,
        upper: bool,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        let mut spec = self.spec.clone();
        let (mut mapping, params) = kwargs_to_layer(py, kwargs)?;
        if params.data.is_some() {
            return Err(PyValueError::new_err(
                "pass either image= or data= to geom_raster, not both",
            ));
        }
        if mapping.get(Aesthetic::X).is_none() && mapping.get(Aesthetic::Y).is_none() {
            mapping.set(Aesthetic::X, "x");
            mapping.set(Aesthetic::Y, "y");
            if mapping.get(Aesthetic::Fill).is_none() {
                mapping.set(Aesthetic::Fill, "value");
            }
        }
        let mut layer = Layer::new(Geom::new(GeomKind::Raster));
        layer.mapping = mapping;
        layer.position = params.position;
        layer.data = Some(Arc::new(data));
        if let Some(cell) = params.width {
            layer.geom.width = cell.clamp(0.0, 1.0);
        }
        layer.stat_params = params_to_stat(&params);
        spec.layers.push(layer);
        apply_image_scales(&mut spec, w, h, upper);
        Py::new(py, PyPlot { spec })
    }

    /// Annotation path for `geom_raster(image=<3-D array>)`: encode the
    /// array as PNG (row order already resolved) and stretch it across the
    /// pixel grid exactly like imshow — true colors, no fill scale, no
    /// expansion.
    fn add_image_annotation(
        &self,
        py: Python<'_>,
        png: Vec<u8>,
        h: usize,
        w: usize,
        upper: bool,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Py<PyPlot>> {
        if let Some(kwargs) = kwargs
            && !kwargs.is_empty()
        {
            return Err(PyValueError::new_err(
                "geom_raster(image=<RGB array>) draws true colors and takes no other arguments; use annotate_image with your own encoding for full control",
            ));
        }
        let mut spec = self.spec.clone();
        spec.images.push(ImageSpec {
            data: png.into(),
            xmin: -0.5,
            xmax: w as f64 - 0.5,
            ymin: -0.5,
            ymax: h as f64 - 0.5,
        });
        apply_image_scales(&mut spec, w, h, upper);
        Py::new(py, PyPlot { spec })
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
            // Omitted limits keep whatever the scale already carries:
            // geom_matrix's auto-mapped path pins cell-grid limits that a
            // later breaks-only scale call must not wipe.
            if let Some(lim) = lim {
                s.limits = Some(lim);
            }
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
            let rgba = py_color_rgba("manual colors", &value)?;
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

// ---------------------------------------------------------------------------
// Figure composition
// ---------------------------------------------------------------------------

/// A composed figure: independent plots arranged on one canvas. Each
/// subplot is a full `Plot` and builds through the ordinary pipeline; the
/// figure only places the rendered documents in a grid.
#[pyclass(name = "Figure")]
pub struct PyFigure {
    spec: FigureSpec,
}

impl PyFigure {
    /// Canvas for this render: the configured figure size, overridden
    /// per call when `width`/`height` are given.
    fn render_spec(&self, width: Option<u32>, height: Option<u32>) -> FigureSpec {
        let mut spec = self.spec.clone();
        if let Some(w) = width {
            spec.width = w;
        }
        if let Some(h) = height {
            spec.height = h;
        }
        spec
    }
}

#[pymethods]
impl PyFigure {
    #[new]
    #[pyo3(signature = (plots, ncol=None, nrow=None, widths=None, heights=None, title=None, width=None, height=None, theme=None))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        plots: Vec<PyRef<'_, PyPlot>>,
        ncol: Option<usize>,
        nrow: Option<usize>,
        widths: Option<Vec<f64>>,
        heights: Option<Vec<f64>>,
        title: Option<String>,
        width: Option<u32>,
        height: Option<u32>,
        theme: Option<PyRef<'_, PyTheme>>,
    ) -> PyResult<Self> {
        if plots.is_empty() {
            return Err(PyValueError::new_err("figure needs at least one plot"));
        }
        if let Some(0) = width {
            return Err(PyValueError::new_err("figure width must be positive"));
        }
        if let Some(0) = height {
            return Err(PyValueError::new_err("figure height must be positive"));
        }
        // A figure theme applies to the figure chrome and every subplot
        // (patchwork `& theme()` semantics).
        let theme = theme.map(|t| t.spec.clone());
        let mut plot_specs: Vec<PlotSpec> = plots.into_iter().map(|p| p.spec.clone()).collect();
        if let Some(t) = &theme {
            for ps in &mut plot_specs {
                ps.theme = t.clone();
            }
        }
        Ok(PyFigure {
            spec: FigureSpec {
                plots: plot_specs,
                ncol,
                nrow,
                widths: widths.unwrap_or_default(),
                heights: heights.unwrap_or_default(),
                gather: Vec::new(),
                title,
                width: width.unwrap_or(900),
                height: height.unwrap_or(600),
                theme,
            },
        })
    }

    #[pyo3(signature = (aesthetics))]
    /// Collect one unified legend per named aesthetic across the
    /// subplots (chainable). Every subplot must carry an identical scale
    /// for each gathered aesthetic — limits, breaks, labels, palette and
    /// trained range must match exactly; mismatching scales are an
    /// error, never normalized.
    fn gather_scales(&self, aesthetics: Vec<String>) -> PyResult<Self> {
        let mut spec = self.spec.clone();
        for name in &aesthetics {
            let aes = Aesthetic::parse(name).ok_or_else(|| {
                PyValueError::new_err(format!(
                    "unknown aesthetic {name:?}; gather fill, color, size, alpha, shape or linetype"
                ))
            })?;
            if aes.is_position() {
                return Err(PyValueError::new_err(format!(
                    "cannot gather {name}: position scales are the per-panel axes; gather non-position scales like fill or color"
                )));
            }
            if !spec.gather.contains(&aes) {
                spec.gather.push(aes);
            }
        }
        Ok(PyFigure { spec })
    }

    #[pyo3(signature = (path, width=None, height=None, dpi=None, physical=false))]
    /// Render and write to `path`: `.svg` writes SVG, `.pdf` writes
    /// vector PDF (page size `px/96` inch, no dpi knob), anything else
    /// writes PNG. `width=`/`height=` override the figure's configured
    /// canvas size in px at the 96 dpi reference; `physical=` tags the
    /// SVG root with pt print units; `dpi=` sets the PNG raster density
    /// (pixels, text and layout scale by dpi/96, physical size stays
    /// px/96 inch; max 9600).
    fn save(
        &self,
        py: Python<'_>,
        path: String,
        width: Option<u32>,
        height: Option<u32>,
        dpi: Option<u32>,
        physical: bool,
    ) -> PyResult<()> {
        check_dpi(dpi)?;
        if width == Some(0) || height == Some(0) {
            return Err(PyValueError::new_err("width/height must be positive"));
        }
        let spec = self.render_spec(width, height);
        let is_svg = path.ends_with(".svg");
        let is_pdf = path.ends_with(".pdf");
        let path2 = path.clone();
        let bytes = py
            .detach(move || -> Result<Vec<u8>, GogError> {
                if is_svg {
                    Ok(render_figure_svg(&spec, spec.width, spec.height, physical)?.into_bytes())
                } else if is_pdf {
                    render_figure_pdf(&spec, spec.width, spec.height)
                } else {
                    render_figure_png(&spec, spec.width, spec.height, dpi.unwrap_or(96))
                }
            })
            .map_err(PyErr::from)?;
        std::fs::write(&path2, bytes).map_err(|e| PyIOError::new_err(e.to_string()))?;
        Ok(())
    }

    #[pyo3(signature = (width=None, height=None))]
    /// Render to vector PDF bytes (single page, `px/96` inch; every
    /// subplot stays true vector with selectable text; see `save` for
    /// the size semantics). The GIL is released during rendering.
    fn pdf<'py>(
        &self,
        py: Python<'py>,
        width: Option<u32>,
        height: Option<u32>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        if width == Some(0) || height == Some(0) {
            return Err(PyValueError::new_err("width/height must be positive"));
        }
        let spec = self.render_spec(width, height);
        let bytes = py
            .detach(move || render_figure_pdf(&spec, spec.width, spec.height))
            .map_err(PyErr::from)?;
        Ok(PyBytes::new(py, &bytes))
    }

    #[pyo3(signature = (width=None, height=None, dpi=None))]
    /// Render to PNG bytes at `width=` × `height=` px (None = the
    /// figure's configured size) and `dpi=` raster density (default 96;
    /// pixels, text and layout scale by dpi/96; max 9600). The GIL is
    /// released during rendering.
    fn png<'py>(
        &self,
        py: Python<'py>,
        width: Option<u32>,
        height: Option<u32>,
        dpi: Option<u32>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        check_dpi(dpi)?;
        if width == Some(0) || height == Some(0) {
            return Err(PyValueError::new_err("width/height must be positive"));
        }
        let spec = self.render_spec(width, height);
        let bytes = py
            .detach(move || render_figure_png(&spec, spec.width, spec.height, dpi.unwrap_or(96)))
            .map_err(PyErr::from)?;
        Ok(PyBytes::new(py, &bytes))
    }

    #[pyo3(signature = (width=None, height=None, physical=false))]
    /// Render to an SVG string at `width=` × `height=` px (None = the
    /// figure's configured size); `physical=` tags the root with pt
    /// print units (px × 72/96) so the document embeds at px/96 inch.
    fn svg(
        &self,
        py: Python<'_>,
        width: Option<u32>,
        height: Option<u32>,
        physical: bool,
    ) -> PyResult<String> {
        if width == Some(0) || height == Some(0) {
            return Err(PyValueError::new_err("width/height must be positive"));
        }
        let spec = self.render_spec(width, height);
        py.detach(move || render_figure_svg(&spec, spec.width, spec.height, physical))
            .map_err(PyErr::from)
    }

    /// Render the figure, write it to a temp file and open it in the
    /// system browser (for non-Jupyter use).
    fn show(&self, py: Python<'_>) -> PyResult<()> {
        let bytes: Vec<u8> = self.png(py, None, None, None)?.as_bytes().to_vec();
        let dir = std::env::temp_dir().join("gog-show");
        std::fs::create_dir_all(&dir).map_err(|e| PyIOError::new_err(e.to_string()))?;
        let path = dir.join(format!("figure-{}.png", std::process::id()));
        std::fs::write(&path, bytes).map_err(|e| PyIOError::new_err(e.to_string()))?;
        if let Ok(webbrowser) = py.import("webbrowser") {
            let url = format!("file://{}", path.display());
            let _ = webbrowser.call_method1("open", (url,));
        } else {
            eprintln!("figure written to {}", path.display());
        }
        Ok(())
    }

    /// Jupyter display hook: PNG bytes.
    fn _repr_png_<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.png(py, None, None, None)
    }

    /// Jupyter display hook: SVG markup.
    fn _repr_svg_(&self, py: Python<'_>) -> PyResult<String> {
        self.svg(py, None, None, false)
    }

    /// Jupyter display hook: inline SVG markup (marimo checks this
    /// first); dense compositions embed a compact PNG data URL instead
    /// (see the plot hook docs).
    fn _repr_html_(&self, py: Python<'_>) -> PyResult<String> {
        let svg = self.svg(py, None, None, false)?;
        if svg.len() <= SVG_MIME_LIMIT {
            return Ok(svg);
        }
        let png = self.png(py, None, None, None)?;
        Ok(format!(
            "<img src=\"data:image/png;base64,{}\" width=\"{}\" height=\"{}\"/>",
            base64_encode(png.as_bytes()),
            self.spec.width,
            self.spec.height
        ))
    }

    #[pyo3(signature = (include=None, exclude=None))]
    /// Rich-display mime bundle: SVG and PNG renditions at the figure's
    /// configured size, filtered by `include`/`exclude` lists of mime
    /// strings; falls back to `text/plain` when nothing survives. Very
    /// dense compositions serve only the compact PNG (see the plot
    /// bundle docs).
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
        // Render the SVG, then drop it when the composition proves too
        // dense to parse quickly in a notebook frontend (the PNG stays).
        let svg_wanted = wanted("image/svg+xml");
        let png_wanted = wanted("image/png");
        let svg: Option<String> = if svg_wanted {
            let svg = self.svg(py, None, None, false)?;
            if svg.len() > SVG_MIME_LIMIT && png_wanted {
                None
            } else {
                Some(svg)
            }
        } else {
            None
        };
        if let Some(s) = svg {
            bundle.set_item("image/svg+xml", s)?;
        }
        if png_wanted {
            bundle.set_item("image/png", self.png(py, None, None, None)?)?;
        }
        if bundle.len() == 0 {
            bundle.set_item("text/plain", "gog.figure".to_string())?;
        }
        Ok(bundle)
    }
}

/// Rust-accelerated core of `gog`: the composable `Plot` spec, aesthetic
/// mappings (`aes`), after-stat markers, and composed figures.
#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyPlot>()?;
    m.add_class::<PyAes>()?;
    m.add_class::<PyAfterStat>()?;
    m.add_class::<PyShape>()?;
    m.add_class::<PyLineType>()?;
    m.add_class::<PyPosition>()?;
    m.add_class::<PyFigure>()?;
    m.add_class::<PyTheme>()?;
    m.add_function(wrap_pyfunction!(after_stat, m)?)?;
    m.add_function(wrap_pyfunction!(available_schemes, m)?)?;
    m.add_function(wrap_pyfunction!(available_palettes, m)?)?;
    m.add_function(wrap_pyfunction!(available_schemes_by_kind, m)?)?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
