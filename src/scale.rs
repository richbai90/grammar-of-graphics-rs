//! Scale domains, transformations, and aesthetic mapping.

mod guides;
mod palette;
mod symbols;

#[cfg(test)]
use guides::label_for;
pub use guides::{GuideBreak, format_number, guide_breaks, nice_breaks};
pub(crate) use palette::unknown_scheme;
pub use palette::{Palette, Rgba, stops_at};
pub use symbols::{LineType, MarkerShape};

use std::collections::HashMap;

use crate::data::{Column, DType};
use crate::error::{GogError, GogResult};
use crate::mapping::{Aesthetic, Value};

/// Domain transformation of a scale, applied **before** statistics
/// (paper §2.2: statistics must be computed on scale-transformed data).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Transform {
    #[default]
    Identity,
    Log10,
    /// Natural log.
    Ln,
    Sqrt,
    /// Negates values; training restores orientation via min/max.
    Reverse,
}

impl Transform {
    pub fn apply(&self, v: f64) -> f64 {
        match self {
            Transform::Identity => v,
            Transform::Log10 => v.log10(),
            Transform::Ln => v.ln(),
            Transform::Sqrt => v.sqrt(),
            Transform::Reverse => -v,
        }
    }

    pub fn inverse(&self, v: f64) -> f64 {
        match self {
            Transform::Identity => v,
            Transform::Log10 => 10f64.powf(v),
            Transform::Ln => v.exp(),
            Transform::Sqrt => v * v,
            Transform::Reverse => -v,
        }
    }

    pub fn is_identity(&self) -> bool {
        matches!(self, Transform::Identity)
    }

    pub fn name(&self) -> &'static str {
        match self {
            Transform::Identity => "identity",
            Transform::Log10 => "log10",
            Transform::Ln => "log",
            Transform::Sqrt => "sqrt",
            Transform::Reverse => "reverse",
        }
    }
}

/// Domain classification of a scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DomainKind {
    Continuous,
    Discrete,
    /// Discrete with a fixed level order (ordered factor data).
    Ordered,
}

/// One scale: the mapping function, its inverse, and their parameters
/// (paper §3.2). Scales are shared across layers so the mapping from data
/// to aesthetics stays consistent.
#[derive(Debug, Clone, PartialEq)]
pub struct Scale {
    pub aesthetic: Aesthetic,
    pub kind: DomainKind,
    /// Domain transformation (continuous scales only), applied pre-stat.
    pub transform: Transform,
    /// Trained continuous range, in transformed space.
    trained: Option<(f64, f64)>,
    /// Trained discrete levels, in first-appearance order.
    levels: Vec<String>,
    /// User-supplied limits; continuous = (lo, hi) in **data** space,
    /// discrete/ordered = explicit level list.
    pub limits: Option<ScaleLimits>,
    /// User-supplied breaks (continuous: data space; discrete: levels).
    pub breaks: Option<Vec<Value>>,
    /// Labels aligned with `breaks` (continuous) or levels (discrete).
    pub labels: Option<Vec<Value>>,
    /// Guide title override (xlab/ylab/scale name).
    pub title: Option<String>,
    /// Output palette for non-position scales.
    pub palette: Palette,
    /// Position expansion multipliers `(low, high)` relative to the range.
    pub expand: (f64, f64),
}

/// Scale limits: continuous numeric or an explicit discrete level list.
#[derive(Debug, Clone, PartialEq)]
pub enum ScaleLimits {
    Continuous(f64, f64),
    Levels(Vec<String>),
}

impl Scale {
    /// Precomputed output values for each trained level (colors, glyphs,
    /// sizes...), indexed by level code. Call once per scale after training;
    /// the hot build path then maps codes through these tables instead of
    /// recomputing palette math per row.
    pub fn color_table(&self) -> GogResult<Vec<Rgba>> {
        let levels = self.level_table();
        (0..levels.len())
            .map(|i| self.palette.color_at_index(i, levels.len(), &levels[i]))
            .collect()
    }

    /// Shape glyphs per trained level.
    pub fn shape_table(&self) -> GogResult<Vec<MarkerShape>> {
        let levels = self.level_table();
        (0..levels.len())
            .map(|i| self.palette.shape_at_index(i, levels.len(), &levels[i]))
            .collect()
    }

    /// Dash styles per trained level.
    pub fn linetype_table(&self) -> GogResult<Vec<LineType>> {
        let levels = self.level_table();
        (0..levels.len())
            .map(|i| self.palette.linetype_at_index(i, levels.len(), &levels[i]))
            .collect()
    }

    /// Color lookup table for a continuous gradient (fast path for the
    /// per-row mapping).
    pub fn gradient_lut(&self) -> Vec<Rgba> {
        const STEPS: usize = 256;
        (0..STEPS)
            .map(|k| self.palette.color_at(k as f64 / (STEPS - 1) as f64))
            .collect()
    }

    /// Dense row codes for a discrete column: index into `level_table()`.
    /// One hash per row, then pure-integer mapping downstream.
    pub fn level_codes(&self, col: &Column, n: usize) -> Vec<u32> {
        let mut map: HashMap<&str, u32> = HashMap::with_capacity(self.level_table().len());
        for (i, l) in self.level_table().iter().enumerate() {
            map.insert(l.as_str(), i as u32);
        }
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let code = col
                .as_str(i)
                .and_then(|s| map.get(s).copied())
                .unwrap_or(u32::MAX);
            out.push(code);
        }
        out
    }

    /// Default scale for an aesthetic given the variable's semantic type
    /// (paper §4: "default scales will be added according to the aesthetic
    /// and type of variable").
    pub fn default_for(aesthetic: Aesthetic, dtype: DType) -> GogResult<Scale> {
        let kind = match dtype {
            DType::Continuous => DomainKind::Continuous,
            DType::Discrete => DomainKind::Discrete,
            DType::Ordered => DomainKind::Ordered,
        };
        let palette = match (aesthetic, kind) {
            (Aesthetic::Color | Aesthetic::Fill, DomainKind::Continuous) => Palette::default(),
            (Aesthetic::Color | Aesthetic::Fill, _) => Palette::Hues {
                start: 15.0,
                span: 360.0,
                luma: 65.0,
                chroma: 100.0,
            },
            (Aesthetic::Size, _) => Palette::SizeRange { min: 1.0, max: 6.0 },
            (Aesthetic::Alpha, _) => Palette::AlphaRange { min: 0.1, max: 1.0 },
            (Aesthetic::Shape, DomainKind::Continuous) => {
                return Err(GogError::Scale(
                    "continuous values cannot be mapped to shape; use a discrete variable".into(),
                ));
            }
            (Aesthetic::Linetype, DomainKind::Continuous) => {
                return Err(GogError::Scale(
                    "continuous values cannot be mapped to linetype; use a discrete variable"
                        .into(),
                ));
            }
            _ => Palette::default(),
        };
        Ok(Scale {
            aesthetic,
            kind,
            transform: Transform::Identity,
            trained: None,
            levels: Vec::new(),
            limits: None,
            breaks: None,
            labels: None,
            title: None,
            palette,
            expand: default_expand(aesthetic, kind),
        })
    }

    /// A log10 position scale (`scale_x_log10`).
    pub fn log10(aesthetic: Aesthetic) -> Scale {
        let mut s =
            Scale::default_for(aesthetic, DType::Continuous).expect("continuous default exists");
        s.transform = Transform::Log10;
        s
    }

    /// A scale through a named scheme from the full prismatica registry
    /// (`scale_fill_scheme("viridis")`, `scale_color_scheme("Set1")`).
    /// Continuous colormaps become multi-stop ramps, qualitative palettes
    /// become fixed categorical colors (cycled for excess levels); the
    /// domain kind is data-driven when the compiler resolves scales, so
    /// either kind works on either domain.
    pub fn scheme(aesthetic: Aesthetic, name: &str) -> GogResult<Scale> {
        let mut s = Scale::default_for(aesthetic, DType::Continuous)?;
        s.palette = Palette::named(name).ok_or_else(|| GogError::Scale(unknown_scheme(name)))?;
        Ok(s)
    }

    pub fn with_transform(mut self, t: Transform) -> Scale {
        self.transform = t;
        self
    }

    /// Stage 1: transform a raw data value (pre-statistics).
    pub fn transform_value(&self, v: f64) -> f64 {
        if self.kind == DomainKind::Continuous {
            self.transform.apply(v)
        } else {
            v
        }
    }

    /// Stage 2: train on a single transformed value.
    pub fn train_continuous(&mut self, v: f64) {
        if !v.is_finite() {
            return;
        }
        self.trained = Some(match self.trained {
            None => (v, v),
            Some((lo, hi)) => (lo.min(v), hi.max(v)),
        });
    }

    /// Stage 2: train on a discrete level.
    pub fn train_level(&mut self, level: &str) {
        if !self.levels.iter().any(|l| l == level) {
            self.levels.push(level.to_string());
        }
    }

    /// Stage 2: adopt an ordered column's fixed levels.
    pub fn train_ordered(&mut self, levels: &[String]) {
        if self.levels.is_empty() {
            self.levels = levels.to_vec();
        }
    }

    /// True when nothing was trained (e.g. all-NA input); callers can then
    /// fall back to default ranges.
    pub fn untrained(&self) -> bool {
        match self.kind {
            DomainKind::Continuous => self.trained.is_none(),
            _ => self.levels.is_empty(),
        }
    }

    /// Continuous range in transformed space after training/limits.
    pub fn range(&self) -> (f64, f64) {
        let (lo, hi) = match (&self.limits, self.trained) {
            (Some(ScaleLimits::Continuous(lo, hi)), _) => {
                (self.transform.apply(*lo), self.transform.apply(*hi))
            }
            (None, Some((lo, hi))) => (lo, hi),
            _ => (0.0, 1.0),
        };
        // A decreasing transform (Reverse) maps (lo, hi) to a descending
        // pair; keep the returned range ascending so mapping stays a
        // monotone interpolation over the trained/limited domain.
        if lo <= hi { (lo, hi) } else { (hi, lo) }
    }

    /// Discrete/ordered level table after training/limits.
    pub fn level_table(&self) -> &[String] {
        match &self.limits {
            Some(ScaleLimits::Levels(levels)) => levels,
            _ => &self.levels,
        }
    }

    /// Stage 3: map a transformed continuous value to a normalized
    /// aesthetic-unit position in `[0, 1]` (expansion applied).
    pub fn map_continuous(&self, v_transformed: f64) -> f64 {
        let (lo, hi) = self.range();
        let span = if (hi - lo).abs() < f64::EPSILON {
            1.0
        } else {
            hi - lo
        };
        let (e_lo, e_hi) = self.expansion();
        let total = span * (1.0 + e_lo + e_hi);
        ((v_transformed - lo + span * e_lo) / total).clamp(0.0, 1.0)
    }

    /// Index of a level in the trained table (None if unseen).
    pub fn level_index(&self, level: &str) -> Option<usize> {
        self.level_table().iter().position(|l| l == level)
    }

    /// Number of discrete slots after expansion (bars and strip layout).
    pub fn discrete_slots(&self) -> f64 {
        let (e_lo, _) = self.expansion();
        (self.level_table().len().max(1) as f64) * (1.0 + e_lo * 2.0)
    }

    /// Map a discrete level to its normalized center position.
    pub fn map_level_pos(&self, level: &str) -> Option<f64> {
        let n = self.level_table().len();
        if n == 0 {
            return None;
        }
        let i = self.level_index(level)?;
        let (e_lo, _) = self.expansion();
        Some((e_lo * n as f64 + i as f64 + 0.5) / self.discrete_slots())
    }

    /// Left edge of a discrete slot (bar drawing).
    pub fn map_level_lo(&self, level: &str) -> Option<f64> {
        let n = self.level_table().len();
        if n == 0 {
            return None;
        }
        let i = self.level_index(level)?;
        let (e_lo, _) = self.expansion();
        Some((e_lo * n as f64 + i as f64) / self.discrete_slots())
    }

    /// Slot width in normalized units (bar drawing).
    pub fn discrete_slot_width(&self) -> f64 {
        1.0 / self.discrete_slots()
    }

    /// Normalized position of a transformed value for color/size/alpha
    /// scales: no expansion, just domain interpolation.
    fn norm_t(&self, v_transformed: f64) -> f64 {
        let (lo, hi) = self.range();
        if (hi - lo).abs() < f64::EPSILON {
            0.5
        } else {
            ((v_transformed - lo) / (hi - lo)).clamp(0.0, 1.0)
        }
    }

    /// Map a continuous (already transformed) value through a color scale.
    pub fn map_color(&self, v_transformed: f64) -> GogResult<Rgba> {
        match self.kind {
            DomainKind::Continuous => Ok(self.palette.color_at(self.norm_t(v_transformed))),
            DomainKind::Discrete | DomainKind::Ordered => Err(GogError::Scale(
                "discrete color requires a level; use map_color_level".into(),
            )),
        }
    }

    /// Map a discrete level through a color scale.
    pub fn map_color_level(&self, level: &str) -> GogResult<Rgba> {
        let levels = self.level_table();
        let i = self
            .level_index(level)
            .ok_or_else(|| GogError::Scale(format!("untrained level {level:?} in color scale")))?;
        self.palette.color_at_index(i, levels.len(), level)
    }

    /// Map a discrete level through a shape scale.
    pub fn map_shape_level(&self, level: &str) -> GogResult<MarkerShape> {
        let levels = self.level_table();
        let i = self
            .level_index(level)
            .ok_or_else(|| GogError::Scale(format!("untrained level {level:?} in shape scale")))?;
        self.palette.shape_at_index(i, levels.len(), level)
    }

    /// Map a discrete level through a linetype scale.
    pub fn map_linetype_level(&self, level: &str) -> GogResult<LineType> {
        let levels = self.level_table();
        let i = self.level_index(level).ok_or_else(|| {
            GogError::Scale(format!("untrained level {level:?} in linetype scale"))
        })?;
        self.palette.linetype_at_index(i, levels.len(), level)
    }

    /// Map a continuous value through a size scale (output in px units).
    pub fn map_size(&self, v_transformed: f64) -> f64 {
        self.palette.size_at(self.norm_t(v_transformed))
    }

    /// Map a discrete level through a size scale.
    pub fn map_size_level(&self, level: &str) -> GogResult<f64> {
        let levels = self.level_table();
        let i = self
            .level_index(level)
            .ok_or_else(|| GogError::Scale(format!("untrained level {level:?} in size scale")))?;
        let t = if levels.len() <= 1 {
            0.5
        } else {
            i as f64 / (levels.len() - 1) as f64
        };
        Ok(self.palette.size_at(t))
    }

    /// Map a continuous value through an alpha scale.
    pub fn map_alpha(&self, v_transformed: f64) -> f64 {
        self.palette.alpha_at(self.norm_t(v_transformed))
    }

    /// Inverse of the position mapping: normalized `[0, 1]` → transformed
    /// value (used by guides).
    pub fn inverse_pos(&self, t: f64) -> f64 {
        let (lo, hi) = self.range();
        let span = if (hi - lo).abs() < f64::EPSILON {
            1.0
        } else {
            hi - lo
        };
        let (e_lo, e_hi) = self.expansion();
        let total = span * (1.0 + e_lo + e_hi);
        lo - span * e_lo + t * total
    }

    /// Data-space value corresponding to normalized position (guides).
    pub fn inverse_transform(&self, t: f64) -> f64 {
        self.transform.inverse(self.inverse_pos(t))
    }

    /// Effective expansion multipliers.
    pub fn expansion(&self) -> (f64, f64) {
        self.expand
    }
}

fn default_expand(aesthetic: Aesthetic, kind: DomainKind) -> (f64, f64) {
    if aesthetic.is_position() {
        match kind {
            DomainKind::Continuous => (0.05, 0.05),
            DomainKind::Discrete | DomainKind::Ordered => (0.6, 0.6),
        }
    } else {
        (0.0, 0.0)
    }
}

#[cfg(test)]
mod tests;
