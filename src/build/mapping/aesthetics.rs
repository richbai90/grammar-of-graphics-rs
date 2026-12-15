//! Map aesthetic values to visual properties.

use super::*;

/// Map one position aesthetic to normalized panel units.
pub(super) fn map_position(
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
pub(super) fn map_color(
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

pub(super) fn map_shape(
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

pub(super) fn map_linetype(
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

pub(super) fn map_size(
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

pub(super) fn map_alpha(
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
pub(super) fn assign_groups(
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
