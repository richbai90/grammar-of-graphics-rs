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

/// Axis titles: explicit label > scale title > mapped variable name.
fn effective_labels(spec: &PlotSpec, works: &[LayerWork]) -> PlotLabels {
    let mut labels = spec.labels.clone();
    if labels.x.is_none() {
        labels.x = spec
            .scales
            .iter()
            .find(|s| s.aesthetic == Aesthetic::X)
            .and_then(|s| s.title.clone())
            .or_else(|| var_name_for(works, Aesthetic::X));
    }
    if labels.y.is_none() {
        labels.y = spec
            .scales
            .iter()
            .find(|s| s.aesthetic == Aesthetic::Y)
            .and_then(|s| s.title.clone())
            .or_else(|| var_name_for(works, Aesthetic::Y));
    }
    labels
}

fn var_name_for(works: &[LayerWork], aes: Aesthetic) -> Option<String> {
    for w in works {
        match w.mapping.get(aes) {
            Some(AesSpec::Var(name)) => return Some(name.clone()),
            Some(AesSpec::AfterStat(name)) => return Some(name.clone()),
            _ => {}
        }
    }
    None
}

/// Check that every plain variable reference exists in the source data
/// (after-stat references are resolved against stat output later).
fn validate_mapping(
    source: &Data,
    mapping: &Mapping,
    geom_name: &str,
    stat: StatKind,
) -> GogResult<()> {
    for (aes, spec) in mapping.iter() {
        match spec {
            AesSpec::Var(name) => {
                if source.column(name).is_none() {
                    return Err(GogError::UnknownVariable(format!(
                        "aesthetic {aes} references unknown variable {name:?}"
                    )));
                }
            }
            AesSpec::AfterStat(name) => {
                // "percent" is a reserved pseudo-variable resolved at
                // mapping time from the fill/color value, never by the stat.
                if name != "percent" && !stat.computed_variables().contains(&name.as_str()) {
                    return Err(GogError::Spec(format!(
                        "stat {} does not compute variable {name:?} (mapped to {aes})",
                        stat.name()
                    )));
                }
            }
            AesSpec::Const(_) => {}
        }
    }
    // Position aesthetics are mandatory.
    if mapping.get(Aesthetic::X).is_none() {
        return Err(GogError::Spec(format!(
            "missing x aesthetic for the {geom_name} layer"
        )));
    }
    Ok(())
}

/// Decide the domain kind of an aesthetic from its backing column.
fn domain_kind_of(
    spec: &PlotSpec,
    works: &[LayerWork],
    aes: Aesthetic,
) -> GogResult<Option<DType>> {
    for w in works {
        match w.mapping.get(aes) {
            Some(AesSpec::Var(name)) => {
                let source: &Data = w.layer.data.as_ref().map(Arc::as_ref).unwrap_or(&spec.data);
                return Ok(Some(
                    source
                        .column(name)
                        .map(Column::dtype)
                        .ok_or_else(|| GogError::UnknownVariable(name.clone()))?,
                ));
            }
            Some(AesSpec::AfterStat(_)) => return Ok(Some(DType::Continuous)),
            // A constant string position is a discrete level (aes(x="")).
            Some(AesSpec::Const(Value::Str(_))) if aes.is_position() => {
                return Ok(Some(DType::Discrete));
            }
            Some(AesSpec::Const(_)) => {}
            None => {}
        }
    }
    Ok(None)
}

/// Build the scale table: user scales first, then defaults by aesthetic +
/// variable type (paper §4).
fn build_scale_table(spec: &PlotSpec, works: &[LayerWork]) -> GogResult<ScaleSet> {
    // Aesthetics that need scales: every mapped aesthetic except constants —
    // except constant STRINGS on position aesthetics (aes(x="") for pie
    // charts), which need a discrete scale with the constant as its level.
    // The image aesthetic is a pass-through (no scale, never trained).
    let mut needed: Vec<Aesthetic> = Vec::new();
    for w in works {
        for (aes, spec) in w.mapping.iter() {
            if aes == Aesthetic::Image {
                continue;
            }
            let needs_scale = !matches!(spec, AesSpec::Const(_))
                || (matches!(spec, AesSpec::Const(Value::Str(_))) && aes.is_position());
            if needs_scale && !needed.contains(&aes) {
                needed.push(aes);
            }
        }
    }
    let mut scales: Vec<Scale> = Vec::new();
    for aes in needed {
        if let Some(user) = spec.scales.iter().find(|s| s.aesthetic == aes) {
            scales.push(user.clone());
            continue;
        }
        let dtype = domain_kind_of(spec, works, aes)?;
        match dtype {
            None => continue,
            Some(dt) => scales.push(Scale::default_for(aes, dt)?),
        }
    }
    // x/y are mandatory scales.
    for aes in [Aesthetic::X, Aesthetic::Y] {
        if !scales.iter().any(|s| s.aesthetic == aes) {
            let dtype = domain_kind_of(spec, works, aes)?.unwrap_or(DType::Continuous);
            scales.push(Scale::default_for(aes, dtype)?);
        }
    }
    Ok(ScaleSet { scales })
}

/// Materialize the layer's mapped columns under aesthetic names, applying
/// scale transforms (stage 1: "scale transformation occurs before
/// statistical transformation", paper §2.2).
fn materialize(
    layer: &Layer,
    mapping: &Mapping,
    scales: &ScaleSet,
    plot_data: &Arc<Data>,
) -> GogResult<Data> {
    let source: &Data = layer.data.as_ref().map(Arc::as_ref).unwrap_or(plot_data);
    let mut out = Data::new();
    for (aes, spec) in mapping.iter() {
        match spec {
            AesSpec::Var(name) => {
                let col = source
                    .column(name)
                    .ok_or_else(|| GogError::UnknownVariable(name.clone()))?;
                let mut col = col.clone();
                // Apply the scale's domain transform to mapped values so
                // statistics operate on transformed data.
                if let Some(scale) = scales.get(aes)
                    && scale.kind == DomainKind::Continuous
                    && !scale.transform.is_identity()
                {
                    col = transform_column(&col, &scale.transform)?;
                }
                out.insert(aes.name(), col);
            }
            AesSpec::Const(v) => {
                // Constants do not need stat treatment, but a constant
                // position (e.g. x="" for a pie chart) needs a padded
                // column so per-row processing stays aligned — and a
                // constant image path pads the image source column.
                match (aes, v) {
                    (Aesthetic::X, Value::Str(s)) => {
                        out.insert("x", Column::str(vec![s.clone(); source.nrows()]));
                    }
                    (Aesthetic::Image, Value::Str(s)) => {
                        out.insert("image", Column::str(vec![s.clone(); source.nrows()]));
                    }
                    _ => {}
                }
            }
            AesSpec::AfterStat(_) => {}
        }
    }
    Ok(out)
}

fn transform_column(col: &Column, t: &Transform) -> GogResult<Column> {
    match col {
        Column::Float(v, m) => {
            let out: Vec<f64> = v.iter().map(|&x| t.apply(x)).collect();
            Ok(Column::Float(out, m.clone()))
        }
        Column::Int(v, m) => {
            let out: Vec<f64> = v.iter().map(|&x| t.apply(x as f64)).collect();
            Ok(Column::Float(out, m.clone()))
        }
        _ => Err(GogError::Scale(
            "cannot apply a numeric transform to a discrete column".into(),
        )),
    }
}

/// Resolve stat parameters that need global context: bin width from the
/// FULL layer data range so facetted histograms share edges (paper §6.1),
/// and user breaks transformed into the stat's (scale-transformed) space.
fn resolve_stat_params(work: &LayerWork, stat: StatKind, scales: &ScaleSet) -> StatParams {
    let mut params = work.layer.stat_params.clone();
    if stat == StatKind::Bin && params.bin_width.is_none() && params.breaks.is_none() {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        if let Some(x_col) = work.data.column("x") {
            for i in 0..x_col.len() {
                if let Some(v) = x_col.as_f64(i) {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
        }
        params.bin_width = if lo.is_finite() && hi > lo {
            Some((hi - lo) / params.bins.max(1) as f64)
        } else {
            Some(1.0)
        };
    }
    if let Some(bs) = &params.breaks
        && let Some(scale) = scales.get(Aesthetic::X)
    {
        params.breaks = Some(bs.iter().map(|&b| scale.transform.apply(b)).collect());
    }
    params
}

/// Panel subset: gather rows; when the panel covers everything, reuse.
fn subset_for_panel(materialized: &Data, panel: &Panel) -> GogResult<Data> {
    if panel.rows.len() == materialized.nrows() {
        Ok(materialized.clone())
    } else {
        materialized.gather(&panel.rows)
    }
}

/// Stage 4: train every scale on every layer's every panel (paper §2.2:
/// each scale is trained on every faceted dataset).
fn train_scales(
    spec: &PlotSpec,
    scales: &mut ScaleSet,
    works: &[LayerWork],
    stat_outs: &[Vec<Data>],
    layer_panels: &[Vec<Panel>],
) -> GogResult<()> {
    // Working copy of indices for ordered adoption.
    let mut ordered_levels: HashMap<Aesthetic, Vec<String>> = HashMap::new();
    for w in works {
        for (aes, aes_spec) in w.mapping.iter() {
            if let AesSpec::Var(name) = aes_spec {
                let source: &Data = w.layer.data.as_ref().map(Arc::as_ref).unwrap_or(&spec.data);
                if let Some(col) = source.column(name)
                    && let Column::Ordered(_, _, levels) = col
                {
                    ordered_levels.insert(aes, levels.clone());
                }
            }
        }
    }
    for scale in &mut scales.scales {
        if let Some(levels) = ordered_levels.get(&scale.aesthetic) {
            scale.train_ordered(levels);
        }
    }
    for (wi, work) in works.iter().enumerate() {
        for (pi, out) in stat_outs[wi].iter().enumerate() {
            let _ = &layer_panels[wi][pi];
            for scale in &mut scales.scales {
                let aes = scale.aesthetic;
                let aes_spec = work.mapping.get(aes);
                let Some(aes_spec) = aes_spec else { continue };
                // Constant string positions (aes(x="")) train their single
                // level from the materialized aesthetic column.
                let const_pos_str =
                    matches!(aes_spec, AesSpec::Const(Value::Str(_))) && aes.is_position();
                if matches!(aes_spec, AesSpec::Const(_)) && !const_pos_str {
                    continue;
                }
                let column = if const_pos_str {
                    out.column(aes.name())
                } else {
                    resolve_column(out, &work.mapping, aes)
                };
                let Some(column) = column else { continue };
                match scale.kind {
                    DomainKind::Continuous => {
                        // Materialized columns are already scale-transformed
                        // (paper §2.2: transformation precedes statistics);
                        // train directly on them.
                        for i in 0..column.len() {
                            if let Some(v) = column.as_f64(i) {
                                scale.train_continuous(v);
                            }
                        }
                    }
                    DomainKind::Discrete | DomainKind::Ordered => {
                        if scale.untrained()
                            && let Column::Ordered(_, _, levels) = column
                        {
                            scale.train_ordered(levels);
                        }
                        for i in 0..column.len() {
                            if let Some(s) = column.as_str(i) {
                                scale.train_level(s);
                            }
                        }
                    }
                }
            }
        }
    }
    // Interval (bar) geoms force the y scale to include the baseline 0;
    // stacked bars train on per-slot stack totals instead of individual
    // bar heights so the axis covers the full stack.
    for w in works {
        if !w.layer.geom.kind.is_interval() {
            continue;
        }
        let Some(y_spec) = w.mapping.get(Aesthetic::Y) else {
            continue;
        };
        if matches!(y_spec, AesSpec::Const(_)) {
            continue;
        }
        let stacking = w.layer.position == PositionKind::Stack;
        let Some(scale) = scales
            .scales
            .iter_mut()
            .find(|s| s.aesthetic == Aesthetic::Y)
        else {
            continue;
        };
        if scale.kind != DomainKind::Continuous {
            continue;
        }
        let zero = scale.transform.apply(0.0);
        if zero.is_finite() {
            scale.train_continuous(zero);
        }
        if stacking {
            // Train on per-slot stack totals (sum of y across groups) so
            // the axis covers the full stack height.
            for out in &stat_outs[w.idx] {
                // Constant string positions resolve via the materialized
                // aesthetic column (resolve_column skips Const specs).
                let x_col = match w.mapping.get(Aesthetic::X) {
                    Some(AesSpec::Const(Value::Str(_))) => out.column("x"),
                    _ => resolve_column(out, &w.mapping, Aesthetic::X),
                };
                let Some(x_col) = x_col else { continue };
                let Some(y_col) = resolve_column(out, &w.mapping, Aesthetic::Y) else {
                    continue;
                };
                let group_cols: Vec<&Column> = [Aesthetic::Fill, Aesthetic::Color]
                    .iter()
                    .filter_map(|&a| out.column(a.name()))
                    .collect();
                let mut slot_totals: std::collections::HashMap<(String, Vec<String>), f64> =
                    std::collections::HashMap::new();
                for i in 0..out.nrows() {
                    let Some(yv) = y_col.as_f64(i) else { continue };
                    // Slot identity: numeric or discrete x value.
                    let x_key = x_col
                        .as_f64(i)
                        .map(|v| format!("{v}"))
                        .or_else(|| x_col.as_str(i).map(|s| format!("s:{s}")));
                    let Some(x_key) = x_key else { continue };
                    let key: Vec<String> = group_cols
                        .iter()
                        .map(|c| c.as_str(i).unwrap_or("").to_string())
                        .collect();
                    *slot_totals.entry((x_key, key)).or_insert(0.0) += yv;
                }
                let per_slot: std::collections::HashMap<String, f64> =
                    slot_totals.into_iter().fold(
                        std::collections::HashMap::new(),
                        |mut acc, ((x, _groups), v)| {
                            *acc.entry(x).or_insert(0.0) += v;
                            acc
                        },
                    );
                for v in per_slot.values() {
                    let tv = scale.transform_value(*v);
                    if tv.is_finite() {
                        scale.train_continuous(tv);
                    }
                }
            }
        }
    }
    Ok(())
}

/// Resolve the column backing an aesthetic in a stat-output dataset:
/// after-stat variables first, then the aesthetic-named column.
fn resolve_column<'a>(out: &'a Data, mapping: &Mapping, aes: Aesthetic) -> Option<&'a Column> {
    match mapping.get(aes) {
        Some(AesSpec::AfterStat(name)) => out.column(name),
        Some(AesSpec::Var(name)) => out.column(name).or_else(|| out.column(aes.name())),
        Some(AesSpec::Const(_)) => None,
        None => None,
    }
}

/// True when the label aesthetic resolves the reserved `percent`
/// after-stat pseudo-variable (`after_stat("percent")` / `..percent..`).
fn label_is_percent(mapping: &Mapping) -> bool {
    matches!(
        mapping.get(Aesthetic::Label),
        Some(AesSpec::AfterStat(name)) if name == "percent"
    )
}

/// Formatted-number cell label: shortest round-trip decimal (the axis
/// label convention). Missing/non-finite values render nothing.
fn numeric_label(v: f64) -> String {
    if v.is_finite() {
        crate::scale::format_number(v)
    } else {
        String::new()
    }
}

/// `after_stat("percent")` formatting: the value scaled by 100 and
/// rounded to one decimal place — compact enough to read inside a matrix
/// cell, and free of float noise (0.075 → "7.5%", not
/// "7.500000000000001%"). A whole number drops the trailing ".0"
/// ("85%", never "-0%"). Non-finite values render nothing.
fn percent_label(v: f64) -> String {
    let scaled = (v * 1000.0).round() / 10.0;
    if !scaled.is_finite() {
        return String::new();
    }
    let scaled = if scaled == 0.0 { 0.0 } else { scaled }; // strip "-0"
    let text = if (scaled * 10.0).round() % 10.0 == 0.0 {
        crate::scale::format_number(scaled)
    } else {
        format!("{scaled:.1}")
    };
    format!("{text}%")
}

/// True if row `i` has a usable value for `aes` (missing values drop the
/// row, matching the default behavior of the reference implementation).
/// Precomputed tables for the hot mapping path: dense row codes per
/// discrete aesthetic plus per-level output tables (so palette math runs
/// once per level, never per row).
struct MapCtx {
    /// Dense codes indexing the scale's level table (u32::MAX = unseen).
    codes: HashMap<Aesthetic, Vec<u32>>,
    /// Slot centers (discrete positions) per level code.
    x_centers: Vec<f64>,
    y_centers: Vec<f64>,
    /// Per-level output tables.
    color_table: Vec<Rgba>,
    fill_table: Vec<Rgba>,
    shape_table: Vec<MarkerShape>,
    size_table: Vec<f64>,
    linetype_table: Vec<LineType>,
    /// Gradient LUTs for continuous color scales.
    color_lut: Vec<Rgba>,
    fill_lut: Vec<Rgba>,
}

/// Compute row codes for every discrete mapped aesthetic.
fn raw_codes(out: &Data, mapping: &Mapping, scales: &ScaleSet) -> HashMap<Aesthetic, Vec<u32>> {
    let mut codes = HashMap::new();
    for scale in scales.scales() {
        let aes = scale.aesthetic;
        if scale.kind == DomainKind::Continuous {
            continue;
        }
        let Some(spec) = mapping.get(aes) else {
            continue;
        };
        if matches!(spec, AesSpec::Const(_)) {
            continue;
        }
        let Some(col) = resolve_column(out, mapping, aes) else {
            continue;
        };
        codes.insert(aes, scale.level_codes(col, col.len()));
    }
    codes
}

/// Row filter: continuous values present, discrete codes seen.
struct FilterCol<'a> {
    col: &'a Column,
    continuous: bool,
}

fn build_filter<'a>(
    out: &'a Data,
    mapping: &Mapping,
    codes: &HashMap<Aesthetic, Vec<u32>>,
) -> Vec<FilterCol<'a>> {
    let mut filters = Vec::new();
    for (aes, spec) in mapping.iter() {
        if matches!(spec, AesSpec::Const(_)) {
            continue;
        }
        let Some(col) = resolve_column(out, mapping, aes) else {
            continue;
        };
        let continuous = col.dtype() == DType::Continuous;
        if !continuous && !codes.contains_key(&aes) {
            continue; // scale unseen (shouldn't happen) — do not filter
        }
        filters.push(FilterCol { col, continuous });
    }
    filters
}

/// Gather `raw_codes` by the kept row indices (or clone when all kept).
fn gather_codes(
    raw: HashMap<Aesthetic, Vec<u32>>,
    keep: &[u32],
    all: bool,
) -> HashMap<Aesthetic, Vec<u32>> {
    raw.into_iter()
        .map(|(aes, codes)| {
            let codes = if all {
                codes
            } else {
                keep.iter().map(|&i| codes[i as usize]).collect()
            };
            (aes, codes)
        })
        .collect()
}

/// Slot center positions per level code for a discrete position scale.
fn slot_centers(scale: &Scale) -> Vec<f64> {
    let levels = scale.level_table();
    let (e_lo, _) = scale.expansion();
    let slots = scale.discrete_slots();
    (0..levels.len())
        .map(|i| (e_lo * levels.len() as f64 + i as f64 + 0.5) / slots)
        .collect()
}

fn lut_index(lut: &[Rgba], t: f64) -> Rgba {
    let k = ((t.clamp(0.0, 1.0)) * (lut.len() - 1) as f64).round() as usize;
    lut[k]
}

/// Stage 5: map a stat-output dataset into normalized aesthetic values.
fn map_data(
    work: &LayerWork,
    out: &Data,
    _panel: &Panel,
    scales: &ScaleSet,
    spec: &PlotSpec,
) -> GogResult<MappedData> {
    // Dense codes for discrete scales first (they also drive the filter).
    let raw = raw_codes(out, &work.mapping, scales);

    // Drop rows missing any mapped value or carrying an unseen level.
    let filters = build_filter(out, &work.mapping, &raw);
    let mut keep: Vec<u32> = Vec::with_capacity(out.nrows());
    'rows: for i in 0..out.nrows() {
        for f in &filters {
            if f.continuous && f.col.as_f64(i).is_none() {
                continue 'rows;
            }
        }
        for (aes, codes) in &raw {
            if codes[i] == u32::MAX {
                let _ = aes;
                continue 'rows;
            }
        }
        keep.push(i as u32);
    }
    let all_kept = keep.len() == out.nrows();
    let out_owned;
    let out: &Data = if all_kept {
        out
    } else {
        out_owned = out.gather(&keep)?;
        &out_owned
    };
    let codes = gather_codes(raw, &keep, all_kept);
    let n = out.nrows();

    // Tables computed once per level / per LUT step.
    let ctx = build_map_ctx(&work.mapping, scales, &codes)?;

    let mut md = MappedData {
        x: Vec::with_capacity(n),
        y: Vec::with_capacity(n),
        color: Vec::new(),
        fill: Vec::new(),
        shape: Vec::new(),
        size: Vec::new(),
        alpha: Vec::new(),
        linetype: Vec::new(),
        label: Vec::new(),
        image: Vec::new(),
        group: Vec::new(),
        rects: Vec::new(),
        box_bounds: Vec::new(),
    };

    // Positions.
    map_position(out, &work.mapping, scales, &ctx, Aesthetic::X, &mut md.x)?;
    map_position(out, &work.mapping, scales, &ctx, Aesthetic::Y, &mut md.y)?;

    // Colors.
    map_color(
        out,
        &work.mapping,
        scales,
        &ctx,
        Aesthetic::Color,
        &mut md.color,
    )?;
    map_color(
        out,
        &work.mapping,
        scales,
        &ctx,
        Aesthetic::Fill,
        &mut md.fill,
    )?;

    // Shape / linetype / size / alpha.
    map_shape(out, &work.mapping, scales, &ctx, &mut md.shape)?;
    map_linetype(out, &work.mapping, scales, &ctx, &mut md.linetype)?;
    map_size(out, &work.mapping, scales, &ctx, &mut md.size)?;
    map_alpha(out, &work.mapping, scales, &mut md.alpha)?;

    // Labels.
    if let Some(AesSpec::Const(Value::Str(s))) = work.mapping.get(Aesthetic::Label) {
        md.label = vec![s.clone(); n];
    } else if label_is_percent(&work.mapping) {
        // after_stat("percent") / ..percent..: the fill (or color) value
        // rendered as a percentage — confidence-matrix and interval cell
        // labels (0.075 → "7.5%").
        let source = resolve_column(out, &work.mapping, Aesthetic::Fill)
            .or_else(|| resolve_column(out, &work.mapping, Aesthetic::Color));
        md.label = (0..n)
            .map(|i| {
                source
                    .and_then(|c| c.as_f64(i))
                    .map(percent_label)
                    .unwrap_or_default()
            })
            .collect();
    } else if let Some(col) = resolve_column(out, &work.mapping, Aesthetic::Label) {
        // Matrix cells annotate their numeric values as formatted numbers
        // (correlation/confidence displays); other geoms keep string labels.
        if work.layer.geom.kind == crate::geom::GeomKind::Matrix && col.dtype() == DType::Continuous
        {
            md.label = (0..n)
                .map(|i| col.as_f64(i).map(numeric_label).unwrap_or_default())
                .collect();
        } else {
            md.label = (0..n)
                .map(|i| col.as_str(i).unwrap_or("").to_string())
                .collect();
        }
    }

    // Image sources (file paths) for the image geom: identity pass-through;
    // missing paths render nothing (the renderer skips empty strings).
    if work.layer.geom.kind == crate::geom::GeomKind::Image {
        md.image = match work.mapping.get(Aesthetic::Image) {
            Some(AesSpec::Const(Value::Str(s))) => vec![s.clone(); n],
            _ => match resolve_column(out, &work.mapping, Aesthetic::Image) {
                Some(col) => (0..n)
                    .map(|i| col.as_str(i).unwrap_or_default().to_string())
                    .collect(),
                None => Vec::new(),
            },
        };
    }

    // Groups: stat-provided grouping (contour), explicit group aesthetic,
    // else discrete color/fill/shape.
    md.group = assign_groups(
        &codes,
        &work.mapping,
        n,
        out.column("group").filter(|_| {
            matches!(
                work.layer.effective_stat(),
                StatKind::Contour | StatKind::Quantile
            )
        }),
    );

    // Interval geometry for interval geoms; a smooth layer with an se
    // band renders the band under the line (paper Fig. 13). Tile/raster
    // geoms get centered cell rectangles instead.
    let wants_band = work.layer.geom.kind == crate::geom::GeomKind::Line
        && work.layer.effective_stat() == StatKind::Smooth
        && work.layer.stat_params.se
        && out.column("ymin").is_some();
    if work.layer.geom.kind.is_tile() {
        build_cell_rects(work, out, scales, &mut md)?;
    } else if work.layer.geom.kind.is_interval() || wants_band {
        build_rects(work, out, scales, &mut md)?;
    }

    let _ = spec;
    Ok(md)
}

fn build_map_ctx(
    mapping: &Mapping,
    scales: &ScaleSet,
    codes: &HashMap<Aesthetic, Vec<u32>>,
) -> GogResult<MapCtx> {
    let table = |aes: Aesthetic, make: &dyn Fn(&Scale) -> GogResult<Vec<Rgba>>| -> Vec<Rgba> {
        scales
            .get(aes)
            .filter(|_| !matches!(mapping.get(aes), None | Some(AesSpec::Const(_))))
            .map(make)
            .transpose()
            .ok()
            .flatten()
            .unwrap_or_default()
    };
    let color_table = table(Aesthetic::Color, &|s: &Scale| s.color_table());
    let fill_table = table(Aesthetic::Fill, &|s: &Scale| s.color_table());
    let color_lut = match scales.get(Aesthetic::Color) {
        Some(s)
            if s.kind == DomainKind::Continuous
                && !matches!(
                    mapping.get(Aesthetic::Color),
                    None | Some(AesSpec::Const(_))
                ) =>
        {
            s.gradient_lut()
        }
        _ => vec![],
    };
    let fill_lut = match scales.get(Aesthetic::Fill) {
        Some(s)
            if s.kind == DomainKind::Continuous
                && !matches!(mapping.get(Aesthetic::Fill), None | Some(AesSpec::Const(_))) =>
        {
            s.gradient_lut()
        }
        _ => vec![],
    };
    let shape_table = match scales.get(Aesthetic::Shape) {
        Some(s)
            if !matches!(
                mapping.get(Aesthetic::Shape),
                None | Some(AesSpec::Const(_))
            ) =>
        {
            s.shape_table()?
        }
        _ => vec![],
    };
    let linetype_table = match scales.get(Aesthetic::Linetype) {
        Some(s)
            if !matches!(
                mapping.get(Aesthetic::Linetype),
                None | Some(AesSpec::Const(_))
            ) =>
        {
            s.linetype_table()?
        }
        _ => vec![],
    };
    let size_table = match scales.get(Aesthetic::Size) {
        Some(s)
            if !matches!(mapping.get(Aesthetic::Size), None | Some(AesSpec::Const(_)))
                && s.kind != DomainKind::Continuous =>
        {
            let levels = s.level_table();
            (0..levels.len())
                .map(|i| {
                    let t = if levels.len() <= 1 {
                        0.5
                    } else {
                        i as f64 / (levels.len() - 1) as f64
                    };
                    s.palette.size_at(t)
                })
                .collect()
        }
        _ => vec![],
    };
    Ok(MapCtx {
        codes: codes.clone(),
        x_centers: scales
            .get(Aesthetic::X)
            .map(slot_centers)
            .unwrap_or_default(),
        y_centers: scales
            .get(Aesthetic::Y)
            .map(slot_centers)
            .unwrap_or_default(),
        color_table,
        fill_table,
        shape_table,
        size_table,
        linetype_table,
        color_lut,
        fill_lut,
    })
}

/// Map one position aesthetic to normalized panel units.
fn map_position(
    out: &Data,
    mapping: &Mapping,
    scales: &ScaleSet,
    ctx: &MapCtx,
    aes: Aesthetic,
    dest: &mut Vec<f64>,
) -> GogResult<()> {
    let Some(spec) = mapping.get(aes) else {
        return Err(GogError::Spec(format!("missing {} aesthetic", aes.name())));
    };
    let scale = scales
        .get(aes)
        .ok_or_else(|| GogError::Scale(format!("no scale for {}", aes.name())))?;
    match spec {
        AesSpec::Const(Value::Str(s)) => {
            // Constant discrete position (e.g. x="" for a pie chart): every
            // row shares the level.
            let pos = scale
                .map_level_pos(s)
                .ok_or_else(|| GogError::Spec(format!("constant {aes} value {s:?} not trained")))?;
            *dest = vec![pos; out.nrows()];
        }
        AesSpec::Const(Value::Num(v)) => {
            *dest = vec![scale.map_continuous(scale.transform_value(*v)); out.nrows()];
        }
        AesSpec::Const(Value::Bool(_)) | AesSpec::Const(Value::None) => {
            return Err(GogError::Spec(format!(
                "constant {aes} must be numeric or string"
            )));
        }
        _ => {
            let col = resolve_column(out, mapping, aes)
                .ok_or_else(|| GogError::Spec(format!("cannot resolve {aes} in stat output")))?;
            match scale.kind {
                DomainKind::Continuous => {
                    dest.reserve(col.len());
                    for i in 0..col.len() {
                        let v = col.as_f64(i).ok_or_else(|| {
                            GogError::Data(format!("missing {aes} value at row {i}"))
                        })?;
                        dest.push(scale.map_continuous(v));
                    }
                }
                DomainKind::Discrete | DomainKind::Ordered => {
                    let centers = if aes == Aesthetic::X {
                        &ctx.x_centers
                    } else {
                        &ctx.y_centers
                    };
                    let codes = ctx
                        .codes
                        .get(&aes)
                        .ok_or_else(|| GogError::Scale(format!("no codes for {aes}")))?;
                    dest.reserve(codes.len());
                    for &code in codes {
                        let pos = centers.get(code as usize).ok_or_else(|| {
                            GogError::Scale(format!("level code {code} out of range for {aes}"))
                        })?;
                        dest.push(*pos);
                    }
                }
            }
        }
    }
    Ok(())
}

/// Map a color/fill aesthetic into concrete RGBA values.
fn map_color(
    out: &Data,
    mapping: &Mapping,
    scales: &ScaleSet,
    ctx: &MapCtx,
    aes: Aesthetic,
    dest: &mut Vec<Rgba>,
) -> GogResult<()> {
    let n = out.nrows();
    let Some(spec) = mapping.get(aes) else {
        return Ok(()); // renderer uses the geom default
    };
    match spec {
        AesSpec::Const(v) => {
            let rgba = color_from_value(v)?;
            *dest = vec![rgba; n];
        }
        _ => {
            let scale = scales
                .get(aes)
                .ok_or_else(|| GogError::Scale(format!("no scale for {}", aes.name())))?;
            let col = resolve_column(out, mapping, aes)
                .ok_or_else(|| GogError::Spec(format!("cannot resolve {aes} in stat output")))?;
            dest.reserve(n);
            match scale.kind {
                DomainKind::Continuous => {
                    let lut = if aes == Aesthetic::Color {
                        &ctx.color_lut
                    } else {
                        &ctx.fill_lut
                    };
                    if lut.is_empty() {
                        for i in 0..n {
                            let v = col
                                .as_f64(i)
                                .ok_or_else(|| GogError::Data("missing color value".into()))?;
                            dest.push(scale.map_color(v)?);
                        }
                    } else {
                        let (lo, hi) = scale.range();
                        let span = hi - lo;
                        for i in 0..n {
                            let v = col
                                .as_f64(i)
                                .ok_or_else(|| GogError::Data("missing color value".into()))?;
                            let t = if span.abs() < f64::EPSILON {
                                0.5
                            } else {
                                (v - lo) / span
                            };
                            dest.push(lut_index(lut, t));
                        }
                    }
                }
                DomainKind::Discrete | DomainKind::Ordered => {
                    let table = if aes == Aesthetic::Color {
                        &ctx.color_table
                    } else {
                        &ctx.fill_table
                    };
                    let codes = ctx
                        .codes
                        .get(&aes)
                        .ok_or_else(|| GogError::Scale(format!("no codes for {aes}")))?;
                    for &code in codes {
                        let c = table
                            .get(code as usize)
                            .ok_or_else(|| GogError::Scale("level code out of range".into()))?;
                        dest.push(*c);
                    }
                }
            }
        }
    }
    Ok(())
}

fn map_shape(
    out: &Data,
    mapping: &Mapping,
    scales: &ScaleSet,
    ctx: &MapCtx,
    dest: &mut Vec<MarkerShape>,
) -> GogResult<()> {
    let n = out.nrows();
    let aes = Aesthetic::Shape;
    let Some(spec) = mapping.get(aes) else {
        return Ok(());
    };
    match spec {
        AesSpec::Const(v) => {
            let key = match v {
                Value::Str(s) => MarkerShape::parse(s)?,
                Value::Num(_) => {
                    return Err(GogError::Spec("shape constant must be a glyph name".into()));
                }
                _ => return Err(GogError::Spec("invalid shape constant".into())),
            };
            *dest = vec![key; n];
        }
        _ => {
            if scales.get(aes).is_none() {
                return Err(GogError::Scale("no scale for shape".into()));
            }
            let codes = ctx
                .codes
                .get(&aes)
                .ok_or_else(|| GogError::Scale("no codes for shape".into()))?;
            dest.reserve(codes.len());
            for &code in codes {
                let key = ctx
                    .shape_table
                    .get(code as usize)
                    .ok_or_else(|| GogError::Scale("shape level code out of range".into()))?;
                dest.push(*key);
            }
        }
    }
    Ok(())
}

fn map_linetype(
    out: &Data,
    mapping: &Mapping,
    scales: &ScaleSet,
    ctx: &MapCtx,
    dest: &mut Vec<LineType>,
) -> GogResult<()> {
    let n = out.nrows();
    let aes = Aesthetic::Linetype;
    let Some(spec) = mapping.get(aes) else {
        return Ok(());
    };
    match spec {
        AesSpec::Const(v) => {
            let key = match v {
                Value::Str(s) => LineType::parse(s)?,
                _ => return Err(GogError::Spec("linetype constant must be a name".into())),
            };
            *dest = vec![key; n];
        }
        _ => {
            if scales.get(aes).is_none() {
                return Err(GogError::Scale("no scale for linetype".into()));
            }
            let codes = ctx
                .codes
                .get(&aes)
                .ok_or_else(|| GogError::Scale("no codes for linetype".into()))?;
            dest.reserve(codes.len());
            for &code in codes {
                let key = ctx
                    .linetype_table
                    .get(code as usize)
                    .ok_or_else(|| GogError::Scale("linetype level code out of range".into()))?;
                dest.push(*key);
            }
        }
    }
    Ok(())
}

fn map_size(
    out: &Data,
    mapping: &Mapping,
    scales: &ScaleSet,
    ctx: &MapCtx,
    dest: &mut Vec<f64>,
) -> GogResult<()> {
    let n = out.nrows();
    let aes = Aesthetic::Size;
    let Some(spec) = mapping.get(aes) else {
        return Ok(());
    };
    match spec {
        AesSpec::Const(v) => {
            let f = v
                .as_f64()
                .ok_or_else(|| GogError::Spec("size constant must be numeric".into()))?;
            *dest = vec![f.max(0.0); n];
        }
        _ => {
            let scale = scales
                .get(aes)
                .ok_or_else(|| GogError::Scale("no scale for size".into()))?;
            match scale.kind {
                DomainKind::Continuous => {
                    let col = resolve_column(out, mapping, aes).ok_or_else(|| {
                        GogError::Spec("cannot resolve size in stat output".into())
                    })?;
                    dest.reserve(n);
                    for i in 0..n {
                        let v = col
                            .as_f64(i)
                            .ok_or_else(|| GogError::Data("missing size value".into()))?;
                        dest.push(scale.map_size(v));
                    }
                }
                DomainKind::Discrete | DomainKind::Ordered => {
                    let codes = ctx
                        .codes
                        .get(&aes)
                        .ok_or_else(|| GogError::Scale("no codes for size".into()))?;
                    dest.reserve(codes.len());
                    for &code in codes {
                        let s = ctx.size_table.get(code as usize).ok_or_else(|| {
                            GogError::Scale("size level code out of range".into())
                        })?;
                        dest.push(*s);
                    }
                }
            }
        }
    }
    Ok(())
}

fn map_alpha(
    out: &Data,
    mapping: &Mapping,
    scales: &ScaleSet,
    dest: &mut Vec<f64>,
) -> GogResult<()> {
    let n = out.nrows();
    let aes = Aesthetic::Alpha;
    let Some(spec) = mapping.get(aes) else {
        return Ok(());
    };
    match spec {
        AesSpec::Const(v) => {
            let f = v
                .as_f64()
                .ok_or_else(|| GogError::Spec("alpha constant must be numeric".into()))?;
            *dest = vec![f.clamp(0.0, 1.0); n];
        }
        _ => {
            let scale = scales
                .get(aes)
                .ok_or_else(|| GogError::Scale("no scale for alpha".into()))?;
            let col = resolve_column(out, mapping, aes)
                .ok_or_else(|| GogError::Spec("cannot resolve alpha in stat output".into()))?;
            dest.reserve(n);
            for i in 0..n {
                let v = col
                    .as_f64(i)
                    .ok_or_else(|| GogError::Data("missing alpha value".into()))?;
                dest.push(scale.map_alpha(v));
            }
        }
    }
    Ok(())
}

/// Group ids: explicit `group` aesthetic wins; otherwise discrete
/// color/fill/shape codes define implicit groups (used to split paths).
fn assign_groups(
    codes: &HashMap<Aesthetic, Vec<u32>>,
    mapping: &Mapping,
    n: usize,
    stat_group: Option<&Column>,
) -> Vec<u32> {
    let mut ids: Vec<u32> = vec![0; n];
    let mut next_id: u32 = 1;
    // Stats that emit their own grouping (contour segments) win first.
    if let Some(g) = stat_group {
        for (i, slot) in ids.iter_mut().enumerate() {
            *slot = g.as_f64(i).map(|v| v as u32 + 1).unwrap_or(0);
        }
        next_id = g
            .as_f64(n.saturating_sub(1))
            .map(|v| v as u32 + 2)
            .unwrap_or(1);
    }
    for aes in [
        Aesthetic::Group,
        Aesthetic::Color,
        Aesthetic::Fill,
        Aesthetic::Shape,
    ] {
        if aes == Aesthetic::Group && ids.iter().any(|&g| g != 0) {
            continue;
        }
        let Some(spec) = mapping.get(aes) else {
            continue;
        };
        if matches!(spec, AesSpec::Const(_)) {
            continue;
        }
        let Some(level_codes) = codes.get(&aes) else {
            continue;
        };
        // Fast path: a single grouping aesthetic maps codes directly to ids.
        if next_id == 1 {
            ids = level_codes
                .iter()
                .map(|&c| if c == u32::MAX { 0 } else { c + 1 })
                .collect();
            next_id = level_codes.iter().max().copied().unwrap_or(0) + 2;
            continue;
        }
        // Interact with existing ids: (existing, code) → new id.
        let mut table: HashMap<(u32, u32), u32> = HashMap::new();
        let mut new_ids: Vec<u32> = Vec::with_capacity(n);
        for (i, slot) in ids.iter().enumerate() {
            let base = *slot;
            let code = level_codes.get(i).copied().unwrap_or(u32::MAX);
            let id = *table.entry((base, code)).or_insert_with(|| {
                let v = next_id;
                next_id += 1;
                v
            });
            new_ids.push(id);
        }
        ids = new_ids;
    }
    ids
}

/// Interval geometry in normalized units for bar/histogram/boxplot etc.
/// Inferred cell spacing for one axis of a tile/raster layer: the sorted
/// unique mapped values plus cell edges at midpoints, extended half a step
/// at the boundary (paper §3.1.3: rectangles centered on data points).
struct CellGrid {
    values: Vec<f64>,
    edges: Vec<f64>,
}

impl CellGrid {
    /// Cell extent around a value; an unknown value collapses to a point.
    fn span_of(&self, v: f64) -> (f64, f64) {
        match self
            .values
            .binary_search_by(|p| p.partial_cmp(&v).unwrap_or(std::cmp::Ordering::Equal))
        {
            Ok(k) => (self.edges[k], self.edges[k + 1]),
            Err(_) => (v, v),
        }
    }
}

/// Build a cell grid from mapped (normalized) positions: dedup finite
/// values, edges at midpoints with half-step extension at the boundaries.
fn cell_edges(values: &[f64]) -> CellGrid {
    let mut vs: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    vs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    vs.dedup();
    let n = vs.len();
    if n == 0 {
        return CellGrid {
            values: vs,
            edges: Vec::new(),
        };
    }
    if n == 1 {
        let v = vs[0];
        return CellGrid {
            values: vs,
            edges: vec![v - 0.5, v + 0.5],
        };
    }
    let mut edges = Vec::with_capacity(n + 1);
    edges.push(vs[0] - (vs[1] - vs[0]) / 2.0);
    for i in 1..n {
        edges.push((vs[i - 1] + vs[i]) / 2.0);
    }
    edges.push(vs[n - 1] + (vs[n - 1] - vs[n - 2]) / 2.0);
    CellGrid { values: vs, edges }
}

/// Resolve one axis extent of a tile/raster cell, in priority order:
/// stat-computed `xmin`/`xmax` (mapped through the position scale), a
/// discrete slot of `width * frac` centered on the slot center, an
/// inferred grid span shrunk to `frac` around its midpoint, else a point
/// cell at the mapped center.
#[allow(clippy::too_many_arguments)]
fn cell_span(
    scale: &Scale,
    lo_col: Option<&Column>,
    hi_col: Option<&Column>,
    i: usize,
    center: f64,
    slot_width: Option<f64>,
    grid: Option<&CellGrid>,
    frac: f64,
) -> (f64, f64) {
    if let (Some(a), Some(b)) = (lo_col, hi_col)
        && let (Some(lo), Some(hi)) = (a.as_f64(i), b.as_f64(i))
    {
        let (m0, m1) = (scale.map_continuous(lo), scale.map_continuous(hi));
        return (m0.min(m1), m0.max(m1));
    }
    if let Some(w) = slot_width {
        let half = w * frac / 2.0;
        return (center - half, center + half);
    }
    if let Some(g) = grid {
        let (lo, hi) = g.span_of(center);
        if hi > lo {
            let mid = (lo + hi) / 2.0;
            let half = (hi - lo) * frac / 2.0;
            return (mid - half, mid + half);
        }
    }
    (center, center)
}

/// Cell rectangles for the tile/raster geoms: rectangles centered at the
/// mapped (x, y) whose extents come from stat cell bounds, discrete slot
/// widths, or inferred grid spacing (paper §3.1.3).
fn build_cell_rects(
    work: &LayerWork,
    out: &Data,
    scales: &ScaleSet,
    md: &mut MappedData,
) -> GogResult<()> {
    let n = md.len();
    if n == 0 {
        return Ok(());
    }
    let kind = work.layer.geom.kind;
    let frac = if kind == crate::geom::GeomKind::Raster {
        1.0
    } else {
        work.layer.geom.width
    };
    let xs = scales
        .get(Aesthetic::X)
        .ok_or_else(|| GogError::Scale("no x scale for tile geom".into()))?;
    let ys = scales
        .get(Aesthetic::Y)
        .ok_or_else(|| GogError::Scale("no y scale for tile geom".into()))?;
    let xmin = out.column("xmin");
    let xmax = out.column("xmax");
    let ymin = out.column("ymin");
    let ymax = out.column("ymax");

    // Slot widths only make sense on discrete position scales; inferred
    // grids only when there is neither a stat extent nor a slot (i.e.
    // continuous positions with no binning).
    let x_slot = (xs.kind != DomainKind::Continuous).then(|| xs.discrete_slot_width());
    let y_slot = (ys.kind != DomainKind::Continuous).then(|| ys.discrete_slot_width());
    let x_grid = if xmin.is_none() && xmax.is_none() && x_slot.is_none() {
        Some(cell_edges(&md.x))
    } else {
        None
    };
    let y_grid = if ymin.is_none() && ymax.is_none() && y_slot.is_none() {
        Some(cell_edges(&md.y))
    } else {
        None
    };

    md.rects.clear();
    // Indexing multiple aligned per-row arrays; clippy's range-loop lint
    // doesn't fit here.
    #[allow(clippy::needless_range_loop)]
    for i in 0..n {
        let (x0, x1) = cell_span(xs, xmin, xmax, i, md.x[i], x_slot, x_grid.as_ref(), frac);
        let (y0, y1) = cell_span(ys, ymin, ymax, i, md.y[i], y_slot, y_grid.as_ref(), frac);
        md.rects.push(Rect {
            x0: x0.min(x1),
            x1: x0.max(x1),
            y0: y0.min(y1),
            y1: y0.max(y1),
        });
    }
    Ok(())
}

fn build_rects(
    work: &LayerWork,
    out: &Data,
    scales: &ScaleSet,
    md: &mut MappedData,
) -> GogResult<()> {
    let n = md.len();
    let mut rects = Vec::with_capacity(n);
    let mut box_bounds: Vec<(f64, f64)> = Vec::with_capacity(n);
    let n_md = md.len();
    let is_boxplot = work.layer.geom.kind == crate::geom::GeomKind::Boxplot;
    let xs = scales
        .get(Aesthetic::X)
        .ok_or_else(|| GogError::Scale("no x scale for interval geom".into()))?;
    let ys = scales
        .get(Aesthetic::Y)
        .ok_or_else(|| GogError::Scale("no y scale for interval geom".into()))?;

    // Errorbar/boxplot/ribbon need interval bounds from a stat; bars may
    // fall back to the baseline..y value.
    let kind = work.layer.geom.kind;
    if matches!(
        kind,
        crate::geom::GeomKind::Errorbar
            | crate::geom::GeomKind::Boxplot
            | crate::geom::GeomKind::Ribbon
    ) && (out.column("ymin").is_none() || out.column("ymax").is_none())
    {
        return Err(GogError::Spec(format!(
            "geom {} requires ymin/ymax; map ..ymin../..ymax.. or use a stat that computes them",
            kind.name()
        )));
    }

    // x edges: prefer stat-computed xmin/xmax (binning), else discrete slots
    // (bars), else constant-width around x.
    let xmin = out.column("xmin");
    let xmax = out.column("xmax");
    // For smooth bands (ymin/ymax on a continuous x): half-step edges from
    // the mapped grid positions.
    let band_x = xs.kind == DomainKind::Continuous && xmin.is_none();
    let mut x_edges: Vec<(f64, f64)> = Vec::with_capacity(n);
    if band_x && n > 0 {
        let step = md.x[n - 1] - md.x[0];
        let half = if n > 1 {
            step / (n - 1) as f64 / 2.0
        } else {
            0.5
        };
        x_edges =
            md.x.iter()
                .enumerate()
                .map(|(i, &xi)| {
                    let lo = if i == 0 {
                        xi - half
                    } else {
                        (xi + md.x[i - 1]) / 2.0
                    };
                    let hi = if i == n - 1 {
                        xi + half
                    } else {
                        (xi + md.x[i + 1]) / 2.0
                    };
                    (lo, hi)
                })
                .collect();
    }
    // Indexing multiple aligned per-row arrays; clippy's range-loop lint
    // doesn't fit here.
    #[allow(clippy::needless_range_loop)]
    for i in 0..n {
        let x0 = if band_x {
            let (lo_edge, hi_edge) = x_edges[i];
            (lo_edge)..=(hi_edge)
        } else {
            match (xmin, xmax) {
                (Some(a), Some(b)) => {
                    let lo = a.as_f64(i).unwrap_or(0.0);
                    let hi = b.as_f64(i).unwrap_or(0.0);
                    xs.map_continuous(lo)..=xs.map_continuous(hi)
                }
                _ => match work.mapping.get(Aesthetic::X) {
                    Some(AesSpec::Const(Value::Str(s))) => {
                        let lo = xs
                            .map_level_lo(s)
                            .ok_or_else(|| GogError::Scale("untrained slot".into()))?;
                        let w = xs.discrete_slot_width();
                        let half = (w * (1.0 - work.layer.geom.width)) / 2.0;
                        (lo + half)..=(lo + w - half)
                    }
                    _ => {
                        // Discrete x position: slot edges.
                        let x = md.x[i];
                        let w = 1.0 / xs.discrete_slots();
                        let half = (w * (1.0 - work.layer.geom.width)) / 2.0;
                        (x - w / 2.0 + half)..=(x + w / 2.0 - half)
                    }
                },
            }
        };
        // y edges: ymin/ymax for boxplot/errorbar/ribbon stats, else value
        // and the baseline 0.
        let (y0, y1) = match (out.column("ymin"), out.column("ymax")) {
            (Some(a), Some(b)) => {
                let lo = a.as_f64(i).unwrap_or(0.0);
                let hi = b.as_f64(i).unwrap_or(0.0);
                let (m0, m1) = (ys.map_continuous(lo), ys.map_continuous(hi));
                (m0.min(m1), m0.max(m1))
            }
            _ => {
                let yv = md.y[i];
                let base = baseline_pos(ys);
                (base.min(yv), base.max(yv))
            }
        };
        rects.push(Rect {
            x0: *x0.start(),
            x1: *x0.end(),
            y0,
            y1,
        });
        if is_boxplot {
            let (lo_b, hi_b) = match (out.column("lower"), out.column("upper")) {
                (Some(a), Some(b)) => {
                    let lo = a.as_f64(i).unwrap_or(0.0);
                    let hi = b.as_f64(i).unwrap_or(0.0);
                    let (m0, m1) = (ys.map_continuous(lo), ys.map_continuous(hi));
                    (m0.min(m1), m0.max(m1))
                }
                _ => (y0, y1),
            };
            box_bounds.push((lo_b, hi_b));
        }
    }
    md.box_bounds = box_bounds;
    md.rects = rects;
    let _ = n_md;
    Ok(())
}

/// Normalized position of the bar baseline (value 0, clamped into panel).
fn baseline_pos(ys: &Scale) -> f64 {
    if ys.kind == DomainKind::Continuous {
        let zero = ys.transform.apply(0.0);
        if zero.is_finite() {
            return ys.map_continuous(zero);
        }
    }
    0.0
}

/// Position adjustments (paper §3.1.4) applied to mapped data. Identity is
/// a no-op; jitter adds uniform noise; stack/dodge act on interval rects
/// and are wired in M3.
fn apply_position(layer: &Layer, md: &mut MappedData) -> GogResult<()> {
    match layer.position {
        PositionKind::Identity => Ok(()),
        PositionKind::Jitter => {
            // Uniform jitter in normalized units (amount is a fraction of
            // the panel; default 0.02). Deterministic seed per layer.
            let mut rng = crate::position::JitterRng::new(0x9E3779B97F4A7C15);
            let amount = layer.stat_params.jitter_amount;
            for v in md.x.iter_mut() {
                *v += rng.next_unit() * 2.0 * amount - amount;
                *v = v.clamp(0.0, 1.0);
            }
            for v in md.y.iter_mut() {
                *v += rng.next_unit() * 2.0 * amount - amount;
                *v = v.clamp(0.0, 1.0);
            }
            Ok(())
        }
        PositionKind::Stack => stack_bars(md),
        PositionKind::Dodge => dodge_bars(md),
    }
}

/// Stack overlapping bars on top of each other, bottom-up in level order.
/// Heights are offsets in normalized units, which stays exact for linear
/// position scales (paper §3.1.4).
fn stack_bars(md: &mut MappedData) -> GogResult<()> {
    if md.rects.is_empty() {
        return Ok(());
    }
    let base = md.rects.iter().map(|r| r.y0).fold(f64::INFINITY, f64::min);
    let base = if base.is_finite() { base } else { 0.0 };
    // Group rect indices by x slot.
    let mut slots: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, r) in md.rects.iter().enumerate() {
        slots.entry(r.x0.to_bits()).or_default().push(i);
    }
    let mut slot_keys: Vec<u64> = slots.keys().copied().collect();
    slot_keys.sort_unstable();
    for key in slot_keys {
        let mut idxs = slots.remove(&key).unwrap_or_default();
        idxs.sort_by_key(|&i| md.group[i]);
        let mut running = base;
        for i in idxs {
            let height = md.rects[i].y1 - md.rects[i].y0;
            md.rects[i].y0 = running;
            md.rects[i].y1 = running + height;
            md.y[i] = (md.rects[i].y0 + md.rects[i].y1) / 2.0;
            running = md.rects[i].y1;
        }
    }
    Ok(())
}

/// Place overlapping bars side by side within their slot, ordered by group.
fn dodge_bars(md: &mut MappedData) -> GogResult<()> {
    if md.rects.is_empty() {
        return Ok(());
    }
    let mut slots: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, r) in md.rects.iter().enumerate() {
        slots.entry(r.x0.to_bits()).or_default().push(i);
    }
    let slot_keys: Vec<u64> = slots.keys().copied().collect();
    for key in slot_keys {
        let mut idxs = slots.remove(&key).unwrap_or_default();
        idxs.sort_by_key(|&i| md.group[i]);
        let lo = md.rects[idxs[0]].x0;
        let hi = md.rects[idxs[0]].x1;
        let span = hi - lo;
        let n = idxs.len().max(1) as f64;
        let sub = span / n;
        for (k, &i) in idxs.iter().enumerate() {
            let x0 = lo + sub * k as f64;
            let x1 = x0 + sub;
            md.rects[i].x0 = x0;
            md.rects[i].x1 = x1;
            md.x[i] = (x0 + x1) / 2.0;
        }
    }
    Ok(())
}

/// Legends for the non-position scales actually used (paper Fig. 7).
fn build_legends(
    scales: &ScaleSet,
    works: &[LayerWork],
    built: &[BuiltLayer],
) -> GogResult<Vec<Legend>> {
    let mut legends = Vec::new();
    for scale in scales.scales() {
        let aes = scale.aesthetic;
        if aes.is_position()
            || matches!(
                aes,
                Aesthetic::Weight | Aesthetic::Group | Aesthetic::Label | Aesthetic::Image
            )
        {
            continue;
        }
        // The geom of the first layer that maps this aesthetic determines
        // the key glyph.
        let mut geom_kind = None;
        for (wi, w) in works.iter().enumerate() {
            if let Some(spec) = w.mapping.get(aes)
                && !matches!(spec, AesSpec::Const(_))
            {
                geom_kind = Some(built[wi].geom.kind);
                break;
            }
        }
        let Some(geom_kind) = geom_kind else { continue };
        let title = scale
            .title
            .clone()
            .or_else(|| var_name_for(works, aes))
            .unwrap_or_else(|| aes.name().to_string());
        match scale.kind {
            DomainKind::Continuous => {
                let (low, high, stops) = match &scale.palette {
                    Palette::Gradient { low, high } => (*low, *high, Vec::new()),
                    Palette::Stops(stops) => (
                        scale.palette.color_at(0.0),
                        scale.palette.color_at(1.0),
                        stops.clone(),
                    ),
                    // Non-gradient continuous scales (size/alpha) get
                    // sampled discrete keys, or the explicit breaks.
                    _ => {
                        if scale.breaks.is_some() {
                            legends.push(explicit_breaks_legend(scale, &title, geom_kind)?);
                        } else {
                            legends.push(continuous_keys_legend(scale, &title, geom_kind)?);
                        }
                        continue;
                    }
                };
                let (lo, hi) = scale.range();
                let min_val = scale.transform.inverse(lo);
                let max_val = scale.transform.inverse(hi);
                let min_label = crate::scale::format_number(min_val);
                let max_label = crate::scale::format_number(max_val);
                legends.push(Legend::Continuous {
                    aesthetic: aes,
                    title,
                    geom: geom_kind,
                    low,
                    high,
                    stops,
                    min_val,
                    max_val,
                    min_label,
                    max_label,
                });
            }
            DomainKind::Discrete | DomainKind::Ordered => {
                let levels = scale.level_table().to_vec();
                let mut entries = Vec::with_capacity(levels.len());
                for (i, level) in levels.iter().enumerate() {
                    let color = scale.palette.color_at_index(i, levels.len(), level)?;
                    let fill = color;
                    let shape = scale.palette.shape_at_index(i, levels.len(), level)?;
                    let size = scale.palette.size_at(if levels.len() <= 1 {
                        0.5
                    } else {
                        i as f64 / (levels.len() - 1) as f64
                    });
                    let linetype = scale.palette.linetype_at_index(i, levels.len(), level)?;
                    entries.push(LegendEntry {
                        label: level.clone(),
                        color,
                        fill,
                        shape,
                        size,
                        linetype,
                    });
                }
                legends.push(Legend::Discrete {
                    aesthetic: aes,
                    title,
                    geom: geom_kind,
                    entries,
                });
            }
        }
    }
    Ok(legends)
}

fn explicit_breaks_legend(
    scale: &Scale,
    title: &str,
    geom_kind: crate::geom::GeomKind,
) -> GogResult<Legend> {
    // Legend entries at the user's breaks with their labels.
    let breaks = guide_breaks(scale);
    let (lo, hi) = scale.range();
    let mut entries = Vec::new();
    for brk in &breaks {
        // Recover the data value at this break for palette sampling.
        let t = if (hi - lo).abs() < f64::EPSILON {
            0.5
        } else {
            ((scale.inverse_pos(brk.pos) - lo) / (hi - lo)).clamp(0.0, 1.0)
        };
        let color = scale.palette.color_at(t);
        let size = scale.palette.size_at(t);
        entries.push(LegendEntry {
            label: brk.label.clone(),
            color,
            fill: color,
            shape: MarkerShape::Circle,
            size,
            linetype: LineType::Solid,
        });
    }
    Ok(Legend::Discrete {
        aesthetic: scale.aesthetic,
        title: title.to_string(),
        geom: geom_kind,
        entries,
    })
}

fn continuous_keys_legend(
    scale: &Scale,
    title: &str,
    geom_kind: crate::geom::GeomKind,
) -> GogResult<Legend> {
    // Sample 5 keys across the domain.
    let (lo, hi) = scale.range();
    let mut entries = Vec::new();
    for k in 0..5 {
        let t = k as f64 / 4.0;
        let v_transformed = lo + (hi - lo) * t;
        let color = scale.palette.color_at(t);
        let size = scale.palette.size_at(t);
        let alpha = scale.palette.alpha_at(t);
        let shape = MarkerShape::Circle;
        let linetype = LineType::Solid;
        entries.push(LegendEntry {
            label: crate::scale::format_number(scale.transform.inverse(v_transformed)),
            color,
            fill: color,
            shape,
            size,
            linetype,
        });
        let _ = alpha;
    }
    Ok(Legend::Discrete {
        aesthetic: scale.aesthetic,
        title: title.to_string(),
        geom: geom_kind,
        entries,
    })
}

/// Parse a color from a spec value: R-style names, #hex, or an error.
pub fn color_from_value(v: &Value) -> GogResult<crate::scale::Rgba> {
    match v {
        Value::Num(n) => {
            // Greyscale by number in [0, 1].
            let g = n.clamp(0.0, 1.0);
            Ok([g, g, g, 1.0])
        }
        Value::Str(s) => parse_color(s),
        _ => Err(GogError::Spec("invalid color value".into())),
    }
}

/// Parse an R-style color name or #hex string into RGBA.
pub fn parse_color(s: &str) -> GogResult<crate::scale::Rgba> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        let (r, g, b, a) = match hex.len() {
            3 => {
                let v = |c: char| {
                    u8::from_str_radix(&c.to_string(), 16)
                        .ok()
                        .map(|x| (x * 17) as f64 / 255.0)
                };
                let mut it = hex.chars();
                match (
                    it.next().and_then(v),
                    it.next().and_then(v),
                    it.next().and_then(v),
                ) {
                    (Some(r), Some(g), Some(b)) => (r, g, b, 1.0),
                    _ => return Err(GogError::Spec(format!("bad hex color {s:?}"))),
                }
            }
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok();
                let g = u8::from_str_radix(&hex[2..4], 16).ok();
                let b = u8::from_str_radix(&hex[4..6], 16).ok();
                match (r, g, b) {
                    (Some(r), Some(g), Some(b)) => {
                        (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 1.0)
                    }
                    _ => return Err(GogError::Spec(format!("bad hex color {s:?}"))),
                }
            }
            8 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok();
                let g = u8::from_str_radix(&hex[2..4], 16).ok();
                let b = u8::from_str_radix(&hex[4..6], 16).ok();
                let a = u8::from_str_radix(&hex[6..8], 16).ok();
                match (r, g, b, a) {
                    (Some(r), Some(g), Some(b), Some(a)) => (
                        r as f64 / 255.0,
                        g as f64 / 255.0,
                        b as f64 / 255.0,
                        a as f64 / 255.0,
                    ),
                    _ => return Err(GogError::Spec(format!("bad hex color {s:?}"))),
                }
            }
            _ => return Err(GogError::Spec(format!("bad hex color {s:?}"))),
        };
        return Ok([r, g, b, a]);
    }
    // "greyNN" / "grayNN" percentage greys.
    let grey = s
        .strip_prefix("grey")
        .or_else(|| s.strip_prefix("gray"))
        .filter(|rest| rest.chars().all(|c| c.is_ascii_digit()) && !rest.is_empty());
    if let Some(pct) = grey {
        let g: f64 = pct
            .parse::<f64>()
            .map_err(|_| GogError::Spec(format!("bad grey level {s:?}")))?;
        if !(0.0..=100.0).contains(&g) {
            return Err(GogError::Spec(format!(
                "grey level {g} out of range 0..100"
            )));
        }
        let v = g / 100.0;
        return Ok([v, v, v, 1.0]);
    }
    match s.to_ascii_lowercase().as_str() {
        "black" => Ok([0.0, 0.0, 0.0, 1.0]),
        "white" => Ok([1.0, 1.0, 1.0, 1.0]),
        "red" => Ok([0.804, 0.0, 0.0, 1.0]),
        "green" => Ok([0.0, 0.502, 0.0, 1.0]),
        "blue" => Ok([0.0, 0.0, 0.804, 1.0]),
        "yellow" => Ok([1.0, 0.808, 0.0, 1.0]),
        "orange" => Ok([1.0, 0.45, 0.0, 1.0]),
        "purple" => Ok([0.502, 0.0, 0.502, 1.0]),
        "steelblue" => Ok([0.275, 0.478, 0.702, 1.0]),
        "transparent" => Ok([0.0, 0.0, 0.0, 0.0]),
        other => Err(GogError::Spec(format!(
            "unknown color {other:?}; use a hex value or a common color name"
        ))),
    }
}

/// Axis guide breaks for a built plot (used by the renderer).
pub fn axis_breaks(plot: &BuiltPlot, aes: Aesthetic) -> Vec<GuideBreak> {
    plot.scales.get(aes).map(guide_breaks).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Column;
    use crate::geom::GeomKind;

    fn table_1_data() -> Data {
        // Paper Table 1: A,B,C,D with 4 observations.
        Data::from_columns(vec![
            ("A".into(), Column::float(vec![2.0, 1.0, 4.0, 9.0])),
            ("B".into(), Column::float(vec![3.0, 2.0, 5.0, 10.0])),
            ("C".into(), Column::float(vec![4.0, 1.0, 15.0, 80.0])),
            (
                "D".into(),
                Column::str(vec!["a".into(), "a".into(), "b".into(), "b".into()]),
            ),
        ])
        .unwrap()
    }

    fn scatter_spec(data: Data) -> PlotSpec {
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "A");
        mapping.set(Aesthetic::Y, "C");
        PlotSpec {
            data: Arc::new(data),
            mapping,
            layers: vec![Layer::new(Geom::new(GeomKind::Point))],
            ..PlotSpec::default()
        }
    }

    #[test]
    fn build_shape_constants_are_validated() {
        // A typo'd glyph name is a spec error listing the valid names —
        // previously it silently drew circles.
        let mut spec = scatter_spec(table_1_data());
        spec.mapping.set(
            Aesthetic::Shape,
            AesSpec::Const(Value::Str("cirlce".into())),
        );
        let err = build(&spec).unwrap_err().to_string();
        assert!(err.contains("valid shapes are"), "{err}");
        assert!(err.contains("square"), "{err}");

        let mut spec = scatter_spec(table_1_data());
        spec.mapping.set(
            Aesthetic::Shape,
            AesSpec::Const(Value::Str("square".into())),
        );
        let built = build(&spec).unwrap();
        let md = built.layers[0].panels[0].as_ref().unwrap();
        assert!(md.shape.iter().all(|&s| s == MarkerShape::Square));
    }

    #[test]
    fn build_linetype_constants_are_validated() {
        let mut spec = scatter_spec(table_1_data());
        spec.mapping.set(
            Aesthetic::Linetype,
            AesSpec::Const(Value::Str("dashed".into())),
        );
        let built = build(&spec).unwrap();
        let md = built.layers[0].panels[0].as_ref().unwrap();
        assert!(md.linetype.iter().all(|&lt| lt == LineType::Dashed));

        let mut spec = scatter_spec(table_1_data());
        spec.mapping.set(
            Aesthetic::Linetype,
            AesSpec::Const(Value::Str("solidd".into())),
        );
        let err = build(&spec).unwrap_err().to_string();
        assert!(err.contains("valid linetypes are"), "{err}");
    }

    #[test]
    fn build_basic_scatter() {
        let spec = scatter_spec(table_1_data());
        let built = build(&spec).unwrap();
        assert_eq!(built.layers.len(), 1);
        assert_eq!(built.panels.len(), 1);
        let md = built.layers[0].panels[0].as_ref().unwrap();
        assert_eq!(md.len(), 4);
        // Paper Table 3 scales x ∈ [0, 200] for range [1, 9]; with
        // expansion (0.05, 0.05) the domain fraction f maps to
        // (f + 0.05) / 1.1. A values are [2, 1, 4, 9].
        // A=1 → f=0; A=9 → f=1; A=2 → f=0.125.
        assert!((md.x[1] - 0.05 / 1.1).abs() < 1e-12);
        assert!((md.x[3] - 1.05 / 1.1).abs() < 1e-12);
        assert!((md.x[0] - 0.175 / 1.1).abs() < 1e-12);
        // y range [1, 80]: C values [4, 1, 15, 80]; y=4 → f=(4-1)/79.
        let fy = (4.0 - 1.0) / 79.0;
        assert!((md.y[0] - (fy + 0.05) / 1.1).abs() < 1e-12);
        // y=1 is the minimum → domain fraction 0 → lower expansion edge.
        assert!((md.y[1] - 0.05 / 1.1).abs() < 1e-12);
    }

    #[test]
    fn build_faceted_by_shape_variable() {
        // Paper Fig. 3: faceting by D.
        let mut spec = scatter_spec(table_1_data());
        spec.facet = Facet::Wrap {
            vars: vec!["D".into()],
            ncol: None,
            nrow: None,
        };
        let built = build(&spec).unwrap();
        assert_eq!(built.panels.len(), 2);
        let pa = built.layers[0].panels[0].as_ref().unwrap();
        let pb = built.layers[0].panels[1].as_ref().unwrap();
        assert_eq!(pa.len(), 2);
        assert_eq!(pb.len(), 2);
        // Global training: x scale spans [1, 9] across BOTH panels (paper
        // Table 6 vs Table 5). Facet a has x ∈ {2, 1}, facet b {4, 9}.
        assert!(pa.x[1] < 0.06); // x=1 near left
        assert!(pb.x[1] > 0.94); // x=9 near right
    }

    #[test]
    fn build_color_mapping_and_legend() {
        let mut spec = scatter_spec(table_1_data());
        spec.mapping.set(Aesthetic::Color, "D");
        let built = build(&spec).unwrap();
        let md = built.layers[0].panels[0].as_ref().unwrap();
        assert_eq!(md.color.len(), 4);
        assert_ne!(md.color[0], md.color[2]); // a vs b differ
        let legend = built
            .legends
            .iter()
            .find(|l| {
                matches!(
                    l,
                    Legend::Discrete {
                        aesthetic: Aesthetic::Color,
                        ..
                    }
                )
            })
            .expect("color legend");
        if let Legend::Discrete { entries, title, .. } = legend {
            assert_eq!(title, "D");
            assert_eq!(entries.len(), 2);
            assert_eq!(entries[0].label, "a");
        }
    }

    #[test]
    fn build_constant_color() {
        let mut spec = scatter_spec(table_1_data());
        spec.mapping.set(Aesthetic::Color, Value::Str("red".into()));
        let built = build(&spec).unwrap();
        let md = built.layers[0].panels[0].as_ref().unwrap();
        assert!(md.color.iter().all(|c| *c == [0.804, 0.0, 0.0, 1.0]));
        // Constant mappings create no legend.
        assert!(built.legends.is_empty());
    }

    #[test]
    fn unknown_variable_errors() {
        let mut spec = scatter_spec(table_1_data());
        spec.mapping.set(Aesthetic::Y, "NOPE");
        let err = build(&spec).unwrap_err();
        assert!(matches!(err, GogError::UnknownVariable(_)));
    }

    #[test]
    fn missing_x_errors() {
        let data = table_1_data();
        let spec = PlotSpec {
            data: Arc::new(data),
            mapping: Mapping::new(),
            layers: vec![Layer::new(Geom::new(GeomKind::Point))],
            ..PlotSpec::default()
        };
        assert!(build(&spec).is_err());
    }

    #[test]
    fn no_layers_errors() {
        let spec = PlotSpec {
            data: Arc::new(table_1_data()),
            ..PlotSpec::default()
        };
        assert!(build(&spec).is_err());
    }

    #[test]
    fn after_stat_validation() {
        let mut spec = scatter_spec(table_1_data());
        spec.layers[0].mapping.set(Aesthetic::Y, "..bogus..");
        let err = build(&spec).unwrap_err();
        assert!(matches!(err, GogError::Spec(_)));
    }

    #[test]
    fn log_scale_transforms_before_stat() {
        // Scale transform happens before stats: with identity stat the
        // mapped positions must reflect the log10 transform.
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![1.0, 10.0, 100.0])),
            ("y".into(), Column::float(vec![1.0, 2.0, 3.0])),
        ])
        .unwrap();
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "x");
        mapping.set(Aesthetic::Y, "y");
        let mut spec = PlotSpec {
            data: Arc::new(data),
            mapping,
            layers: vec![Layer::new(Geom::new(GeomKind::Point))],
            ..PlotSpec::default()
        };
        spec.scales.push(Scale::log10(Aesthetic::X));
        let built = build(&spec).unwrap();
        let md = built.layers[0].panels[0].as_ref().unwrap();
        // log10 domain [0, 2]: x=10 → 0.5 domain fraction → (0.5+0.05)/1.1.
        assert!((md.x[1] - 0.55 / 1.1).abs() < 1e-12);
    }

    #[test]
    fn bar_identity_on_discrete_x_makes_rects() {
        let data = Data::from_columns(vec![
            ("cat".into(), Column::str(vec!["a".into(), "b".into()])),
            ("v".into(), Column::float(vec![3.0, 5.0])),
        ])
        .unwrap();
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "cat");
        mapping.set(Aesthetic::Y, "v");
        let spec = PlotSpec {
            data: Arc::new(data),
            mapping,
            layers: vec![Layer::new(Geom::new(GeomKind::Bar)).with_stat(StatKind::Identity)],
            ..PlotSpec::default()
        };
        let built = build(&spec).unwrap();
        let md = built.layers[0].panels[0].as_ref().unwrap();
        assert_eq!(md.rects.len(), 2);
        // Bar a: slot 0 of 2 (slots = 2.2*2 = 4.4), width 1.0 → full slot.
        assert!((md.rects[0].x0 - 1.2 / 4.4).abs() < 1e-12);
        assert!((md.rects[0].x1 - 2.2 / 4.4).abs() < 1e-12);
        // Bar baseline is 0: y0 at map(0) with expansion.
        let y_expected = 0.05 / 1.1; // range [0, 5]: map(0) = 0.05/1.1
        assert!((md.rects[0].y0 - y_expected).abs() < 1e-12);
        // Bar heights differ.
        assert!(md.rects[1].y1 > md.rects[0].y1);
    }

    #[test]
    fn parse_color_names_and_hex() {
        assert_eq!(parse_color("#FF0000").unwrap(), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(parse_color("#0F0").unwrap()[1], 1.0);
        assert_eq!(parse_color("grey50").unwrap(), [0.5, 0.5, 0.5, 1.0]);
        assert_eq!(parse_color("white").unwrap(), [1.0, 1.0, 1.0, 1.0]);
        assert!(parse_color("nope").is_err());
        assert_eq!(
            parse_color("grey50").unwrap(),
            color_from_value(&Value::Str("grey50".into())).unwrap()
        );
    }

    #[test]
    fn axis_labels_fall_back_to_variable_names() {
        let spec = scatter_spec(table_1_data());
        let built = build(&spec).unwrap();
        assert_eq!(built.labels.x.as_deref(), Some("A"));
        assert_eq!(built.labels.y.as_deref(), Some("C"));
    }

    #[test]
    fn layer_data_override() {
        // Minard-style: second layer with its own data.
        let troops = table_1_data();
        let cities = Data::from_columns(vec![
            ("A".into(), Column::float(vec![5.0, 7.0])),
            ("C".into(), Column::float(vec![40.0, 60.0])),
        ])
        .unwrap();
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "A");
        mapping.set(Aesthetic::Y, "C");
        let mut plot_mapping = mapping.clone();
        plot_mapping.set(Aesthetic::Label, "B");
        let mut city_layer = Layer::new(Geom::new(GeomKind::Text));
        city_layer.data = Some(Arc::new(cities));
        city_layer
            .mapping
            .set(Aesthetic::Label, Value::Str("Kowno".into()));
        let spec = PlotSpec {
            data: Arc::new(troops),
            mapping: plot_mapping,
            layers: vec![Layer::new(Geom::new(GeomKind::Point)), city_layer],
            ..PlotSpec::default()
        };
        let built = build(&spec).unwrap();
        let cities_md = built.layers[1].panels[0].as_ref().unwrap();
        assert_eq!(cities_md.len(), 2);
        assert_eq!(cities_md.label, vec!["Kowno", "Kowno"]);
        // Plot default mapping (Label→"B") does not leak into the override:
        // the layer label constant wins.
        let troops_md = built.layers[0].panels[0].as_ref().unwrap();
        assert_eq!(troops_md.label.len(), 4);
    }

    fn matrix_data() -> Data {
        // A 2x2 categorical grid (tile/raster over discrete axes).
        Data::from_columns(vec![
            (
                "gx".into(),
                Column::str(vec!["a".into(), "a".into(), "b".into(), "b".into()]),
            ),
            (
                "gy".into(),
                Column::str(vec!["u".into(), "v".into(), "u".into(), "v".into()]),
            ),
            ("v".into(), Column::float(vec![1.0, 2.0, 3.0, 4.0])),
        ])
        .unwrap()
    }

    fn tile_spec(kind: GeomKind, data: Data) -> PlotSpec {
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "gx");
        mapping.set(Aesthetic::Y, "gy");
        mapping.set(Aesthetic::Fill, "v");
        PlotSpec {
            data: Arc::new(data),
            mapping,
            layers: vec![Layer::new(Geom::new(kind))],
            ..PlotSpec::default()
        }
    }

    #[test]
    fn tile_rects_use_discrete_slots() {
        // Discrete x and y: cells are slot_width * frac squares centered
        // on the slot centers (Tile defaults to width 0.9).
        let built = build(&tile_spec(GeomKind::Tile, matrix_data())).unwrap();
        let md = built.layers[0].panels[0].as_ref().unwrap();
        assert_eq!(md.rects.len(), 4);
        let slot = 1.0 / (2.0 * 2.2); // 2 levels, discrete expansion 0.6 per side
        for r in &md.rects {
            assert!((r.x1 - r.x0 - 0.9 * slot).abs() < 1e-12);
            assert!((r.y1 - r.y0 - 0.9 * slot).abs() < 1e-12);
        }
        // Raster fills the slot completely.
        let built = build(&tile_spec(GeomKind::Raster, matrix_data())).unwrap();
        let md = built.layers[0].panels[0].as_ref().unwrap();
        for r in &md.rects {
            assert!((r.x1 - r.x0 - slot).abs() < 1e-12);
        }
    }

    #[test]
    fn tile_rects_from_bin2d_stat_extents() {
        // stat_bin2d emits xmin/xmax/ymin/ymax: the rects come straight
        // from those columns (no slot or grid inference).
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![0.5, 1.5, 0.5, 1.5])),
            ("y".into(), Column::float(vec![0.5, 0.5, 1.5, 1.5])),
        ])
        .unwrap();
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "x");
        mapping.set(Aesthetic::Y, "y");
        let mut layer =
            Layer::new(Geom::new(GeomKind::Raster)).with_stat(crate::stat::StatKind::Bin2d);
        layer.stat_params.bins = 2;
        let spec = PlotSpec {
            data: Arc::new(data),
            mapping,
            layers: vec![layer],
            ..PlotSpec::default()
        };
        let built = build(&spec).unwrap();
        let md = built.layers[0].panels[0].as_ref().unwrap();
        assert_eq!(md.rects.len(), 4);
        // One point per cell; every cell is half the normalized domain.
        for r in &md.rects {
            assert!((r.x1 - r.x0 - 0.5).abs() < 1e-6);
            assert!((r.y1 - r.y0 - 0.5).abs() < 1e-6);
        }
    }

    #[test]
    fn image_paths_extracted_from_column_and_constant() {
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![1.0, 2.0])),
            ("y".into(), Column::float(vec![1.0, 2.0])),
            (
                "img".into(),
                Column::str(vec!["a.png".into(), "b.png".into()]),
            ),
        ])
        .unwrap();
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "x");
        mapping.set(Aesthetic::Y, "y");
        mapping.set(Aesthetic::Image, "img");
        let spec = PlotSpec {
            data: Arc::new(data),
            mapping,
            layers: vec![Layer::new(Geom::new(GeomKind::Image))],
            ..PlotSpec::default()
        };
        let built = build(&spec).unwrap();
        let md = built.layers[0].panels[0].as_ref().unwrap();
        assert_eq!(md.image, vec!["a.png".to_string(), "b.png".to_string()]);

        // A constant image_path pads the source column.
        let data2 = Data::from_columns(vec![
            ("x".into(), Column::float(vec![1.0, 2.0])),
            ("y".into(), Column::float(vec![1.0, 2.0])),
        ])
        .unwrap();
        let mut mapping2 = Mapping::new();
        mapping2.set(Aesthetic::X, "x");
        mapping2.set(Aesthetic::Y, "y");
        mapping2.set(Aesthetic::Image, Value::Str("const.png".into()));
        let spec2 = PlotSpec {
            data: Arc::new(data2),
            mapping: mapping2,
            layers: vec![Layer::new(Geom::new(GeomKind::Image))],
            ..PlotSpec::default()
        };
        let built2 = build(&spec2).unwrap();
        let md2 = built2.layers[0].panels[0].as_ref().unwrap();
        assert_eq!(md2.image, vec!["const.png".to_string(); 2]);
    }

    #[test]
    fn annotation_only_plot_builds() {
        // A plot with image annotations but zero layers (the true-color
        // geom_raster path) builds and normalizes its annotation.
        let spec = PlotSpec {
            images: vec![ImageSpec {
                data: Arc::from(vec![0u8; 4]),
                xmin: -0.5,
                xmax: 2.5,
                ymin: -0.5,
                ymax: 1.5,
            }],
            ..PlotSpec::default()
        };
        let built = build(&spec).unwrap();
        assert_eq!(built.images.len(), 1);
    }

    #[test]
    fn matrix_cells_fill_slots() {
        // Matrix cells are contiguous (full slot) like raster cells.
        let built = build(&tile_spec(GeomKind::Matrix, matrix_data())).unwrap();
        let md = built.layers[0].panels[0].as_ref().unwrap();
        assert_eq!(md.rects.len(), 4);
        let slot = 1.0 / (2.0 * 2.2); // 2 levels, discrete expansion 0.6 per side
        for r in &md.rects {
            assert!((r.x1 - r.x0 - slot).abs() < 1e-12);
            assert!((r.y1 - r.y0 - slot).abs() < 1e-12);
        }
    }

    fn matrix_percent_spec(mapping: Mapping) -> PlotSpec {
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![0.0, 1.0])),
            ("y".into(), Column::float(vec![0.0, 0.0])),
            ("conf".into(), Column::float(vec![0.075, 0.85])),
        ])
        .unwrap();
        PlotSpec {
            data: Arc::new(data),
            mapping,
            layers: vec![Layer::new(Geom::new(GeomKind::Matrix))],
            ..PlotSpec::default()
        }
    }

    #[test]
    fn percent_after_stat_labels_fill_value() {
        // after_stat("percent") renders the fill value × 100, with float
        // noise rounded away (0.075 → "7.5%", not "7.500000000000001%").
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "x");
        mapping.set(Aesthetic::Y, "y");
        mapping.set(Aesthetic::Fill, "conf");
        mapping.set(Aesthetic::Label, AesSpec::AfterStat("percent".into()));
        let built = build(&matrix_percent_spec(mapping)).unwrap();
        let md = built.layers[0].panels[0].as_ref().unwrap();
        assert_eq!(md.label, vec!["7.5%", "85%"]);
    }

    #[test]
    fn percent_after_stat_dot_syntax_and_zero_negative() {
        // ..percent.. is the ..name.. spelling of the same after-stat;
        // 0 and negatives normalize (no "-0%", sign kept for negatives).
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![0.0, 1.0, 2.0])),
            ("y".into(), Column::float(vec![0.0, 0.0, 0.0])),
            ("conf".into(), Column::float(vec![0.0, -0.25, 1.0 / 3.0])),
        ])
        .unwrap();
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "x");
        mapping.set(Aesthetic::Y, "y");
        mapping.set(Aesthetic::Fill, "conf");
        mapping.set(Aesthetic::Label, AesSpec::parse("..percent.."));
        let spec = PlotSpec {
            data: Arc::new(data),
            mapping,
            layers: vec![Layer::new(Geom::new(GeomKind::Matrix))],
            ..PlotSpec::default()
        };
        let built = build(&spec).unwrap();
        let md = built.layers[0].panels[0].as_ref().unwrap();
        assert_eq!(md.label, vec!["0%", "-25%", "33.3%"]);
    }

    #[test]
    fn percent_after_stat_non_finite_renders_nothing() {
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![0.0, 1.0])),
            ("y".into(), Column::float(vec![0.0, 0.0])),
            ("conf".into(), Column::float(vec![f64::NAN, 0.5])),
        ])
        .unwrap();
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "x");
        mapping.set(Aesthetic::Y, "y");
        mapping.set(Aesthetic::Fill, "conf");
        mapping.set(Aesthetic::Label, AesSpec::AfterStat("percent".into()));
        let spec = PlotSpec {
            data: Arc::new(data),
            mapping,
            layers: vec![Layer::new(Geom::new(GeomKind::Matrix))],
            ..PlotSpec::default()
        };
        let built = build(&spec).unwrap();
        let md = built.layers[0].panels[0].as_ref().unwrap();
        assert_eq!(md.label, vec!["", "50%"]);
    }

    #[test]
    fn matrix_numeric_labels_format_values() {
        // aes(label="v") on a numeric column: matrix cells annotate the
        // formatted value; tile cells keep string labels (empty here).
        let built = {
            let mut mapping = Mapping::new();
            mapping.set(Aesthetic::X, "gx");
            mapping.set(Aesthetic::Y, "gy");
            mapping.set(Aesthetic::Fill, "v");
            mapping.set(Aesthetic::Label, "v");
            let spec = PlotSpec {
                data: Arc::new(matrix_data()),
                mapping,
                layers: vec![Layer::new(Geom::new(GeomKind::Matrix))],
                ..PlotSpec::default()
            };
            build(&spec).unwrap()
        };
        let md = built.layers[0].panels[0].as_ref().unwrap();
        assert_eq!(md.label, vec!["1", "2", "3", "4"]);

        // The tile geom keeps the historical behavior: numeric label
        // columns render nothing.
        let built = {
            let mut mapping = Mapping::new();
            mapping.set(Aesthetic::X, "gx");
            mapping.set(Aesthetic::Y, "gy");
            mapping.set(Aesthetic::Label, "v");
            let spec = PlotSpec {
                data: Arc::new(matrix_data()),
                mapping,
                layers: vec![Layer::new(Geom::new(GeomKind::Tile))],
                ..PlotSpec::default()
            };
            build(&spec).unwrap()
        };
        let md = built.layers[0].panels[0].as_ref().unwrap();
        assert_eq!(md.label, vec!["", "", "", ""]);
    }

    #[test]
    fn built_image_annotation_normalized() {
        // An annotation spanning the full [0,10]x[0,10] domain maps to
        // the full [0,1] normalized panel rectangle (expansion applied).
        let data = table_1_data();
        let mut spec = scatter_spec(data);
        spec.images.push(ImageSpec {
            data: Arc::from(vec![0u8; 4]),
            xmin: 1.0,
            xmax: 9.0,
            ymin: 1.0,
            ymax: 80.0,
        });
        let built = build(&spec).unwrap();
        assert_eq!(built.images.len(), 1);
        let im = &built.images[0];
        assert!((im.x0 - 0.05 / 1.1).abs() < 1e-9);
        assert!((im.x1 - 1.05 / 1.1).abs() < 1e-9);
        assert!((im.y0 - 0.05 / 1.1).abs() < 1e-9);
        assert!((im.y1 - 1.05 / 1.1).abs() < 1e-9);
    }
}
