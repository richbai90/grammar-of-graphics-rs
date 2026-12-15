//! Python plot output methods.

use super::*;

#[pymethods]
impl PyPlot {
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
