//! Rendering for plot cells.

use super::*;

/// Tile/raster cells: fill-only rectangles from the cell rect geometry
/// (heatmaps and rasters have no stroke, only the fill scale).
pub(super) fn draw_tiles<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
) -> GogResult<()> {
    for i in 0..md.len().min(md.rects.len()) {
        let rect = &md.rects[i];
        // Clamp into the panel like the interval geoms do.
        let x0 = rect.x0.clamp(0.0, 1.0);
        let x1 = rect.x1.clamp(0.0, 1.0);
        let y0 = rect.y0.clamp(0.0, 1.0);
        let y1 = rect.y1.clamp(0.0, 1.0);
        let (ax0, ay0) = tf.point(x0, y0, pr);
        let (ax1, ay1) = tf.point(x1, y1, pr);
        let (left, right) = (ax0.min(ax1), ax0.max(ax1));
        let (top, bot) = (ay0.min(ay1), ay0.max(ay1));
        let fill = rgb(with_alpha(point_fill(md, i), point_alpha(md, i)));
        panel
            .draw(&Rectangle::new(
                [(left, top), (right, bot)],
                style_fill(fill),
            ))
            .map_err(backend_err)?;
    }
    Ok(())
}

/// Cell count above which a tile/raster layer renders through an offscreen
/// bitmap instead of one vector rectangle per cell: an image-sized raster
/// would otherwise emit hundreds of thousands of `<rect>` elements (tens of
/// MB of SVG) and a proportional render cost.
const HEAVY_TILES: usize = 4096;

/// True when a tile/raster/matrix layer holds enough cells to warrant the
/// offscreen bitmap path.
pub(super) fn is_heavy_tile_layer(layer: &BuiltLayer) -> bool {
    matches!(
        layer.geom.kind,
        crate::geom::GeomKind::Tile | crate::geom::GeomKind::Raster | crate::geom::GeomKind::Matrix
    ) && layer
        .panels
        .iter()
        .flatten()
        .map(|md| md.rects.len())
        .sum::<usize>()
        > HEAVY_TILES
}

/// Render a dense tile/raster layer by rasterizing its cells into an
/// offscreen RGB buffer (pre-filled with the panel background) and blitting
/// it into the panel. On the SVG backend the bitmap is embedded directly,
/// keeping the document size independent of the cell count.
pub(super) fn draw_tiles_offscreen<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
    theme: &ThemeSpec,
) -> GogResult<()> {
    let (w, h) = (pr.w.max(1), pr.h.max(1));
    let len = w as usize * h as usize * 3;
    let bg = panel_bg_rgb(theme);
    let mut buf: Vec<u8> = bg.iter().copied().cycle().take(len).collect();
    {
        let offscreen = BitMapBackend::with_buffer(&mut buf, (w, h)).into_drawing_area();
        let local = PanelRect { x: 0, y: 0, w, h };
        draw_tiles(&offscreen, md, tf, &local)?;
        offscreen.present().map_err(backend_err)?;
    }
    let img = image::RgbImage::from_raw(w, h, buf)
        .ok_or_else(|| GogError::Render("tile buffer size mismatch".into()))?;
    blit_image(
        panel,
        &image::DynamicImage::ImageRgb8(img),
        pr.x,
        pr.y,
        w,
        h,
        1.0,
        bg,
    )
}

/// Per-row image stamps: each row's `image` aesthetic holds a file path;
/// the image is drawn centered at (x, y) with the `size` aesthetic as its
/// width in px, height from the aspect ratio, layer alpha applied.
pub(super) fn draw_images<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
    imgs: &ImageStore,
    theme: &ThemeSpec,
) -> GogResult<()> {
    if tf.is_polar() {
        return Ok(());
    }
    for i in 0..md.len() {
        if md.x[i].is_nan() || md.y[i].is_nan() {
            continue;
        }
        let Some(path) = md.image.get(i).filter(|p| !p.is_empty()) else {
            continue;
        };
        let Some(img) = imgs.geom.get(path) else {
            continue;
        };
        let w = point_size_for_image(md, i);
        let aspect = img.height().max(1) as f64 / img.width().max(1) as f64;
        let h = ((w as f64) * aspect) as u32;
        let (cx, cy) = tf.point(md.x[i], md.y[i], pr);
        blit_image(
            panel,
            img,
            cx - (w as i32) / 2,
            cy - (h as i32) / 2,
            w,
            h,
            point_alpha(md, i),
            panel_bg_rgb(theme),
        )?;
    }
    Ok(())
}

/// Image stamp width in px from the `size` aesthetic (default 48).
pub(super) fn point_size_for_image(md: &MappedData, i: usize) -> u32 {
    let s = md.size.get(i).copied().unwrap_or(48.0).clamp(4.0, 512.0);
    (s as u32).max(1)
}

/// Boxplot rendering: whiskers (full rect height), box (middle half), and
/// a median line at the rect middle (stat refinement comes in M5).
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_boxplot<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    left: i32,
    top: i32,
    right: i32,
    bot: i32,
    box_top: i32,
    box_bot: i32,
    fill: RGBAColor,
    color: RGBAColor,
    ss: f64,
) -> GogResult<()> {
    let mid = left + (right - left) / 2;
    // Whiskers.
    panel
        .draw(&PathElement::new(
            vec![(mid, top), (mid, bot)],
            style_stroke(color, stroke_w(1, ss)),
        ))
        .map_err(backend_err)?;
    // Box.
    panel
        .draw(&Rectangle::new(
            [(left, box_top), (right, box_bot)],
            style_fill(fill),
        ))
        .map_err(backend_err)?;
    panel
        .draw(&Rectangle::new(
            [(left, box_top), (right, box_bot)],
            style_stroke(color, stroke_w(1, ss)),
        ))
        .map_err(backend_err)?;
    // Median line.
    panel
        .draw(&PathElement::new(
            vec![
                (left, (box_top + box_bot) / 2),
                (right, (box_top + box_bot) / 2),
            ],
            style_stroke(color, stroke_w(2, ss)),
        ))
        .map_err(backend_err)?;
    Ok(())
}

/// Polar rectangle (bar → circle segment, paper §6.2).
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_polar_rect<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    md: &MappedData,
    tf: &PanelTransform,
    i: usize,
    pr: &PanelRect,
    fill: RGBAColor,
    color: RGBAColor,
    ss: f64,
) -> GogResult<()> {
    let rect = &md.rects[i];
    let PanelTransform::Polar {
        theta_is_x,
        start,
        direction,
    } = tf
    else {
        return Ok(());
    };
    let (t0, t1, r0, r1) = if *theta_is_x {
        (rect.x0, rect.x1, rect.y0, rect.y1)
    } else {
        (rect.y0, rect.y1, rect.x0, rect.x1)
    };
    let a0 = *start + *direction * t0 * std::f64::consts::TAU;
    let a1 = *start + *direction * t1 * std::f64::consts::TAU;
    let pts = arc_segment(pr, a0, a1, r0, r1);
    panel
        .draw(&Polygon::new(pts.clone(), style_fill(fill)))
        .map_err(backend_err)?;
    // Polygon always fills its style color (plotters behavior), so
    // outlines go through a path element instead.
    let mut outline = pts;
    outline.push(outline[0]);
    panel
        .draw(&PathElement::new(
            outline,
            style_stroke(color, stroke_w(1, ss)),
        ))
        .map_err(backend_err)
}

/// Polygon points of an arc segment (pie slice with inner radius).
pub(super) fn arc_segment(pr: &PanelRect, a0: f64, a1: f64, r0: f64, r1: f64) -> Vec<(i32, i32)> {
    let cx = pr.x as f64 + pr.w as f64 / 2.0;
    let cy = pr.y as f64 + pr.h as f64 / 2.0;
    let r_max = pr.w.min(pr.h) as f64 / 2.0;
    let steps = 24.max(((a1 - a0).abs() / std::f64::consts::TAU * 128.0) as usize);
    let rr0 = r0 * r_max;
    let rr1 = r1 * r_max;
    let mut pts = Vec::with_capacity(2 * steps + 2);
    for k in 0..=steps {
        let a = a0 + (a1 - a0) * k as f64 / steps as f64;
        pts.push(((cx + rr1 * a.cos()) as i32, (cy - rr1 * a.sin()) as i32));
    }
    for k in (0..=steps).rev() {
        let a = a0 + (a1 - a0) * k as f64 / steps as f64;
        pts.push(((cx + rr0 * a.cos()) as i32, (cy - rr0 * a.sin()) as i32));
    }
    pts
}
