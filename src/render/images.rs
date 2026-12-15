//! Decode and draw raster images used by a plot.

use super::*;

/// Decoded images needed for one `draw_plot` call: per-row geom images
/// keyed by file path, and the decoded annotation images aligned with
/// `BuiltPlot.images`.
pub(super) struct ImageStore {
    pub(super) geom: HashMap<String, image::DynamicImage>,
    pub(super) annotations: Vec<image::DynamicImage>,
}

/// Decode every image the plot will draw once, up front.
pub(super) fn build_image_store(built: &BuiltPlot) -> GogResult<ImageStore> {
    let mut geom = HashMap::new();
    for layer in &built.layers {
        if layer.geom.kind != crate::geom::GeomKind::Image {
            continue;
        }
        for md in layer.panels.iter().flatten() {
            for path in &md.image {
                if path.is_empty() || geom.contains_key(path) {
                    continue;
                }
                let bytes = std::fs::read(path)
                    .map_err(|e| GogError::Render(format!("image read {path:?}: {e}")))?;
                geom.insert(path.clone(), decode_image(&bytes)?);
            }
        }
    }
    let annotations = built
        .images
        .iter()
        .map(|im| decode_image(&im.data))
        .collect::<GogResult<Vec<_>>>()?;
    Ok(ImageStore { geom, annotations })
}

/// Decode an encoded image (PNG/JPEG/GIF/BMP, auto-detected by content).
fn decode_image(bytes: &[u8]) -> GogResult<image::DynamicImage> {
    image::load_from_memory(bytes).map_err(|e| GogError::Render(format!("image decode: {e}")))
}

/// Resize an image to `w`×`h` and composite it (with layer alpha) over the
/// panel background, producing an RGB buffer for `BitMapElement`.
fn image_to_rgb(
    img: &image::DynamicImage,
    w: u32,
    h: u32,
    alpha: f64,
    bg: [u8; 3],
) -> GogResult<Vec<u8>> {
    let (w, h) = (w.max(1), h.max(1));
    let resized =
        image::imageops::resize(&img.to_rgba8(), w, h, image::imageops::FilterType::Triangle);
    let mut out = Vec::with_capacity((w * h * 3) as usize);
    let a = alpha.clamp(0.0, 1.0);
    for px in resized.pixels() {
        let [r, g, b, pa] = px.0;
        let pa = (pa as f64 / 255.0) * a;
        out.push((r as f64 * pa + bg[0] as f64 * (1.0 - pa)).round() as u8);
        out.push((g as f64 * pa + bg[1] as f64 * (1.0 - pa)).round() as u8);
        out.push((b as f64 * pa + bg[2] as f64 * (1.0 - pa)).round() as u8);
    }
    Ok(out)
}

/// Blit a decoded image into the drawing area at a top-left pixel position.
#[allow(clippy::too_many_arguments)]
pub(super) fn blit_image<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    img: &image::DynamicImage,
    left: i32,
    top: i32,
    w: u32,
    h: u32,
    alpha: f64,
    bg: [u8; 3],
) -> GogResult<()> {
    let buf = image_to_rgb(img, w, h, alpha, bg)?;
    let elem = BitMapElement::with_owned_buffer((left, top), (w, h), buf)
        .ok_or_else(|| GogError::Render("image buffer size mismatch".into()))?;
    panel.draw(&elem).map_err(backend_err)?;
    Ok(())
}
