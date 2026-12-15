"""Figure composition and rendering wrappers."""

from typing import Any, Sequence

from . import _native, Plot, _display_notebook, _render_off_loop
from ._theme import _theme


def figure(
    plots: "Sequence[Plot]",
    ncol: "int | None" = None,
    nrow: "int | None" = None,
    widths: "Sequence[float] | None" = None,
    heights: "Sequence[float] | None" = None,
    title: "str | None" = None,
    width: "int | None" = None,
    height: "int | None" = None,
    theme: "_native.Theme | str | None" = None,
) -> "Figure":
    """Compose independent plots onto one canvas.

    A subplot is a complete :class:`Plot` — its own data, layers,
    scales and legends; composition sits one level above the grammar
    (where facets partition one graph, a figure juxtaposes finished
    graphs). Each subplot is re-laid-out at its cell size, so text stays
    crisp and every axis keeps its own range.

    Sizing model: canvas ``width``/``height`` are px at the 96 dpi
    reference density; the physical print size of any export is
    ``px / 96`` inch; ``dpi=`` on the output methods (`save`, `png`)
    scales the whole design (pixels, fonts, margins, strokes) by
    ``dpi / 96`` to raise raster density without changing the physical
    size.

    Args:
        plots: The subplots, in row-major order.
        ncol: Columns per row (default: all plots in one row).
        nrow: Rows (default: derived from ``ncol`` and the plot count).
        widths: Relative column widths (default: equal); one value per
            column.
        heights: Relative row heights (default: equal); one value per
            row.
        title: Figure title drawn above the grid.
        width: Canvas width in px at the 96 dpi reference (default 900).
        height: Canvas height in px (default 600). The output methods
            (`save`/`png`/`svg`) and the notebook repr hooks render at
            this size unless overridden per call.
        theme: Figure-level theme (:class:`gog.Theme`, or a path to a
            flat TOML theme file read by :func:`gog.theme`); applies to
            the figure chrome *and* every subplot (patchwork ``&
            theme()`` semantics). Without one, each subplot keeps its
            own theme.

    Returns:
        A :class:`Figure` with `save`/`png`/`svg` and the notebook
        display hooks.
    """
    if isinstance(theme, str):
        theme = _theme(theme)
    return Figure._from_inner(
        _native.Figure(
            [p._inner for p in plots],
            ncol=ncol,
            nrow=nrow,
            widths=widths,
            heights=heights,
            title=title,
            width=width,
            height=height,
            theme=theme,
        )
    )


class Figure:
    """A composed figure: independent plots arranged in a grid.

    Created by :func:`figure`; renders through the same output surface
    as :class:`Plot` (`save`, `png`, `svg`, notebook repr hooks).
    """

    __slots__ = ("_inner",)

    _inner: "_native.Figure"

    @classmethod
    def _from_inner(cls, inner: "_native.Figure") -> "Figure":
        figure = cls.__new__(cls)
        figure._inner = inner
        return figure

    def __init__(self, *args: Any, **kwargs: Any) -> None:
        """Figures are created by :func:`figure`, not directly."""
        raise TypeError("use gog.figure(plots, ...) to create a Figure")

    def __repr__(self) -> str:
        """One-line summary of the figure."""
        return repr(self._inner)

    def gather_scales(self, *aesthetics: str) -> "Figure":
        """Collect one unified legend per named aesthetic across the
        subplots.

        Every subplot must carry an identical scale for each gathered
        aesthetic — limits, breaks, labels, palette and trained range
        must match exactly; mismatching scales are an error, never
        normalized. The unified legends render in a single column on the
        right of the canvas.

        Args:
            *aesthetics: Non-position aesthetic names, e.g.
                ``"fill"``, ``"color"``.
        """
        return Figure._from_inner(self._inner.gather_scales(list(aesthetics)))

    def save(
        self,
        path: str,
        width: "int | None" = None,
        height: "int | None" = None,
        dpi: "int | None" = None,
        physical: bool = False,
    ) -> None:
        """Render and write to ``path``: a ``.svg`` suffix writes SVG,
        ``.pdf`` writes vector PDF, anything else writes PNG.

        ``width=``/``height=`` override the figure's configured canvas
        size in px at the 96 dpi reference; ``physical=`` tags the SVG
        root with pt print units (px × 72/96); ``dpi=`` sets the PNG
        raster density — pixels, fonts, margins and strokes scale by
        ``dpi / 96`` while the physical size stays ``px / 96`` inch
        (default 96; capped at 9600). A ``.pdf`` suffix writes a
        single-page vector PDF of ``px / 96`` inch —
        resolution-independent, with every subplot's text kept as
        selectable glyphs."""
        return self._inner.save(path, width, height, dpi, physical)

    def png(
        self,
        width: "int | None" = None,
        height: "int | None" = None,
        dpi: "int | None" = None,
    ) -> bytes:
        """Render to PNG bytes at ``dpi=`` raster density (default 96;
        the GIL is released during rendering)."""
        return self._inner.png(width, height, dpi)

    def svg(
        self,
        width: "int | None" = None,
        height: "int | None" = None,
        physical: bool = False,
    ) -> str:
        """Render to an SVG string; ``physical=`` tags the root with pt
        print units (px × 72/96)."""
        return self._inner.svg(width, height, physical)

    def pdf(
        self,
        width: "int | None" = None,
        height: "int | None" = None,
    ) -> bytes:
        """Render to a single-page vector PDF of ``px / 96`` inch
        (``None`` = the figure's configured size): every subplot stays
        true vector and text stays embedded as selectable glyphs, so the
        page is resolution-independent — use ``width=``/``height=`` to
        set the physical print size, not the pixel density."""
        return self._inner.pdf(width, height)

    async def svg_async(
        self,
        width: "int | None" = None,
        height: "int | None" = None,
        physical: bool = False,
    ) -> str:
        """Awaitable :meth:`svg` for large figures — renders off the
        GIL on a thread-pool executor and returns an ``asyncio`` future,
        so the event loop and other threads keep running while the
        figure renders (see :meth:`Plot.svg_async`)."""
        return await _render_off_loop(self._inner.svg, width, height, physical)

    async def png_async(
        self,
        width: "int | None" = None,
        height: "int | None" = None,
        dpi: "int | None" = None,
    ) -> bytes:
        """Awaitable :meth:`png` for large figures — renders off the
        GIL (see :meth:`svg_async` for the concurrency semantics)."""
        return await _render_off_loop(self._inner.png, width, height, dpi)

    async def pdf_async(
        self,
        width: "int | None" = None,
        height: "int | None" = None,
    ) -> bytes:
        """Awaitable :meth:`pdf` for large figures — renders off the
        GIL (see :meth:`svg_async` for the concurrency semantics)."""
        return await _render_off_loop(self._inner.pdf, width, height)

    async def save_async(
        self,
        path: str,
        width: "int | None" = None,
        height: "int | None" = None,
        dpi: "int | None" = None,
        physical: bool = False,
    ) -> None:
        """Awaitable :meth:`save` for large figures — renders off the
        GIL (see :meth:`svg_async` for the concurrency semantics)."""
        return await _render_off_loop(
            self._inner.save, path, width, height, dpi, physical
        )

    def show(self) -> None:
        """Render the figure, write it to a temp file and open it in the
        system browser (for non-Jupyter use)."""
        return self._inner.show()

    def display(self) -> None:
        """Display the figure in the current notebook or console.

        Uses :func:`IPython.display.display` when IPython is importable
        (Jupyter), falling back to `show` (temp file + browser).
        """
        _display_notebook(self)

    def _repr_png_(self) -> bytes:
        """Jupyter display hook: PNG bytes."""
        return self._inner._repr_png_()

    def _repr_svg_(self) -> str:
        """Jupyter display hook: SVG markup."""
        return self._inner._repr_svg_()

    def _repr_html_(self) -> str:
        """Jupyter display hook: inline SVG markup (marimo checks this
        first). Dense plots embed a compact PNG data URL instead, so the
        frontend never parses megabyte-scale SVGs."""
        return self._inner._repr_html_()

    def _repr_mimebundle_(
        self,
        include: "Sequence[str] | None" = None,
        exclude: "Sequence[str] | None" = None,
        **kwargs: Any,
    ) -> "dict[str, Any]":
        """Rich-display mime bundle: SVG and PNG renditions, filtered
        by ``include``/``exclude``; falls back to ``text/plain`` when
        nothing survives the filter."""
        return self._inner._repr_mimebundle_(
            list(include) if include is not None else None,
            list(exclude) if exclude is not None else None,
        )


Figure.__module__ = "gog"
