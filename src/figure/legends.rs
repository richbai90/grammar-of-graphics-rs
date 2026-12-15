//! Combine compatible legends across figure panels.

use super::*;

/// Relative tolerance for gathered-scale comparison: values within this
/// fraction of the larger magnitude (at least 1.0) count as equal, so
/// floating point noise between identical pipelines never blocks
/// gathering.
const GATHER_EPS: f64 = 1e-9;

fn values_close(a: f64, b: f64) -> bool {
    (a - b).abs() <= GATHER_EPS * a.abs().max(b.abs()).max(1.0)
}

fn rgba_close(a: &crate::scale::Rgba, b: &crate::scale::Rgba) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| values_close(*x, *y))
}

fn stops_close(a: &[(f64, crate::scale::Rgba)], b: &[(f64, crate::scale::Rgba)]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|((p1, c1), (p2, c2))| values_close(*p1, *p2) && rgba_close(c1, c2))
}

/// Continuous legends match when everything but the labels is equal and
/// the domain endpoints agree within floating point tolerance (the labels
/// are textual renderings of those endpoints and may still differ);
/// discrete legends must match exactly.
fn legends_equivalent(a: &Legend, b: &Legend) -> bool {
    match (a, b) {
        (
            Legend::Continuous {
                title: t1,
                geom: g1,
                low: l1,
                high: h1,
                stops: s1,
                min_val: lo1,
                max_val: hi1,
                ..
            },
            Legend::Continuous {
                title: t2,
                geom: g2,
                low: l2,
                high: h2,
                stops: s2,
                min_val: lo2,
                max_val: hi2,
                ..
            },
        ) => {
            t1 == t2
                && g1 == g2
                && rgba_close(l1, l2)
                && rgba_close(h1, h2)
                && stops_close(s1, s2)
                && values_close(*lo1, *lo2)
                && values_close(*hi1, *hi2)
        }
        _ => a == b,
    }
}

/// Collect one legend per gathered aesthetic from the subplots, requiring
/// the scales to match within floating point tolerance — gathered scales
/// are never normalized. The gathered legends are removed from the
/// subplots (the figure draws a single unified column).
pub(super) fn gather_legends(
    built: &mut [BuiltPlot],
    gather: &[Aesthetic],
) -> GogResult<Vec<Legend>> {
    let mut collected = Vec::with_capacity(gather.len());
    for aes in gather {
        let name = aes.name();
        let reference = built
            .first()
            .and_then(|b| b.legends.iter().find(|l| l.aesthetic() == *aes))
            .cloned();
        let Some(reference) = reference else {
            return Err(GogError::Spec(format!(
                "figure cannot gather {name}: subplot 1 has no {name} scale"
            )));
        };
        for (i, b) in built.iter().enumerate().skip(1) {
            let Some(legend) = b.legends.iter().find(|l| l.aesthetic() == *aes) else {
                return Err(GogError::Spec(format!(
                    "figure cannot gather {name}: subplot {} has no {name} scale",
                    i + 1
                )));
            };
            if !legends_equivalent(legend, &reference) {
                return Err(GogError::Spec(format!(
                    "figure cannot gather {name}: subplot {}'s scale differs from subplot 1's \
                     (limits, breaks, labels, palette and trained range must match within \
                     floating point tolerance; gathered scales are never normalized)",
                    i + 1
                )));
            }
        }
        collected.push(reference);
    }
    for b in built.iter_mut() {
        b.legends.retain(|l| !gather.contains(&l.aesthetic()));
    }
    Ok(collected)
}

/// A synthesized empty plot carrying only the unified legends, rendered
/// as the figure's legend column (reusing the full legend machinery).
pub(super) fn legend_carrier(
    legends: Vec<Legend>,
    width: u32,
    height: u32,
    theme: ThemeSpec,
) -> BuiltPlot {
    BuiltPlot {
        panels: Vec::new(),
        layout: (1, 1),
        layers: Vec::new(),
        scales: ScaleSet::default(),
        legends,
        coord: Coord::Cartesian,
        facet: Facet::None,
        labels: PlotLabels::default(),
        legend: LegendSpec::default(),
        images: Vec::new(),
        width,
        height,
        theme,
        stroke_scale: 1.0,
    }
}
