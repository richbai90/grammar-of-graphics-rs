//! SVG, PNG, and PDF output encoding.

use super::*;

/// Render a built plot to an SVG string. With `physical`, the root tag
/// carries print units: `width`/`height` in pt (px × 72/96) plus a
/// viewBox in px, so the document renders identically in browsers but
/// embeds at `px/96` inch physical size.
pub fn render_svg(built: &BuiltPlot, physical: bool) -> GogResult<String> {
    let mut out = String::with_capacity(64 * 1024);
    {
        let root =
            SVGBackend::with_string(&mut out, (built.width, built.height)).into_drawing_area();
        draw_plot(&root, built, false, false)?;
    }
    if physical {
        out = tag_physical_units(&out, built.width, built.height)?;
    }
    Ok(out)
}

/// Rewrite the root tag's pixel `width`/`height` to pt (1 px = 0.75 pt).
/// The viewBox stays in px, so the rendering is unchanged.
fn tag_physical_units(svg: &str, width: u32, height: u32) -> GogResult<String> {
    let open = svg
        .find('>')
        .ok_or_else(|| GogError::Render("malformed svg".into()))?;
    let (root, rest) = svg.split_at(open + 1);
    let w_attr = format!("width=\"{width}\"");
    let h_attr = format!("height=\"{height}\"");
    if !root.contains(&w_attr) || !root.contains(&h_attr) {
        return Err(GogError::Render(
            "svg root is missing the expected pixel width/height attributes".into(),
        ));
    }
    let root = root.replace(&w_attr, &format!("width=\"{}pt\"", pt_size(width)));
    let root = root.replace(&h_attr, &format!("height=\"{}pt\"", pt_size(height)));
    let mut out = String::with_capacity(svg.len());
    out.push_str(&root);
    out.push_str(rest);
    Ok(out)
}

/// px → pt at the 96 dpi reference (0.75 pt per px).
fn pt_size(px: u32) -> f64 {
    px as f64 * 3.0 / 4.0
}

/// Render a built plot to PNG bytes at `dpi` raster density: the canvas
/// dims, text and layout scale by dpi/96 while the physical size stays
/// `px/96` inch (matplotlib print semantics). The PNG carries a pHYs
/// chunk with the density.
pub fn render_png(built: &BuiltPlot, dpi: u32) -> GogResult<Vec<u8>> {
    if dpi == 0 {
        return Err(GogError::Spec("dpi must be positive".into()));
    }
    let scale = dpi as f64 / REF_DPI;
    let scaled;
    let built: &BuiltPlot = if scale == 1.0 {
        built
    } else {
        let mut b = built.clone();
        b.width = scale_dim(built.width, scale)?;
        b.height = scale_dim(built.height, scale)?;
        b.theme = built.theme.scaled(scale);
        b.stroke_scale = scale;
        scaled = b;
        &scaled
    };
    render_png_at(built, dpi)
}

/// True when the theme's canvas cannot paint anything visible — a
/// blanked background or a fully transparent color. Such plots render
/// through the SVG (which carries the transparency natively) instead of
/// the RGB bitmap backend.
pub(crate) fn canvas_is_transparent(theme: &ThemeSpec) -> bool {
    theme.background().map_or(true, |c| c[3] <= 0.0)
}

/// Render at the built plot's exact pixel dims and tag the PNG with the
/// given density (used by figure composition, which pre-scales its
/// subplot dims, themes and stroke scales).
pub(crate) fn render_png_at(built: &BuiltPlot, dpi: u32) -> GogResult<Vec<u8>> {
    // A blanked (or fully transparent) canvas needs an alpha channel the
    // RGB bitmap pipeline cannot represent, so the plot renders through
    // its SVG — same drawing code, transparent margins preserved — and
    // rasterizes with resvg. Opaque canvases keep the fast bitmap path.
    if canvas_is_transparent(&built.theme) {
        let svg = render_svg(built, false)?;
        return rasterize_png(&svg, built.width, built.height, dpi);
    }
    let mut buf = vec![0u8; (built.width as usize) * (built.height as usize) * 3];
    let heavy = has_heavy_points(built);
    {
        let root =
            BitMapBackend::with_buffer(&mut buf, (built.width, built.height)).into_drawing_area();
        draw_plot(&root, built, heavy, true)?;
    }
    if heavy {
        stamp_heavy_points(&mut buf, built)?;
    }
    encode_png(buf, built.width, built.height, dpi)
}

/// Rasterize an SVG document at exactly `width` × `height` px into RGBA
/// PNG bytes tagged with the `dpi` density. Used for transparent-canvas
/// PNG output: plotters' bitmap backend has no alpha pixel format, but
/// the SVG rendering carries every fill's transparency.
pub(crate) fn rasterize_png(svg: &str, width: u32, height: u32, dpi: u32) -> GogResult<Vec<u8>> {
    let mut options = resvg::usvg::Options::default();
    // Text shaping needs fonts: scan the system (usvg resolves the
    // generic "sans-serif"/"serif" families against fontdb).
    options.fontdb_mut().load_system_fonts();
    let tree = resvg::usvg::Tree::from_str(svg, &options)
        .map_err(|e| GogError::Render(format!("png svg parse: {e}")))?;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| GogError::Render(format!("png canvas {width}x{height}")))?;
    resvg::render(
        &tree,
        resvg::usvg::Transform::default(),
        &mut pixmap.as_mut(),
    );
    // tiny-skia stores premultiplied RGBA; the PNG encoder wants straight
    // alpha, so un-premultiply each channel against its own alpha.
    let mut straight = pixmap.take();
    for px in straight.chunks_exact_mut(4) {
        let a = px[3];
        if a < 255 {
            if a == 0 {
                px[..3].fill(0);
            } else {
                for c in &mut px[..3] {
                    *c = ((*c as u16 * 255 + a as u16 / 2) / a as u16) as u8;
                }
            }
        }
    }
    encode_png_rgba(straight, width, height, dpi)
}

/// Render a built plot to PDF bytes (vector): the SVG document is
/// converted with `svg2pdf` at the 96 dpi reference, so the page size is
/// `px/96` inch (the same physical size the SVG carries via `physical`
/// units) while text stays embedded as selectable glyphs and shapes stay
/// true vectors. There is no dpi knob — PDF is resolution-independent.
pub fn render_pdf(built: &BuiltPlot) -> GogResult<Vec<u8>> {
    let svg = render_svg(built, false)?;
    svg_to_pdf(&svg)
}

/// Convert an SVG document (px units at the 96 dpi reference) to a
/// single-page PDF of `px/96` inch.
pub(crate) fn svg_to_pdf(svg: &str) -> GogResult<Vec<u8>> {
    let mut options = svg2pdf::usvg::Options::default();
    // Text shaping needs fonts: scan the system (usvg resolves the
    // generic "sans-serif"/"serif" families against fontdb).
    options.fontdb_mut().load_system_fonts();
    let tree = svg2pdf::usvg::Tree::from_str(svg, &options)
        .map_err(|e| GogError::Render(format!("pdf svg parse: {e}")))?;
    svg2pdf::to_pdf(
        &tree,
        svg2pdf::ConversionOptions::default(),
        // SVG px sizes are 96 dpi-referenced; the PDF page is measured in
        // points (72/inch), so px × 72/96 gives the exact physical size.
        svg2pdf::PageOptions {
            dpi: REF_DPI as f32,
        },
    )
    .map_err(|e| GogError::Render(format!("pdf convert: {e}")))
}

/// Encode RGB pixels as PNG through the `png` crate, tagging a pHYs
/// chunk with the pixel density (px per meter from dpi).
pub(crate) fn encode_png(rgb: Vec<u8>, width: u32, height: u32, dpi: u32) -> GogResult<Vec<u8>> {
    encode_png_buf(rgb, width, height, dpi, png::ColorType::Rgb)
}

/// Encode straight-alpha RGBA pixels as PNG, tagged like [`encode_png`].
fn encode_png_rgba(rgba: Vec<u8>, width: u32, height: u32, dpi: u32) -> GogResult<Vec<u8>> {
    encode_png_buf(rgba, width, height, dpi, png::ColorType::Rgba)
}

/// Shared PNG encoder: `color` selects the 3- or 4-channel encoding and
/// must match the buffer layout.
fn encode_png_buf(
    buf: Vec<u8>,
    width: u32,
    height: u32,
    dpi: u32,
    color: png::ColorType,
) -> GogResult<Vec<u8>> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        let ppm = (dpi as f64 * 39.3701).round() as u32;
        encoder.set_pixel_dims(Some(png::PixelDimensions {
            xppu: ppm,
            yppu: ppm,
            unit: png::Unit::Meter,
        }));
        let mut writer = encoder
            .write_header()
            .map_err(|e| GogError::Render(format!("png header: {e}")))?;
        writer
            .write_image_data(&buf)
            .map_err(|e| GogError::Render(format!("png encode: {e}")))?;
    }
    Ok(bytes)
}
