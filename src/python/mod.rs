//! PyO3 bindings: the fluent Python surface over the pure-Rust core.
//!
//! ```python
//! from gog import ggplot, aes
//! (ggplot(df, aes(x="carat", y="price", color="clarity"))
//!     .geom_point()
//!     .scale_x_log10()
//!     .save("out.png"))
//! ```
mod aesthetics;
mod colors;
mod data;
mod figure;
mod plot_layers;
mod plot_options;
mod plot_output;
mod plot_scales;
mod theme;

use aesthetics::{LayerParams, kwargs_to_layer};
pub use aesthetics::{
    PyAes, PyAfterStat, PyLineType, PyPosition, PyShape, after_stat, available_palettes,
    available_schemes, available_schemes_by_kind,
};
use colors::*;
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
