use std::collections::HashMap;

use plotters::coord::Shift;
use plotters::element::BitMapElement;
use plotters::prelude::*;
use plotters::style::text_anchor::{HPos, Pos, VPos};

use crate::build::{BuiltLayer, BuiltPlot, Legend, LegendEntry, MappedData};
use crate::coord::{Coord, ThetaAxis};
use crate::error::{GogError, GogResult};
use crate::facet::Facet;
use crate::mapping::Aesthetic;
use crate::scale::{LineType, MarkerShape, Rgba, guide_breaks};
#[cfg(test)]
use crate::theme::ChromeColor;
use crate::theme::ThemeSpec;

/// Reference density: a dpi of 96 reproduces today's output exactly.
const REF_DPI: f64 = 96.0;

/// Scale a hardcoded stroke width by the plot's stroke scale, clamped to
/// ≥ 1 px.
fn stroke_w(w: u32, scale: f64) -> u32 {
    ((w as f64 * scale).round().max(1.0)) as u32
}

/// Scale a pixel dimension, rejecting overflow (dpi² pixel growth is
/// bounded by the dpi cap in the bindings).
fn scale_dim(v: u32, scale: f64) -> GogResult<u32> {
    let out = v as f64 * scale;
    if !out.is_finite() || out > u32::MAX as f64 {
        return Err(GogError::Spec(format!(
            "scaled canvas dimension overflows: {v} × {scale}"
        )));
    }
    Ok((out.round().max(1.0)) as u32)
}

/// Resolve the theme's panel background as an sRGB triple for the
/// offscreen RGB buffers (image blits, dense tile rasterization).
/// A blanked or fully transparent panel fill resolves to white in RGB
/// buffers (they cannot represent transparency; SVG output skips the
/// fill entirely).
fn panel_bg_rgb(theme: &ThemeSpec) -> [u8; 3] {
    let [r, g, b, _] = theme
        .panel_bg()
        .map(|c| if c[3] <= 0.0 { [1.0, 1.0, 1.0, 1.0] } else { c })
        .unwrap_or([1.0, 1.0, 1.0, 1.0]);
    [
        (r * 255.0).round() as u8,
        (g * 255.0).round() as u8,
        (b * 255.0).round() as u8,
    ]
}
const GEOM_DEFAULT_COLOR: Rgba = [0.35, 0.35, 0.35, 1.0];

/// The historical canvas color; opaque bitmap renders (the RGB backend
/// cannot represent transparency) fall back to it for a blanked or fully
/// transparent background. Transparent-canvas PNGs render through the
/// SVG instead and never reach the fallback.
const CANVAS_WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];

fn rgb(c: Rgba) -> RGBAColor {
    RGBAColor(
        (c[0] * 255.0) as u8,
        (c[1] * 255.0) as u8,
        (c[2] * 255.0) as u8,
        c[3],
    )
}

fn style_fill(c: RGBAColor) -> ShapeStyle {
    ShapeStyle {
        color: c,
        filled: true,
        stroke_width: 1,
    }
}

fn style_stroke(c: RGBAColor, w: u32) -> ShapeStyle {
    ShapeStyle {
        color: c,
        filled: false,
        stroke_width: w,
    }
}

/// Decoded images needed for one `draw_plot` call: per-row geom images
/// keyed by file path, and the decoded annotation images aligned with
/// `BuiltPlot.images`.
struct ImageStore {
    geom: HashMap<String, image::DynamicImage>,
    annotations: Vec<image::DynamicImage>,
}

/// Decode every image the plot will draw once, up front.
fn build_image_store(built: &BuiltPlot) -> GogResult<ImageStore> {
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
fn blit_image<DB: DrawingBackend>(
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

/// Panel pixel rect.
#[derive(Debug, Clone, Copy)]
struct PanelRect {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

/// Colorbar width in px: a value ≤ 1.0 is a fraction of the figure width,
/// above 1.0 absolute px (truncated).
fn colorbar_width_px(built: &BuiltPlot) -> i32 {
    let w = built.legend.width;
    if w <= 1.0 {
        ((w * built.width as f64).round() as i32).max(1)
    } else {
        (w.trunc() as i32).max(1)
    }
}

/// Colorbar height in px, same dual-unit rule as the width (fraction of
/// the figure height when ≤ 1.0).
fn colorbar_height_px(built: &BuiltPlot) -> i32 {
    let h = built.legend.height;
    if h <= 1.0 {
        ((h * built.height as f64).round() as i32).max(20)
    } else {
        (h.trunc() as i32).max(20)
    }
}

/// Width of the legend column reserved beside the panels: zero when there
/// are no legends or the scheme hides them, otherwise the minimum column
/// widened when a custom colorbar width needs more room.
fn legend_column_w(built: &BuiltPlot) -> u32 {
    if built.legends.is_empty() || built.legend.scheme == crate::build::LegendScheme::Hidden {
        return 0;
    }
    built
        .theme
        .metrics()
        .legend_min_w
        .max(colorbar_width_px(built) as u32 + 60)
}

/// Tick label margin in px: the theme override, else the historical
/// 6 px gap between the panel edge and the tick labels.
fn tick_label_margin_px(theme: &ThemeSpec) -> i32 {
    theme
        .tick_label_margin
        .map(|v| v.round().max(0.0) as i32)
        .unwrap_or(6)
}

/// How much an explicit tick label margin adds to (or removes from)
/// the axis band reservations and the axis title offsets: the
/// historical bands are sized for the 6 px default.
fn tick_label_margin_delta(theme: &ThemeSpec) -> i32 {
    tick_label_margin_px(theme) - 6
}

/// Compute the overall layout from the built plot.
fn compute_layout(built: &BuiltPlot) -> Vec<PanelRect> {
    let m = built.theme.metrics();
    let (ncols, nrows) = built.layout;
    let ncols = ncols.max(1);
    let nrows = nrows.max(1);

    let legend_w = legend_column_w(built);

    let title_h = if built.labels.title.is_some() {
        m.title_h
    } else {
        m.margin / 2
    };
    let strip_h = if built.panels.len() > 1 && !built.panels.iter().all(|p| p.labels.is_empty()) {
        m.strip_h
    } else {
        0
    };
    // Axis reservations shrink when there is nothing to draw (empty
    // breaks or blank titles), so narrow canvases keep their panels
    // readable — critical for figure subplot cells.
    let x_ticks = built
        .scales
        .get(Aesthetic::X)
        .map(|s| !guide_breaks(s).is_empty())
        .unwrap_or(false);
    let y_ticks = built
        .scales
        .get(Aesthetic::Y)
        .map(|s| !guide_breaks(s).is_empty())
        .unwrap_or(false);
    let non_empty = |l: &Option<String>| l.as_deref().is_some_and(|t| !t.is_empty());
    let tick_slot = 8;
    let tlm_delta = tick_label_margin_delta(&built.theme);
    let y_band = if y_ticks {
        (m.axis_tick_w as i32 + tlm_delta).max(tick_slot)
    } else {
        tick_slot
    };
    let x_band = if x_ticks {
        (m.axis_label_h as i32 + tlm_delta).max(tick_slot)
    } else {
        tick_slot
    };
    let left = (m.margin as i32 + y_band)
        + if non_empty(&built.labels.y) {
            m.axis_title_w as i32
        } else {
            tick_slot
        }
        + if built.legend.scheme == crate::build::LegendScheme::Left {
            legend_w as i32
        } else {
            0
        };
    let right = built.width as i32
        - m.margin as i32
        - if built.legend.scheme == crate::build::LegendScheme::Left {
            0
        } else {
            legend_w as i32
        };
    let top = m.margin as i32 + title_h as i32;
    let bottom = built.height as i32
        - m.margin as i32
        - x_band
        - if non_empty(&built.labels.x) {
            m.axis_title_h as i32
        } else {
            tick_slot
        };

    let grid_w = (right - left).max(50) as u32;
    // Strip labels take room above the panel rows.
    let grid_h = ((bottom - top) - strip_h as i32).max(50) as u32;
    let pw = ((grid_w - m.panel_gap * (ncols as u32 - 1)) / ncols as u32).max(10);
    let ph = ((grid_h - m.panel_gap * (nrows as u32 - 1)) / nrows as u32).max(10);

    (0..built.panels.len())
        .map(|i| {
            let r = built.panels[i].row as u32;
            let c = built.panels[i].col as u32;
            PanelRect {
                x: left + ((pw + m.panel_gap) * c) as i32,
                y: top + strip_h as i32 + ((ph + m.panel_gap) * r) as i32,
                w: pw,
                h: ph,
            }
        })
        .collect()
}

/// Points beyond this threshold use the manual pixel fast path on the
/// bitmap backend (plotters' per-element cost dominates for huge scatters).
const HEAVY_POINTS: usize = 100_000;

fn draw_plot<DB: DrawingBackend>(
    root: &DrawingArea<DB, Shift>,
    built: &BuiltPlot,
    skip_heavy_points: bool,
    opaque_canvas: bool,
) -> GogResult<()> {
    // Canvas behind the margins and axis chrome (theme `background`).
    // A blanked background leaves SVG transparent, but an opaque bitmap
    // buffer starts black, so it must fill white — otherwise black axis
    // text and ticks vanish into the canvas (PNG has no alpha channel).
    // A fully transparent background color resolves the same way.
    let canvas = built
        .theme
        .background()
        .map(|c| {
            if opaque_canvas && c[3] <= 0.0 {
                CANVAS_WHITE
            } else {
                c
            }
        })
        .or_else(|| opaque_canvas.then_some(CANVAS_WHITE));
    if let Some(bg) = canvas {
        root.fill(&rgb(bg)).map_err(backend_err)?;
    }

    let theme = &built.theme;
    let family = theme.family.as_str();
    let m = theme.metrics();
    let text_c = rgb(theme.text().unwrap_or([0.0, 0.0, 0.0, 0.0])); // blanked text renders transparent
    let panels = compute_layout(built);
    let imgs = build_image_store(built)?;

    // Title.
    if let Some(title) = &built.labels.title {
        let style = (family, theme.title_size())
            .into_text_style(&root.dim_in_pixel())
            .pos(Pos::new(HPos::Center, VPos::Top))
            .color(&text_c);
        root.draw(&Text::new(
            title.clone(),
            ((root.dim_in_pixel().0 as i32) / 2, m.margin as i32),
            style,
        ))
        .map_err(backend_err)?;
    }

    // Panels: background + grid + geoms, drawn in absolute coordinates.
    for (pi, pr) in panels.iter().enumerate() {
        draw_panel(root, built, pi, pr, skip_heavy_points, opaque_canvas, &imgs)?;
    }

    // Facet strip labels: grid puts column labels on top and row labels on
    // the right (ggplot2 style); wrap joins all labels above the panel.
    if built.panels.len() > 1 {
        let (row_vars, col_vars) = match &built.facet {
            Facet::Grid { rows, cols } => (rows.len(), cols.len()),
            _ => (0, 0),
        };
        let is_grid = row_vars > 0 || col_vars > 0;
        for (pi, pr) in panels.iter().enumerate() {
            let labels = &built.panels[pi].labels;
            if labels.is_empty() {
                continue;
            }
            if is_grid && row_vars > 0 && col_vars > 0 && labels.len() >= 2 {
                // Labels are ordered [row..., col...].
                let (row_labels, col_labels) = labels.split_at(row_vars.min(labels.len()));
                let col_style = (family, theme.strip_text_size())
                    .into_text_style(&root.dim_in_pixel())
                    .pos(Pos::new(HPos::Center, VPos::Bottom))
                    .color(&text_c);
                root.draw(&Text::new(
                    col_labels.join(" "),
                    (pr.x + (pr.w as i32) / 2, pr.y - 2),
                    col_style,
                ))
                .map_err(backend_err)?;
                let row_style = (family, theme.strip_text_size())
                    .into_text_style(&root.dim_in_pixel())
                    .pos(Pos::new(HPos::Left, VPos::Center))
                    .color(&text_c);
                root.draw(&Text::new(
                    row_labels.join(" "),
                    (pr.x + pr.w as i32 + 4, pr.y + (pr.h as i32) / 2),
                    row_style,
                ))
                .map_err(backend_err)?;
            } else {
                let style = (family, theme.strip_text_size())
                    .into_text_style(&root.dim_in_pixel())
                    .pos(Pos::new(HPos::Center, VPos::Bottom))
                    .color(&text_c);
                root.draw(&Text::new(
                    labels.join(" "),
                    (pr.x + (pr.w as i32) / 2, pr.y - 2),
                    style,
                ))
                .map_err(backend_err)?;
            }
        }
    }

    draw_axes(root, built, &panels)?;

    if !built.legends.is_empty() {
        draw_legends(root, built)?;
    }

    Ok(())
}

fn draw_panel<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    built: &BuiltPlot,
    pi: usize,
    pr: &PanelRect,
    skip_heavy_points: bool,
    opaque_canvas: bool,
    imgs: &ImageStore,
) -> GogResult<()> {
    let ss = built.stroke_scale;
    // Panel background (theme `panel_bg`); blanked themes skip the fill.
    // On opaque bitmaps a fully transparent fill is skipped too — the
    // canvas below shows through, which is what transparency means there
    // (plotters' bitmap fill ignores alpha and would paint black).
    let panel_fill = built
        .theme
        .panel_bg()
        .filter(|c| !(opaque_canvas && c[3] <= 0.0));
    if let Some(bg) = panel_fill {
        panel
            .draw(&Rectangle::new(
                [(pr.x, pr.y), (pr.x + pr.w as i32, pr.y + pr.h as i32)],
                style_fill(rgb(bg)),
            ))
            .map_err(backend_err)?;
    }

    // Grid lines from scale breaks (theme `grid`; white on the grey
    // panel by default). A blanked grid draws nothing, and so does a
    // zero `grid_size` (the theme's gridline thickness override; unset
    // keeps the historical 1 px stroke at the render density).
    let grid_w = match built.theme.grid_size {
        Some(v) => v.round().max(0.0) as u32,
        None => stroke_w(1, ss),
    };
    let grid = (grid_w > 0)
        .then(|| built.theme.grid().map(|c| style_stroke(rgb(c), grid_w)))
        .flatten();
    if let Some(grid) = grid {
        for (aes, vertical) in [(Aesthetic::X, true), (Aesthetic::Y, false)] {
            if let Some(scale) = built.scales.get(aes) {
                for brk in guide_breaks(scale) {
                    let off = (brk.pos * if vertical { pr.w } else { pr.h } as f64) as i32;
                    if vertical {
                        let x = pr.x + off;
                        panel
                            .draw(&Rectangle::new(
                                [(x, pr.y), (x + grid_w as i32, pr.y + pr.h as i32)],
                                grid,
                            ))
                            .map_err(backend_err)?;
                    } else {
                        let y = pr.y + pr.h as i32 - off;
                        panel
                            .draw(&Rectangle::new(
                                [(pr.x, y), (pr.x + pr.w as i32, y + grid_w as i32)],
                                grid,
                            ))
                            .map_err(backend_err)?;
                    }
                }
            }
        }
    }

    let tf = panel_transform(built, pr);
    // Image annotations sit under every layer (ggplot2 annotation
    // semantics: annotation_raster below the data).
    if !built.images.is_empty() {
        for (im, img) in built.images.iter().zip(&imgs.annotations) {
            let (ax0, ay0) = tf.point(im.x0, im.y0, pr);
            let (ax1, ay1) = tf.point(im.x1, im.y1, pr);
            let (left, right) = (ax0.min(ax1), ax0.max(ax1));
            let (top, bot) = (ay0.min(ay1), ay0.max(ay1));
            blit_image(
                panel,
                img,
                left,
                top,
                (right - left).max(1) as u32,
                (bot - top).max(1) as u32,
                1.0,
                panel_bg_rgb(&built.theme),
            )?;
        }
    }
    for (li, layer) in built.layers.iter().enumerate() {
        if skip_heavy_points && is_heavy_layer(built, li) {
            continue;
        }
        if let Some(md) = layer.panels.get(pi).and_then(|p| p.as_ref()) {
            draw_layer(panel, layer, md, &tf, pr, imgs, &built.theme, ss)?;
        }
    }
    Ok(())
}

/// Total points in one point-geom layer across panels.
fn layer_point_count(built: &BuiltPlot, li: usize) -> usize {
    built.layers[li]
        .panels
        .iter()
        .flatten()
        .map(|md| md.len())
        .sum()
}

/// A heavy point layer: big enough for the manual fast path, cartesian
/// coords, and fully opaque (no blending needed).
fn is_heavy_layer(built: &BuiltPlot, li: usize) -> bool {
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
fn has_heavy_points(built: &BuiltPlot) -> bool {
    (0..built.layers.len()).any(|li| is_heavy_layer(built, li))
}

/// Rasterize heavy point layers directly into the RGB buffer, honoring the
/// mapped marker shape (same geometry as [`draw_glyph`]).
fn stamp_heavy_points(buf: &mut [u8], built: &BuiltPlot) -> GogResult<()> {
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
fn star_vertex(k: usize, r: f64) -> (f64, f64) {
    let ang = -std::f64::consts::FRAC_PI_2 + k as f64 * std::f64::consts::PI / 5.0;
    let rad = if k.is_multiple_of(2) { 2.0 * r } else { r };
    (rad * ang.cos(), -rad * ang.sin())
}

/// Pixel offsets covering one marker glyph for the heavy-point stamp,
/// mirroring [`draw_glyph`]'s geometry at radius `r`: a filled body when
/// `stroke` is 0, otherwise the boundary ring between the shape dilated
/// and eroded by `stroke / 2`. Cross is the stroked polyline. Built once
/// per (shape, radius, stroke) and blitted for every point.
fn glyph_stamp(shape: MarkerShape, r: f64, stroke: u32) -> Vec<(i32, i32)> {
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

/// Coordinate mapping for a panel: normalized units → pixel offsets inside
/// the panel rect. Polar coords reshape positions AND geoms (paper §3.3);
/// the semi-log coord applies a log transform at DRAW time (paper §6.3:
/// "transformations with the coord system occur as the very last step, and
/// they affect the geoms: a straight line becomes a curve").
#[derive(Debug, Clone, Copy)]
enum PanelTransform {
    Cartesian,
    Polar {
        theta_is_x: bool,
        start: f64,
        direction: f64,
    },
    /// Draw-time log on one or both axes: normalized position p recovers
    /// the data value v = lo + p·span, then re-normalizes through log(v).
    LogCartesian {
        log_x: bool,
        log_y: bool,
        lo_lin_x: f64,
        span_lin_x: f64,
        lo_log_x: f64,
        span_log_x: f64,
        lo_lin_y: f64,
        span_lin_y: f64,
        lo_log_y: f64,
        span_log_y: f64,
    },
}

fn panel_transform(built: &BuiltPlot, _pr: &PanelRect) -> PanelTransform {
    match built.coord {
        Coord::Cartesian => PanelTransform::Cartesian,
        Coord::Polar {
            theta,
            start,
            direction,
            ..
        } => PanelTransform::Polar {
            theta_is_x: theta == ThetaAxis::X,
            start: start.to_radians(),
            direction,
        },
        Coord::SemiLog { log_x, log_y, base } => {
            let lb = base.ln();
            let (lo_x, hi_x) = built
                .scales
                .get(Aesthetic::X)
                .map(|s| s.range())
                .unwrap_or((0.0, 1.0));
            let (lo_y, hi_y) = built
                .scales
                .get(Aesthetic::Y)
                .map(|s| s.range())
                .unwrap_or((0.0, 1.0));
            let loggable_x = log_x && lo_x > 0.0 && hi_x > lo_x;
            let loggable_y = log_y && lo_y > 0.0 && hi_y > lo_y;
            PanelTransform::LogCartesian {
                log_x,
                log_y,
                lo_lin_x: lo_x,
                span_lin_x: hi_x - lo_x,
                lo_log_x: if loggable_x { lb } else { 0.0 },
                span_log_x: if loggable_x { hi_x.ln() - lb } else { 1.0 },
                lo_lin_y: lo_y,
                span_lin_y: hi_y - lo_y,
                lo_log_y: if loggable_y { lb } else { 0.0 },
                span_log_y: if loggable_y { hi_y.ln() - lb } else { 1.0 },
            }
        }
    }
}

impl PanelTransform {
    /// Normalized panel units → absolute pixel coordinates (screen space,
    /// y down), inside `pr`.
    fn point(&self, nx: f64, ny: f64, pr: &PanelRect) -> (i32, i32) {
        let (w, h) = (pr.w, pr.h);
        match self {
            PanelTransform::Cartesian => (
                pr.x + (nx * w as f64) as i32,
                pr.y + h as i32 - (ny * h as f64) as i32,
            ),
            PanelTransform::Polar {
                theta_is_x,
                start,
                direction,
            } => {
                let (tp, rp) = if *theta_is_x { (nx, ny) } else { (ny, nx) };
                let theta = *start + *direction * tp * std::f64::consts::TAU;
                let r = rp * (w.min(h) as f64) / 2.0;
                let cx = pr.x as f64 + w as f64 / 2.0;
                let cy = pr.y as f64 + h as f64 / 2.0;
                ((cx + r * theta.cos()) as i32, (cy - r * theta.sin()) as i32)
            }
            PanelTransform::LogCartesian {
                log_x,
                log_y,
                lo_lin_x,
                span_lin_x,
                lo_log_x,
                span_log_x,
                lo_lin_y,
                span_lin_y,
                lo_log_y,
                span_log_y,
            } => {
                let mx = if *log_x && *span_lin_x > 0.0 {
                    let v = lo_lin_x + nx * span_lin_x;
                    if v > 0.0 {
                        ((v.ln() - lo_log_x) / span_log_x).clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                } else {
                    nx
                };
                let my = if *log_y && *span_lin_y > 0.0 {
                    let v = lo_lin_y + ny * span_lin_y;
                    if v > 0.0 {
                        ((v.ln() - lo_log_y) / span_log_y).clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                } else {
                    ny
                };
                (
                    pr.x + (mx * w as f64) as i32,
                    pr.y + h as i32 - (my * h as f64) as i32,
                )
            }
        }
    }

    fn is_polar(&self) -> bool {
        matches!(self, PanelTransform::Polar { .. })
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_layer<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    layer: &BuiltLayer,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
    imgs: &ImageStore,
    theme: &ThemeSpec,
    ss: f64,
) -> GogResult<()> {
    let kind = layer.geom.kind;
    match kind {
        crate::geom::GeomKind::Point => draw_points(panel, md, tf, pr, ss)?,
        crate::geom::GeomKind::Text => draw_texts(panel, md, tf, pr, theme)?,
        crate::geom::GeomKind::Path => draw_paths(panel, md, tf, pr, false, ss)?,
        crate::geom::GeomKind::Line => draw_paths(panel, md, tf, pr, true, ss)?,
        crate::geom::GeomKind::Polygon => draw_polygons(panel, md, tf, pr, ss)?,
        // Rectangle-cell renderings (heatmaps, rasters). Dense layers go
        // through an offscreen bitmap so SVG output stays small.
        crate::geom::GeomKind::Tile | crate::geom::GeomKind::Raster => {
            if is_heavy_tile_layer(layer) {
                draw_tiles_offscreen(panel, md, tf, pr, theme)?
            } else {
                draw_tiles(panel, md, tf, pr)?
            }
        }
        // Matrix: full-slot cells plus value annotations drawn centered
        // in each cell (labels survive the heavy bitmap path as text).
        crate::geom::GeomKind::Matrix => {
            if is_heavy_tile_layer(layer) {
                draw_tiles_offscreen(panel, md, tf, pr, theme)?
            } else {
                draw_tiles(panel, md, tf, pr)?
            }
            draw_matrix_labels(panel, md, tf, pr, theme)?;
        }
        crate::geom::GeomKind::Image => draw_images(panel, md, tf, pr, imgs, theme)?,
        // Interval renderings (paper Fig. 6) all read the rect geometry.
        crate::geom::GeomKind::Bar
        | crate::geom::GeomKind::Histogram
        | crate::geom::GeomKind::Boxplot
        | crate::geom::GeomKind::Errorbar
        | crate::geom::GeomKind::Ribbon => draw_intervals(panel, md, tf, pr, kind, ss)?,
    }
    Ok(())
}

fn point_color(md: &MappedData, i: usize) -> Rgba {
    md.color.get(i).copied().unwrap_or(GEOM_DEFAULT_COLOR)
}

fn point_fill(md: &MappedData, i: usize) -> Rgba {
    if !md.fill.is_empty() {
        md.fill[i]
    } else {
        point_color(md, i)
    }
}

fn point_alpha(md: &MappedData, i: usize) -> f64 {
    md.alpha.get(i).copied().unwrap_or(1.0).clamp(0.0, 1.0)
}

fn point_size(md: &MappedData, i: usize) -> f64 {
    md.size.get(i).copied().unwrap_or(3.5)
}

fn with_alpha(c: Rgba, a: f64) -> Rgba {
    [c[0], c[1], c[2], c[3] * a]
}

fn draw_points<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
    ss: f64,
) -> GogResult<()> {
    for i in 0..md.len() {
        if md.x[i].is_nan() || md.y[i].is_nan() {
            continue;
        }
        let (x, y) = tf.point(md.x[i], md.y[i], pr);
        let size = point_size(md, i).max(0.5);
        let color = rgb(with_alpha(point_color(md, i), point_alpha(md, i)));
        let fill = rgb(with_alpha(point_fill(md, i), point_alpha(md, i)));
        let shape = md.shape.get(i).copied().unwrap_or(MarkerShape::Circle);
        draw_glyph(panel, x, y, size, shape, color, fill, ss)?;
    }
    Ok(())
}

/// Draw one point glyph.
#[allow(clippy::too_many_arguments)]
fn draw_glyph<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    x: i32,
    y: i32,
    r: f64,
    shape: MarkerShape,
    color: RGBAColor,
    fill: RGBAColor,
    ss: f64,
) -> GogResult<()> {
    let r = r.max(1.0) as i32;
    // Filled glyph when fill alpha > 0, outline otherwise.
    let style = if fill.3 > 0.0 {
        style_fill(fill)
    } else {
        style_stroke(color, stroke_w(1, ss))
    };
    match shape {
        MarkerShape::Square => panel
            .draw(&Rectangle::new([(x - r, y - r), (x + r, y + r)], style))
            .map_err(backend_err)?,
        MarkerShape::Triangle => panel
            .draw(&Polygon::new(
                vec![(x, y - 2 * r), (x - r, y + r), (x + r, y + r)],
                style,
            ))
            .map_err(backend_err)?,
        MarkerShape::Diamond => panel
            .draw(&Polygon::new(
                vec![(x, y - 2 * r), (x + r, y), (x, y + 2 * r), (x - r, y)],
                style,
            ))
            .map_err(backend_err)?,
        MarkerShape::Cross => panel
            .draw(&PathElement::new(
                vec![
                    (x - r, y - r),
                    (x + r, y + r),
                    (x + r, y - r),
                    (x - r, y + r),
                ],
                style_stroke(color, stroke_w(2, ss)),
            ))
            .map_err(backend_err)?,
        MarkerShape::Star => {
            let pts: Vec<(i32, i32)> = (0..10)
                .map(|k| {
                    let ang = -std::f64::consts::FRAC_PI_2 + k as f64 * std::f64::consts::PI / 5.0;
                    let rad = if k % 2 == 0 { r as f64 * 2.0 } else { r as f64 };
                    (x as f64 + rad * ang.cos(), y as f64 - rad * ang.sin())
                })
                .map(|(fx, fy)| (fx as i32, fy as i32))
                .collect();
            panel.draw(&Polygon::new(pts, style)).map_err(backend_err)?;
        }
        // Default glyph: circle.
        MarkerShape::Circle => panel
            .draw(&Circle::new((x, y), r.max(1), style))
            .map_err(backend_err)?,
    }
    Ok(())
}

fn draw_texts<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
    theme: &ThemeSpec,
) -> GogResult<()> {
    for i in 0..md.len() {
        if md.x[i].is_nan() || md.y[i].is_nan() {
            continue;
        }
        let label = md.label.get(i).cloned().unwrap_or_default();
        if label.is_empty() {
            continue;
        }
        let (x, y) = tf.point(md.x[i], md.y[i], pr);
        // Explicit size= wins; otherwise the label defaults to the
        // theme's axis text size.
        let size = match md.size.get(i) {
            Some(&s) => (s.max(4.0) * 3.0) as u32,
            None => theme.axis_text_size() as u32,
        };
        let tc = rgb(point_color(md, i));
        let style = (theme.family.as_str(), size)
            .into_text_style(&panel.dim_in_pixel())
            .pos(Pos::new(HPos::Center, VPos::Center))
            .color(&tc);
        panel
            .draw(&Text::new(label, (x, y), style))
            .map_err(backend_err)?;
    }
    Ok(())
}

/// Matrix cell annotations: the label aesthetic drawn centered in each
/// cell, colored for contrast against the cell fill (white on dark
/// fills, black on light ones) so numbers stay readable on any palette.
/// The font shrinks with the cell so dense matrices keep labels inside
/// their cells.
fn draw_matrix_labels<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
    theme: &ThemeSpec,
) -> GogResult<()> {
    if !md.label.iter().any(|l| !l.is_empty()) {
        return Ok(());
    }
    for i in 0..md.len() {
        let label = md.label.get(i).cloned().unwrap_or_default();
        if label.is_empty() || md.x[i].is_nan() || md.y[i].is_nan() {
            continue;
        }
        let (x, y) = tf.point(md.x[i], md.y[i], pr);
        // Shrink toward the cell extent: a label must fit inside its
        // cell, so the cell's smaller pixel dimension bounds the size.
        let size = match md.rects.get(i) {
            Some(r) => {
                let cw = (r.x1 - r.x0).abs() * pr.w as f64;
                let ch = (r.y1 - r.y0).abs() * pr.h as f64;
                let fit = 0.6 * cw.min(ch);
                theme.axis_text_size().min(fit).max(4.0) as u32
            }
            None => theme.axis_text_size() as u32,
        };
        let tc = rgb(contrast_text_color(point_fill(md, i)));
        let style = (theme.family.as_str(), size)
            .into_text_style(&panel.dim_in_pixel())
            .pos(Pos::new(HPos::Center, VPos::Center))
            .color(&tc);
        panel
            .draw(&Text::new(label, (x, y), style))
            .map_err(backend_err)?;
    }
    Ok(())
}

/// Text color that reads on top of a fill: alpha-blend the fill against
/// white (the SVG background behind opaque strokes) and pick white text
/// on dark cells, black on light ones.
fn contrast_text_color(c: Rgba) -> Rgba {
    let blend = |ch: f64| ch * c[3] + (1.0 - c[3]);
    let luminance = 0.299 * blend(c[0]) + 0.587 * blend(c[1]) + 0.114 * blend(c[2]);
    if luminance > 0.5 {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        [1.0, 1.0, 1.0, 1.0]
    }
}

/// Path segments: points split by group; `sort_x` turns path into line.
fn draw_paths<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
    sort_x: bool,
    ss: f64,
) -> GogResult<()> {
    // Smooth layers carry an se band as rects: draw it under the line
    // (paper Fig. 13).
    if !md.rects.is_empty() {
        for rect in &md.rects {
            let (x0, y0) = tf.point(rect.x0, rect.y0, pr);
            let (x1, y1) = tf.point(rect.x1, rect.y1, pr);
            let c = if md.fill.is_empty() {
                point_color(md, 0)
            } else {
                md.fill[0]
            };
            let band = with_alpha(c, 0.25);
            panel
                .draw(&Rectangle::new(
                    [(x0.min(x1), y0.min(y1)), (x0.max(x1), y0.max(y1))],
                    style_fill(rgb(band)),
                ))
                .map_err(backend_err)?;
        }
    }
    let mut groups: std::collections::HashMap<u32, Vec<usize>> = std::collections::HashMap::new();
    for (i, g) in md.group.iter().enumerate() {
        groups.entry(*g).or_default().push(i);
    }
    let mut groups: Vec<(u32, Vec<usize>)> = groups.into_iter().collect();
    groups.sort_by_key(|(g, _)| *g);
    for (_, idxs) in groups {
        let mut idxs = idxs;
        if sort_x {
            idxs.sort_by(|&a, &b| {
                md.x[a]
                    .partial_cmp(&md.x[b])
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        if idxs.len() < 2 {
            continue;
        }
        let pts: Vec<(i32, i32)> = idxs
            .iter()
            .filter_map(|&i| {
                if md.x[i].is_nan() || md.y[i].is_nan() {
                    return None;
                }
                Some(tf.point(md.x[i], md.y[i], pr))
            })
            .collect();
        if pts.len() < 2 {
            continue;
        }
        let color_varies =
            !md.color.is_empty() && (1..idxs.len()).any(|k| md.color[idxs[k]] != md.color[idxs[0]]);
        if color_varies {
            for k in 1..idxs.len() {
                let c = rgb(with_alpha(
                    point_color(md, idxs[k]),
                    point_alpha(md, idxs[k]),
                ));
                panel
                    .draw(&PathElement::new(
                        vec![pts[k - 1], pts[k]],
                        style_stroke(c, stroke_w(2, ss)),
                    ))
                    .map_err(backend_err)?;
            }
        } else {
            let c = rgb(with_alpha(
                point_color(md, idxs[0]),
                point_alpha(md, idxs[0]),
            ));
            let lt = md.linetype.first().copied().unwrap_or(LineType::Solid);
            panel
                .draw(&PathElement::new(
                    pts,
                    style_stroke(dash_color(lt, c), stroke_w(2, ss)),
                ))
                .map_err(backend_err)?;
        }
    }
    Ok(())
}

/// plotters has no native dash patterns on Path; emulate non-solid
/// linetypes by lowering alpha and draw solid strokes otherwise.
fn dash_color(lt: LineType, c: RGBAColor) -> RGBAColor {
    match lt {
        LineType::Solid => c,
        _ => RGBAColor(c.0, c.1, c.2, c.3 * 0.8),
    }
}

fn draw_polygons<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
    ss: f64,
) -> GogResult<()> {
    let mut groups: std::collections::HashMap<u32, Vec<usize>> = std::collections::HashMap::new();
    for (i, g) in md.group.iter().enumerate() {
        groups.entry(*g).or_default().push(i);
    }
    let mut groups: Vec<(u32, Vec<usize>)> = groups.into_iter().collect();
    groups.sort_by_key(|(g, _)| *g);
    for (_, idxs) in groups {
        let pts: Vec<(i32, i32)> = idxs
            .iter()
            .filter_map(|&i| {
                if md.x[i].is_nan() || md.y[i].is_nan() {
                    return None;
                }
                Some(tf.point(md.x[i], md.y[i], pr))
            })
            .collect();
        if pts.len() < 3 {
            continue;
        }
        let fill = rgb(with_alpha(
            point_fill(md, idxs[0]),
            point_alpha(md, idxs[0]),
        ));
        let stroke = rgb(with_alpha(
            point_color(md, idxs[0]),
            point_alpha(md, idxs[0]),
        ));
        panel
            .draw(&Polygon::new(
                pts,
                ShapeStyle {
                    color: fill,
                    filled: true,
                    stroke_width: stroke_w(1, ss),
                },
            ))
            .map_err(backend_err)?;
        let _ = stroke;
    }
    Ok(())
}

/// Interval geoms (paper Fig. 6): bar, boxplot, error bar, ribbon — all
/// read the rect geometry produced by build.
fn draw_intervals<DB: DrawingBackend>(
    panel: &DrawingArea<DB, Shift>,
    md: &MappedData,
    tf: &PanelTransform,
    pr: &PanelRect,
    kind: crate::geom::GeomKind,
    ss: f64,
) -> GogResult<()> {
    for i in 0..md.len().min(md.rects.len()) {
        let rect = &md.rects[i];
        // Clamp into the panel (stack totals could exceed trained range).
        let clamped = crate::build::Rect {
            x0: rect.x0.clamp(0.0, 1.0),
            x1: rect.x1.clamp(0.0, 1.0),
            y0: rect.y0.clamp(0.0, 1.0),
            y1: rect.y1.clamp(0.0, 1.0),
        };
        let rect = &clamped;
        let fill = rgb(with_alpha(point_fill(md, i), point_alpha(md, i)));
        let color = rgb(with_alpha(point_color(md, i), point_alpha(md, i)));
        if kind == crate::geom::GeomKind::Errorbar {
            // Thin vertical line with caps.
            let (x0, y0) = tf.point((rect.x0 + rect.x1) / 2.0, rect.y0, pr);
            let (x1, y1) = tf.point((rect.x0 + rect.x1) / 2.0, rect.y1, pr);
            let (top, bot) = (y0.min(y1), y0.max(y1));
            panel
                .draw(&PathElement::new(
                    vec![(x0, top), (x1, bot)],
                    style_stroke(color, stroke_w(1, ss)),
                ))
                .map_err(backend_err)?;
            for cy in [top, bot] {
                panel
                    .draw(&Rectangle::new(
                        [(x0 - 5, cy), (x0 + 5, cy + 1)],
                        style_fill(color),
                    ))
                    .map_err(backend_err)?;
            }
            continue;
        }
        if tf.is_polar() {
            draw_polar_rect(panel, md, tf, i, pr, fill, color, ss)?;
            continue;
        }
        let (x0, y0) = tf.point(rect.x0, rect.y0, pr);
        let (x1, y1) = tf.point(rect.x1, rect.y1, pr);
        let (left, right) = (x0.min(x1), x0.max(x1));
        let (top, bot) = (y0.min(y1), y0.max(y1));
        if kind == crate::geom::GeomKind::Boxplot {
            let (by0, by1) = md.box_bounds.get(i).copied().unwrap_or((rect.y0, rect.y1));
            let (bt, bb) = tf.point((rect.x0 + rect.x1) / 2.0, by0, pr);
            let (_, bb2) = tf.point((rect.x0 + rect.x1) / 2.0, by1, pr);
            draw_boxplot(
                panel,
                left,
                top,
                right,
                bot,
                bt.min(bb2).max(top),
                bb.max(bb2).min(bot),
                fill,
                color,
                ss,
            )?;
        } else if kind == crate::geom::GeomKind::Ribbon {
            // Ribbon: fill only, no stroke.
            panel
                .draw(&Rectangle::new(
                    [(left, top), (right, bot)],
                    style_fill(fill),
                ))
                .map_err(backend_err)?;
        } else {
            // Bar: filled rect with outline.
            panel
                .draw(&Rectangle::new(
                    [(left, top), (right, bot)],
                    style_fill(fill),
                ))
                .map_err(backend_err)?;
            panel
                .draw(&Rectangle::new(
                    [(left, top), (right, bot)],
                    style_stroke(color, stroke_w(1, ss)),
                ))
                .map_err(backend_err)?;
        }
    }
    Ok(())
}

/// Tile/raster cells: fill-only rectangles from the cell rect geometry
/// (heatmaps and rasters have no stroke, only the fill scale).
fn draw_tiles<DB: DrawingBackend>(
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
fn is_heavy_tile_layer(layer: &BuiltLayer) -> bool {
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
fn draw_tiles_offscreen<DB: DrawingBackend>(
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
fn draw_images<DB: DrawingBackend>(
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
fn point_size_for_image(md: &MappedData, i: usize) -> u32 {
    let s = md.size.get(i).copied().unwrap_or(48.0).clamp(4.0, 512.0);
    (s as u32).max(1)
}

/// Boxplot rendering: whiskers (full rect height), box (middle half), and
/// a median line at the rect middle (stat refinement comes in M5).
#[allow(clippy::too_many_arguments)]
fn draw_boxplot<DB: DrawingBackend>(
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
fn draw_polar_rect<DB: DrawingBackend>(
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
fn arc_segment(pr: &PanelRect, a0: f64, a1: f64, r0: f64, r1: f64) -> Vec<(i32, i32)> {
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

/// Axes: tick marks + labels on the outer edges (shared across panels,
/// ggplot2 style), axis titles.
fn draw_axes<DB: DrawingBackend>(
    root: &DrawingArea<DB, Shift>,
    built: &BuiltPlot,
    panels: &[PanelRect],
) -> GogResult<()> {
    if panels.is_empty() {
        return Ok(());
    }
    let theme = &built.theme;
    let family = theme.family.as_str();
    let m = theme.metrics();
    let text_c = rgb(theme.text().unwrap_or([0.0, 0.0, 0.0, 0.0])); // blanked text renders transparent
    let ss = built.stroke_scale;
    // Tick marks share the chrome text color; blanked text removes them.
    // `axis_tick_length`/`axis_tick_size` override the length and
    // thickness in px (either 0 removes the marks); unset keeps the
    // historical 4 px length and 2 px stroke at the render density.
    let tick_len = match theme.axis_tick_length {
        Some(v) => v.round().max(0.0) as i32,
        None => 4,
    };
    let tick_w = match theme.axis_tick_size {
        Some(v) => v.round().max(0.0) as i32,
        None => stroke_w(2, ss).max(1) as i32,
    };
    let tlm = tick_label_margin_px(theme);
    let tlm_delta = tick_label_margin_delta(theme);
    let tick = (tick_len > 0 && tick_w > 0)
        .then(|| theme.text().map(|c| style_fill(rgb(c))))
        .flatten();
    let max_y = panels
        .iter()
        .map(|p| p.y + p.h as i32)
        .fold(i32::MIN, i32::max);
    let min_y = panels.iter().map(|p| p.y).fold(i32::MAX, i32::min);
    let max_x = panels
        .iter()
        .map(|p| p.x + p.w as i32)
        .fold(i32::MIN, i32::max);
    let min_x = panels.iter().map(|p| p.x).fold(i32::MAX, i32::min);

    let (ncols, _) = built.layout;
    let ncols = ncols.max(1);
    let pw = panels.first().map(|p| p.w).unwrap_or(0) + m.panel_gap;
    let mut columns: Vec<PanelRect> = Vec::new();
    for c in 0..ncols {
        let cx = panels.first().map(|p| p.x).unwrap_or(0) + ((pw * c as u32) as i32);
        if let Some(p) = panels
            .iter()
            .find(|p| p.x == cx && p.y + p.h as i32 == max_y)
        {
            columns.push(*p);
        }
    }
    // Axis lines along the outer panel edges (bottom edge for x, left
    // edge for y) in the chrome text color — the structural spines that
    // keep the axes readable on any panel or canvas background. Polar
    // coordinates map the axes onto the circle, so they draw no straight
    // lines. The theme's `axis_line_size` sets the bar thickness (0
    // removes the bars); unset keeps the historical 1 px stroke at the
    // render density (an explicit override is already density-scaled
    // through `ThemeSpec::scaled`).
    if !matches!(built.coord, Coord::Polar { .. }) {
        let bar_w = match theme.axis_line_size {
            Some(w) => w.round().max(0.0) as i32,
            None => stroke_w(1, ss).max(1) as i32,
        };
        if bar_w > 0
            && let Some(line) = theme.text().map(|c| style_fill(rgb(c)))
        {
            for col in &columns {
                root.draw(&Rectangle::new(
                    [(col.x, max_y), (col.x + col.w as i32, max_y + bar_w)],
                    line,
                ))
                .map_err(backend_err)?;
            }
            for p in panels.iter().filter(|p| p.x == min_x) {
                root.draw(&Rectangle::new(
                    [(min_x - bar_w, p.y), (min_x, p.y + p.h as i32)],
                    line,
                ))
                .map_err(backend_err)?;
            }
        }
    }

    if let Some(xscale) = built.scales.get(Aesthetic::X) {
        for col in &columns {
            for brk in guide_breaks(xscale) {
                let x = col.x + (brk.pos * col.w as f64) as i32;
                let style = (family, theme.axis_text_size())
                    .into_text_style(root)
                    .pos(Pos::new(HPos::Center, VPos::Top))
                    .color(&text_c);
                root.draw(&Text::new(brk.label, (x, max_y + tlm), style))
                    .map_err(backend_err)?;
                // Tick mark: a small filled dash extending below the
                // panel edge (a stroked zero-width rect renders as an
                // invisible hairline in browsers).
                if let Some(tick) = &tick {
                    root.draw(&Rectangle::new(
                        [
                            (x - tick_w / 2, max_y),
                            (x - tick_w / 2 + tick_w, max_y + tick_len),
                        ],
                        *tick,
                    ))
                    .map_err(backend_err)?;
                }
            }
        }
        if let Some(title) = &built.labels.x {
            let style = (family, theme.axis_title_size())
                .into_text_style(root)
                .pos(Pos::new(HPos::Center, VPos::Top))
                .color(&text_c);
            root.draw(&Text::new(
                title.clone(),
                (
                    (min_x + max_x) / 2,
                    max_y + m.axis_label_h as i32 + tlm_delta,
                ),
                style,
            ))
            .map_err(backend_err)?;
        }
    }

    if let Some(yscale) = built.scales.get(Aesthetic::Y) {
        if let Some(row) = panels.iter().find(|p| p.x == min_x) {
            for brk in guide_breaks(yscale) {
                let y = row.y + row.h as i32 - (brk.pos * row.h as f64) as i32;
                let style = (family, theme.axis_text_size())
                    .into_text_style(root)
                    .pos(Pos::new(HPos::Right, VPos::Center))
                    .color(&text_c);
                root.draw(&Text::new(brk.label, (min_x - tlm, y), style))
                    .map_err(backend_err)?;
                // Tick mark: a small filled dash extending left of the
                // panel edge (the y axis drew no marks before).
                if let Some(tick) = &tick {
                    root.draw(&Rectangle::new(
                        [
                            (min_x - tick_len, y - tick_w / 2),
                            (min_x, y - tick_w / 2 + tick_w),
                        ],
                        *tick,
                    ))
                    .map_err(backend_err)?;
                }
            }
        }
        if let Some(title) = &built.labels.y {
            let style = (family, theme.axis_title_size())
                .into_text_style(root)
                .pos(Pos::new(HPos::Center, VPos::Center))
                .color(&text_c);
            root.draw(&Text::new(
                title.clone(),
                (
                    min_x - m.axis_tick_w as i32 - 10 - tlm_delta,
                    (min_y + max_y) / 2,
                ),
                style,
            ))
            .map_err(backend_err)?;
        }
    }
    Ok(())
}

/// Legends on the right (paper Fig. 7: keys respond to geoms).
fn draw_legends<DB: DrawingBackend>(
    root: &DrawingArea<DB, Shift>,
    built: &BuiltPlot,
) -> GogResult<()> {
    if built.legend.scheme == crate::build::LegendScheme::Hidden {
        return Ok(());
    }
    let theme = &built.theme;
    let family = theme.family.as_str();
    let m = theme.metrics();
    let text_c = rgb(theme.text().unwrap_or([0.0, 0.0, 0.0, 0.0])); // blanked text renders transparent
    let total_w = root.dim_in_pixel().0 as i32;
    let x0 = match built.legend.scheme {
        crate::build::LegendScheme::Left => m.margin as i32 + 4,
        _ => total_w - legend_column_w(built) as i32 + 12,
    };
    let mut y = m.margin as i32 + m.title_h as i32;
    // Discrete legends stack from the top of the legend column.
    for legend in &built.legends {
        if let Legend::Discrete {
            title,
            geom,
            entries,
            ..
        } = legend
        {
            let style = (family, theme.legend_title_size())
                .into_text_style(root)
                .pos(Pos::new(HPos::Left, VPos::Top))
                .color(&text_c);
            root.draw(&Text::new(title.clone(), (x0, y), style))
                .map_err(backend_err)?;
            y += 20;
            for entry in entries {
                draw_legend_key(
                    root,
                    theme,
                    built.stroke_scale,
                    *geom,
                    x0 + 10,
                    y + 8,
                    entry,
                )?;
                let style = (family, theme.legend_text_size())
                    .into_text_style(root)
                    .pos(Pos::new(HPos::Left, VPos::Center))
                    .color(&text_c);
                root.draw(&Text::new(entry.label.clone(), (x0 + 28, y + 8), style))
                    .map_err(backend_err)?;
                y += 20;
            }
            y += 14;
        }
    }
    // Continuous legends (colorbars) share the vertical band over the
    // panel area. With a single colorbar the bar height is the configured
    // fraction of the total figure height, centered on the panel and
    // clamped into the panel span; multiple colorbars split the panel
    // span into slots.
    let continuous: Vec<&Legend> = built
        .legends
        .iter()
        .filter(|l| matches!(l, Legend::Continuous { .. }))
        .collect();
    if continuous.is_empty() {
        return Ok(());
    }
    let panels = compute_layout(built);
    let (panel_top, panel_bottom) = if panels.is_empty() {
        (
            m.margin as i32 + m.title_h as i32,
            built.height as i32 - m.margin as i32,
        )
    } else {
        (
            panels.iter().map(|p| p.y).fold(i32::MAX, i32::min),
            panels
                .iter()
                .map(|p| p.y + p.h as i32)
                .fold(i32::MIN, i32::max),
        )
    };
    let span = (panel_bottom - panel_top).max(60);
    let slot_h = span / continuous.len() as i32;
    let bar_w = colorbar_width_px(built);
    for (ci, legend) in continuous.iter().enumerate() {
        let Legend::Continuous {
            title,
            low,
            high,
            stops,
            min_label,
            max_label,
            ..
        } = legend
        else {
            continue;
        };
        let slot_top = panel_top + ci as i32 * slot_h;
        let slot_bot = if ci + 1 == continuous.len() {
            panel_top + span
        } else {
            slot_top + slot_h
        };
        let (bar_top, bar_bot, title_y) = if continuous.len() == 1 {
            let want = colorbar_height_px(built);
            let center = (panel_top + panel_bottom) / 2;
            let top = (center - want / 2).max(panel_top);
            let bot = (top + want).min(panel_bottom);
            if bot - top >= 20 {
                (top, bot, (top - 16).max(2))
            } else {
                (slot_top + 18, slot_bot - 2, slot_top)
            }
        } else {
            (slot_top + 18, slot_bot - 2, slot_top)
        };
        let style = (family, theme.legend_title_size())
            .into_text_style(root)
            .pos(Pos::new(HPos::Left, VPos::Top))
            .color(&text_c);
        root.draw(&Text::new(title.clone(), (x0, title_y), style))
            .map_err(backend_err)?;
        let bar_x = x0 + 10;
        for k in 0..bar_bot - bar_top {
            let t = k as f64 / (bar_bot - bar_top - 1).max(1) as f64;
            // Named schemes sample their multi-stop ramp; plain gradients
            // interpolate the two endpoints linearly in RGB.
            let c = if stops.is_empty() {
                lerp_color(*low, *high, t)
            } else {
                crate::scale::stops_at(stops, t)
            };
            root.draw(&Rectangle::new(
                [
                    (bar_x, bar_top + (bar_bot - bar_top) - 1 - k),
                    (bar_x + bar_w, bar_top + (bar_bot - bar_top) - k),
                ],
                style_fill(rgb(c)),
            ))
            .map_err(backend_err)?;
        }
        let cbs = theme.colorbar_text_size();
        let style_max = (family, cbs)
            .into_text_style(&root.dim_in_pixel())
            .pos(Pos::new(HPos::Left, VPos::Center))
            .color(&text_c);
        root.draw(&Text::new(
            max_label.clone(),
            (bar_x + bar_w + 4, bar_top + 5),
            style_max,
        ))
        .map_err(backend_err)?;
        let style_min = (family, cbs)
            .into_text_style(&root.dim_in_pixel())
            .pos(Pos::new(HPos::Left, VPos::Center))
            .color(&text_c);
        root.draw(&Text::new(
            min_label.clone(),
            (bar_x + bar_w + 4, bar_bot - 5),
            style_min,
        ))
        .map_err(backend_err)?;
    }
    Ok(())
}

fn lerp_color(low: Rgba, high: Rgba, t: f64) -> Rgba {
    [
        low[0] + (high[0] - low[0]) * t,
        low[1] + (high[1] - low[1]) * t,
        low[2] + (high[2] - low[2]) * t,
        1.0,
    ]
}

/// Legend key glyph responding to the geom kind (paper Fig. 7).
fn draw_legend_key<DB: DrawingBackend>(
    root: &DrawingArea<DB, Shift>,
    theme: &ThemeSpec,
    ss: f64,
    geom: crate::geom::GeomKind,
    x: i32,
    y: i32,
    entry: &LegendEntry,
) -> GogResult<()> {
    let color = rgb(entry.color);
    let fill = rgb(entry.fill);
    match geom {
        crate::geom::GeomKind::Text => {
            let style = (theme.family.as_str(), theme.legend_text_size())
                .into_text_style(root)
                .pos(Pos::new(HPos::Center, VPos::Center))
                .color(&color);
            root.draw(&Text::new("a".to_string(), (x + 4, y), style))
                .map_err(backend_err)?;
        }
        crate::geom::GeomKind::Path | crate::geom::GeomKind::Line => {
            root.draw(&PathElement::new(
                vec![(x - 6, y), (x + 10, y)],
                style_stroke(color, stroke_w(2, ss)),
            ))
            .map_err(backend_err)?;
        }
        crate::geom::GeomKind::Bar
        | crate::geom::GeomKind::Histogram
        | crate::geom::GeomKind::Tile
        | crate::geom::GeomKind::Raster
        | crate::geom::GeomKind::Matrix => {
            root.draw(&Rectangle::new(
                [(x - 6, y - 6), (x + 10, y + 6)],
                style_fill(fill),
            ))
            .map_err(backend_err)?;
            root.draw(&Rectangle::new(
                [(x - 6, y - 6), (x + 10, y + 6)],
                style_stroke(color, stroke_w(1, ss)),
            ))
            .map_err(backend_err)?;
        }
        crate::geom::GeomKind::Image => {
            root.draw(&Rectangle::new(
                [(x - 6, y - 5), (x + 10, y + 5)],
                style_fill(fill),
            ))
            .map_err(backend_err)?;
        }
        crate::geom::GeomKind::Polygon | crate::geom::GeomKind::Ribbon => {
            root.draw(&Rectangle::new(
                [(x - 6, y - 5), (x + 10, y + 5)],
                style_fill(fill),
            ))
            .map_err(backend_err)?;
        }
        crate::geom::GeomKind::Errorbar | crate::geom::GeomKind::Boxplot => {
            root.draw(&PathElement::new(
                vec![(x + 2, y - 6), (x + 2, y + 6)],
                style_stroke(color, stroke_w(1, ss)),
            ))
            .map_err(backend_err)?;
        }
        _ => {
            // Fixed-size key glyph regardless of mapped size.
            draw_glyph_named(root, x + 4, y, 5, entry.shape, color, fill, ss)?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_glyph_named<DB: DrawingBackend>(
    root: &DrawingArea<DB, Shift>,
    x: i32,
    y: i32,
    r: i32,
    shape: MarkerShape,
    color: RGBAColor,
    fill: RGBAColor,
    ss: f64,
) -> GogResult<()> {
    let style = style_fill(fill);
    let outline = style_stroke(color, stroke_w(1, ss));
    match shape {
        MarkerShape::Square => {
            root.draw(&Rectangle::new([(x - r, y - r), (x + r, y + r)], style))
                .map_err(backend_err)?;
            root.draw(&Rectangle::new([(x - r, y - r), (x + r, y + r)], outline))
                .map_err(backend_err)?;
        }
        MarkerShape::Triangle => {
            let pts = vec![(x, y - 2 * r), (x - r, y + r), (x + r, y + r)];
            root.draw(&Polygon::new(pts.clone(), style))
                .map_err(backend_err)?;
            let mut o = pts;
            o.push(o[0]);
            root.draw(&PathElement::new(o, outline))
                .map_err(backend_err)?;
        }
        MarkerShape::Diamond => {
            let pts = vec![(x, y - 2 * r), (x + r, y), (x, y + 2 * r), (x - r, y)];
            root.draw(&Polygon::new(pts.clone(), style))
                .map_err(backend_err)?;
            let mut o = pts;
            o.push(o[0]);
            root.draw(&PathElement::new(o, outline))
                .map_err(backend_err)?;
        }
        MarkerShape::Cross => root
            .draw(&PathElement::new(
                vec![
                    (x - r, y - r),
                    (x + r, y + r),
                    (x + r, y - r),
                    (x - r, y + r),
                ],
                style_stroke(color, stroke_w(2, ss)),
            ))
            .map_err(backend_err)?,
        MarkerShape::Star => {
            let pts: Vec<(i32, i32)> = (0..10)
                .map(|k| {
                    let ang = -std::f64::consts::FRAC_PI_2 + k as f64 * std::f64::consts::PI / 5.0;
                    let rad = if k % 2 == 0 { r as f64 * 2.0 } else { r as f64 };
                    (x as f64 + rad * ang.cos(), y as f64 - rad * ang.sin())
                })
                .map(|(fx, fy)| (fx as i32, fy as i32))
                .collect();
            root.draw(&Polygon::new(pts.clone(), style))
                .map_err(backend_err)?;
            let mut o = pts;
            o.push(o[0]);
            root.draw(&PathElement::new(o, outline))
                .map_err(backend_err)?;
        }
        MarkerShape::Circle => root
            .draw(&Circle::new((x, y), r, style))
            .map_err(backend_err)?,
    }
    Ok(())
}

fn backend_err(e: impl std::fmt::Display) -> GogError {
    GogError::Render(format!("{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::{PlotLabels, PlotSpec, build};
    use crate::data::{Column, Data};
    use crate::geom::Geom;
    use crate::layer::Layer;
    use crate::mapping::{Aesthetic, Mapping, Value};
    use std::sync::Arc;

    fn scatter_spec() -> PlotSpec {
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![1.0, 2.0, 3.0, 4.0, 5.0])),
            ("y".into(), Column::float(vec![2.0, 1.5, 3.3, 3.0, 4.8])),
            (
                "g".into(),
                Column::str(vec![
                    "a".into(),
                    "a".into(),
                    "b".into(),
                    "b".into(),
                    "a".into(),
                ]),
            ),
        ])
        .unwrap();
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "x");
        mapping.set(Aesthetic::Y, "y");
        PlotSpec {
            data: Arc::new(data),
            mapping,
            layers: vec![Layer::new(Geom::new(crate::geom::GeomKind::Point))],
            ..PlotSpec::default()
        }
    }

    #[test]
    fn svg_scatter_renders_elements() {
        let built = build(&scatter_spec()).unwrap();
        let svg = render_svg(&built, false).unwrap();
        assert!(svg.contains("<svg"));
        assert!(svg.contains("circle"));
        // Axis tick labels present (1..5 nice breaks).
        assert!(svg.contains("text"));
    }

    fn text_content(svg: &str, needle: &str) -> bool {
        // plotters writes text content on its own line: ">\ng\n</text>".
        svg.contains(&format!(">\n{needle}\n</text>"))
    }

    #[test]
    fn png_scatter_is_valid_png() {
        let built = build(&scatter_spec()).unwrap();
        let png = render_png(&built, 96).unwrap();
        // PNG magic + IHDR.
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        assert!(png.len() > 1000);
    }

    #[test]
    fn png_blank_background_still_shows_axes() {
        // A blanked background renders as a transparent RGBA PNG (the
        // plot rasterizes through its SVG, which carries the alpha) and
        // the axis chrome still draws opaque on top of it.
        let mut spec = scatter_spec();
        spec.theme.background = Some(ChromeColor::Blank);
        let built = build(&spec).unwrap();
        let png = render_png(&built, 96).unwrap();
        let color_type = image::load_from_memory(&png).unwrap().color();
        assert_eq!(
            color_type,
            image::ColorType::Rgba8,
            "a blanked canvas encodes an alpha channel"
        );
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        let (w, h) = (img.width(), img.height());
        // Canvas corners are fully transparent.
        let transparent = |x: u32, y: u32| {
            let p = img.get_pixel(x, y).0;
            p[3] == 0
        };
        assert!(transparent(1, 1), "top-left canvas pixel is transparent");
        assert!(
            transparent(w - 2, h - 2),
            "bottom-right canvas pixel is transparent"
        );
        // Axis chrome is visible: dark pixels exist below the panels (x
        // tick labels + axis title) and in the left margin (y tick
        // marks). The SVG rasterizer anti-aliases thin marks, so the
        // threshold accepts partial-coverage pixels rather than only
        // fully opaque ones. Layout at base 12: margin 18, axis title
        // 30, tick labels 26, tick marks 46.
        let dark_text = |band: (u32, u32, u32, u32), label: &str| {
            for y in band.1..band.3 {
                for x in band.0..band.2 {
                    let p = img.get_pixel(x, y).0;
                    if p[3] > 120 && p[0] < 120 && p[1] < 120 && p[2] < 120 {
                        return;
                    }
                }
            }
            panic!("no opaque dark axis text found in the {label} band");
        };
        let metrics = built.theme.metrics();
        let title_end = h - metrics.margin; // axis title band ends at the margin
        let labels_start = h - metrics.margin - metrics.axis_title_h - metrics.axis_label_h;
        dark_text((0, labels_start, w, title_end), "x tick/label band");
        // The left margin strip holds y tick marks and labels.
        dark_text((0, 0, metrics.axis_tick_w, h), "left tick strip");
        // The dark theme (background color set) keeps its dark canvas.
        let mut spec = scatter_spec();
        spec.theme.background = Some(ChromeColor::Spec("#101010".into()));
        let img = image::load_from_memory(&render_png(&build(&spec).unwrap(), 96).unwrap())
            .unwrap()
            .to_rgb8();
        let p = img.get_pixel(1, 1).0;
        assert!(p[0] < 30, "dark background canvas renders dark");
    }

    #[test]
    fn png_transparent_canvas_with_white_panel() {
        // The notebook scenario: a blanked canvas over a white panel —
        // the margins stay transparent while the panel renders opaque
        // white, so the figure floats over any document background.
        let mut spec = scatter_spec();
        spec.theme.background = Some(ChromeColor::Blank);
        spec.theme.panel_bg = Some(ChromeColor::Spec("#FFFFFF".into()));
        let built = build(&spec).unwrap();
        let png = render_png(&built, 96).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        let (w, h) = (img.width(), img.height());
        let p = img.get_pixel(1, 1).0;
        assert_eq!(p[3], 0, "canvas margin is transparent");
        // The panel occupies most of the canvas: fully opaque white
        // pixels must exist in quantity.
        let mut white = 0;
        let mut transparent = 0;
        for y in 0..h {
            for x in 0..w {
                let p = img.get_pixel(x, y).0;
                if p[3] == 0 {
                    transparent += 1;
                } else if p[3] == 255 && p[0] == 255 && p[1] == 255 && p[2] == 255 {
                    white += 1;
                }
            }
        }
        assert!(transparent > (w * h) / 20, "margins are transparent");
        assert!(white > (w * h) / 20, "panel renders opaque white");
    }

    #[test]
    fn png_opaque_canvas_keeps_the_rgb_fast_path() {
        // The default theme keeps the historical opaque RGB pipeline.
        let built = build(&scatter_spec()).unwrap();
        let png = render_png(&built, 96).unwrap();
        let img = image::load_from_memory(&png).unwrap();
        assert_eq!(img.color(), image::ColorType::Rgb8);
        let img = img.to_rgb8();
        let p = img.get_pixel(1, 1).0;
        assert!(p[0] > 250 && p[1] > 250 && p[2] > 250, "white canvas");
    }

    #[test]
    fn svg_tick_marks_render_on_both_axes() {
        // Tick marks are small filled chrome-colored dashes: x ticks hang
        // below the panel edge, y ticks stick out left of it. They must
        // stay visible on any background (a zero-width stroked rect —
        // the old x-tick form — renders as an invisible hairline).
        let built = build(&scatter_spec()).unwrap();
        let svg = render_svg(&built, false).unwrap();
        let count_marks = |w_max: u32, h_max: u32| -> usize {
            let mut n = 0;
            for chunk in svg.split("<rect").skip(1) {
                let tag = chunk.split("/>").next().unwrap_or("");
                let attr = |name: &str| -> Option<u32> {
                    let i = tag.find(name)?;
                    let rest = &tag[i + name.len()..];
                    let rest = rest.trim_start_matches(['=', '"']);
                    let end = rest.find('"')?;
                    rest[..end].parse::<u32>().ok()
                };
                let (Some(w), Some(h)) = (attr("width=\""), attr("height=\"")) else {
                    continue;
                };
                if w <= w_max && h <= h_max && tag.contains("fill=\"#000000\"") {
                    n += 1;
                }
            }
            n
        };
        // x ticks: ~2 wide × 4 tall; y ticks: ~4 wide × 2 tall.
        assert!(
            count_marks(3, 5) >= 3,
            "expected x-axis tick marks in the SVG"
        );
        assert!(
            count_marks(5, 3) >= 3,
            "expected y-axis tick marks in the SVG"
        );
    }

    #[test]
    fn svg_axis_lines_render_on_both_axes() {
        // The axis "spines": a 1px line along the bottom panel edge and
        // one along the left edge, in the chrome text color (black by
        // default) — visible even on a white/transparent background.
        let built = build(&scatter_spec()).unwrap();
        let svg = render_svg(&built, false).unwrap();
        let long_black = |horizontal: bool| -> bool {
            for chunk in svg.split("<rect").skip(1) {
                let tag = chunk.split("/>").next().unwrap_or("");
                if !tag.contains("fill=\"#000000\"") {
                    continue;
                }
                let num = |name: &str| -> Option<u32> {
                    let i = tag.find(name)?;
                    let rest = tag[i + name.len()..].trim_start_matches(['=', '"']);
                    let end = rest.find('"')?;
                    rest[..end].parse::<u32>().ok()
                };
                let (Some(w), Some(h)) = (num("width=\""), num("height=\"")) else {
                    continue;
                };
                if horizontal && h <= 2 && w >= 50 {
                    return true;
                }
                if !horizontal && w <= 2 && h >= 50 {
                    return true;
                }
            }
            false
        };
        assert!(long_black(true), "no x axis line (long thin black rect)");
        assert!(long_black(false), "no y axis line (tall thin black rect)");
    }

    /// The axis bars in an SVG: (width, height) of every long thin black
    /// rect (one per spine; tick marks are short and excluded).
    fn axis_bars(svg: &str) -> Vec<(u32, u32)> {
        let mut bars = Vec::new();
        for chunk in svg.split("<rect").skip(1) {
            let tag = chunk.split("/>").next().unwrap_or("");
            if !tag.contains("fill=\"#000000\"") {
                continue;
            }
            let num = |name: &str| -> Option<u32> {
                let i = tag.find(name)?;
                let rest = tag[i + name.len()..].trim_start_matches(['=', '"']);
                let end = rest.find('"')?;
                rest[..end].parse::<u32>().ok()
            };
            let (Some(w), Some(h)) = (num("width=\""), num("height=\"")) else {
                continue;
            };
            if (h <= 8 && w >= 50) || (w <= 8 && h >= 50) {
                bars.push((w, h));
            }
        }
        bars
    }

    #[test]
    fn svg_theme_axis_line_size_zero_removes_bars() {
        let mut spec = scatter_spec();
        spec.theme.axis_line_size = Some(0.0);
        let built = build(&spec).unwrap();
        let svg = render_svg(&built, false).unwrap();
        assert!(
            axis_bars(&svg).is_empty(),
            "axis_line_size=0 must remove the axis bars: {svg}"
        );
    }

    #[test]
    fn svg_theme_axis_line_size_sets_thickness() {
        let mut spec = scatter_spec();
        spec.theme.axis_line_size = Some(3.0);
        let built = build(&spec).unwrap();
        let svg = render_svg(&built, false).unwrap();
        let bars = axis_bars(&svg);
        assert!(
            bars.iter()
                .any(|&(w, h)| (h == 3 && w >= 50) || (w == 3 && h >= 50)),
            "axis_line_size=3 must draw 3px bars, got {bars:?}"
        );
    }

    /// Filled black tick marks: (width, height) pairs — small black
    /// rects (the bars are long, gridlines are white strokes).
    fn tick_marks(svg: &str) -> Vec<(u32, u32)> {
        let mut ticks = Vec::new();
        for chunk in svg.split("<rect").skip(1) {
            let tag = chunk.split("/>").next().unwrap_or("");
            if !tag.contains("fill=\"#000000\"") {
                continue;
            }
            let num = |name: &str| -> Option<u32> {
                let i = tag.find(name)?;
                let rest = tag[i + name.len()..].trim_start_matches(['=', '"']);
                let end = rest.find('"')?;
                rest[..end].parse::<u32>().ok()
            };
            let (Some(w), Some(h)) = (num("width=\""), num("height=\"")) else {
                continue;
            };
            if w <= 8 && h <= 8 {
                ticks.push((w, h));
            }
        }
        ticks
    }

    #[test]
    fn svg_theme_tick_size_and_length() {
        // Zero thickness (or zero length) removes the tick marks.
        for zero_field in ["axis_tick_size", "axis_tick_length"] {
            let mut spec = scatter_spec();
            match zero_field {
                "axis_tick_size" => spec.theme.axis_tick_size = Some(0.0),
                _ => spec.theme.axis_tick_length = Some(0.0),
            }
            let built = build(&spec).unwrap();
            let svg = render_svg(&built, false).unwrap();
            assert!(
                tick_marks(&svg).is_empty(),
                "{zero_field}=0 must remove the tick marks: {svg}"
            );
        }
        // A 5px tick thickness renders 5px-thick marks.
        let mut spec = scatter_spec();
        spec.theme.axis_tick_size = Some(5.0);
        let built = build(&spec).unwrap();
        let svg = render_svg(&built, false).unwrap();
        assert!(
            tick_marks(&svg)
                .iter()
                .any(|&(w, h)| (w, h) == (5, 4) || (w, h) == (4, 5)),
            "axis_tick_size=5 must draw 5px-thick marks"
        );
    }

    /// The panel background rect (w, h).
    fn panel_rect(svg: &str) -> (u32, u32) {
        for chunk in svg.split("<rect").skip(1) {
            let tag = chunk.split("/>").next().unwrap_or("");
            if !tag.contains("fill=\"#EBF0F5\"") {
                continue;
            }
            let num = |name: &str| -> Option<u32> {
                let i = tag.find(name)?;
                let rest = tag[i + name.len()..].trim_start_matches(['=', '"']);
                let end = rest.find('"')?;
                rest[..end].parse::<u32>().ok()
            };
            if let (Some(w), Some(h)) = (num("width=\""), num("height=\"")) {
                if w > 100 && h > 100 {
                    return (w, h);
                }
            }
        }
        (0, 0)
    }

    #[test]
    fn svg_theme_plot_margin_reserves_padding() {
        let default = panel_rect(&render_svg(&build(&scatter_spec()).unwrap(), false).unwrap());
        let mut spec = scatter_spec();
        spec.theme.plot_margin = Some(40.0);
        let padded = panel_rect(&render_svg(&build(&spec).unwrap(), false).unwrap());
        assert!(
            padded.0 < default.0 && padded.1 < default.1,
            "plot_margin=40 must shrink the panel on both axes: {default:?} -> {padded:?}"
        );
    }

    #[test]
    fn svg_theme_tick_label_margin_reserves_band() {
        let default = panel_rect(&render_svg(&build(&scatter_spec()).unwrap(), false).unwrap());
        // Both axis bands grow by the margin delta (6 -> 20): the panel
        // loses 14px of extent on both axes (the scatter has ticks on
        // both).
        let mut spec = scatter_spec();
        spec.theme.tick_label_margin = Some(20.0);
        let shifted = panel_rect(&render_svg(&build(&spec).unwrap(), false).unwrap());
        assert_eq!(
            shifted,
            (default.0 - 14, default.1 - 14),
            "both axis bands must grow by the tick label margin delta"
        );
    }

    #[test]
    fn svg_theme_grid_size() {
        // Zero thickness removes the gridlines (white strokes).
        let mut spec = scatter_spec();
        spec.theme.grid_size = Some(0.0);
        let built = build(&spec).unwrap();
        let svg = render_svg(&built, false).unwrap();
        assert!(
            !svg.contains("stroke=\"#FFFFFF\""),
            "grid_size=0 must remove the gridlines: {svg}"
        );
        // Default keeps them.
        let built = build(&scatter_spec()).unwrap();
        let svg = render_svg(&built, false).unwrap();
        assert!(svg.contains("stroke=\"#FFFFFF\""));
    }

    #[test]
    fn svg_colored_points_and_legend() {
        let mut spec = scatter_spec();
        spec.mapping.set(Aesthetic::Color, "g");
        let built = build(&spec).unwrap();
        let svg = render_svg(&built, false).unwrap();
        assert!(svg.contains("<svg"));
        // Legend title from the variable name.
        assert!(text_content(&svg, "g"));
    }

    #[test]
    fn svg_bar_identity() {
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
            layers: vec![
                Layer::new(Geom::new(crate::geom::GeomKind::Bar))
                    .with_stat(crate::stat::StatKind::Identity),
            ],
            ..PlotSpec::default()
        };
        let built = build(&spec).unwrap();
        let svg = render_svg(&built, false).unwrap();
        assert!(svg.contains("rect"));
    }

    #[test]
    fn svg_faceted_two_panels() {
        let mut spec = scatter_spec();
        spec.mapping.set(Aesthetic::Color, "g");
        spec.facet = crate::facet::Facet::Wrap {
            vars: vec!["g".into()],
            ncol: Some(2),
            nrow: None,
        };
        let built = build(&spec).unwrap();
        let svg = render_svg(&built, false).unwrap();
        // Strip labels for the two levels.
        assert!(text_content(&svg, "a"));
        assert!(text_content(&svg, "b"));
    }

    #[test]
    fn svg_polar_pie_shape() {
        // Stacked pie comes in M4; here verify polar point transform works.
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![0.0, 0.25, 0.5])),
            ("y".into(), Column::float(vec![0.5, 0.8, 1.0])),
        ])
        .unwrap();
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "x");
        mapping.set(Aesthetic::Y, "y");
        let spec = PlotSpec {
            data: Arc::new(data),
            mapping,
            layers: vec![Layer::new(Geom::new(crate::geom::GeomKind::Point))],
            coord: crate::coord::Coord::polar_y(),
            ..PlotSpec::default()
        };
        let built = build(&spec).unwrap();
        let svg = render_svg(&built, false).unwrap();
        assert!(svg.contains("circle"));
        assert!(svg.contains("<svg"));
    }

    #[test]
    fn title_and_labels_appear() {
        let mut spec = scatter_spec();
        spec.labels = PlotLabels {
            title: Some("Test Title".into()),
            x: Some("Custom X".into()),
            y: Some("Custom Y".into()),
        };
        let built = build(&spec).unwrap();
        let svg = render_svg(&built, false).unwrap();
        assert!(text_content(&svg, "Test Title"));
        assert!(text_content(&svg, "Custom X"));
        assert!(text_content(&svg, "Custom Y"));
    }

    #[test]
    fn text_geom_renders_labels() {
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![1.0, 2.0])),
            ("y".into(), Column::float(vec![2.0, 3.0])),
        ])
        .unwrap();
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "x");
        mapping.set(Aesthetic::Y, "y");
        mapping.set(Aesthetic::Label, Value::Str("Kowno".into()));
        let spec = PlotSpec {
            data: Arc::new(data),
            mapping,
            layers: vec![Layer::new(Geom::new(crate::geom::GeomKind::Text))],
            ..PlotSpec::default()
        };
        let built = build(&spec).unwrap();
        let svg = render_svg(&built, false).unwrap();
        assert!(text_content(&svg, "Kowno"));
    }

    /// A tiny 2x2 PNG for the image-geom tests.
    fn tiny_png() -> Vec<u8> {
        let img = image::RgbImage::from_pixel(2, 2, image::Rgb([200, 30, 30]));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageOutputFormat::Png,
            )
            .unwrap();
        bytes
    }

    fn raster_spec() -> PlotSpec {
        // A 2x2 categorical grid with a continuous fill (heatmap shape).
        let data = Data::from_columns(vec![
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
        .unwrap();
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "gx");
        mapping.set(Aesthetic::Y, "gy");
        mapping.set(Aesthetic::Fill, "v");
        PlotSpec {
            data: Arc::new(data),
            mapping,
            layers: vec![Layer::new(Geom::new(crate::geom::GeomKind::Raster))],
            ..PlotSpec::default()
        }
    }

    #[test]
    fn svg_raster_renders_rect_cells() {
        let built = build(&raster_spec()).unwrap();
        let svg = render_svg(&built, false).unwrap();
        assert!(svg.contains("<svg"));
        assert!(svg.contains("<rect"));
    }

    #[test]
    fn png_raster_is_valid_png() {
        let built = build(&raster_spec()).unwrap();
        let png = render_png(&built, 96).unwrap();
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    }

    #[test]
    fn svg_annotate_image_embeds_image() {
        let mut spec = scatter_spec();
        spec.images.push(crate::build::ImageSpec {
            data: tiny_png().into(),
            xmin: 1.0,
            xmax: 9.0,
            ymin: 1.0,
            ymax: 80.0,
        });
        let built = build(&spec).unwrap();
        let svg = render_svg(&built, false).unwrap();
        // plotters-svg with its image feature embeds the bitmap directly.
        assert!(svg.contains("<image"));
    }

    #[test]
    fn png_annotate_image_is_valid_png() {
        let mut spec = scatter_spec();
        spec.images.push(crate::build::ImageSpec {
            data: tiny_png().into(),
            xmin: 1.0,
            xmax: 9.0,
            ymin: 1.0,
            ymax: 80.0,
        });
        let built = build(&spec).unwrap();
        let png = render_png(&built, 96).unwrap();
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    }

    /// Decoded IHDR width/height of a PNG byte buffer.
    fn png_dims(png: &[u8]) -> (u32, u32) {
        // IHDR starts at byte 16; width and height are big-endian u32s.
        let w = u32::from_be_bytes(png[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(png[20..24].try_into().unwrap());
        (w, h)
    }

    /// PDF page size in pt from the `/MediaBox [0 0 W H]` entry.
    fn pdf_page_pt(pdf: &[u8]) -> (u32, u32) {
        let text = String::from_utf8_lossy(pdf);
        let pos = text
            .find("/MediaBox [0 0")
            .unwrap_or_else(|| panic!("pdf has no MediaBox: {text}"));
        let mut nums = text[pos + 14..].split_whitespace();
        let w = nums.next().unwrap().parse::<u32>().unwrap();
        let h = nums.next().unwrap().trim_end_matches(']').parse().unwrap();
        (w, h)
    }

    #[test]
    fn pdf_is_single_page_at_physical_size() {
        let mut spec = scatter_spec();
        spec.width = 800;
        spec.height = 600;
        let built = build(&spec).unwrap();
        let pdf = render_pdf(&built).unwrap();
        assert!(pdf.starts_with(b"%PDF-1."));
        assert!(pdf.windows(5).any(|w| w == b"%%EOF"));
        // 800×600 px at the 96 dpi reference → 600×450 pt = px/96 inch.
        assert_eq!(pdf_page_pt(&pdf), (600, 450));
        let mut small_spec = scatter_spec();
        small_spec.width = 400;
        small_spec.height = 300;
        let small = render_pdf(&build(&small_spec).unwrap()).unwrap();
        assert_eq!(pdf_page_pt(&small), (300, 225));
    }

    /// Extract the pHYs chunk's pixels-per-unit values, if present.
    fn png_phys(png: &[u8]) -> Option<(u32, u32, u8)> {
        let mut i = 8;
        while i + 8 <= png.len() {
            let len = u32::from_be_bytes(png[i..i + 4].try_into().unwrap()) as usize;
            let kind = &png[i + 4..i + 8];
            if kind == b"pHYs" {
                let x = u32::from_be_bytes(png[i + 8..i + 12].try_into().unwrap());
                let y = u32::from_be_bytes(png[i + 12..i + 16].try_into().unwrap());
                return Some((x, y, png[i + 16]));
            }
            i += 12 + len;
        }
        None
    }

    #[test]
    fn png_default_dpi_keeps_dims() {
        let built = build(&scatter_spec()).unwrap();
        let png = render_png(&built, 96).unwrap();
        assert_eq!(png_dims(&png), (built.width, built.height));
        // 96 dpi → 3780 px per meter (96 × 39.3701).
        assert_eq!(png_phys(&png), Some((3780, 3780, 1)));
    }

    #[test]
    fn png_dpi_scales_dims_and_physical_size_stays() {
        let built = build(&scatter_spec()).unwrap();
        let png96 = render_png(&built, 96).unwrap();
        let png300 = render_png(&built, 300).unwrap();
        let (w96, _h96) = png_dims(&png96);
        let (w300, h300) = png_dims(&png300);
        assert_eq!(w300, ((built.width as f64) * 300.0 / 96.0).round() as u32);
        assert_eq!(h300, ((built.height as f64) * 300.0 / 96.0).round() as u32);
        // Physical size is unchanged: w/dpi must agree.
        assert!(
            ((w300 as f64 / 300.0) - (w96 as f64 / 96.0)).abs() < 1e-6,
            "physical width drifted"
        );
        assert_eq!(png_phys(&png300), Some((11811, 11811, 1)));
    }

    #[test]
    fn png_dpi_zero_is_rejected() {
        let built = build(&scatter_spec()).unwrap();
        assert!(render_png(&built, 0).is_err());
    }

    /// plotters-svg writes font-size as the plotters px size ÷ 1.24.
    fn svg_font_size(px: f64) -> String {
        format!("font-size=\"{}\"", px / 1.24)
    }

    #[test]
    fn theme_changes_svg_font_sizes() {
        let mut spec = scatter_spec();
        spec.labels = PlotLabels {
            title: Some("T".into()),
            x: Some("X".into()),
            y: Some("Y".into()),
        };
        spec.theme.base_size = 24.0;
        let built = build(&spec).unwrap();
        let svg = render_svg(&built, false).unwrap();
        assert!(svg.contains(&svg_font_size(36.0)), "title 1.5×24");
        assert!(svg.contains(&svg_font_size(22.0)), "ticks 0.9×24");
        assert!(svg.contains(&svg_font_size(26.0)), "axis title 1.1×24");
        // Family override reaches the SVG too.
        let mut spec2 = spec.clone();
        spec2.theme.family = "serif".into();
        let built2 = build(&spec2).unwrap();
        let svg2 = render_svg(&built2, false).unwrap();
        assert!(svg2.contains("font-family=\"serif\""));
    }

    #[test]
    fn svg_physical_units_tag_root() {
        let built = build(&scatter_spec()).unwrap();
        let svg = render_svg(&built, true).unwrap();
        let wpt = built.width as f64 * 0.75;
        let hpt = built.height as f64 * 0.75;
        assert!(
            svg.contains(&format!("width=\"{wpt}pt\" height=\"{hpt}pt\"")),
            "physical root tag missing: {}",
            &svg[..svg.find('>').unwrap_or(0) + 1]
        );
        assert!(svg.contains(&format!("viewBox=\"0 0 {} {}\"", built.width, built.height)));
        // Logical output stays plain px.
        let logical = render_svg(&built, false).unwrap();
        assert!(logical.contains(&format!(
            "width=\"{}\" height=\"{}\"",
            built.width, built.height
        )));
    }

    #[test]
    fn geom_text_default_follows_theme() {
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![1.0, 2.0])),
            ("y".into(), Column::float(vec![2.0, 3.0])),
        ])
        .unwrap();
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "x");
        mapping.set(Aesthetic::Y, "y");
        mapping.set(Aesthetic::Label, Value::Str("hi".into()));
        let mut spec = PlotSpec {
            data: Arc::new(data),
            mapping,
            layers: vec![Layer::new(Geom::new(crate::geom::GeomKind::Text))],
            ..PlotSpec::default()
        };
        let built = build(&spec).unwrap();
        let svg = render_svg(&built, false).unwrap();
        assert!(svg.contains(&svg_font_size(11.0)));
        spec.theme.base_size = 20.0;
        let built = build(&spec).unwrap();
        let svg = render_svg(&built, false).unwrap();
        assert!(svg.contains(&svg_font_size(18.0)));
    }

    #[test]
    fn explicit_geom_text_size_wins() {
        let data = Data::from_columns(vec![
            ("x".into(), Column::float(vec![1.0])),
            ("y".into(), Column::float(vec![2.0])),
        ])
        .unwrap();
        let mut mapping = Mapping::new();
        mapping.set(Aesthetic::X, "x");
        mapping.set(Aesthetic::Y, "y");
        mapping.set(Aesthetic::Label, Value::Str("hi".into()));
        mapping.set(Aesthetic::Size, Value::Num(5.0));
        let spec = PlotSpec {
            data: Arc::new(data),
            mapping,
            layers: vec![Layer::new(Geom::new(crate::geom::GeomKind::Text))],
            ..PlotSpec::default()
        };
        let built = build(&spec).unwrap();
        let svg = render_svg(&built, false).unwrap();
        // Explicit size 5 → 5*3 = 15 px, untouched by the theme default.
        assert!(svg.contains(&svg_font_size(15.0)));
    }

    #[test]
    fn glyph_stamp_matches_draw_glyph_geometry() {
        // Circle keeps rounded corners; square fills its bounding box.
        let circle = glyph_stamp(MarkerShape::Circle, 3.0, 0);
        let square = glyph_stamp(MarkerShape::Square, 3.0, 0);
        assert!(!circle.contains(&(3, 3)));
        assert!(circle.contains(&(3, 0)));
        assert!(square.contains(&(3, 3)) && square.contains(&(-3, -3)));
        assert_eq!(square.len(), 7 * 7);
        // Triangle: single top vertex at (0, -2r), full base at (±r, r).
        let tri = glyph_stamp(MarkerShape::Triangle, 3.0, 0);
        assert!(tri.contains(&(0, -6)) && !tri.contains(&(1, -6)));
        assert!(tri.contains(&(-3, 3)) && tri.contains(&(3, 3)));
        // Diamond: single-pixel vertical tips, horizontal tips at ±r.
        let dia = glyph_stamp(MarkerShape::Diamond, 3.0, 0);
        assert!(dia.contains(&(0, -6)) && dia.contains(&(0, 6)));
        assert!(!dia.contains(&(1, -6)) && !dia.contains(&(3, 1)));
        assert!(dia.contains(&(3, 0)));
        // Star: draw_glyph's first vertex points down (screen coords), so
        // the bottom spike holds (0, 5) while (1, 5) and the region above
        // the upper spikes stay empty.
        let star = glyph_stamp(MarkerShape::Star, 3.0, 0);
        assert!(star.contains(&(0, 5)));
        assert!(!star.contains(&(1, 5)));
        assert!(!star.contains(&(0, -5)));
        assert!(!star.iter().any(|&(dx, dy)| dx.abs() > 6 || dy.abs() > 6));
        // Cross: stroked polyline — on-arm pixels filled, off-arm empty.
        let cross = glyph_stamp(MarkerShape::Cross, 3.0, 2);
        assert!(cross.contains(&(0, 0)) && cross.contains(&(2, 2)) && cross.contains(&(3, 0)));
        assert!(!cross.contains(&(0, 2)));
        // Stroked (non-filled) square is a 1px boundary ring, not a body.
        let ring = glyph_stamp(MarkerShape::Square, 3.0, 1);
        assert!(ring.contains(&(3, 3)) && !ring.contains(&(2, 2)));
        assert_eq!(ring.len(), 4 * 7 - 4);
    }
}
