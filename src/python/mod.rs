//! PyO3 bindings: the fluent Python surface over the pure-Rust core.
//!
//! ```python
//! from gog import ggplot, aes
//! (ggplot(df, aes(x="carat", y="price", color="clarity"))
//!     .geom_point()
//!     .scale_x_log10()
//!     .save("out.png"))
//! ```
mod data;
mod figure;
mod plot_layers;
mod plot_options;
mod plot_output;
mod plot_scales;
mod theme;

use data::*;
use figure::PyFigure;
use theme::{PyTheme, apply_theme_opts};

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
