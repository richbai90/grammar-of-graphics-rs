//! Python plot layers methods.

use super::*;

#[pymethods]
impl PyPlot {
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
}
