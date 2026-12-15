//! Plot mapping preparation.

use super::*;

mod aesthetics;
use aesthetics::*;

/// Resolve the column backing an aesthetic in a stat-output dataset:
/// after-stat variables first, then the aesthetic-named column.
pub(super) fn resolve_column<'a>(
    out: &'a Data,
    mapping: &Mapping,
    aes: Aesthetic,
) -> Option<&'a Column> {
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
pub(super) fn map_data(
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
