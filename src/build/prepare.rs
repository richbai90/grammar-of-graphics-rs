//! Prepare layer data, mappings, and scales for the build pipeline.

use super::*;

/// Axis titles: explicit label > scale title > mapped variable name.
pub(super) fn effective_labels(spec: &PlotSpec, works: &[LayerWork]) -> PlotLabels {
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

pub(super) fn var_name_for(works: &[LayerWork], aes: Aesthetic) -> Option<String> {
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
pub(super) fn validate_mapping(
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
pub(super) fn domain_kind_of(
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
pub(super) fn build_scale_table(spec: &PlotSpec, works: &[LayerWork]) -> GogResult<ScaleSet> {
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
pub(super) fn materialize(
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

pub(super) fn transform_column(col: &Column, t: &Transform) -> GogResult<Column> {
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
pub(super) fn resolve_stat_params(
    work: &LayerWork,
    stat: StatKind,
    scales: &ScaleSet,
) -> StatParams {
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
pub(super) fn subset_for_panel(materialized: &Data, panel: &Panel) -> GogResult<Data> {
    if panel.rows.len() == materialized.nrows() {
        Ok(materialized.clone())
    } else {
        materialized.gather(&panel.rows)
    }
}

/// Stage 4: train every scale on every layer's every panel (paper §2.2:
/// each scale is trained on every faceted dataset).
pub(super) fn train_scales(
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
