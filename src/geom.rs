use crate::mapping::Aesthetic;
use crate::stat::StatKind;

/// Geometric objects classified by dimensionality (paper §3.1.3):
/// 0d: point, text; 1d: path, line (ordered path); 2d: polygon, interval.
/// The interval geom has several renderings (Fig. 6): bar, line, error
/// bar, ribbon; histogram is an alias of interval with a default bin stat
/// (paper §6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GeomKind {
    Point,
    Text,
    Path,
    Line,
    Polygon,
    /// Bar (interval geom, rendered as a filled rectangle).
    Bar,
    /// Alias of bar + bin stat (paper §6.1).
    Histogram,
    /// Boxplot rendering of an interval geom.
    Boxplot,
    /// Error-bar rendering of an interval geom.
    Errorbar,
    /// Ribbon (band) rendering of an interval geom (frequency polygon Fig. 14).
    Ribbon,
    /// Rectangle cell centered at (x, y): the heatmap geom (paper Fig. 7
    /// legend "tiles"). Cell extents come from stat xmin/xmax/ymin/ymax
    /// columns, discrete slot widths, or the grid spacing of the data.
    Tile,
    /// Equal-spaced raster cells — `tile` with the full cell width forced
    /// (the fast path for dense heatmaps and image grids).
    Raster,
    /// Image stamps: draw the image named by the `image` aesthetic (a
    /// file path) centered at (x, y), sized by `size` in pixels.
    Image,
    /// Matrix cells for confidence matrices, cross-correlations and
    /// other gridded value displays: full-slot rectangles (no gaps) with
    /// optional cell annotations via the `label` aesthetic — numeric
    /// label columns render as formatted numbers, and the reserved
    /// `after_stat("percent")` reference renders the fill/color value as
    /// a percentage.
    Matrix,
}

impl GeomKind {
    /// Default stat when none is supplied (paper §3.1.3: every geom has a
    /// default statistic).
    pub fn default_stat(self) -> StatKind {
        match self {
            GeomKind::Point | GeomKind::Text | GeomKind::Path | GeomKind::Line => {
                StatKind::Identity
            }
            GeomKind::Polygon => StatKind::Identity,
            GeomKind::Bar => StatKind::Count,
            GeomKind::Histogram => StatKind::Bin,
            GeomKind::Boxplot => StatKind::Boxplot,
            GeomKind::Errorbar => StatKind::Identity,
            GeomKind::Ribbon => StatKind::Identity,
            GeomKind::Tile | GeomKind::Raster => StatKind::Identity,
            GeomKind::Image => StatKind::Identity,
            GeomKind::Matrix => StatKind::Identity,
        }
    }

    /// The bare interval/bar family all render as location-parameterized
    /// intervals internally (paper §3.1.3: location-based parameterization).
    pub fn is_interval(self) -> bool {
        matches!(
            self,
            GeomKind::Bar
                | GeomKind::Histogram
                | GeomKind::Boxplot
                | GeomKind::Errorbar
                | GeomKind::Ribbon
        )
    }

    /// True for the rectangle-cell geoms (tile/raster/matrix): centered
    /// cells from stat extents, slot widths or grid spacing, not baseline
    /// intervals.
    pub fn is_tile(self) -> bool {
        matches!(self, GeomKind::Tile | GeomKind::Raster | GeomKind::Matrix)
    }

    pub fn is_0d(self) -> bool {
        matches!(self, GeomKind::Point | GeomKind::Text)
    }

    pub fn is_1d(self) -> bool {
        matches!(self, GeomKind::Path | GeomKind::Line)
    }

    pub fn name(self) -> &'static str {
        match self {
            GeomKind::Point => "point",
            GeomKind::Text => "text",
            GeomKind::Path => "path",
            GeomKind::Line => "line",
            GeomKind::Polygon => "polygon",
            GeomKind::Bar => "bar",
            GeomKind::Histogram => "histogram",
            GeomKind::Boxplot => "boxplot",
            GeomKind::Errorbar => "errorbar",
            GeomKind::Ribbon => "ribbon",
            GeomKind::Tile => "tile",
            GeomKind::Raster => "raster",
            GeomKind::Image => "image",
            GeomKind::Matrix => "matrix",
        }
    }

    /// Aesthetics this geom can display (position always required).
    pub fn supported(&self) -> &'static [Aesthetic] {
        match self {
            GeomKind::Point => &[
                Aesthetic::X,
                Aesthetic::Y,
                Aesthetic::Color,
                Aesthetic::Shape,
                Aesthetic::Size,
                Aesthetic::Alpha,
                Aesthetic::Fill,
            ],
            GeomKind::Text => &[
                Aesthetic::X,
                Aesthetic::Y,
                Aesthetic::Label,
                Aesthetic::Color,
                Aesthetic::Size,
                Aesthetic::Alpha,
            ],
            GeomKind::Path | GeomKind::Line => &[
                Aesthetic::X,
                Aesthetic::Y,
                Aesthetic::Color,
                Aesthetic::Size,
                Aesthetic::Alpha,
                Aesthetic::Linetype,
                Aesthetic::Group,
            ],
            GeomKind::Polygon => &[
                Aesthetic::X,
                Aesthetic::Y,
                Aesthetic::Color,
                Aesthetic::Fill,
                Aesthetic::Alpha,
                Aesthetic::Group,
            ],
            GeomKind::Bar | GeomKind::Histogram => &[
                Aesthetic::X,
                Aesthetic::Y,
                Aesthetic::Fill,
                Aesthetic::Color,
                Aesthetic::Alpha,
                Aesthetic::Weight,
                Aesthetic::Group,
            ],
            GeomKind::Boxplot => &[
                Aesthetic::X,
                Aesthetic::Y,
                Aesthetic::Fill,
                Aesthetic::Color,
                Aesthetic::Alpha,
                Aesthetic::Weight,
                Aesthetic::Group,
            ],
            GeomKind::Errorbar => &[
                Aesthetic::X,
                Aesthetic::Y,
                Aesthetic::Color,
                Aesthetic::Alpha,
                Aesthetic::Linetype,
                Aesthetic::Group,
            ],
            GeomKind::Ribbon => &[
                Aesthetic::X,
                Aesthetic::Y,
                Aesthetic::Fill,
                Aesthetic::Color,
                Aesthetic::Alpha,
                Aesthetic::Group,
            ],
            GeomKind::Tile | GeomKind::Raster => &[
                Aesthetic::X,
                Aesthetic::Y,
                Aesthetic::Fill,
                Aesthetic::Color,
                Aesthetic::Alpha,
                Aesthetic::Group,
            ],
            // Matrix cells can be annotated: the label aesthetic renders
            // each cell's value inside it.
            GeomKind::Matrix => &[
                Aesthetic::X,
                Aesthetic::Y,
                Aesthetic::Fill,
                Aesthetic::Color,
                Aesthetic::Alpha,
                Aesthetic::Label,
                Aesthetic::Group,
            ],
            GeomKind::Image => &[
                Aesthetic::X,
                Aesthetic::Y,
                Aesthetic::Image,
                Aesthetic::Size,
                Aesthetic::Alpha,
                Aesthetic::Color,
            ],
        }
    }
}

/// Bar width as a fraction of its slot (1.0 = slot fully occupied, the
/// pie-chart requirement of paper §6.2). Stored per-geom because it is a
/// location parameter of the rendering, not of the stat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geom {
    pub kind: GeomKind,
    /// Bar/interval width as fraction of the discrete slot (0..=1].
    pub width: f64,
}

impl Geom {
    pub fn new(kind: GeomKind) -> Self {
        Geom {
            kind,
            width: match kind {
                // Contiguous cells: histogram bars, rasters and matrices
                // fill their slot; other geoms keep a small gap.
                GeomKind::Histogram | GeomKind::Bar | GeomKind::Raster | GeomKind::Matrix => 1.0,
                _ => 0.9,
            },
        }
    }

    pub fn with_width(mut self, width: f64) -> Self {
        self.width = width.clamp(0.0, 1.0);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geom_stat_defaults() {
        assert_eq!(
            Geom::new(GeomKind::Point).kind.default_stat(),
            StatKind::Identity
        );
        assert_eq!(
            Geom::new(GeomKind::Histogram).kind.default_stat(),
            StatKind::Bin
        );
        assert_eq!(
            Geom::new(GeomKind::Bar).kind.default_stat(),
            StatKind::Count
        );
        assert_eq!(
            Geom::new(GeomKind::Boxplot).kind.default_stat(),
            StatKind::Boxplot
        );
    }

    #[test]
    fn bar_width_defaults_full_for_histogram() {
        let h = Geom::new(GeomKind::Histogram);
        assert_eq!(h.width, 1.0);
        let p = Geom::new(GeomKind::Point);
        assert_eq!(p.width, 0.9);
        let b = Geom::new(GeomKind::Bar).with_width(2.0);
        assert_eq!(b.width, 1.0); // clamped
    }

    #[test]
    fn interval_classification() {
        assert!(GeomKind::Bar.is_interval());
        assert!(GeomKind::Ribbon.is_interval());
        assert!(!GeomKind::Point.is_interval());
        assert!(GeomKind::Point.is_0d());
        assert!(GeomKind::Line.is_1d());
    }

    #[test]
    fn tile_kinds_default_full_or_gapped() {
        // Raster cells fill their slot (1.0); tiles keep a small gap.
        assert_eq!(Geom::new(GeomKind::Raster).width, 1.0);
        assert_eq!(Geom::new(GeomKind::Tile).width, 0.9);
        assert!(GeomKind::Raster.is_tile());
        assert!(GeomKind::Tile.is_tile());
        assert!(!GeomKind::Bar.is_tile());
        assert_eq!(
            Geom::new(GeomKind::Tile).kind.default_stat(),
            StatKind::Identity
        );
        assert_eq!(
            Geom::new(GeomKind::Image)
                .kind
                .supported()
                .contains(&Aesthetic::Image),
            true
        );
    }

    #[test]
    fn matrix_kind_defaults() {
        let m = Geom::new(GeomKind::Matrix);
        assert_eq!(m.width, 1.0); // contiguous cells, like raster
        assert!(GeomKind::Matrix.is_tile());
        assert_eq!(GeomKind::Matrix.default_stat(), StatKind::Identity);
        assert_eq!(GeomKind::Matrix.name(), "matrix");
        let supported = GeomKind::Matrix.supported();
        assert!(supported.contains(&Aesthetic::Label));
        assert!(supported.contains(&Aesthetic::Fill));
        assert!(!GeomKind::Matrix.is_interval());
    }
}
