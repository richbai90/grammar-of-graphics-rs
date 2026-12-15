//! Python bindings for figure composition and output.

use super::*;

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
