//! Python plot options methods.

use super::*;

#[pymethods]
impl PyPlot {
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
}
