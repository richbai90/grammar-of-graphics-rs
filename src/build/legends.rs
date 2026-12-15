//! Plot legends preparation.

use super::*;

/// Legends for the non-position scales actually used (paper Fig. 7).
pub(super) fn build_legends(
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
