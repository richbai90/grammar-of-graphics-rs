//! Fast rasterization of dense point layers.

use super::*;

/// Total points in one point-geom layer across panels.
pub(super) fn layer_point_count(built: &BuiltPlot, li: usize) -> usize {
    built.layers[li]
        .panels
        .iter()
        .flatten()
        .map(|md| md.len())
        .sum()
}

/// A heavy point layer: big enough for the manual fast path, cartesian
/// coords, and fully opaque (no blending needed).
pub(super) fn is_heavy_layer(built: &BuiltPlot, li: usize) -> bool {
    if !matches!(built.coord, Coord::Cartesian | Coord::SemiLog { .. })
        || built.layers[li].geom.kind != crate::geom::GeomKind::Point
    {
        return false;
    }
    if layer_point_count(built, li) < HEAVY_POINTS {
        return false;
    }
    built.layers[li]
        .panels
        .iter()
        .flatten()
        .all(|md| md.alpha.iter().all(|&a| a >= 0.999))
}

/// True when at least one layer qualifies for the manual fast path.
pub(super) fn has_heavy_points(built: &BuiltPlot) -> bool {
    (0..built.layers.len()).any(|li| is_heavy_layer(built, li))
}

/// Rasterize heavy point layers directly into the RGB buffer, honoring the
/// mapped marker shape (same geometry as [`draw_glyph`]).
pub(super) fn stamp_heavy_points(buf: &mut [u8], built: &BuiltPlot) -> GogResult<()> {
    let (w, _h) = (built.width as usize, built.height as usize);
    let panels = compute_layout(built);
    let ss = built.stroke_scale;
    // Glyph masks are cached across points: a dense layer almost always
    // repeats one (shape, radius, stroke) triple, so the per-shape
    // rasterization runs once and stamping is a tight offset blit.
    let mut cached: Option<(MarkerShape, i32, u32)> = None;
    let mut mask: Vec<(i32, i32)> = Vec::new();
    for li in 0..built.layers.len() {
        if !is_heavy_layer(built, li) {
            continue;
        }
        for (pi, md) in built.layers[li].panels.iter().enumerate() {
            let Some(md) = md else { continue };
            let Some(pr) = panels.get(pi) else { continue };
            let tf = panel_transform(built, pr);
            let px0 = pr.x;
            let py0 = pr.y;
            let px1 = pr.x + pr.w as i32;
            let py1 = pr.y + pr.h as i32;
            for i in 0..md.len() {
                if md.x[i].is_nan() || md.y[i].is_nan() {
                    continue;
                }
                let (x, y) = tf.point(md.x[i], md.y[i], pr);
                if x < px0 || x >= px1 || y < py0 || y >= py1 {
                    continue;
                }
                let c = point_color(md, i);
                let fill = point_fill(md, i);
                // Bitmap fills paint the color channels solid regardless of
                // alpha, so any positive fill alpha means a filled glyph
                // (same branch draw_glyph takes); alpha 0 strokes instead.
                let filled = fill[3] > 0.0;
                let (r, g, b) = if filled {
                    (
                        (fill[0] * 255.0) as u8,
                        (fill[1] * 255.0) as u8,
                        (fill[2] * 255.0) as u8,
                    )
                } else {
                    (
                        (c[0] * 255.0) as u8,
                        (c[1] * 255.0) as u8,
                        (c[2] * 255.0) as u8,
                    )
                };
                let rad = point_size(md, i).max(0.7) as i32;
                if rad <= 1 {
                    let idx = (y as usize * w + x as usize) * 3;
                    buf[idx] = r;
                    buf[idx + 1] = g;
                    buf[idx + 2] = b;
                    continue;
                }
                let shape = md.shape.get(i).copied().unwrap_or(MarkerShape::Circle);
                let stroke = match shape {
                    // Cross is a stroked polyline regardless of fill.
                    MarkerShape::Cross => stroke_w(2, ss),
                    _ if filled => 0,
                    _ => stroke_w(1, ss),
                };
                let key = (shape, rad, stroke);
                if cached != Some(key) {
                    mask = glyph_stamp(shape, rad as f64, stroke);
                    cached = Some(key);
                }
                for &(dx, dy) in &mask {
                    let xx = x + dx;
                    let yy = y + dy;
                    if xx < px0 || xx >= px1 || yy < py0 || yy >= py1 {
                        continue;
                    }
                    let idx = (yy as usize * w + xx as usize) * 3;
                    buf[idx] = r;
                    buf[idx + 1] = g;
                    buf[idx + 2] = b;
                }
            }
        }
    }
    Ok(())
}

/// Vertex `k` (0..10) of the star polygon relative to its center, matching
/// [`draw_glyph`]: outer vertices at radius `2r`, inner at `r`.
pub(super) fn star_vertex(k: usize, r: f64) -> (f64, f64) {
    let ang = -std::f64::consts::FRAC_PI_2 + k as f64 * std::f64::consts::PI / 5.0;
    let rad = if k.is_multiple_of(2) { 2.0 * r } else { r };
    (rad * ang.cos(), -rad * ang.sin())
}

/// Pixel offsets covering one marker glyph for the heavy-point stamp,
/// mirroring [`draw_glyph`]'s geometry at radius `r`: a filled body when
/// `stroke` is 0, otherwise the boundary ring between the shape dilated
/// and eroded by `stroke / 2`. Cross is the stroked polyline. Built once
/// per (shape, radius, stroke) and blitted for every point.
pub(super) fn glyph_stamp(shape: MarkerShape, r: f64, stroke: u32) -> Vec<(i32, i32)> {
    let mut pts = Vec::new();
    if shape == MarkerShape::Cross {
        let hw = (stroke as f64 / 2.0).max(0.5);
        let segs = [[(-r, -r), (r, r)], [(r, r), (r, -r)], [(r, -r), (-r, r)]];
        let ext = (r + hw).ceil() as i32;
        for dy in -ext..=ext {
            for dx in -ext..=ext {
                let (px, py) = (dx as f64, dy as f64);
                let mut hit = false;
                for &[a, b] in &segs {
                    let (ax, ay) = a;
                    let (bx, by) = b;
                    let (vx, vy) = (bx - ax, by - ay);
                    let t = ((px - ax) * vx + (py - ay) * vy) / (vx * vx + vy * vy);
                    let t = t.clamp(0.0, 1.0);
                    let (ex, ey) = (ax + t * vx - px, ay + t * vy - py);
                    if ex * ex + ey * ey <= hw * hw {
                        hit = true;
                        break;
                    }
                }
                if hit {
                    pts.push((dx, dy));
                }
            }
        }
        return pts;
    }
    // Interior test at radius `rad`: every vertex is an r-multiple of the
    // unit glyph, so one test yields both the filled body (radius r) and
    // the stroked ring (radii r ± stroke/2).
    let inside = |dx: f64, dy: f64, rad: f64| -> bool {
        match shape {
            MarkerShape::Circle => dx * dx + dy * dy <= rad * rad,
            MarkerShape::Square => dx.abs() <= rad && dy.abs() <= rad,
            // Top vertex (0, -2r), base corners (±r, r): rows widen
            // linearly toward the base.
            MarkerShape::Triangle => {
                dy >= -2.0 * rad && dy <= rad && 3.0 * dx.abs() <= dy + 2.0 * rad
            }
            MarkerShape::Diamond => 2.0 * dx.abs() + dy.abs() <= 2.0 * rad,
            // Star: even-odd test against the 10-vertex polygon.
            MarkerShape::Star => {
                let mut hit = false;
                let mut j = 9;
                for k in 0..10 {
                    let (x1, y1) = star_vertex(j, rad);
                    let (x2, y2) = star_vertex(k, rad);
                    if (y1 > dy) != (y2 > dy) && dx < (x2 - x1) * (dy - y1) / (y2 - y1) + x1 {
                        hit = !hit;
                    }
                    j = k;
                }
                hit
            }
            MarkerShape::Cross => false,
        }
    };
    let hw = stroke as f64 / 2.0;
    let (r_out, r_in) = if stroke == 0 {
        (r, f64::NAN) // filled: nothing is eroded away
    } else {
        (r + hw, r - hw)
    };
    let (h_ext, v_ext) = match shape {
        MarkerShape::Triangle | MarkerShape::Diamond => (r_out, 2.0 * r_out),
        MarkerShape::Star => (2.0 * r_out, 2.0 * r_out),
        _ => (r_out, r_out),
    };
    for dy in -(v_ext.ceil() as i32)..=(v_ext.ceil() as i32) {
        for dx in -(h_ext.ceil() as i32)..=(h_ext.ceil() as i32) {
            let (fx, fy) = (dx as f64, dy as f64);
            if !inside(fx, fy, r_out) {
                continue;
            }
            if !r_in.is_nan() && inside(fx, fy, r_in) {
                continue;
            }
            pts.push((dx, dy));
        }
    }
    pts
}
