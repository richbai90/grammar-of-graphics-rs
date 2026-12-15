"""gog: a layered grammar of graphics plotting engine (Rust core).

Declarative, ggplot2-style plotting implemented after Wilkinson's
*Grammar of Graphics* (the design source of truth is kept in
``resources/A Layered Grammar of Graphics.txt``).

Typical usage::

    from gog import ggplot, aes, after_stat

    (ggplot(df, aes(x="carat", y="price", color="clarity"))
        .geom_point()
        .scale_x_log10()
        .facet_wrap("clarity", ncol=3)
        .save("plot.png"))

Data may be any object exposing ``__arrow_c_stream__`` (polars, pandas,
pyarrow), a plain dict of columns (1-D numpy arrays accepted as column
values), or an ndarray (1-D → ``index``/``value`` columns plotted as
x = row index, y = value; 2-D → an image for ``geom_raster``). In
Jupyter, plots render automatically via the PNG/SVG repr hooks — light
plots display as crisp vectors, while dense plots (many marks)
automatically fall back to a compact PNG so the frontend never parses
megabyte-scale SVGs.

Async cells (marimo, Jupyter): ``svg_async()``/``png_async()``/
``pdf_async()``/``save_async()`` render off the GIL and return
``asyncio`` futures, so the event loop stays live while large plots
render — e.g. ``svg = await plot.svg_async(1200, 800)``.

Themes (``theme(...)`` / ``Plot.theme(...)``) carry font sizes, layout
metrics and chrome colors (``background=``, ``panel_bg=``, ``grid=``,
``text=``). The full theme can also live in a flat ``.toml`` file whose
keys are exactly the ``theme()`` argument names; pass the path as the
first argument and explicit keyword arguments overrule the file.

The public API here is plain, documented Python that wraps the compiled
:gmod:`gog._native` module, so editors and ``help()`` show complete
documentation without needing the binary inspected. The native classes
keep full type stubs in ``python/gog/_native.pyi``.
"""

import asyncio
from typing import Any, Sequence

from gog import _native
from gog._native import AfterStat, LineType, Position, Shape, Theme, __version__

from . import colors
from ._theme import _UNSET, _theme, _theme_kwargs, theme

__all__ = [
    "AfterStat",
    "Figure",
    "LineType",
    "Plot",
    "Position",
    "Shape",
    "Theme",
    "__version__",
    "aes",
    "after_stat",
    "available_palettes",
    "available_schemes",
    "available_schemes_by_kind",
    "colors",
    "figure",
    "ggplot",
    "theme",
]

__version__ = __version__


def _cmap_scheme(
    name: "str | colors.Ramp", caller: str
) -> str:
    """Coerce a continuous-cmap scheme argument to its registry string:
    `gog.colors` enum members pass through by value, plain strings are
    taken as-is, and a categorical palette is rejected with a hint toward
    the brewer entry points."""
    if isinstance(name, colors.Scheme):
        if isinstance(name, colors.categorical):
            raise TypeError(
                f"{caller} takes a continuous colormap (gog.colors.continuous/"
                "divergent/cyclic/multi_sequential or a registry name); "
                f"{name.value!r} is a categorical palette — use "
                "scale_color_brewer/scale_fill_brewer"
            )
        return name.value
    if isinstance(name, str):
        return name
    raise TypeError(
        f"{caller} scheme must be a string or a gog.colors enum member, "
        f"got {type(name).__name__}"
    )


def _palette_name(name: "str | colors.Scheme", caller: str) -> str:
    """Coerce a qualitative-palette argument to its registry string: only
    `gog.colors.categorical` members (or plain strings) are accepted."""
    if isinstance(name, colors.Scheme):
        if not isinstance(name, colors.categorical):
            raise TypeError(
                f"{caller} takes a qualitative palette (gog.colors.categorical "
                f"or a registry name); {name.value!r} is a continuous colormap "
                "— use scale_color_cmap/scale_fill_cmap"
            )
        return name.value
    if isinstance(name, str):
        return name
    raise TypeError(
        f"{caller} palette must be a string or a gog.colors.categorical "
        f"member, got {type(name).__name__}"
    )


def _scheme_name(name: "str | colors.Scheme", caller: str) -> str:
    """Coerce a registry scheme argument to its string: `gog.colors`
    members pass through by value (continuous and categorical alike —
    the scheme entry points take both), plain strings as-is."""
    if isinstance(name, colors.Scheme):
        return name.value
    if isinstance(name, str):
        return name
    raise TypeError(
        f"{caller} scheme must be a string or a gog.colors enum member, "
        f"got {type(name).__name__}"
    )


def aes(
    *args: "str | int | float | bool | AfterStat",
    **kwargs: "str | int | float | bool | AfterStat | Sequence[float]",
) -> "_native.aes":
    """Create an aesthetic mapping (the ``aes`` of the grammar).

    Positional arguments fill ``x`` then ``y``; keyword arguments name
    aesthetics directly: ``x``, ``y``, ``color``, ``fill``, ``shape``,
    ``size``, ``alpha``, ``linetype``, ``weight``, ``label`` and
    ``group``.

    Values may be column names (``color="clarity"``), constants
    (``x="", size=4``), RGBA values for the color/fill aesthetics
    (``fill=(0.2, 0.4, 0.8)`` — 3–4 numbers, floats in ``0.0..=1.0`` or
    ints in ``0..=255``), or statistic-computed variables via
    :func:`after_stat` (``y=after_stat("count")``, paper §6.1).

    The closed-set aesthetics take either a :class:`Shape` /
    :class:`LineType` enum member as a constant — ``shape=Shape.Triangle``
    draws every mark with that glyph (Shape members: Circle, Square,
    Triangle, Cross, Diamond, Star; LineType members: Solid, Dashed,
    Dotted, DashDot, LongDash, TwoDash) — or a plain string mapping a
    column whose levels cycle through the set: ``shape="cyl"``.

    Examples:
        >>> aes(x="carat", y="price", color="clarity")
    """
    return _native.aes(*args, **kwargs)


def after_stat(name: str) -> AfterStat:
    """Reference a statistic-computed variable in an aesthetic mapping.

    Statistics add variables to the layer data that can be mapped with
    an ``..name..`` after-stat reference (paper §6.1). The names each
    stat computes are documented on the corresponding ``stat_*`` /
    ``geom_*`` method.

    Args:
        name: The computed variable, e.g. ``"count"``, ``"density"``,
            ``"ymin"`` or ``"sample"``.

    Returns:
        A marker accepted anywhere an aesthetic value is accepted, e.g.
        ``aes(y=after_stat("count"))`` maps y to the bin count that
        ``geom_histogram`` computes.
    """
    return _native.after_stat(name)


def available_schemes() -> "list[str]":
    """List every continuous color scheme name usable with
    :meth:`Plot.scale_color_cmap`, :meth:`Plot.scale_fill_cmap` and
    ``colorbar(scheme=)``.

    The full prismatica registry — 300+ colormaps across all ten
    collections: matplotlib's ``viridis``/``magma``/``plasma``/
    ``inferno``/``cividis``/``twilight``/``mako``/``rocket``, the
    Crameri scientific maps (``batlow``, ``roma``/``romaO``,
    ``batlowK``, ...), CET, CMOcean, ColorBrewer, CMasher, NCAR,
    CARTOColors, Moreland and D3 — sorted case-insensitively. Lookups
    accept any casing and ignore ``_``/``-`` (``"BatlowK"``,
    ``"bat_low"`` and ``"batlow"`` all resolve). Prefer the typed
    vocabulary in :mod:`gog.colors` (``continuous``, ``divergent``,
    ``cyclic``, ...) over raw strings.

    Examples:
        >>> "viridis" in available_schemes()
        True
    """
    return list(_native.available_schemes())


def available_palettes() -> "list[str]":
    """List every qualitative palette name usable with
    :meth:`Plot.scale_color_brewer` and :meth:`Plot.scale_fill_brewer`.

    The registry's 70 discrete (qualitative) palettes: ColorBrewer's
    ``Set1``/``Set2``/``Set3``/``Dark2``/``Paired``/``Pastel1``/
    ``Pastel2``/``Accent``, D3's ``Tableau10``, CARTOColors'
    qualitative sets and more, sorted case-insensitively. Lookups
    accept any casing and ignore ``_``/``-``. Prefer the typed
    vocabulary in :mod:`gog.colors` (``categorical``) over raw strings.

    Examples:
        >>> "Set1" in available_palettes()
        True
    """
    return list(_native.available_palettes())


def available_schemes_by_kind() -> "dict[str, list[str]]":
    """Group every continuous color scheme name by the registry's own
    classification: keys are ``"sequential"``, ``"diverging"``,
    ``"cyclic"``, ``"multi_sequential"`` and ``"qualitative"``, values are
    the names sorted case-insensitively. The groups partition
    :func:`available_schemes` exactly.

    This is the metadata behind the :mod:`gog.colors` enums; the
    ``qualitative`` group is the one continuous-registry group not exposed
    as an enum, because all of its names also appear in
    :func:`available_palettes` (``gog.colors.categorical``).

    Examples:
        >>> "viridis" in available_schemes_by_kind()["sequential"]
        True
    """
    return dict(_native.available_schemes_by_kind())


def _display_notebook(obj: "Plot | Figure") -> None:
    """Notebook display for plots and figures: IPython's `display` when
    available (Jupyter), otherwise render to a temp file and open a
    browser."""
    try:
        from IPython.display import display as ipython_display  # type: ignore[import-not-found]
    except ImportError:
        obj.show()
        return
    ipython_display(obj)


async def _render_off_loop(fn: Any, /, *args: Any) -> Any:
    """Await a blocking native render call without blocking the loop.

    The call runs on the default thread-pool executor; the native method
    releases the GIL for the actual render, so the event loop, other
    coroutines and threads keep running while large plots render.
    """
    loop = asyncio.get_running_loop()
    return await loop.run_in_executor(None, lambda: fn(*args))


def ggplot(data: Any | None = None, mapping: "_native.aes | None" = None) -> "Plot":
    """Create a new plot specification.

    Args:
        data: A dataframe exposing ``__arrow_c_stream__`` (polars,
            pandas ≥ 2.2, pyarrow), a dict of columns (values may be
            lists, tuples, 1-D numpy arrays or other ``tolist()``-able
            array-likes, with numbers, strings, bools or ``None`` for
            missing), or an ndarray: 1-D becomes ``index``/``value``
            columns (a bare vector plots as x = row index, y = value
            unless aesthetics are mapped explicitly) and 2-D is treated
            as an image (``x`` = column index, ``y`` = row index,
            ``value`` = intensity) for `geom_raster`.
        mapping: The plot-default aesthetic mapping from :func:`aes`.
            Layers may override any aesthetic per layer (paper §4).

    Returns:
        A composable :class:`Plot`; chain ``geom_*``, ``stat_*``,
        ``scale_*``, ``facet_*`` and ``coord_*`` methods, then render
        with ``save``/``png``/``svg``/``show``.
    """
    return Plot._from_inner(_native.Plot(data, mapping))


from ._plot import Plot


from ._figure import Figure, figure
