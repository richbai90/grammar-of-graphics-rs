//! Build the layered plot specification into renderable data.

mod colors;
mod legends;
mod mapping;
mod prepare;
mod rectangles;

pub use colors::{color_from_value, parse_color};
use legends::build_legends;
use mapping::*;
use prepare::*;
use rectangles::*;

use std::collections::HashMap;
use std::sync::Arc;

use crate::coord::Coord;
use crate::data::{Column, DType, Data};
use crate::error::{GogError, GogResult};
use crate::facet::{Facet, Panel};
use crate::geom::Geom;
use crate::layer::Layer;
use crate::mapping::{AesSpec, Aesthetic, Mapping, Value};
use crate::position::PositionKind;
use crate::scale::{
    DomainKind, GuideBreak, LineType, MarkerShape, Palette, Rgba, Scale, Transform, guide_breaks,
};
use crate::stat::{self, StatKind, StatParams};
use crate::theme::ThemeSpec;

/// Plot annotations (title, axis labels).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlotLabels {
    pub title: Option<String>,
    pub x: Option<String>,
    pub y: Option<String>,
}

/// The declarative plot specification consumed by `build()`.
#[derive(Debug, Clone)]
pub struct PlotSpec {
    pub data: Arc<Data>,
    pub mapping: Mapping,
    pub layers: Vec<Layer>,
    /// User-supplied scales overriding the defaults (paper §4).
    pub scales: Vec<Scale>,
    pub coord: Coord,
    pub facet: Facet,
    pub labels: PlotLabels,
    /// Colorbar/legend placement and geometry.
    pub legend: LegendSpec,
    /// Image annotations drawn under the layers in every panel: a raster
    /// image stretched across a data-space rectangle.
    pub images: Vec<ImageSpec>,
    pub width: u32,
    pub height: u32,
    /// Text sizes and layout metrics (see [`ThemeSpec`]).
    pub theme: ThemeSpec,
}

impl Default for PlotSpec {
    fn default() -> Self {
        PlotSpec {
            data: Arc::new(Data::new()),
            mapping: Mapping::new(),
            layers: Vec::new(),
            scales: Vec::new(),
            coord: Coord::Cartesian,
            facet: Facet::None,
            labels: PlotLabels::default(),
            legend: LegendSpec::default(),
            images: Vec::new(),
            width: 800,
            height: 600,
            theme: ThemeSpec::default(),
        }
    }
}

/// One image annotation: encoded image bytes (PNG/JPEG/GIF/BMP,
/// auto-detected) spanning a rectangle in data coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageSpec {
    pub data: Arc<[u8]>,
    pub xmin: f64,
    pub xmax: f64,
    pub ymin: f64,
    pub ymax: f64,
}

/// An image annotation resolved to normalized panel units (the rectangle is
/// clamped into [0, 1] by the position scales, like every geom).
#[derive(Debug, Clone, PartialEq)]
pub struct BuiltImage {
    pub data: Arc<[u8]>,
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
}

/// One trained scale per aesthetic used by the plot.
#[derive(Debug, Clone, Default)]
pub struct ScaleSet {
    scales: Vec<Scale>,
}

impl ScaleSet {
    pub fn get(&self, aes: Aesthetic) -> Option<&Scale> {
        self.scales.iter().find(|s| s.aesthetic == aes)
    }

    pub fn scales(&self) -> &[Scale] {
        &self.scales
    }
}

/// A normalized-space rectangle (interval geometry): all values in [0, 1]
/// panel units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
}

/// Fully resolved per-panel data of one layer, ready for the renderer.
/// Position values are normalized panel units; aesthetic values are
/// concrete (colors, glyph keys, pixel sizes).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MappedData {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub color: Vec<crate::scale::Rgba>,
    pub fill: Vec<crate::scale::Rgba>,
    pub shape: Vec<MarkerShape>,
    pub size: Vec<f64>,
    pub alpha: Vec<f64>,
    pub linetype: Vec<LineType>,
    pub label: Vec<String>,
    /// Group id per point (paths are split by group).
    pub group: Vec<u32>,
    /// Interval geometry; when non-empty it is aligned with the points.
    pub rects: Vec<Rect>,
    /// Box bounds (lower..upper quartiles) for boxplot geoms, aligned with
    /// rects (whisker rect = ymin..ymax, box drawn between these).
    pub box_bounds: Vec<(f64, f64)>,
    /// Image sources (file paths) per point for the image geom.
    pub image: Vec<String>,
}

impl MappedData {
    pub fn len(&self) -> usize {
        self.x.len()
    }

    pub fn is_empty(&self) -> bool {
        self.x.is_empty()
    }
}

/// Legends for non-position scales (paper §3.2: axes for position scales,
/// legends for everything else; Fig. 7: keys respond to the geoms used).
#[derive(Debug, Clone, PartialEq)]
pub enum Legend {
    Discrete {
        aesthetic: Aesthetic,
        title: String,
        /// Geom that determines the key glyph drawing.
        geom: crate::geom::GeomKind,
        entries: Vec<LegendEntry>,
    },
    Continuous {
        aesthetic: Aesthetic,
        title: String,
        /// Geom that determines the key glyph drawing.
        geom: crate::geom::GeomKind,
        low: crate::scale::Rgba,
        high: crate::scale::Rgba,
        /// Multi-stop ramp for named color schemes; empty = linear
        /// low..high interpolation.
        stops: Vec<(f64, crate::scale::Rgba)>,
        /// Data-space domain endpoints (the numbers behind the labels),
        /// kept for tolerance-aware legend comparison when figures
        /// gather scales.
        min_val: f64,
        max_val: f64,
        min_label: String,
        max_label: String,
    },
}

impl Legend {
    /// The aesthetic this legend documents.
    pub fn aesthetic(&self) -> Aesthetic {
        match self {
            Legend::Discrete { aesthetic, .. } | Legend::Continuous { aesthetic, .. } => *aesthetic,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LegendEntry {
    pub label: String,
    pub color: crate::scale::Rgba,
    pub fill: crate::scale::Rgba,
    pub shape: MarkerShape,
    pub size: f64,
    pub linetype: LineType,
}

/// Placement scheme of the legend column (colorbar): right of the panels
/// (default), left of the panels, or hidden entirely (ggplot2's
/// `theme(legend.position = "none")`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LegendScheme {
    #[default]
    Right,
    Left,
    Hidden,
}

/// Plot-level colorbar/legend configuration: placement scheme, colorbar
/// height and width. Both dimensions take a dual-unit value: ≤ 1.0 is a
/// fraction of the total figure dimension (height → figure height, width
/// → figure width); > 1.0 is absolute pixels (truncated).
#[derive(Debug, Clone, PartialEq)]
pub struct LegendSpec {
    pub scheme: LegendScheme,
    /// Colorbar height: fraction of figure height when ≤ 1.0, else px.
    pub height: f64,
    /// Colorbar width: fraction of figure width when ≤ 1.0, else px.
    pub width: f64,
}

impl Default for LegendSpec {
    fn default() -> Self {
        LegendSpec {
            scheme: LegendScheme::Right,
            height: 1.0,
            width: 18.0,
        }
    }
}

/// One built layer: its geometry kind plus per-panel mapped data.
#[derive(Debug, Clone)]
pub struct BuiltLayer {
    pub geom: Geom,
    pub position: PositionKind,
    /// Index-aligned with `BuiltPlot.panels`; None = layer has no data here.
    pub panels: Vec<Option<MappedData>>,
}

/// A facet panel's placement.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelKey {
    pub labels: Vec<String>,
    pub row: usize,
    pub col: usize,
}

/// The compiled plot: everything the renderer needs, no data-space values.
#[derive(Debug, Clone)]
pub struct BuiltPlot {
    pub panels: Vec<PanelKey>,
    /// (columns, rows) of the panel grid.
    pub layout: (usize, usize),
    pub layers: Vec<BuiltLayer>,
    pub scales: ScaleSet,
    pub legends: Vec<Legend>,
    pub coord: Coord,
    pub facet: Facet,
    pub labels: PlotLabels,
    /// Colorbar/legend placement and geometry (resolved from the spec).
    pub legend: LegendSpec,
    /// Image annotations in normalized panel units, drawn under the layers.
    pub images: Vec<BuiltImage>,
    pub width: u32,
    pub height: u32,
    /// Resolved theme (copied from the spec).
    pub theme: ThemeSpec,
    /// Multiplier for every hardcoded stroke width (grid lines, axis
    /// ticks, legend keys, boxplot/errorbar strokes); 1.0 at the 96 dpi
    /// reference, dpi/96 for print-density rendering.
    pub stroke_scale: f64,
}

/// Per-layer working state.
struct LayerWork {
    idx: usize,
    layer: Layer,
    mapping: Mapping,
    /// Materialized data: aesthetic-named columns (x, y, color, ...) with
    /// scale transforms applied (stage 1 of the pipeline, paper §2.2).
    data: Data,
}

/// Compile a plot spec into a `BuiltPlot` following the paper's pipeline:
/// per layer: materialize mapped columns → scale transform → facet split →
/// stat (per subset) → global scale training → scale mapping → position
/// adjustment; coord transform happens at render time (paper §6.3).
pub fn build(spec: &PlotSpec) -> GogResult<BuiltPlot> {
    if spec.layers.is_empty() && spec.images.is_empty() {
        return Err(GogError::Spec(
            "plot has no layers; add e.g. geom_point()".into(),
        ));
    }
    spec.theme.validate()?;

    // ---- Effective mappings and layer data --------------------------------
    let mut works: Vec<LayerWork> = Vec::with_capacity(spec.layers.len());
    for (idx, layer) in spec.layers.iter().enumerate() {
        let source: &Data = layer.data.as_ref().map(Arc::as_ref).unwrap_or(&spec.data);
        let mut mapping = Mapping::merge(&spec.mapping, &layer.mapping);
        // 1-D array data (columns "index" + "value", e.g. ggplot(ndarray)):
        // infer the position aesthetics the way matplotlib plots a bare
        // vector — x is the row index and y the value. Stats that consume a
        // single variable (bins over the samples, bar counts, densities, the
        // qq sample) treat "value" as their variable instead; their stat-y
        // defaults below still apply.
        let has_index_value = source.column("index").is_some() && source.column("value").is_some();
        if has_index_value {
            let stat = layer.effective_stat();
            let stat_consumes_values = matches!(
                stat,
                StatKind::Bin | StatKind::Count | StatKind::Density | StatKind::QQ
            );
            if mapping.get(Aesthetic::X).is_none() {
                let x_name = if stat_consumes_values {
                    "value"
                } else {
                    "index"
                };
                mapping.set(Aesthetic::X, AesSpec::Var(x_name.into()));
            }
            if mapping.get(Aesthetic::Y).is_none() && !stat_consumes_values {
                mapping.set(Aesthetic::Y, AesSpec::Var("value".into()));
            }
        }
        // Bars and histograms default the bar height to the bin/level
        // count when y is not mapped (paper §6.1); qq plots map the sample.
        if mapping.get(Aesthetic::Y).is_none() {
            match layer.effective_stat() {
                StatKind::Bin | StatKind::Count => {
                    mapping.set(Aesthetic::Y, AesSpec::AfterStat("count".into()));
                }
                StatKind::QQ => {
                    mapping.set(Aesthetic::Y, AesSpec::AfterStat("sample".into()));
                }
                _ => {}
            }
        }
        validate_mapping(
            source,
            &mapping,
            layer.geom.kind.name(),
            layer.effective_stat(),
        )?;
        // The image geom needs an image source (column or constant path).
        if layer.geom.kind == crate::geom::GeomKind::Image
            && mapping.get(Aesthetic::Image).is_none()
        {
            return Err(GogError::Spec(
                "geom image requires the image aesthetic (a column of file paths, or a constant)"
                    .into(),
            ));
        }
        works.push(LayerWork {
            idx,
            layer: layer.clone(),
            mapping,
            data: Data::new(),
        });
    }

    // ---- Scale table ------------------------------------------------------
    let mut scale_set = build_scale_table(spec, &works)?;

    // ---- Stage 1: materialize + transform (pre-stat) ----------------------
    for work in &mut works {
        work.data = materialize(&work.layer, &work.mapping, &scale_set, &spec.data)?;
    }

    // ---- Stage 2: facet split + stat per subset ---------------------------
    let panels_src: Vec<Panel> = spec.facet.split(&spec.data)?;
    // Each layer facets its own effective data (Minard-style overrides).
    let mut layer_panels: Vec<Vec<Panel>> = Vec::with_capacity(works.len());
    for work in &works {
        match &work.layer.data {
            Some(d) if !Arc::ptr_eq(d, &spec.data) => {
                // Facet the override by the same facet variables, independently.
                layer_panels.push(spec.facet.split(d)?);
            }
            _ => layer_panels.push(panels_src.clone()),
        }
    }

    // ---- Stage 3: stat compute (per layer, per panel) ---------------------
    let mut stat_outs: Vec<Vec<Data>> = Vec::with_capacity(works.len());
    for work in &works {
        let stat = work.layer.effective_stat();
        // Global stat-parameter resolution: bin widths come from the FULL
        // layer data range so facetted histograms share bin edges (§6.1).
        let params = resolve_stat_params(work, stat, &scale_set);
        let mut outs = Vec::with_capacity(layer_panels[work.idx].len());
        for panel in &layer_panels[work.idx] {
            let subset = subset_for_panel(&work.data, panel)?;
            let out = stat::compute(stat, &params, &subset, &work.mapping)?;
            outs.push(out);
        }
        stat_outs.push(outs);
    }

    // ---- Stage 4: global scale training (across layers AND panels) --------
    train_scales(spec, &mut scale_set, &works, &stat_outs, &layer_panels)?;

    // ---- Panel layout -----------------------------------------------------
    // Polar coordinates drop the position-scale expansion: the pie radius
    // spans [0, 1] fully and slices start at the pole (paper §6.2).
    if matches!(spec.coord, Coord::Polar { .. }) {
        for s in &mut scale_set.scales {
            if s.aesthetic.is_position() {
                s.expand = (0.0, 0.0);
            }
        }
    }

    // Image annotations resolve their data-space rectangle through the
    // trained position scales (paper §3.2: the inverse map used for guides
    // works the same for annotations).
    let images = spec
        .images
        .iter()
        .map(|img| {
            let xs = scale_set
                .get(Aesthetic::X)
                .ok_or_else(|| GogError::Scale("no x scale for image annotation".into()))?;
            let ys = scale_set
                .get(Aesthetic::Y)
                .ok_or_else(|| GogError::Scale("no y scale for image annotation".into()))?;
            Ok(BuiltImage {
                data: img.data.clone(),
                x0: xs.map_continuous(xs.transform_value(img.xmin)),
                x1: xs.map_continuous(xs.transform_value(img.xmax)),
                y0: ys.map_continuous(ys.transform_value(img.ymin)),
                y1: ys.map_continuous(ys.transform_value(img.ymax)),
            })
        })
        .collect::<GogResult<Vec<_>>>()?;

    let n_panels = panels_src.len().max(1);
    let (ncols, nrows) = spec.facet.suggested_layout(&spec.data, n_panels);
    let mut panels: Vec<PanelKey> = Vec::with_capacity(n_panels);
    for (i, p) in panels_src.iter().enumerate() {
        panels.push(PanelKey {
            labels: p.labels.clone(),
            row: i / ncols,
            col: i % ncols,
        });
    }

    // ---- Stage 5: scale mapping + position --------------------------------
    let mut built_layers: Vec<BuiltLayer> = Vec::with_capacity(works.len());
    for work in &works {
        let _stat_kind = work.layer.effective_stat();
        let mut mapped_panels: Vec<Option<MappedData>> =
            Vec::with_capacity(stat_outs[work.idx].len());
        for (pi, out) in stat_outs[work.idx].iter().enumerate() {
            let panel = &layer_panels[work.idx][pi];
            if out.nrows() == 0 {
                mapped_panels.push(None);
                continue;
            }
            let mut md = map_data(work, out, panel, &scale_set, spec)?;
            apply_position(&work.layer, &mut md)?;
            mapped_panels.push(Some(md));
        }
        built_layers.push(BuiltLayer {
            geom: work.layer.geom,
            position: work.layer.position,
            panels: mapped_panels,
        });
    }

    // ---- Guides -----------------------------------------------------------
    let legends = build_legends(&scale_set, &works, &built_layers)?;

    Ok(BuiltPlot {
        panels,
        layout: (ncols, nrows),
        layers: built_layers,
        scales: scale_set,
        legends,
        coord: spec.coord,
        facet: spec.facet.clone(),
        labels: effective_labels(spec, &works),
        legend: spec.legend.clone(),
        images,
        width: spec.width,
        height: spec.height,
        theme: spec.theme.clone(),
        stroke_scale: 1.0,
    })
}

/// Axis guide breaks for a built plot (used by the renderer).
pub fn axis_breaks(plot: &BuiltPlot, aes: Aesthetic) -> Vec<GuideBreak> {
    plot.scales.get(aes).map(guide_breaks).unwrap_or_default()
}

#[cfg(test)]
mod tests;
