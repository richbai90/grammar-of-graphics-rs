# Exporting, notebooks, and async

Both `Plot` and `Figure` share the same output, notebook, and async rendering methods.

## File export and in-memory bytes

| Method | Returns / Writes | Notes |
|---|---|---|
| `save(path, width=None, height=None, dpi=None, physical=False)` | Writes file | `.svg` writes SVG, `.pdf` writes vector PDF, anything else writes PNG |
| `png(width=None, height=None, dpi=None)` | `bytes` | PNG image bytes; releases the GIL during rendering |
| `svg(width=None, height=None, physical=False)` | `str` | SVG markup string |
| `pdf(width=None, height=None)` | `bytes` | Single-page vector PDF with selectable text |
| `show()` | `None` | Renders to a temporary file and opens it in the system browser |
| `display()` | `None` | Uses `IPython.display.display()` in notebooks; falls back to `show()` elsewhere |

### Understanding `width`, `height`, `dpi`, and `physical`

`gog` uses a **96 dpi reference canvas**:

- `width` and `height` set the logical canvas size in pixels at 96 dpi (defaults: `800×600` for `Plot`, `900×600` for `Figure`).
- The physical print size is always `width / 96` by `height / 96` inches.
- `dpi=` (PNG only) increases raster density by scaling pixels, fonts, margins, and stroke widths by `dpi / 96` while keeping layout proportions and physical print size unchanged (default `96`, capped at `9600`).
- `physical=True` (SVG only) tags the `<svg>` root with `pt` print units (`px × 72 / 96`) so the SVG embeds at its exact physical size in print tools.
- PDF output is always single-page vector at `width / 96` by `height / 96` inches, so adjust `width` and `height` to control print dimensions.

```python
# High-DPI PNG for slides or print
plot.save("figure.png", width=800, height=500, dpi=300)

# Print-sized vector SVG and PDF
plot.save("figure.svg", width=800, height=500, physical=True)
plot.save("figure.pdf", width=800, height=500)
```

## Jupyter and marimo notebooks

`Plot` and `Figure` implement `_repr_html_`, `_repr_svg_`, `_repr_png_`, and `_repr_mimebundle_`. Leaving a plot as the final expression in a notebook cell renders it automatically.

### Automatic PNG fallback for dense plots

Light plots render as crisp inline vector SVG. When a plot's serialized SVG would exceed ~1.5 MB (for example, a 100,000-point scatter plot), `_repr_html_` and `_repr_mimebundle_` automatically serve a compact PNG instead. This keeps the browser from stalling while parsing megabytes of SVG.

To force vector SVG explicitly, call `plot.svg()` or request `include=["image/svg+xml"]` on `_repr_mimebundle_()`.

## Non-blocking async rendering

For large plots in async environments (marimo, Jupyter async cells, FastAPI, or asyncio apps), use the awaitable methods:

- `await plot.svg_async(width=None, height=None, physical=False)`
- `await plot.png_async(width=None, height=None, dpi=None)`
- `await plot.pdf_async(width=None, height=None)`
- `await plot.save_async(path, width=None, height=None, dpi=None, physical=False)`

```python
import asyncio
from gog import ggplot, aes

async def render_dashboard(df):
    p = ggplot(df, aes(x="x", y="y")).geom_point()
    svg_str = await p.svg_async(width=1200, height=800)
    await p.save_async("dashboard.png", width=1200, height=800, dpi=150)
    return svg_str
```

Because the native Rust renderer releases the Python GIL, awaiting these methods runs the render on the default thread-pool executor while keeping the `asyncio` event loop, timers, and other coroutines responsive. Cancelling the await stops waiting, though an already-started native render runs to completion in the background and discards its result.
