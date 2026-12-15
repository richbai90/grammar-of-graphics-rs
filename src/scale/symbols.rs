//! Marker shapes and line styles.

use crate::error::{GogError, GogResult};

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

pub(super) fn default_shape(i: usize) -> MarkerShape {
    MarkerShape::ALL[i % MarkerShape::ALL.len()]
}

pub(super) fn default_linetype(i: usize) -> LineType {
    LineType::ALL[i % LineType::ALL.len()]
}
