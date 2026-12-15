//! Statistical transformations applied to layer data.

mod aggregation;
mod binning;
mod contour;
mod distribution;

use aggregation::{compute_count, compute_summary, compute_unique};
use binning::{compute_bin, compute_bin2d};
use contour::compute_contour;
use distribution::{
    compute_boxplot, compute_density, compute_qq, compute_quantile, compute_smooth,
};
pub use distribution::{norm_inv, silverman_bandwidth};

use crate::data::{Column, Data};
use crate::error::{GogError, GogResult};
use crate::mapping::{AesSpec, Aesthetic, Mapping};

/// Statistical transformations from Table 7 of the paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum StatKind {
    /// Divide continuous range into bins, count points per bin.
    Bin,
    /// Rectangular binning of (x, y): count points per cell of a 2d grid.
    Bin2d,
    /// Count observations per discrete x value (bar geom's default stat).
    Count,
    /// Statistics necessary for a boxplot.
    Boxplot,
    /// Contour lines of a 2d density estimate.
    Contour,
    /// 1d density estimate.
    Density,
    /// f(x) = x.
    #[default]
    Identity,
    /// Add small random offsets to values.
    Jitter,
    /// Quantile-quantile values.
    QQ,
    /// Quantile regression.
    Quantile,
    /// Smoothed conditional mean of y given x.
    Smooth,
    /// Aggregate y values for given x.
    Summary,
    /// Remove duplicated (x, y) observations.
    Unique,
}

impl StatKind {
    /// Default geom when none is supplied (paper §3.1.3: every statistic
    /// has a default geom).
    pub fn default_geom(self) -> crate::geom::GeomKind {
        match self {
            StatKind::Identity => crate::geom::GeomKind::Point,
            StatKind::Bin => crate::geom::GeomKind::Histogram,
            StatKind::Bin2d => crate::geom::GeomKind::Raster,
            StatKind::Count => crate::geom::GeomKind::Bar,
            StatKind::Boxplot => crate::geom::GeomKind::Boxplot,
            StatKind::Contour => crate::geom::GeomKind::Path,
            StatKind::Density => crate::geom::GeomKind::Ribbon,
            StatKind::Jitter => crate::geom::GeomKind::Point,
            StatKind::QQ => crate::geom::GeomKind::Point,
            StatKind::Quantile => crate::geom::GeomKind::Line,
            StatKind::Smooth => crate::geom::GeomKind::Line,
            StatKind::Summary => crate::geom::GeomKind::Point,
            StatKind::Unique => crate::geom::GeomKind::Point,
        }
    }

    /// Variables this stat adds to the dataset (mapped with `..name..`).
    pub fn computed_variables(self) -> &'static [&'static str] {
        match self {
            StatKind::Identity => &[],
            StatKind::Count => &["count"],
            StatKind::Bin => &["count", "density", "xmin", "xmax", "ncount", "ndensity"],
            StatKind::Bin2d => &["count", "density", "xmin", "xmax", "ymin", "ymax"],
            StatKind::Boxplot => &["ymin", "lower", "middle", "upper", "ymax"],
            StatKind::Contour => &["level"],
            StatKind::Density => &["density"],
            StatKind::Jitter => &[],
            StatKind::QQ => &["sample"],
            StatKind::Quantile => &["quantile"],
            StatKind::Smooth => &["y", "se"],
            StatKind::Summary => &[],
            StatKind::Unique => &[],
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            StatKind::Bin => "bin",
            StatKind::Bin2d => "bin2d",
            StatKind::Count => "count",
            StatKind::Boxplot => "boxplot",
            StatKind::Contour => "contour",
            StatKind::Density => "density",
            StatKind::Identity => "identity",
            StatKind::Jitter => "jitter",
            StatKind::QQ => "qq",
            StatKind::Quantile => "quantile",
            StatKind::Smooth => "smooth",
            StatKind::Summary => "summary",
            StatKind::Unique => "unique",
        }
    }
}

/// Parameters of a stat instance.
#[derive(Debug, Clone, PartialEq)]
pub struct StatParams {
    /// Bin stat: fixed bin width (paper §6.1 histograms are parameterized
    /// by bin width, not bin count).
    pub bin_width: Option<f64>,
    /// Bin2d stat: fixed cell height (y bin width); `bin_width` covers x.
    pub bin_height: Option<f64>,
    /// Bin stat: explicit breaks.
    pub breaks: Option<Vec<f64>>,
    /// Bin stat: number of bins when neither width nor breaks given
    /// (default 30 per paper §6.1).
    pub bins: usize,
    /// Smooth: se band flag.
    pub se: bool,
    /// Smooth/summary: explicit x resolution for evaluation grids.
    pub n: usize,
    /// Smooth: bandwidth for loess-style smoothing (method="lm" ignores it).
    pub bandwidth: Option<f64>,
    /// Quantile: probability levels.
    pub quantiles: Vec<f64>,
    /// Summary: aggregation function name.
    pub summary_fun: SummaryFun,
    /// Jitter: amount of jitter as a fraction of the panel range.
    pub jitter_amount: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SummaryFun {
    #[default]
    Mean,
    Median,
    Sum,
    Min,
    Max,
    Count,
}

impl Default for StatParams {
    fn default() -> Self {
        StatParams {
            bin_width: None,
            bin_height: None,
            breaks: None,
            bins: 30,
            se: true,
            n: 100,
            bandwidth: None,
            quantiles: vec![0.25, 0.5, 0.75],
            summary_fun: SummaryFun::Mean,
            jitter_amount: 0.02,
        }
    }
}

/// Grouping keys preserved through aggregation stats: the discrete
/// aesthetics (fill/color/...) that must survive binning so stacked bars
/// and colored histograms work.
fn group_columns<'a>(data: &'a Data, mapping: &Mapping) -> Vec<(Aesthetic, &'a Column)> {
    let mut out = Vec::new();
    for aes in [
        Aesthetic::Fill,
        Aesthetic::Color,
        Aesthetic::Shape,
        Aesthetic::Linetype,
        Aesthetic::Group,
    ] {
        let Some(spec) = mapping.get(aes) else {
            continue;
        };
        if matches!(spec, AesSpec::Const(_)) {
            continue;
        }
        if let Some(col) = data.column(aes.name())
            && matches!(
                col.dtype(),
                crate::data::DType::Discrete | crate::data::DType::Ordered
            )
        {
            out.push((aes, col));
        }
    }
    out
}

/// Row weights (weight aesthetic) or all-ones.
fn weight_column(data: &Data) -> Option<&Column> {
    data.column("weight")
}

fn row_weight(data: &Data, i: usize) -> f64 {
    weight_column(data)
        .and_then(|c| c.as_f64(i))
        .filter(|w| *w >= 0.0 && w.is_finite())
        .unwrap_or(1.0)
}

/// Compute one stat over a (facet-subset) dataset. The paper (§3.1.2):
/// a stat takes a dataset as input and returns a dataset as output, adding
/// new variables that can be mapped with `..name..`.
pub fn compute(
    stat: StatKind,
    params: &StatParams,
    data: &Data,
    mapping: &Mapping,
) -> GogResult<Data> {
    match stat {
        StatKind::Identity => Ok(data.clone()),
        StatKind::Bin => compute_bin(params, data, mapping),
        StatKind::Bin2d => compute_bin2d(params, data, mapping),
        StatKind::Count => compute_count(data, mapping),
        StatKind::Unique => compute_unique(data, mapping),
        StatKind::Summary => compute_summary(params, data, mapping),
        StatKind::Smooth => compute_smooth(params, data),
        StatKind::Density => compute_density(params, data),
        StatKind::Boxplot => compute_boxplot(data, mapping),
        StatKind::QQ => compute_qq(data),
        StatKind::Quantile => compute_quantile(params, data),
        StatKind::Contour => compute_contour(params, data),
        // Position jitter is handled by the position adjustment; the stat
        // form is deferred.
        StatKind::Jitter => Ok(data.clone()),
    }
}

#[cfg(test)]
mod tests;
