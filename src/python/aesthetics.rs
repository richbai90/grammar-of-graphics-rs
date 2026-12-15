//! Python aesthetics, layer parameters, and closed-set values.

use super::*;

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
pub(super) struct LayerParams {
    pub(super) position: PositionKind,
    pub(super) width: Option<f64>,
    pub(super) bin_width: Option<f64>,
    pub(super) bin_height: Option<f64>,
    pub(super) bins: Option<usize>,
    pub(super) bandwidth: Option<f64>,
    pub(super) n: Option<usize>,
    pub(super) quantiles: Option<Vec<f64>>,
    /// Per-layer data override (Minard-style, paper §5).
    pub(super) data: Option<Arc<Data>>,
}

pub(super) fn kwargs_to_layer(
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
