//! Python theme construction and accessors.

use super::*;

// ---------------------------------------------------------------------------
// Theme
// ---------------------------------------------------------------------------

/// Apply partial theme options onto a theme: unspecified fields keep
/// their current values. Chrome colors (`background`, `panel_bg`, `grid`,
/// `text`) arrive as parsed [`ChromeColor`] settings (a color spec or
/// blank); bad values already failed in `py_chrome_color` at chain time.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_theme_opts(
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
