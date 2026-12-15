//! Python plot scales methods.

use super::*;

#[pymethods]
impl PyPlot {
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
}
