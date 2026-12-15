use std::collections::HashMap;

use palette::{FromColor, Lchuv, Srgb, white_point::D65};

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

/// RGBA color with components in `[0, 1]`.
pub type Rgba = [f64; 4];

/// Output palette of a non-position scale.
#[derive(Debug, Clone, PartialEq)]
pub enum Palette {
    /// Smooth path through HCL color space between two endpoint colors
    /// (paper §4: continuous color maps to a smooth HCL path).
    Gradient { low: Rgba, high: Rgba },
    /// Multi-stop RGB gradient (named schemes like viridis): control
    /// points at normalized positions in [0, 1], linearly interpolated.
    Stops(Vec<(f64, Rgba)>),
    /// Fixed qualitative colors from a named discrete palette (ColorBrewer
    /// Set1, D3 Tableau10, ...), cycled by index when levels exceed the
    /// palette size (paper §4: qualitative palettes for categorical data).
    Categorical(Vec<Rgba>),
    /// Evenly spaced hues with equal luminance/chroma (paper §4).
    Hues {
        start: f64,
        span: f64,
        luma: f64,
        chroma: f64,
    },
    /// Explicit values for a manual scale, keyed by level name.
    ManualColors(Vec<(String, Rgba)>),
    /// Explicit glyph keys for a manual shape scale.
    ManualShapes(Vec<(String, MarkerShape)>),
    /// Size output range (e.g. Minard's `scale_size(to = c(1, 10))`).
    SizeRange { min: f64, max: f64 },
    /// Alpha output range.
    AlphaRange { min: f64, max: f64 },
    /// Explicit dash keys for a manual linetype scale.
    ManualLinetypes(Vec<(String, LineType)>),
}

impl Default for Palette {
    fn default() -> Self {
        Palette::Gradient {
            low: [0.075, 0.169, 0.263, 1.0],  // #132B43
            high: [0.337, 0.694, 0.969, 1.0], // #56B1F7
        }
    }
}

impl Palette {
    /// Interpolated continuous color at `t` in `[0, 1]`.
    pub fn color_at(&self, t: f64) -> Rgba {
        let t = t.clamp(0.0, 1.0);
        match self {
            Palette::Gradient { low, high } => hcl_gradient(*low, *high, t),
            Palette::Stops(stops) => stops_at(stops, t),
            // Qualitative palettes step through their fixed colors when
            // fed continuous positions (e.g. a legend ramp or a numeric
            // column on a categorical scale).
            Palette::Categorical(colors) => {
                if colors.is_empty() {
                    return [0.0, 0.0, 0.0, 1.0];
                }
                let i = (t * colors.len() as f64).floor() as usize;
                colors[i.min(colors.len() - 1)]
            }
            _ => [0.0, 0.0, 0.0, 1.0],
        }
    }

    /// A named scheme from the full prismatica registry as a palette.
    /// Continuous colormaps (308 across all ten collections: matplotlib's
    /// viridis/magma/plasma/inferno/cividis/twilight/mako/rocket, the
    /// Crameri maps such as batlow and batlowK, CET, CMOcean, ColorBrewer,
    /// CMasher, NCAR, CARTOColors, Moreland and D3) become multi-stop
    /// ramps; the discrete qualitative palettes (Set1, Tableau10, ...)
    /// become fixed categorical colors. When a name exists in both
    /// collections, a qualitative-kind colormap resolves through the
    /// discrete palette (exact colors, cycling) and any other kind
    /// through the interpolated ramp.
    /// Every palette variant samples both ways — ramps index evenly
    /// across levels (`viridis_d` behavior) and categorical colors step
    /// through continuous positions — so the scheme choice is independent
    /// of the domain kind. Lookup is case-insensitive over both
    /// collections, canonical mixed-case names like `BatlowK` or `RdBu`
    /// resolve too, and underscores/hyphens normalize away
    /// (`bat_low` → `batlow`).
    pub fn named(name: &str) -> Option<Palette> {
        let cmap = find_colormap(name);
        // The registry's qualitative colormaps duplicate the discrete
        // palettes (Set1, Set2, Category10, ...): exact fixed colors with
        // wrap-around cycling beat a 64-sample LUT ramp that interpolates
        // between the palette's colors. Non-qualitative colormaps
        // (sequential/diverging/cyclic) win over any discrete duplicate —
        // the interpolated ramp is the intended semantics (RdBu's smooth
        // diverging gradient, not eleven adjacent class colors).
        if cmap.is_some_and(|cm| cm.meta.kind == prismatica::ColormapKind::Qualitative) {
            if let Some(palette) = Self::named_palette(name) {
                return Some(palette);
            }
        }
        if let Some(cmap) = cmap {
            // The registry interpolates its own LUT, so 64 samples
            // reproduce the ramp faithfully through every control point.
            const SAMPLES: usize = 64;
            let stops = (0..=SAMPLES)
                .map(|i| {
                    let t = i as f64 / SAMPLES as f64;
                    let c = cmap.eval(t as f32);
                    (
                        t,
                        [
                            c.r as f64 / 255.0,
                            c.g as f64 / 255.0,
                            c.b as f64 / 255.0,
                            1.0,
                        ],
                    )
                })
                .collect();
            return Some(Palette::Stops(stops));
        }
        Self::named_palette(name)
    }

    /// A named qualitative palette from the prismatica discrete registry
    /// (ColorBrewer Set1/Set2/Dark2/Paired/..., D3 Tableau10, CARTOColors
    /// qualitative sets) as fixed categorical colors. The discrete-only
    /// lookup behind [`Palette::named`]'s fallback; same normalization:
    /// case-insensitive, separators ignored.
    pub fn named_palette(name: &str) -> Option<Palette> {
        let pal = find_palette(name)?;
        let colors = pal
            .iter()
            .map(|c| {
                [
                    c.r as f64 / 255.0,
                    c.g as f64 / 255.0,
                    c.b as f64 / 255.0,
                    1.0,
                ]
            })
            .collect();
        Some(Palette::Categorical(colors))
    }

    /// Every continuous color scheme name in the registry, sorted
    /// case-insensitively (308 entries with all collections enabled).
    pub fn available_schemes() -> Vec<&'static str> {
        let mut names: Vec<&'static str> = prismatica::all_colormaps()
            .iter()
            .map(|cm| cm.meta.name)
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names
    }

    /// Every discrete (qualitative) palette name in the registry, sorted
    /// case-insensitively; usable with `scale_color_scheme` /
    /// `scale_fill_scheme` alongside the continuous colormaps.
    pub fn available_palettes() -> Vec<&'static str> {
        let mut names: Vec<&'static str> = prismatica::all_discrete_palettes()
            .iter()
            .map(|p| p.meta.name)
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names
    }

    /// Every continuous colormap name grouped by the registry's own
    /// classification (`ColormapKind`): sequential,
    /// diverging, cyclic, multi_sequential, qualitative. Within each group
    /// names are sorted case-insensitively, and the groups always partition
    /// [`Self::available_schemes`] exactly. This is the metadata behind the
    /// Python `gog.colors` enums (`continuous`, `divergent`, `cyclic`, ...).
    pub fn schemes_by_kind() -> Vec<(&'static str, Vec<&'static str>)> {
        let mut groups: Vec<(&'static str, Vec<&'static str>)> = vec![
            ("sequential", Vec::new()),
            ("diverging", Vec::new()),
            ("cyclic", Vec::new()),
            ("multi_sequential", Vec::new()),
            ("qualitative", Vec::new()),
            ("other", Vec::new()),
        ];
        for cm in prismatica::all_colormaps() {
            let idx = match cm.meta.kind {
                prismatica::ColormapKind::Sequential => 0,
                prismatica::ColormapKind::Diverging => 1,
                prismatica::ColormapKind::Cyclic => 2,
                prismatica::ColormapKind::MultiSequential => 3,
                prismatica::ColormapKind::Qualitative => 4,
                _ => 5,
            };
            groups[idx].1.push(cm.meta.name);
        }
        // Drop empty groups so callers never see registry gaps.
        groups.retain(|(_, names)| !names.is_empty());
        for (_, names) in &mut groups {
            names.sort_by_key(|n| n.to_lowercase());
        }
        groups
    }

    /// Discrete color for level `i` (named `level`) out of `n` levels.
    /// Manual palettes match by level name, falling back to position.
    pub fn color_at_index(&self, i: usize, n: usize, level: &str) -> GogResult<Rgba> {
        match self {
            Palette::Hues { start, span, luma, chroma } => {
                // Divide the hue circle into n slices (ggplot2 scheme): two
                // levels give opposite hues, nine levels give 40° steps.
                let hue = if n <= 1 {
                    *start
                } else {
                    (*start + span.min(360.0) * i as f64 / n as f64).rem_euclid(360.0)
                };
                let l = if n > 9 {
                    // Vary luminance for large palettes (ggplot2 behavior).
                    30.0 + 65.0 * i as f64 / (n - 1) as f64
                } else {
                    *luma
                };
                Ok(hcl_color(hue, *chroma, l))
            }
            Palette::ManualColors(vals) => manual_lookup(vals, i, level)
                .copied()
                .ok_or_else(|| {
                    GogError::Scale(format!(
                        "manual color palette has {} values but level {level:?} (index {i}) requested",
                        vals.len()
                    ))
                }),
            // Multi-stop schemes sampled evenly across their ramp.
            Palette::Stops(_) => {
                let t = if n <= 1 {
                    0.5
                } else {
                    i as f64 / (n - 1).max(1) as f64
                };
                Ok(self.color_at(t))
            }
            // Qualitative palettes repeat their fixed colors when there
            // are more levels than entries (prismatica's wrap-around).
            Palette::Categorical(colors) => {
                if colors.is_empty() {
                    return Ok([0.0, 0.0, 0.0, 1.0]);
                }
                Ok(colors[i % colors.len()])
            }
            _ => Ok([0.0, 0.0, 0.0, 1.0]),
        }
    }

    /// Glyph for level `i` (shape scales).
    pub fn shape_at_index(&self, i: usize, _n: usize, level: &str) -> GogResult<MarkerShape> {
        match self {
            Palette::ManualShapes(vals) => manual_lookup(vals, i, level)
                .copied()
                .ok_or_else(|| GogError::Scale("manual shape palette exhausted".into())),
            _ => Ok(default_shape(i)),
        }
    }

    /// Dash style for level `i` (linetype scales).
    pub fn linetype_at_index(&self, i: usize, _n: usize, level: &str) -> GogResult<LineType> {
        match self {
            Palette::ManualLinetypes(vals) => manual_lookup(vals, i, level)
                .copied()
                .ok_or_else(|| GogError::Scale("manual linetype palette exhausted".into())),
            _ => Ok(default_linetype(i)),
        }
    }

    /// Map a normalized domain position to a size value.
    pub fn size_at(&self, t: f64) -> f64 {
        match self {
            Palette::SizeRange { min, max } => min + (max - min) * t.clamp(0.0, 1.0),
            _ => 1.0 + 5.0 * t.clamp(0.0, 1.0),
        }
    }

    pub fn alpha_at(&self, t: f64) -> f64 {
        match self {
            Palette::AlphaRange { min, max } => min + (max - min) * t.clamp(0.0, 1.0),
            _ => 0.1 + 0.9 * t.clamp(0.0, 1.0),
        }
    }
}

type HclF64 = Lchuv<D65, f64>;

/// Registry-name normalization: trimmed, lowercased, separators removed
/// (`Bat-low_K` → `batlowk`), so lookups match the canonical names
/// case-insensitively regardless of underscore/hyphen style.
fn normalize_name(name: &str) -> String {
    name.trim().to_lowercase().replace(['_', '-'], "")
}

/// Case-insensitive lookup of a continuous colormap across the full
/// prismatica registry (the crate's own `find_by_name` is case-sensitive,
/// which would hide mixed-case canonical names such as `BatlowK`).
fn find_colormap(name: &str) -> Option<&'static prismatica::Colormap> {
    let key = normalize_name(name);
    prismatica::all_colormaps()
        .into_iter()
        .find(|cm| normalize_name(cm.meta.name) == key)
}

/// Case-insensitive lookup of a discrete qualitative palette.
fn find_palette(name: &str) -> Option<&'static prismatica::DiscretePalette> {
    let key = normalize_name(name);
    prismatica::all_discrete_palettes()
        .into_iter()
        .find(|p| normalize_name(p.meta.name) == key)
}

/// Error message naming every available scheme across both registry
/// collections, so users can discover the full registry straight from
/// the failure.
pub(crate) fn unknown_scheme(name: &str) -> String {
    format!(
        "unknown color scheme {name:?}; available colormaps: {} \
         | qualitative palettes: {}",
        Palette::available_schemes().join(", "),
        Palette::available_palettes().join(", ")
    )
}

/// Interpolate a multi-stop ramp at `t` in `[0, 1]` (linear RGB between
/// adjacent control points; outside the stop range clamps to the ends).
pub fn stops_at(stops: &[(f64, Rgba)], t: f64) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    let (first, last) = match (stops.first(), stops.last()) {
        (Some((a, _)), Some((b, _))) if b > a => (*a, *b),
        _ => return [0.0, 0.0, 0.0, 1.0],
    };
    let span = last - first;
    let u = if span <= 0.0 { 0.0 } else { (t - first) / span };
    for pair in stops.windows(2) {
        let (p0, c0) = pair[0];
        let (p1, c1) = pair[1];
        if u >= p0 && u <= p1 {
            let f = if p1 > p0 { (u - p0) / (p1 - p0) } else { 0.0 };
            return [
                c0[0] + (c1[0] - c0[0]) * f,
                c0[1] + (c1[1] - c0[1]) * f,
                c0[2] + (c1[2] - c0[2]) * f,
                1.0,
            ];
        }
    }
    stops
        .last()
        .map(|(_, c)| *c)
        .unwrap_or([0.0, 0.0, 0.0, 1.0])
}

/// Manual palette lookup: match by level name first, fall back to position.
fn manual_lookup<'a, V>(vals: &'a [(String, V)], i: usize, level: &str) -> Option<&'a V> {
    vals.iter()
        .find(|(name, _)| name == level)
        .map(|(_, v)| v)
        .or_else(|| vals.get(i).map(|(_, v)| v))
}

/// Convert sRGB endpoints to HCL (CIE LCh_uv), interpolate, convert back.
fn hcl_gradient(low: Rgba, high: Rgba, t: f64) -> Rgba {
    let a = srgb_to_hcl([low[0], low[1], low[2]]);
    let b = srgb_to_hcl([high[0], high[1], high[2]]);
    // Shortest arc between hues.
    let mut dh = b.hue.into_positive_degrees() - a.hue.into_positive_degrees();
    if dh > 180.0 {
        dh -= 360.0;
    } else if dh < -180.0 {
        dh += 360.0;
    }
    let h = HclF64::new(
        a.l + (b.l - a.l) * t,
        a.chroma + (b.chroma - a.chroma) * t,
        (a.hue.into_positive_degrees() + dh * t).rem_euclid(360.0),
    );
    let rgb: Srgb<f64> = Srgb::from_color(h);
    [
        rgb.red,
        rgb.green,
        rgb.blue,
        low[3] + (high[3] - low[3]) * t,
    ]
}

/// Evenly spaced hue color (paper §4: "evenly spaced hues with equal
/// luminance and chroma").
fn hcl_color(hue: f64, chroma: f64, luma: f64) -> Rgba {
    let h = HclF64::new(luma, chroma, hue.rem_euclid(360.0));
    let rgb: Srgb<f64> = Srgb::from_color(h);
    [rgb.red, rgb.green, rgb.blue, 1.0]
}

fn srgb_to_hcl(rgb: [f64; 3]) -> HclF64 {
    HclF64::from_color(Srgb::new(rgb[0], rgb[1], rgb[2]))
}

/// Marker glyphs for the shape aesthetic. The closed set makes
/// `aes(shape=...)` values validated at spec time — a typo is a spec
/// error listing the valid names, not a silently drawn circle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkerShape {
    Circle,
    Square,
    Triangle,
    Cross,
    Diamond,
    Star,
}

impl MarkerShape {
    /// Every glyph, in default cycling order.
    pub const ALL: [MarkerShape; 6] = [
        MarkerShape::Circle,
        MarkerShape::Square,
        MarkerShape::Triangle,
        MarkerShape::Cross,
        MarkerShape::Diamond,
        MarkerShape::Star,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            MarkerShape::Circle => "circle",
            MarkerShape::Square => "square",
            MarkerShape::Triangle => "triangle",
            MarkerShape::Cross => "cross",
            MarkerShape::Diamond => "diamond",
            MarkerShape::Star => "star",
        }
    }

    /// Parse a glyph name, rejecting anything outside [`MarkerShape::ALL`].
    pub fn parse(name: &str) -> GogResult<MarkerShape> {
        MarkerShape::ALL
            .iter()
            .find(|s| s.as_str() == name)
            .copied()
            .ok_or_else(|| {
                GogError::Spec(format!(
                    "unknown shape {name:?}; valid shapes are {}",
                    MarkerShape::ALL
                        .iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            })
    }
}

/// Line dash styles for the linetype aesthetic, validated the same way
/// as [`MarkerShape`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineType {
    Solid,
    Dashed,
    Dotted,
    DashDot,
    LongDash,
    TwoDash,
}

impl LineType {
    /// Every style, in default cycling order.
    pub const ALL: [LineType; 6] = [
        LineType::Solid,
        LineType::Dashed,
        LineType::Dotted,
        LineType::DashDot,
        LineType::LongDash,
        LineType::TwoDash,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            LineType::Solid => "solid",
            LineType::Dashed => "dashed",
            LineType::Dotted => "dotted",
            LineType::DashDot => "dashdot",
            LineType::LongDash => "longdash",
            LineType::TwoDash => "twodash",
        }
    }

    /// On/off/on/off dash lengths in units of line width (zeros mean a
    /// solid run).
    pub fn dash_pattern(self) -> [f64; 4] {
        match self {
            LineType::Solid => [1.0, 0.0, 0.0, 0.0],
            LineType::Dashed => [4.0, 2.0, 0.0, 0.0],
            LineType::Dotted => [1.0, 2.0, 0.0, 0.0],
            LineType::DashDot => [4.0, 2.0, 1.0, 2.0],
            LineType::LongDash => [8.0, 2.0, 0.0, 0.0],
            LineType::TwoDash => [4.0, 2.0, 2.0, 2.0],
        }
    }

    /// Parse a linetype name, rejecting anything outside [`LineType::ALL`].
    pub fn parse(name: &str) -> GogResult<LineType> {
        LineType::ALL
            .iter()
            .find(|lt| lt.as_str() == name)
            .copied()
            .ok_or_else(|| {
                GogError::Spec(format!(
                    "unknown linetype {name:?}; valid linetypes are {}",
                    LineType::ALL
                        .iter()
                        .map(|lt| lt.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            })
    }
}

fn default_shape(i: usize) -> MarkerShape {
    MarkerShape::ALL[i % MarkerShape::ALL.len()]
}

fn default_linetype(i: usize) -> LineType {
    LineType::ALL[i % LineType::ALL.len()]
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

/// One axis/legend tick: a normalized panel position and its label.
#[derive(Debug, Clone, PartialEq)]
pub struct GuideBreak {
    pub pos: f64,
    pub label: String,
}

/// Guide breaks for this scale: normalized positions + labels, ready for
/// the renderer (axes for position scales, legend keys otherwise).
pub fn guide_breaks(scale: &Scale) -> Vec<GuideBreak> {
    match scale.kind {
        DomainKind::Continuous => {
            let (lo, hi) = scale.range();
            let raw = match &scale.breaks {
                Some(bs) => bs
                    .iter()
                    .filter_map(|b| match b {
                        Value::Num(n) => Some(scale.transform.apply(*n)),
                        Value::Str(s) => s.parse::<f64>().ok().map(|v| scale.transform.apply(v)),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
                None => nice_breaks(lo, hi, 5),
            };
            let breaks: Vec<f64> = raw
                .into_iter()
                .filter(|&b| b >= lo - f64::EPSILON && b <= hi + f64::EPSILON)
                .collect();
            breaks
                .iter()
                .enumerate()
                .map(|(i, &b)| GuideBreak {
                    pos: scale.map_continuous(b),
                    label: label_for(scale, &breaks, i),
                })
                .collect()
        }
        DomainKind::Discrete | DomainKind::Ordered => {
            let levels = scale.level_table().to_vec();
            levels
                .iter()
                .filter_map(|level| {
                    scale.map_level_pos(level).map(|pos| GuideBreak {
                        pos,
                        label: level.clone(),
                    })
                })
                .collect()
        }
    }
}

/// Labels, handling user-supplied alignment with breaks.
fn label_for(scale: &Scale, breaks: &[f64], i: usize) -> String {
    match &scale.labels {
        Some(ls) => match ls.get(i) {
            Some(Value::Str(s)) => s.clone(),
            Some(Value::Num(n)) => format_number(*n),
            _ => format_number(scale.transform.inverse(breaks[i])),
        },
        None => format_number(scale.transform.inverse(breaks[i])),
    }
}

/// Nice axis breaks spanning `[lo, hi]` with roughly `target` ticks
/// (pretty ticks at 1/2/5 × 10^k steps).
pub fn nice_breaks(lo: f64, hi: f64, target: usize) -> Vec<f64> {
    if !lo.is_finite() || !hi.is_finite() || hi <= lo {
        return vec![lo];
    }
    let span = hi - lo;
    let raw = span / target.max(1) as f64;
    let e = raw.log10().floor();
    let mag = 10f64.powf(e);
    let norm = raw / mag;
    let mant: i64 = if norm <= 1.0 {
        1
    } else if norm <= 2.0 {
        2
    } else if norm <= 5.0 {
        5
    } else {
        10
    };
    let step = mant as f64 * mag;
    if !step.is_finite() || step <= 0.0 {
        return vec![lo];
    }
    let i0 = (lo / step).ceil() as i64;
    let i1 = (hi / step).floor() as i64;
    let mut out = Vec::new();
    for k in i0..=i1 {
        // Snap to the decimal grid so accumulated FP error never shows up
        // in tick labels.
        let v = k as f64 * step;
        let snapped: f64 = format!("{v:.12}").parse().unwrap_or(v);
        out.push(if snapped == 0.0 { 0.0 } else { snapped });
    }
    if out.is_empty() {
        out.push(lo);
    }
    out
}

/// Format a number for axis labels: shortest round-trip decimal, with
/// thousands separators for large magnitudes (paper §5 uses comma labels).
pub fn format_number(v: f64) -> String {
    if !v.is_finite() {
        return "NA".into();
    }
    let formatted = format!("{v}");
    add_commas(&formatted)
}

fn add_commas(s: &str) -> String {
    let integral_only = !s.contains('.');
    let is_number = s.parse::<f64>().is_ok();
    if integral_only && is_number && s.len() > 3 {
        let (sign, digits) = match s.strip_prefix('-') {
            Some(rest) => ("-", rest),
            None => ("", s),
        };
        let mut out = String::with_capacity(s.len() + 3);
        out.push_str(sign);
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(c);
        }
        out
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests;
