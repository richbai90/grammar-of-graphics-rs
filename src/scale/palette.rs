//! Color palettes and registry lookup.

use palette::{FromColor, Lchuv, Srgb, white_point::D65};

use super::symbols::{default_linetype, default_shape};
use super::{LineType, MarkerShape};
use crate::error::{GogError, GogResult};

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
