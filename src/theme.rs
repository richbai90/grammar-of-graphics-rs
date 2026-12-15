//! Theme: font sizes, layout metrics and chrome colors derived from one
//! base size.
//!
//! `base_size` is the reference text size in px at 96 dpi (default 12);
//! every other element size derives from it by a fixed ratio chosen so
//! that `base_size = 12` reproduces the historical hardcoded px values
//! exactly (title 18, axis ticks 11, axis titles 13, strips 11, legend
//! 12/11, colorbar 10, figure title 14). Layout metrics scale by
//! `base_size / 12`. Chrome colors (`background`, `panel_bg`, `grid`,
//! `text`) keep their historical constants when unset; the same fields
//! are exposed by the Python `theme()` API and read flat from TOML
//! theme files (see `python/gog/__init__.py::theme`).

use crate::error::{GogError, GogResult};
use crate::scale::Rgba;

/// Base size whose derived values equal the historical px constants.
const BASE_REF: f64 = 12.0;

/// Historical chrome colors (the values reproduced when unset).
const PANEL_BG: Rgba = [235.0 / 255.0, 240.0 / 255.0, 245.0 / 255.0, 1.0];

const CANVAS_BG: Rgba = [1.0, 1.0, 1.0, 1.0];
const GRID_COLOR: Rgba = [1.0, 1.0, 1.0, 1.0];
const TEXT_COLOR: Rgba = [0.0, 0.0, 0.0, 1.0];

/// One chrome color setting: the field is either unset (keep the current
/// value), blanked (the element is removed — Python `None`, TOML
/// `"none"`), or a color spec string (hex like `#RRGGBB`/`#RRGGBBAA`,
/// `greyNN`, a common name, or the canonical `#rrggbb[aa]` form the
/// RGBA-tuple parsing produces).
#[derive(Debug, Clone, PartialEq)]
pub enum ChromeColor {
    /// The element is removed: no gridlines, no panel fill, no canvas
    /// fill (transparent), invisible chrome text.
    Blank,
    /// A color spec string, parsed by [`crate::build::parse_color`].
    Spec(String),
}

impl ChromeColor {
    /// Parse the setting: `None` when blanked, the resolved color
    /// otherwise. An unset field (`setting == None`) keeps `default`.
    /// Unparseable specs fall back to the element's default (validation
    /// reports them at chain time).
    pub fn resolve(setting: Option<&ChromeColor>, default: Rgba) -> Option<Rgba> {
        match setting {
            Some(ChromeColor::Blank) => None,
            Some(ChromeColor::Spec(s)) => Some(crate::build::parse_color(s).unwrap_or(default)),
            None => Some(default),
        }
    }
}

/// Text sizes, layout metrics and chrome colors for one plot or figure.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeSpec {
    /// Reference text size in px (at the 96 dpi reference density).
    pub base_size: f64,
    /// Font family used for every text element.
    pub family: String,
    /// Plot title size; `None` derives `1.5 × base` (18 px @ 12).
    pub title_size: Option<f64>,
    /// Axis title size; `None` derives `1.1 × base` (13 px @ 12).
    pub axis_title_size: Option<f64>,
    /// Axis tick label size; `None` derives `0.9 × base` (11 px @ 12).
    pub axis_text_size: Option<f64>,
    /// Facet strip label size; `None` derives `0.9 × base` (11 px @ 12).
    pub strip_text_size: Option<f64>,
    /// Legend title size; `None` derives `1.0 × base` (12 px @ 12).
    pub legend_title_size: Option<f64>,
    /// Legend entry text size; `None` derives `0.9 × base` (11 px @ 12).
    pub legend_text_size: Option<f64>,
    /// Axis bar (spine) thickness in px at the 96 dpi reference density;
    /// `0` removes the bars. `None` keeps the historical 1 px stroke
    /// (density-scaled at render time).
    pub axis_line_size: Option<f64>,
    /// Axis tick mark thickness in px; `0` removes the tick marks.
    /// `None` keeps the historical 2 px stroke (density-scaled at render
    /// time).
    pub axis_tick_size: Option<f64>,
    /// Axis tick mark length in px; `0` removes the tick marks. `None`
    /// keeps the historical 4 px.
    pub axis_tick_length: Option<f64>,
    /// Gap between the panel edge and the tick labels in px (default
    /// 6). Also shifts the axis titles and grows the axis band
    /// reservations by the difference from the default.
    pub tick_label_margin: Option<f64>,
    /// Outer padding around the whole plot — the empty border between
    /// the axes/labels/title and the canvas edge — in px (default 18).
    pub plot_margin: Option<f64>,
    /// Gap between faceted panels in px (default 12).
    pub panel_spacing: Option<f64>,
    /// Grid line thickness in px; `0` removes the gridlines. `None`
    /// keeps the historical 1 px stroke (density-scaled at render time).
    pub grid_size: Option<f64>,
    /// Canvas color behind the margins and axis chrome; `None` keeps
    /// the historical white.
    pub background: Option<ChromeColor>,
    /// Panel rectangle fill behind the data; `None` keeps the
    /// historical ggplot2-grey `#EBF0F5`.
    pub panel_bg: Option<ChromeColor>,
    /// Grid line color; `None` keeps the historical white-on-grey.
    pub grid: Option<ChromeColor>,
    /// Chrome text color (title, axis text, strips, legends, tick
    /// marks); `None` keeps the historical black.
    pub text: Option<ChromeColor>,
}

impl Default for ThemeSpec {
    fn default() -> Self {
        ThemeSpec {
            base_size: 12.0,
            family: "sans-serif".into(),
            title_size: None,
            axis_title_size: None,
            axis_text_size: None,
            strip_text_size: None,
            legend_title_size: None,
            legend_text_size: None,
            axis_line_size: None,
            axis_tick_size: None,
            axis_tick_length: None,
            tick_label_margin: None,
            plot_margin: None,
            panel_spacing: None,
            grid_size: None,
            background: None,
            panel_bg: None,
            grid: None,
            text: None,
        }
    }
}

/// Layout metrics (px): the historical constants scaled by
/// `base_size / 12` (factor clamped to ≥ 0.25).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Metrics {
    pub margin: u32,
    pub title_h: u32,
    pub axis_label_h: u32,
    pub axis_title_h: u32,
    pub axis_tick_w: u32,
    pub axis_title_w: u32,
    pub strip_h: u32,
    pub panel_gap: u32,
    pub legend_min_w: u32,
    pub gap: u32,
}

fn scaled_px(px: f64, factor: f64) -> u32 {
    ((px * factor).round().max(1.0)) as u32
}

impl ThemeSpec {
    /// Resolve one element size: the override when set, else the derived
    /// ratio, rounded to whole px and clamped to ≥ 1.
    fn element(override_size: Option<f64>, base: f64, ratio: f64) -> f64 {
        (override_size.unwrap_or(base * ratio)).round().max(1.0)
    }

    /// Plot title size in px (18 @ base 12).
    pub fn title_size(&self) -> f64 {
        Self::element(self.title_size, self.base_size, 1.5)
    }

    /// Axis title size in px (13 @ base 12).
    pub fn axis_title_size(&self) -> f64 {
        Self::element(self.axis_title_size, self.base_size, 1.1)
    }

    /// Axis tick label size in px (11 @ base 12). Also the default for
    /// `geom_text` labels without an explicit size.
    pub fn axis_text_size(&self) -> f64 {
        Self::element(self.axis_text_size, self.base_size, 0.9)
    }

    /// Facet strip label size in px (11 @ base 12).
    pub fn strip_text_size(&self) -> f64 {
        Self::element(self.strip_text_size, self.base_size, 0.9)
    }

    /// Legend title size in px (12 @ base 12).
    pub fn legend_title_size(&self) -> f64 {
        Self::element(self.legend_title_size, self.base_size, 1.0)
    }

    /// Legend entry text size in px (11 @ base 12).
    pub fn legend_text_size(&self) -> f64 {
        Self::element(self.legend_text_size, self.base_size, 0.9)
    }

    /// Colorbar end-label size in px (10 @ base 12).
    pub fn colorbar_text_size(&self) -> f64 {
        (0.85 * self.base_size).round().max(1.0)
    }

    /// Figure (composition) title size in px (14 @ base 12).
    pub fn figure_title_size(&self) -> f64 {
        (1.2 * self.base_size).round().max(1.0)
    }

    /// Canvas color: the override resolved from its color setting, else
    /// the historical white. `None` when the element is blanked
    /// (transparent canvas).
    pub fn background(&self) -> Option<Rgba> {
        ChromeColor::resolve(self.background.as_ref(), CANVAS_BG)
    }

    /// Panel fill color: the override resolved from its color setting,
    /// else the historical ggplot2-grey `#EBF0F5`. `None` when the
    /// element is blanked (no panel fill).
    pub fn panel_bg(&self) -> Option<Rgba> {
        ChromeColor::resolve(self.panel_bg.as_ref(), PANEL_BG)
    }

    /// Grid line color: the override resolved from its color setting,
    /// else the historical white. `None` when gridlines are blanked
    /// (none drawn).
    pub fn grid(&self) -> Option<Rgba> {
        ChromeColor::resolve(self.grid.as_ref(), GRID_COLOR)
    }

    /// Chrome text color: the override resolved from its color setting,
    /// else the historical black. `None` renders text fully transparent
    /// (element blanked).
    pub fn text(&self) -> Option<Rgba> {
        ChromeColor::resolve(self.text.as_ref(), TEXT_COLOR)
    }

    /// One layout metric in px: the explicit absolute-px override, else
    /// the historical constant scaled by the base factor (floored at 1
    /// like the historical constants).
    fn metric(override_px: Option<f64>, historical: f64, factor: f64) -> u32 {
        match override_px {
            Some(v) => v.round().max(0.0) as u32,
            None => scaled_px(historical, factor),
        }
    }

    /// Layout metrics scaled from the historical constants by
    /// `base_size / 12`.
    pub fn metrics(&self) -> Metrics {
        let s = (self.base_size / BASE_REF).max(0.25);
        Metrics {
            margin: Self::metric(self.plot_margin, 18.0, s),
            title_h: scaled_px(34.0, s),
            axis_label_h: scaled_px(26.0, s),
            axis_title_h: scaled_px(30.0, s),
            axis_tick_w: scaled_px(46.0, s),
            axis_title_w: scaled_px(36.0, s),
            strip_h: scaled_px(20.0, s),
            panel_gap: Self::metric(self.panel_spacing, 12.0, s),
            legend_min_w: scaled_px(150.0, s),
            gap: scaled_px(12.0, s),
        }
    }

    /// Check the spec is renderable: `base_size` must be finite and
    /// positive, every chrome color must parse, and the structural size
    /// overrides (when set) must be finite and non-negative.
    pub fn validate(&self) -> GogResult<()> {
        if !self.base_size.is_finite() || self.base_size <= 0.0 {
            return Err(GogError::Spec(format!(
                "theme base_size must be a positive number, got {base_size}",
                base_size = self.base_size
            )));
        }
        for (field, value) in [
            ("axis_line_size", self.axis_line_size),
            ("axis_tick_size", self.axis_tick_size),
            ("axis_tick_length", self.axis_tick_length),
            ("tick_label_margin", self.tick_label_margin),
            ("plot_margin", self.plot_margin),
            ("panel_spacing", self.panel_spacing),
            ("grid_size", self.grid_size),
        ] {
            if let Some(v) = value
                && (!v.is_finite() || v < 0.0)
            {
                return Err(GogError::Spec(format!(
                    "theme {field} must be a non-negative number, got {v}"
                )));
            }
        }
        for (field, value) in [
            ("background", &self.background),
            ("panel_bg", &self.panel_bg),
            ("grid", &self.grid),
            ("text", &self.text),
        ] {
            if let Some(ChromeColor::Spec(spec)) = value {
                crate::build::parse_color(spec)
                    .map_err(|e| GogError::Spec(format!("theme {field} invalid: {e}")))?;
            }
        }
        Ok(())
    }

    /// A copy scaled by `factor` (used by dpi rendering: the whole design
    /// grows by dpi/96 while the physical canvas size stays put). Chrome
    /// colors are physical values and pass through unscaled.
    pub fn scaled(&self, factor: f64) -> ThemeSpec {
        ThemeSpec {
            base_size: self.base_size * factor,
            family: self.family.clone(),
            title_size: self.title_size.map(|v| v * factor),
            axis_title_size: self.axis_title_size.map(|v| v * factor),
            axis_text_size: self.axis_text_size.map(|v| v * factor),
            strip_text_size: self.strip_text_size.map(|v| v * factor),
            legend_title_size: self.legend_title_size.map(|v| v * factor),
            legend_text_size: self.legend_text_size.map(|v| v * factor),
            axis_line_size: self.axis_line_size.map(|v| v * factor),
            axis_tick_size: self.axis_tick_size.map(|v| v * factor),
            axis_tick_length: self.axis_tick_length.map(|v| v * factor),
            tick_label_margin: self.tick_label_margin.map(|v| v * factor),
            plot_margin: self.plot_margin.map(|v| v * factor),
            panel_spacing: self.panel_spacing.map(|v| v * factor),
            grid_size: self.grid_size.map(|v| v * factor),
            background: self.background.clone(),
            panel_bg: self.panel_bg.clone(),
            grid: self.grid.clone(),
            text: self.text.clone(),
        }
    }
}

#[cfg(test)]
mod tests;
