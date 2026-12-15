# Theme + DPI: print-ready figure configuration

Status: implementation-ready. All design forks resolved with the user on 2026-12-14.

## Problem

Nothing in the rendered output scales today: 15+ font sizes are hardcoded px
literals (`("sans-serif", N)`) across `src/render.rs` (title 18, axis ticks 11,
axis titles 13, strips 11, legend 12/11, colorbar 10) and `src/figure.rs`
(figure title 14); layout metrics are hardcoded constants (`MARGIN 18`,
`TITLE_H 34`, `AXIS_LABEL_H 26`, `AXIS_TICK_W 46`, `AXIS_TITLE_W 36`,
`STRIP_H 20`, `PANEL_GAP 12`, `LEGEND_MIN_W 150`, duplicated as
`MARGIN/TITLE_H/GAP` in `figure.rs`); canvas dims are u32 px everywhere; PNG
carries no DPI metadata; SVG carries no physical units. Consequence: a
print-sized render (`png(width=2400)` of an 800px design) draws hairline
layout with unreadable 11px text, and publishers can't tell what physical
size a figure is.

## Decisions (user-approved)

1. **Theme API**: `theme(base_size=...)` — one number derives all font sizes
   and layout metrics (ggplot2 `theme_gray` style) with optional per-element
   overrides.
2. **DPI semantics**: `png/save(..., dpi=N)` scales the whole design —
   pixels, fonts, margins, stroke widths — by `N/96` (matplotlib print
   behavior). Default 96 = today's output. Physical size of the canvas is
   `px/96 inch` and never depends on dpi; dpi only sets raster density.
   PNG also gains a pHYs metadata chunk.
3. **Figure theme propagation**: `figure(..., theme=...)` applies to figure
   chrome *and* every subplot (patchwork `& theme()` semantics); subplots
   keep their own themes when no figure theme is given.
4. **Extras (both approved)**: SVG export can tag physical print units;
   `geom_text`/label text defaults derive from the theme (explicit `size=`
   still wins).

## Design

### 1. `src/theme.rs` (new module, export from `src/lib.rs`)

```rust
pub struct ThemeSpec {
    pub base_size: f64,              // px @ 96dpi reference; default 12
    pub family: String,              // "sans-serif"
    // Per-element overrides in px; None = derive from base_size:
    pub title_size: Option<f64>,        // default 1.5 * base   (=18 @12)
    pub axis_title_size: Option<f64>,   // default 1.1 * base   (=13 @12)
    pub axis_text_size: Option<f64>,    // default 0.9 * base   (=11 @12)
    pub strip_text_size: Option<f64>,   // default 0.9 * base   (=11 @12)
    pub legend_title_size: Option<f64>, // default 1.0 * base   (=12 @12)
    pub legend_text_size: Option<f64>,  // default 0.9 * base   (=11 @12)
}
```

- Derived sizes round to whole px (`.round()`), min clamp ≥ 1.
- Defaults reproduce today's values **exactly** at `base_size=12` (ratio
  table above is chosen so rounding lands on the current px numbers).
- `metrics(&self) -> Metrics` scales today's constants by `base_size/12`
  (clamped to ≥ 0.25): `margin 18, title_h 34, axis_label_h 26,
  axis_title_h 30, axis_tick_w 46, axis_title_w 36, strip_h 20,
  panel_gap 12, legend_min_w 150, gap 12`. Replace all const uses in
  `render.rs`/`figure.rs` with `built.theme.metrics()` (figure.rs uses the
  figure theme's metrics). `LEGEND_MIN_W` stops being `pub(crate)`.
- `validate()`: `base_size` finite and > 0, else `GogError::Spec`.
- `scaled(&self, factor: f64) -> ThemeSpec`: `base_size` and every `Some`
  override × factor (used by dpi rendering).

### 2. Pipeline wiring

- `PlotSpec.theme: ThemeSpec` (default), copied by `build()` into a new
  `BuiltPlot.theme` field.
- `BuiltPlot.stroke_scale: f64` (default 1.0): all hardcoded stroke widths
  (grid 1, axis ticks 2, legend key 2, boxplot/errorbar widths) multiply by
  it, `(w as f64 * s).round().max(1)`.
- `render.rs` text sites: replace every `("sans-serif", N)` and
  `("sans-serif", size)` with `(theme.family.as_str(), size)` where size =
  theme element size (f64). `draw_texts` default (no constant `Size`
  aesthetic) becomes `theme.axis_text_size()`; explicit `size=` unchanged.
- `render_png(built, dpi: u32)`: `scale = dpi/96`; clone built →
  `width/height` × scale (checked u32 overflow → `GogError::Spec`),
  `theme.scaled(scale)`, `stroke_scale = scale`.
- `render_svg(built, physical: bool)`: content unchanged; when `physical`,
  root tag becomes `width="{W*3/4}pt" height="{H*3/4}pt" viewBox="0 0 W H"`
  (pt = px × 72/96 — render-identical in browsers, physical size W/96 inch
  for print embedding).

### 3. Figure level (`src/figure.rs`)

- `FigureSpec.theme: Option<ThemeSpec>` (`None` = leave subplot themes
  alone; `Some(t)` = apply to each subplot *and* figure chrome — title at
  `1.2 × base`, margins/gap from `t.metrics()`).
- `render_figure_svg(spec, w, h, physical: bool)` /
  `render_figure_png(spec, w, h, dpi: u32)`: dpi scales figure dims + theme
  first, then layouts/subplot renders inherit it (cells derive from scaled
  dims; subplots rendered with the same dpi/stroke scale).
- `legend_carrier` gains the theme.

### 4. PNG DPI metadata (pHYs)

Final PNG encode goes through the `png` crate directly (`png = "0.17"`
direct dependency; 0.17.16 already vendored via `image`): `Encoder`,
`set_pixel_dims(Some(PixelDimensions { x, y, unit: Meter }))` with
`(dpi × 39.3701).round()` pixels per meter. Encoder params otherwise match
today's RGB8 output.

### 5. Bindings (`src/python/mod.rs`) — keep the sync rules

- `#[pyclass(name = "Theme")]` wrapping `ThemeSpec`, `#[new]` kwargs all
  `Option` (partial update: unspecified fields keep current values).
- `Plot.theme(base_size=None, family=None, ...overrides) -> PyPlot`
  chainable (clone spec, merge into `spec.theme`), mirrors the existing
  builder methods.
- `PyFigure::new(..., theme=None)`: `Some` → store + propagate into
  subplot `PlotSpec`s at construction (already-cloneable).
- Output methods — Plot: `save(path, width=None, height=None, dpi=None,
  physical=False)`, `png(..., dpi=None)`, `svg(..., physical=False)`
  (width/height become `Option` → None = spec dims; keeps figure parity;
  positional back-compat preserved). Figure: `save/png/svg(..., dpi/physical)`.
  dpi validates positive and ≤ 9600 (memory bound: pixels grow dpi²);
  errors via existing `GogError → PyErr` mapping.
- Repr hooks (`_repr_png_/…_`) stay at logical size, no dpi.

### 6. Python wrapper (`python/gog/__init__.py`)

- `gog.theme(**kwargs) -> Theme` thin wrapper (full annotations, docstrings).
- `Plot.theme(...)`, `figure(..., theme=None)` param, updated
  `save/png/svg` signatures + docs (state the px-@96dpi / physical-inch /
  dpi-density model in the `figure` and `theme` docstrings).

### 7. Stubs (`python/gog/_native.pyi`) — mirror every new/changed signature.

## Ordered tasks

1. Add `src/theme.rs` (`ThemeSpec`, `Metrics`, validation, `scaled`),
   export in `src/lib.rs`, unit tests for defaults/metrics/validation.
2. `src/build.rs`: `PlotSpec.theme`, `BuiltPlot.theme`, `stroke_scale`.
3. `src/render.rs`: theme-driven fonts/metrics/strokes; `render_png(dpi)`,
   `render_svg(physical)`; `draw_texts` default; internal Rust tests updated.
4. `src/figure.rs`: `FigureSpec.theme` propagation, theme metrics for
   chrome, dpi/physical in both render functions.
5. `Cargo.toml` + PNG encode through `png` crate with `set_pixel_dims`.
6. `src/python/mod.rs` bindings; `python/gog/_native.pyi`; wrapper updates.
7. Tests: Rust (theme defaults == today's consts; dpi output dims ×
   300/96; physical svg root attrs; figure theme propagation) and Python
   (`tests/test_python_api.py`: theme changes `font-size` attrs, saved PNG
   decodes with correct dims + pHYs dpi, `figure(theme=...)` reaches
   subplots, default output unchanged).
8. Regenerate `python/gallery/*.svg` (expect zero visual diff), update
   `CHANGELOG.md` (unreleased section).

## Validation

- `cargo clippy --all-features`, `cargo fmt`, `cargo test`
- `uv run maturin develop` then `uv run pytest tests/test_python_api.py`
- `uv run python -m gog.gallery` regen + eyeball diff
- mypy strict clean over `python/gog`
- Perf sanity: `cargo test --release --test perf_1m_rows` at default dpi

## Risks / notes

- dpi ≤ 9600 cap is a deliberate memory bound (dpi² pixel growth); document
  it in the dpi docstring.
- Metrics scaling with `base_size` changes layout at non-default themes —
  that is the feature (ggplot2 semantics), not a regression; only
  `base_size=12` is guaranteed layout-identical to today.
- `LEGEND_MIN_W` const in layout logic becomes a per-theme metric; keep the
  dual-unit colorbar rule (`colorbar size dual units`) unchanged.
- `image` 0.24's own encoder stays for image decoding (`blit` path); only
  the final PNG re-encode moves to the `png` crate.
- Existing positional `save(path, 800, 600)` call sites keep working.
- Prismatica GPL constraint unchanged; `png`/`image` crates are permissive.