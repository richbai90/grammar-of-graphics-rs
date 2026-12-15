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


class _Unset:
    """Sentinel for unspecified theme keyword arguments — distinct from
    ``None``, which explicitly blanks a chrome color (``theme(grid=None)``
    removes the gridlines)."""

    def __repr__(self) -> str:
        return "<unset>"


_UNSET = _Unset()

# The four chrome colors; these accept color specs, RGBA values, and
# explicit ``None`` to blank the element.
_THEME_COLOR_KEYS = ("background", "panel_bg", "grid", "text")


def _theme_kwargs(colors: "dict[str, Any]") -> "dict[str, Any]":
    """Normalize theme keyword arguments: non-color arguments drop
    ``None`` (unspecified); chrome colors use the ``_UNSET`` sentinel
    instead, so an explicit ``None`` blanks the element (passed through
    as the ``"none"`` spec)."""
    out: "dict[str, Any]" = {}
    for key, value in colors.items():
        if key in _THEME_COLOR_KEYS:
            if value is not _UNSET:
                out[key] = "none" if value is None else value
        elif value is not None:
            out[key] = value
    return out


_TOML_THEME_KEYS = frozenset(
    {
        "base_size",
        "family",
        "title_size",
        "axis_title_size",
        "axis_text_size",
        "strip_text_size",
        "legend_title_size",
        "legend_text_size",
        "axis_line_size",
        "axis_tick_size",
        "axis_tick_length",
        "tick_label_margin",
        "plot_margin",
        "panel_spacing",
        "grid_size",
        "background",
        "panel_bg",
        "grid",
        "text",
    }
)


def _read_theme_toml(source: str) -> "dict[str, Any]":
    """Read a flat theme file: every key names a :func:`theme` argument.

    TOML parsing uses the standard library (`tomllib`, Python ≥ 3.11),
    so theme files stay simple key = value tables — no nested objects to
    learn. Unknown keys fail with the full key list.
    """
    try:
        import tomllib
    except ImportError as e:  # pragma: no cover - Python ≥ 3.11 in practice
        raise ValueError("theme TOML files need Python ≥ 3.11 (tomllib)") from e
    try:
        with open(source, "rb") as f:
            raw = tomllib.load(f)
    except OSError as e:
        raise ValueError(f"cannot read theme file {source!r}: {e}") from e
    except tomllib.TOMLDecodeError as e:
        raise ValueError(f"invalid TOML in theme file {source!r}: {e}") from e
    unknown = sorted(set(raw) - _TOML_THEME_KEYS)
    if unknown:
        raise ValueError(
            f"unknown key(s) {unknown} in theme file {source!r}; valid keys are "
            f"{sorted(_TOML_THEME_KEYS)}"
        )
    for key, value in raw.items():
        if key in _THEME_COLOR_KEYS:
            # Chrome colors: a spec string, an RGBA array (3–4 numbers),
            # or "none" to blank the element.
            if not isinstance(value, (str, list)) or (
                isinstance(value, list)
                and (len(value) not in (3, 4) or not all(isinstance(v, (int, float)) for v in value))
            ):
                raise ValueError(
                    f"theme file key {key!r} must be a color spec string or "
                    f"an RGBA array of 3–4 numbers, got {type(value).__name__}"
                )
        elif not isinstance(value, (int, float, str)):
            raise ValueError(
                f"theme file key {key!r} must be a number or string, got "
                f"{type(value).__name__}"
            )
    return raw


def theme(
    source: "str | None" = None,
    base_size: "float | None" = None,
    family: "str | None" = None,
    title_size: "float | None" = None,
    axis_title_size: "float | None" = None,
    axis_text_size: "float | None" = None,
    strip_text_size: "float | None" = None,
    legend_title_size: "float | None" = None,
    legend_text_size: "float | None" = None,
    axis_line_size: "float | None" = None,
    axis_tick_size: "float | None" = None,
    axis_tick_length: "float | None" = None,
    tick_label_margin: "float | None" = None,
    plot_margin: "float | None" = None,
    panel_spacing: "float | None" = None,
    grid_size: "float | None" = None,
    background: "str | Sequence[float] | None" = _UNSET,
    panel_bg: "str | Sequence[float] | None" = _UNSET,
    grid: "str | Sequence[float] | None" = _UNSET,
    text: "str | Sequence[float] | None" = _UNSET,
) -> "_native.Theme":
    """Create a theme: one number derives every font size and layout
    metric (ggplot2 ``theme_gray`` style), with optional per-element
    overrides — and the full theme can come from a flat ``.toml`` file.

    Sizes are px at the 96 dpi reference density: ``base_size=12`` (the
    default) reproduces the historical output exactly (title 18, axis
    ticks 11, axis titles 13, strips 11, legend 12/11, colorbar labels
    10, figure titles 14). Layout metrics (margins, gaps, axis
    reservations) scale by ``base_size / 12``.

    The density for raster output is controlled separately via
    ``save(..., dpi=N)`` / ``png(..., dpi=N)``, which scale the whole
    design by ``N / 96`` while the physical size stays ``px / 96`` inch.

    Args:
        source: Optional path to a flat TOML theme file whose keys are
            exactly the other arguments of this function, e.g.::

                base_size = 12
                family = "sans-serif"
                background = "#FFFFFF"
                panel_bg = "#EBF0F5"
                grid = "#FFFFFF"
                text = "#000000"

            Explicit keyword arguments overrule values read from the
            file. Chrome colors in the file accept the same forms as the
            keyword arguments (a color spec string, an RGBA array, or
            ``"none"`` to blank the element). Unknown keys are rejected
            with the valid key list.
        base_size: Reference text size in px (default 12); must be
            positive.
        family: Font family (default ``"sans-serif"``).
        title_size: Plot title override in px (derived ``1.5 × base``).
        axis_title_size: Axis title override in px (``1.1 × base``).
        axis_text_size: Axis tick label override in px (``0.9 × base``);
            also the default size for `geom_text` labels.
        strip_text_size: Facet strip label override in px (``0.9 ×
            base``).
        legend_title_size: Legend title override in px (``1.0 × base``).
        legend_text_size: Legend entry text override in px (``0.9 ×
            base``).
        axis_line_size: Axis bar (spine) thickness override in px;
            ``0`` removes the bars (default 1 px, density-scaled).
        axis_tick_size: Tick mark thickness override in px; ``0``
            removes the marks (default 2 px).
        axis_tick_length: Tick mark length override in px (default 4).
        tick_label_margin: Gap between the panel edge and the tick
            labels in px (default 6).
        plot_margin: Outer padding around the whole plot in px
            (default 18).
        panel_spacing: Gap between facet panels in px (default 12).
        grid_size: Gridline thickness override in px; ``0`` removes the
            gridlines (default 1 px, density-scaled).
        background: Canvas color behind the margins and axis chrome
            (default white) — a color spec (``#RRGGBB``/``#RRGGBBAA``,
            ``greyNN``, common names), an RGBA value (3–4 numbers:
            floats in ``0.0..=1.0`` or ints in ``0..=255``), or ``None``
            to blank the canvas (transparent).
        panel_bg: Panel fill behind the data (default ``#EBF0F5``, the
            ggplot2 grey; same accepted forms; ``None`` removes the
            panel fill).
        grid: Grid line color (default white; same accepted forms).
            ``None`` (or the string ``"none"``) removes the gridlines.
        text: Chrome text and tick-mark color (title, axis text, strips,
            legends; default black; same accepted forms; ``None`` makes
            the chrome text invisible).

    Returns:
        A :class:`Theme` accepted by :func:`figure` (applies to the
        figure chrome and every subplot) — a ``Plot`` picks its theme up
        via ``Plot.theme(...)``.
    """
    explicit = _theme_kwargs(
        {
            "base_size": base_size,
            "family": family,
            "title_size": title_size,
            "axis_title_size": axis_title_size,
            "axis_text_size": axis_text_size,
            "strip_text_size": strip_text_size,
            "legend_title_size": legend_title_size,
            "legend_text_size": legend_text_size,
            "axis_line_size": axis_line_size,
            "axis_tick_size": axis_tick_size,
            "axis_tick_length": axis_tick_length,
            "tick_label_margin": tick_label_margin,
            "plot_margin": plot_margin,
            "panel_spacing": panel_spacing,
            "grid_size": grid_size,
            "background": background,
            "panel_bg": panel_bg,
            "grid": grid,
            "text": text,
        }
    )
    props: "dict[str, Any]" = _read_theme_toml(source) if source is not None else {}
    props.update(explicit)
    return _native.Theme(**props)


# Module-level alias: scopes that take a `theme` parameter (figure,
# Plot.theme) shadow the public name and call through this instead.
_theme = theme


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


class Plot:
    """A composable plot specification.

    A plot combines a default dataset and mapping with layers of
    (geom, stat, position), one scale per aesthetic, a facet spec and a
    coordinate system (paper §3). Every chain method returns a new
    independent :class:`Plot`, so partial specs stay reusable.

    Layer kwargs shared by all geoms:

    - aesthetic names mapped to column names, constants (including RGBA
      values for ``color=``/``fill=``) or :func:`after_stat` values
      (``color="clarity"``, ``fill=(0.2, 0.4, 0.8)``,
      ``y=after_stat("count")``);
    - ``data=``: per-layer dataset override (Minard-style, paper §5);
    - ``position=``: ``"identity"`` (default), ``"stack"``, ``"dodge"``
      or ``"jitter"`` — ``"stack"`` is the default for `geom_bar` and
      `geom_histogram`.

    Render with `save`, `png`, `svg`, or let Jupyter call the repr
    hooks automatically.
    """

    __slots__ = ("_inner",)

    _inner: "_native.Plot"

    @classmethod
    def _from_inner(cls, inner: "_native.Plot") -> "Plot":
        """Re-wrap a native spec so chains keep the documented type."""
        plot = cls.__new__(cls)
        plot._inner = inner
        return plot

    def __init__(
        self,
        data: Any | None = None,
        mapping: "_native.aes | None" = None,
    ) -> None:
        """Create a plot from a dataset and a default `aes` mapping."""
        self._inner = _native.Plot(data, mapping)

    def __repr__(self) -> str:
        """One-line summary of the spec."""
        return repr(self._inner)

    # -- Layers -------------------------------------------------------------

    def geom_point(self, **kwargs: Any) -> "Plot":
        """Add a point layer.

        Kwargs name aesthetics (``x=``, ``color=``, ``shape=``, ...);
        ``data=`` overrides the layer dataset; ``position=`` may be a
        :class:`Position` member or one of ``"identity"``, ``"stack"``,
        ``"dodge"``, ``"jitter"``.
        """
        return Plot._from_inner(self._inner.geom_point(**kwargs))

    def geom_text(self, **kwargs: Any) -> "Plot":
        """Add a text layer drawing the ``label`` aesthetic at each
        position; ``size=`` (a constant number) sets the font size."""
        return Plot._from_inner(self._inner.geom_text(**kwargs))

    def geom_path(self, **kwargs: Any) -> "Plot":
        """Add a path layer connecting rows in data order; paths are
        split by the ``group`` aesthetic (Minard's march, paper §5)."""
        return Plot._from_inner(self._inner.geom_path(**kwargs))

    def geom_line(self, **kwargs: Any) -> "Plot":
        """Add a line layer: a path whose points are sorted by x within
        each group."""
        return Plot._from_inner(self._inner.geom_line(**kwargs))

    def geom_polygon(self, **kwargs: Any) -> "Plot":
        """Add a filled polygon layer; polygons close per ``group``."""
        return Plot._from_inner(self._inner.geom_polygon(**kwargs))

    def geom_bar(
        self,
        width: float | None = None,
        **kwargs: Any,
    ) -> "Plot":
        """Add a bar layer: counts per discrete x level by default
        (stacked when a fill/color aesthetic is present), or identity
        bars when y is mapped with an identity stat.

        Args:
            width: Bar width as a fraction of the discrete slot; 1.0
                fills the slot (required for full-circle pies, §6.2).
        """
        if width is not None:
            kwargs["width"] = width
        return Plot._from_inner(self._inner.geom_bar(**kwargs))

    def geom_histogram(
        self,
        bin_width: float | None = None,
        bins: int | None = None,
        **kwargs: Any,
    ) -> "Plot":
        """Add a histogram layer: bin stat + bar.

        Binning is parameterized by width (paper §6.1): give
        ``bin_width=`` (data units), or ``bins=`` (default 30), or
        ``breaks=[...]``. Bin widths resolve on the full data range so
        facetted histograms share edges. Stacks when a fill aesthetic
        is present.
        """
        if bin_width is not None:
            kwargs["bin_width"] = bin_width
        if bins is not None:
            kwargs["bins"] = bins
        return Plot._from_inner(self._inner.geom_histogram(**kwargs))

    def geom_boxplot(self, **kwargs: Any) -> "Plot":
        """Add a boxplot layer: per-group five-number summaries with
        whiskers, box and median."""
        return Plot._from_inner(self._inner.geom_boxplot(**kwargs))

    def geom_errorbar(self, **kwargs: Any) -> "Plot":
        """Add an error-bar layer; requires ``ymin``/``ymax`` interval
        columns (from a stat or after-stat mappings)."""
        return Plot._from_inner(self._inner.geom_errorbar(**kwargs))

    def geom_ribbon(self, **kwargs: Any) -> "Plot":
        """Add a ribbon (band) layer spanning ``ymin`` to ``ymax`` —
        e.g. a density curve or a confidence band."""
        return Plot._from_inner(self._inner.geom_ribbon(**kwargs))

    def geom_tile(self, **kwargs: Any) -> "Plot":
        """Add a tile layer: rectangle cells centered at ``(x, y)`` with
        small gaps (``width=`` sets the cell fraction, default 0.9);
        fill comes from the fill/color scale. Heatmap geometry
        (paper §3.1.3)."""
        return Plot._from_inner(self._inner.geom_tile(**kwargs))

    def geom_raster(
        self,
        image: "Any | None" = None,
        origin: "str | None" = None,
        **kwargs: Any,
    ) -> "Plot":
        """Add a raster layer: rectangle cells centered at ``(x, y)``
        filling their extents completely (no gaps).

        Pass a 2-D numeric array (numpy ndarray or nested sequences) as
        ``image=`` to render it the way matplotlib's ``imshow`` does:
        ``x`` = column index, ``y`` = row index (row 0 at the top for the
        default ``origin="upper"``), the value on the fill scale, and the
        axes pinned to the pixel grid with no padding. A 3-D ``(H, W, 3
        | 4)`` array renders as a true-color RGB(A) image — float arrays
        are treated as ``[0, 1]`` intensities, other dtypes as ``[0,
        255]`` (channels are used as-is; convert BGR→RGB yourself when
        coming from cv2).

        With no position aesthetics mapped and image-style plot data
        (columns ``x``, ``y``, ``value`` — e.g. ``ggplot(two_d_array)``),
        the mapping and image geometry are applied automatically.

        Args:
            image: A 2-D value array or a 3-D RGB(A) array to render.
            origin: ``"upper"`` (default, row 0 at the top like imshow)
                or ``"lower"`` (row 0 at the bottom).
        """
        return Plot._from_inner(self._inner.geom_raster(image=image, origin=origin, **kwargs))

    def geom_matrix(
        self,
        labels: "Any | None" = None,
        **kwargs: Any,
    ) -> "Plot":
        """Add a matrix layer: contiguous full-slot cells for confidence
        matrices, cross-correlations and other gridded value displays
        (rows on y, columns on x, value on the fill/color scale).

        With image-style plot data (columns ``x``, ``y``, ``value`` —
        e.g. ``ggplot(matrix_2d)``), the mapping is applied
        automatically.

        Args:
            labels: ``True`` annotates each cell with its fill
                variable's value, ``"percent"`` with the percentage
                form — the reserved ``after_stat("percent")`` reference,
                which any ``aes(label=...)`` can use directly
                (``0.075`` → ``"7.5%"``); ``False``/``None`` draws no
                cell annotations.
        """
        return Plot._from_inner(self._inner.geom_matrix(labels=labels, **kwargs))

    def geom_image(
        self,
        image_path: "str | None" = None,
        **kwargs: Any,
    ) -> "Plot":
        """Add an image-stamp layer: one image per row, drawn centered
        at ``(x, y)``.

        The ``image`` aesthetic names a column of file paths, or pass a
        constant ``image_path=``. ``size=`` sets the stamp width in px
        (default 48); height follows the aspect ratio.

        Args:
            image_path: A constant image file path for every row.
        """
        if image_path is not None:
            kwargs["image_path"] = image_path
        return Plot._from_inner(self._inner.geom_image(**kwargs))

    def geom_jitter(self, **kwargs: Any) -> "Plot":
        """Add a point layer with uniform jitter to reduce
        overplotting; ``amount=`` (a fraction of the panel) controls
        the spread."""
        return Plot._from_inner(self._inner.geom_jitter(**kwargs))

    def geom_density(self, **kwargs: Any) -> "Plot":
        """Add a density layer: a Gaussian kernel density estimate
        drawn as a filled ribbon.

        ``bandwidth=`` overrides Silverman's rule of thumb; ``n=``
        sets the evaluation grid resolution (default 100).
        """
        return Plot._from_inner(self._inner.geom_density(**kwargs))

    def geom_contour(self, **kwargs: Any) -> "Plot":
        """Add a contour layer: isolines of a 2d Gaussian kernel
        density estimate via marching squares.

        Needs x and y aesthetics; ``n=`` sets the evaluation grid
        resolution (default 30).
        """
        return Plot._from_inner(self._inner.geom_contour(**kwargs))

    def stat_qq(self, **kwargs: Any) -> "Plot":
        """Add a quantile-quantile layer: the sorted sample (the y
        aesthetic, or x when y is absent) against theoretical normal
        quantiles."""
        return Plot._from_inner(self._inner.stat_qq(**kwargs))

    def stat_quantile(self, **kwargs: Any) -> "Plot":
        """Add quantile-regression lines fitted by iteratively
        reweighted least squares; ``quantiles=[0.25, 0.75]`` picks the
        levels (default 0.25/0.5/0.75)."""
        return Plot._from_inner(self._inner.stat_quantile(**kwargs))

    def stat_smooth(
        self,
        se: bool | None = None,
        **kwargs: Any,
    ) -> "Plot":
        """Add a smooth layer: a least-squares line of y on x with a
        standard-error band, evaluated on an ``n=``-point grid.

        Args:
            se: Draw the standard-error band (default true).
        """
        if se is not None:
            kwargs["se"] = se
        return Plot._from_inner(self._inner.stat_smooth(**kwargs))

    def stat_bin(
        self,
        bin_width: float | None = None,
        bins: int | None = None,
        breaks: Sequence[float] | None = None,
        **kwargs: Any,
    ) -> "Plot":
        """Add an explicit bin + bar layer.

        Args:
            bin_width: Fixed bin width in data units.
            bins: Number of bins (default 30).
            breaks: Explicit bin edges.
        """
        if bin_width is not None:
            kwargs["bin_width"] = bin_width
        if bins is not None:
            kwargs["bins"] = bins
        if breaks is not None:
            kwargs["breaks"] = breaks
        return Plot._from_inner(self._inner.stat_bin(**kwargs))

    def stat_bin2d(
        self,
        bins: "int | None" = None,
        bin_width: "float | None" = None,
        bin_height: "float | None" = None,
        **kwargs: Any,
    ) -> "Plot":
        """Add a 2d-binned raster layer: rectangular binning of ``(x,
        y)`` (paper Table 7's bin in two dimensions), one cell per
        non-empty bin with the count (or density, via a fill mapping)
        on the fill scale.

        Args:
            bins: Number of bins per axis (default 30).
            bin_width: Fixed cell width on x, in data units.
            bin_height: Fixed cell height on y, in data units.
        """
        if bins is not None:
            kwargs["bins"] = bins
        if bin_width is not None:
            kwargs["bin_width"] = bin_width
        if bin_height is not None:
            kwargs["bin_height"] = bin_height
        return Plot._from_inner(self._inner.stat_bin2d(**kwargs))

    def annotate_image(
        self,
        source: "bytes | str",
        xmin: float,
        xmax: float,
        ymin: float,
        ymax: float,
    ) -> "Plot":
        """Add an image annotation spanning a data-space rectangle.

        Drawn under every layer in each panel (ggplot2 annotation
        semantics), stretched to the rectangle corners.

        Args:
            source: Encoded image bytes (PNG/JPEG/GIF/BMP) or a path to
                an image file (read on call).
            xmin/xmax/ymin/ymax: The rectangle corners in data
                coordinates.
        """
        if isinstance(source, str):
            with open(source, "rb") as f:
                data = f.read()
        else:
            data = source
        return Plot._from_inner(
            self._inner.annotate_image(data, xmin, xmax, ymin, ymax)
        )

    # -- Scales -------------------------------------------------------------

    def scale_x_log10(self) -> "Plot":
        """Log10-transform the x domain **before** statistics (paper
        §2.2: scale transformations precede statistical ones)."""
        return Plot._from_inner(self._inner.scale_x_log10())

    def scale_y_log10(self) -> "Plot":
        """Log10-transform the y domain before statistics."""
        return Plot._from_inner(self._inner.scale_y_log10())

    def scale_x_reverse(self) -> "Plot":
        """Reverse the x axis direction."""
        return Plot._from_inner(self._inner.scale_x_reverse())

    def scale_y_reverse(self) -> "Plot":
        """Reverse the y axis direction."""
        return Plot._from_inner(self._inner.scale_y_reverse())

    def scale_x_continuous(
        self,
        limits: "tuple[float, float] | None" = None,
        breaks: Sequence[float] | None = None,
        labels: Sequence[str] | None = None,
        name: str | None = None,
    ) -> "Plot":
        """Configure the x scale.

        Args:
            limits: Data-space domain ``(lo, hi)``.
            breaks: Explicit tick positions.
            labels: Labels aligned with the breaks.
            name: Axis title override.
        """
        return Plot._from_inner(
            self._inner.scale_x_continuous(limits, breaks, labels, name)
        )

    def scale_y_continuous(
        self,
        limits: "tuple[float, float] | None" = None,
        breaks: Sequence[float] | None = None,
        labels: Sequence[str] | None = None,
        name: str | None = None,
    ) -> "Plot":
        """Configure the y scale (see `scale_x_continuous`)."""
        return Plot._from_inner(
            self._inner.scale_y_continuous(limits, breaks, labels, name)
        )

    def scale_fill_continuous(
        self,
        limits: "tuple[float, float] | None" = None,
        breaks: "Sequence[float] | None" = None,
        labels: "Sequence[str] | None" = None,
        name: "str | None" = None,
    ) -> "Plot":
        """Configure the fill scale: data-space ``limits`` (e.g. matching
        value ranges across figure subplots so their scales can be
        gathered), legend ``breaks``/``labels``, and legend ``name``."""
        return Plot._from_inner(
            self._inner.scale_fill_continuous(limits, breaks, labels, name)
        )

    def scale_color_continuous(
        self,
        limits: "tuple[float, float] | None" = None,
        breaks: "Sequence[float] | None" = None,
        labels: "Sequence[str] | None" = None,
        name: "str | None" = None,
    ) -> "Plot":
        """Configure the color scale (see :meth:`scale_fill_continuous`)."""
        return Plot._from_inner(
            self._inner.scale_color_continuous(limits, breaks, labels, name)
        )

    def scale_color_manual(
        self, values: "dict[str, str | Sequence[float]]"
    ) -> "Plot":
        """Map discrete color levels by name, e.g.
        ``{"a": "red", "b": "#00FF00", "c": "grey50", "d": (0.2, 0.4, 0.8)}``
        — keyed entries match by level name with positional fallback;
        values are color specs or RGBA values (3–4 numbers, floats in
        ``0.0..=1.0`` or ints in ``0..=255``)."""
        return Plot._from_inner(self._inner.scale_color_manual(values))

    def colorbar(
        self,
        position: "str | None" = None,
        scheme: "str | colors.Ramp | None" = None,
        height: "float | None" = None,
        width: "float | None" = None,
    ) -> "Plot":
        """Configure the colorbar (continuous legend) placement, color
        scheme and geometry.

        Args:
            position: ``"right"`` (default, vertical bar right of the
                panels), ``"left"``, or ``"none"`` to hide all legends
                (the panel reclaims the space).
            scheme: A named scientific color scheme for the fill
                aesthetic — any of the 300+ built-in colormaps
                (``"viridis"``, ``"magma"``, ``"plasma"``, ``"inferno"``,
                ``"cividis"``, ``"batlow"``, ``"mako"``, ``"rocket"``,
                …), or a :mod:`gog.colors` enum member
                (``colors.continuous.viridis``). Names are
                case-insensitive. Equivalent to :meth:`scale_fill_cmap`;
                see :func:`available_schemes` for the full list.
            height: Bar height as a fraction of the total figure height
                when ≤ 1.0 (default 1.0 — the full panel height), or
                absolute px when > 1.0. The bar is centered on the panel
                and clamped into the panel span.
            width: Bar width as a fraction of the total figure width when
                ≤ 1.0, or absolute px when > 1.0 (truncated; default 18).
        """
        if scheme is not None:
            scheme = _cmap_scheme(scheme, "colorbar")
        return Plot._from_inner(
            self._inner.colorbar(
                position=position, scheme=scheme, height=height, width=width
            )
        )

    def scale_fill_cmap(
        self, name: "str | colors.Ramp"
    ) -> "Plot":
        """Map the fill aesthetic through a named scientific color
        scheme: any of the registry's colormaps — ``"viridis"``,
        ``"magma"``, ``"plasma"``, ``"inferno"``, ``"cividis"``,
        ``"batlow"``, ``"mako"``, ``"rocket"``, ... (300+ built-in; see
        :func:`available_schemes`; case-insensitive). Typed members from
        :mod:`gog.colors` are accepted instead of strings:
        ``scale_fill_cmap(colors.continuous.algae)``."""
        return Plot._from_inner(
            self._inner.scale_fill_cmap(_cmap_scheme(name, "scale_fill_cmap"))
        )

    def scale_color_cmap(
        self, name: "str | colors.Ramp"
    ) -> "Plot":
        """Map the color aesthetic through a named scientific color
        scheme (see :meth:`scale_fill_cmap`)."""
        return Plot._from_inner(
            self._inner.scale_color_cmap(_cmap_scheme(name, "scale_color_cmap"))
        )

    def scale_fill_brewer(
        self, name: "str | colors.categorical"
    ) -> "Plot":
        """Map the fill aesthetic through a named qualitative palette —
        ColorBrewer's ``"Set1"``, ``"Set2"``, ``"Set3"``, ``"Dark2"``,
        ``"Paired"``, ``"Accent"``, D3's ``"Tableau10"`` and more
        (see :func:`available_palettes`). Levels cycle through the fixed
        colors when there are more categories than palette entries.
        Typed members from :mod:`gog.colors` are accepted instead of
        strings: ``scale_fill_brewer(colors.categorical.Set1)``."""
        return Plot._from_inner(
            self._inner.scale_fill_brewer(_palette_name(name, "scale_fill_brewer"))
        )

    def scale_color_brewer(
        self, name: "str | colors.categorical"
    ) -> "Plot":
        """Map the color aesthetic through a named qualitative palette
        (see :meth:`scale_fill_brewer`)."""
        return Plot._from_inner(
            self._inner.scale_color_brewer(_palette_name(name, "scale_color_brewer"))
        )

    def scale_fill_scheme(
        self, name: "str | colors.Scheme"
    ) -> "Plot":
        """Map the fill aesthetic through a named scheme from the full
        registry: continuous colormaps (``"viridis"``, ``"batlow"``,
        ``"RdBu"``, ...; see :func:`available_schemes`) become
        multi-stop ramps and qualitative palettes (``"Set1"``,
        ``"Tableau10"``, ...; see :func:`available_palettes`) become
        fixed categorical colors (cycled for excess levels). The domain
        kind stays data-driven, so a ramp on discrete data samples
        evenly and a palette on continuous data steps through its
        colors. Typed members from :mod:`gog.colors` are accepted
        instead of strings."""
        return Plot._from_inner(
            self._inner.scale_fill_scheme(_scheme_name(name, "scale_fill_scheme"))
        )

    def scale_color_scheme(
        self, name: "str | colors.Scheme"
    ) -> "Plot":
        """Map the color aesthetic through a named scheme (see
        :meth:`scale_fill_scheme`)."""
        return Plot._from_inner(
            self._inner.scale_color_scheme(_scheme_name(name, "scale_color_scheme"))
        )

    def scale_colour_manual(
        self, values: "dict[str, str | Sequence[float]]"
    ) -> "Plot":
        """Alias for `scale_color_manual`."""
        return Plot._from_inner(self._inner.scale_colour_manual(values))

    def scale_fill_manual(
        self, values: "dict[str, str | Sequence[float]]"
    ) -> "Plot":
        """Map discrete fill levels to colors by name (color specs or
        RGBA values, as in :meth:`scale_color_manual`)."""
        return Plot._from_inner(self._inner.scale_fill_manual(values))

    def scale_size(
        self,
        range: "tuple[float, float]",
        breaks: Sequence[float] | None = None,
        labels: Sequence[str] | None = None,
        limits: "tuple[float, float] | None" = None,
    ) -> "Plot":
        """Map a continuous variable to size in px (Minard:
        ``scale_size(range=(1, 10), breaks=[...], labels=[...])``).

        Args:
            range: Output size range ``(min, max)`` in pixels.
            breaks: Legend breaks in data units.
            labels: Legend labels aligned with the breaks.
            limits: Domain clamp ``(lo, hi)``.
        """
        return Plot._from_inner(
            self._inner.scale_size(range, breaks, labels, limits)
        )

    # -- Labels -------------------------------------------------------------

    def xlab(self, label: str) -> "Plot":
        """Set the x axis title."""
        return Plot._from_inner(self._inner.xlab(label))

    def ylab(self, label: str) -> "Plot":
        """Set the y axis title."""
        return Plot._from_inner(self._inner.ylab(label))

    def ggtitle(self, title: str) -> "Plot":
        """Set the plot title."""
        return Plot._from_inner(self._inner.ggtitle(title))

    def labs(
        self,
        title: str | None = None,
        x: str | None = None,
        y: str | None = None,
    ) -> "Plot":
        """Set title and axis labels in one call."""
        return Plot._from_inner(self._inner.labs(title, x, y))

    # -- Facets & coordinates ----------------------------------------------

    def facet_wrap(
        self,
        *vars: str,
        ncol: "int | None" = None,
        nrow: "int | None" = None,
    ) -> "Plot":
        """Facet by one or more variables into panels laid out
        left-to-right, top-to-bottom; ``ncol=``/``nrow=`` shape the
        grid (default: roughly square)."""
        return Plot._from_inner(self._inner.facet_wrap(*vars, ncol=ncol, nrow=nrow))

    def facet_grid(
        self,
        rows: "str | Sequence[str] | None" = None,
        cols: "str | Sequence[str] | None" = None,
    ) -> "Plot":
        """Facet into a row × col panel matrix (empty panels are kept);
        column strips go on top, row strips on the right."""
        return Plot._from_inner(self._inner.facet_grid(rows=rows, cols=cols))

    def coord_cartesian(self) -> "Plot":
        """Use standard Cartesian coordinates (the default)."""
        return Plot._from_inner(self._inner.coord_cartesian())

    def coord_log(
        self,
        log_x: bool = True,
        log_y: bool = False,
        base: float = 10.0,
    ) -> "Plot":
        """Apply a log transform at draw time (paper §6.3: the coord
        transform is the last step, so straight geoms become curves).

        For log axis ticks prefer `scale_x_log10` /
        `scale_y_log10`, which transform before statistics.
        """
        return Plot._from_inner(self._inner.coord_log(log_x, log_y, base))

    def coord_polar(
        self,
        theta: str = "y",
        start: float = 0.0,
        direction: float = 1.0,
    ) -> "Plot":
        """Use polar coordinates (paper §6.2).

        Args:
            theta: ``"y"`` maps bar height to angle (pie charts);
                ``"x"`` maps it to the radius (bullseyes). Combine with
                ``geom_bar(width=1.0)`` for full-circle pies.
            start: Opening angle in degrees.
            direction: +1 counterclockwise, -1 clockwise.
        """
        return Plot._from_inner(self._inner.coord_polar(theta, start, direction))

    # -- Theme ---------------------------------------------------------------

    def theme(
        self,
        source: "str | None" = None,
        base_size: "float | None" = None,
        family: "str | None" = None,
        title_size: "float | None" = None,
        axis_title_size: "float | None" = None,
        axis_text_size: "float | None" = None,
        strip_text_size: "float | None" = None,
        legend_title_size: "float | None" = None,
        legend_text_size: "float | None" = None,
        axis_line_size: "float | None" = None,
        axis_tick_size: "float | None" = None,
        axis_tick_length: "float | None" = None,
        tick_label_margin: "float | None" = None,
        plot_margin: "float | None" = None,
        panel_spacing: "float | None" = None,
        grid_size: "float | None" = None,
        background: "str | Sequence[float] | None" = _UNSET,
        panel_bg: "str | Sequence[float] | None" = _UNSET,
        grid: "str | Sequence[float] | None" = _UNSET,
        text: "str | Sequence[float] | None" = _UNSET,
    ) -> "Plot":
        """Set the plot theme (chainable).

        One ``base_size=`` derives every font size and layout metric
        (see :func:`gog.theme` for the full semantics); per-element
        overrides in px win over the derived sizes; the structural
        sizes set chrome geometry in px (``axis_line_size=``,
        ``axis_tick_size=``, ``axis_tick_length=``, ``tick_label_margin=``,
        ``plot_margin=``, ``panel_spacing=``, ``grid_size=``); chrome
        colors (``background=``, ``panel_bg=``, ``grid=``, ``text=``)
        accept color specs (hex like ``#RRGGBB``, ``greyNN``, common
        names), RGBA values (3–4 numbers), or ``None`` to blank the
        element (``theme(grid=None)`` removes the gridlines);
        unspecified fields keep their current values.

        ``source=`` (first positional argument) may be a path to a flat
        TOML theme file whose keys match this method's arguments — the
        file defines the base theme and explicit keyword arguments
        overrule it. Unspecified properties then keep the plot's
        existing values. ``base_size=12`` (the default) reproduces the
        historical output exactly.
        """
        colors = {"background": background, "panel_bg": panel_bg, "grid": grid, "text": text}
        if source is None:
            return Plot._from_inner(
                self._inner.theme(
                    base_size=base_size,
                    family=family,
                    title_size=title_size,
                    axis_title_size=axis_title_size,
                    axis_text_size=axis_text_size,
                    strip_text_size=strip_text_size,
                    legend_title_size=legend_title_size,
                    legend_text_size=legend_text_size,
                    axis_line_size=axis_line_size,
                    axis_tick_size=axis_tick_size,
                    axis_tick_length=axis_tick_length,
                    tick_label_margin=tick_label_margin,
                    plot_margin=plot_margin,
                    panel_spacing=panel_spacing,
                    grid_size=grid_size,
                    **_theme_kwargs(colors),
                )
            )
        # TOML path: resolve the file into a concrete theme (explicit
        # keyword arguments overrule the file), then apply its values
        # onto the plot — unset properties keep the plot's current ones.
        resolved = theme(
            source,
            base_size=base_size,
            family=family,
            title_size=title_size,
            axis_title_size=axis_title_size,
            axis_text_size=axis_text_size,
            strip_text_size=strip_text_size,
            legend_title_size=legend_title_size,
            legend_text_size=legend_text_size,
            axis_line_size=axis_line_size,
            axis_tick_size=axis_tick_size,
            axis_tick_length=axis_tick_length,
            tick_label_margin=tick_label_margin,
            plot_margin=plot_margin,
            panel_spacing=panel_spacing,
            grid_size=grid_size,
            background=background,
            panel_bg=panel_bg,
            grid=grid,
            text=text,
        )
        return Plot._from_inner(
            self._inner.theme(
                base_size=resolved.base_size,
                family=resolved.family,
                title_size=resolved.title_size,
                axis_title_size=resolved.axis_title_size,
                axis_text_size=resolved.axis_text_size,
                strip_text_size=resolved.strip_text_size,
                legend_title_size=resolved.legend_title_size,
                legend_text_size=resolved.legend_text_size,
                axis_line_size=resolved.axis_line_size,
                axis_tick_size=resolved.axis_tick_size,
                axis_tick_length=resolved.axis_tick_length,
                tick_label_margin=resolved.tick_label_margin,
                plot_margin=resolved.plot_margin,
                panel_spacing=resolved.panel_spacing,
                grid_size=resolved.grid_size,
                background=resolved.background,
                panel_bg=resolved.panel_bg,
                grid=resolved.grid,
                text=resolved.text,
            )
        )

    # -- Output -------------------------------------------------------------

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

        ``width=``/``height=`` set the canvas in px at the 96 dpi
        reference density (``None`` = the plot's configured size);
        ``physical=`` tags the SVG root with pt print units so the
        document embeds at ``px / 96`` inch; ``dpi=`` sets the PNG raster
        density — pixels, fonts, margins and stroke widths scale by
        ``dpi / 96`` while the physical size stays ``px / 96`` inch
        (default 96 = today's output; capped at 9600 since pixel count
        grows with dpi²). A ``.pdf`` suffix writes a single-page vector
        PDF of ``px / 96`` inch — resolution-independent, with the text
        kept as selectable glyphs.
        """
        return self._inner.save(path, width, height, dpi, physical)

    def png(
        self,
        width: "int | None" = None,
        height: "int | None" = None,
        dpi: "int | None" = None,
    ) -> bytes:
        """Render to PNG bytes at ``dpi=`` raster density (default 96;
        see `save` for the density semantics; the GIL is released during
        rendering)."""
        return self._inner.png(width, height, dpi)

    def svg(
        self,
        width: "int | None" = None,
        height: "int | None" = None,
        physical: bool = False,
    ) -> str:
        """Render to an SVG string at ``width=`` × ``height=`` px
        (``None`` = the plot's configured size); ``physical=`` tags the
        root with pt print units (px × 72/96)."""
        return self._inner.svg(width, height, physical)

    def pdf(
        self,
        width: "int | None" = None,
        height: "int | None" = None,
    ) -> bytes:
        """Render to a single-page vector PDF of ``px / 96`` inch
        (``None`` = the plot's configured size): shapes stay true
        vectors and text stays embedded as selectable glyphs, so the
        page is resolution-independent — use ``width=``/``height=`` to
        set the physical print size, not the pixel density."""
        return self._inner.pdf(width, height)

    async def svg_async(
        self,
        width: "int | None" = None,
        height: "int | None" = None,
        physical: bool = False,
    ) -> str:
        """Awaitable :meth:`svg` for large plots: renders off the GIL on
        a thread-pool executor and returns an ``asyncio`` future, so the
        event loop and other threads keep running while this plot
        renders. Cancel the await to stop waiting (an in-flight render
        still runs to completion in the background; its result is
        discarded)."""
        return await _render_off_loop(self._inner.svg, width, height, physical)

    async def png_async(
        self,
        width: "int | None" = None,
        height: "int | None" = None,
        dpi: "int | None" = None,
    ) -> bytes:
        """Awaitable :meth:`png` for large plots — renders off the GIL
        (see :meth:`svg_async` for the concurrency semantics)."""
        return await _render_off_loop(self._inner.png, width, height, dpi)

    async def pdf_async(
        self,
        width: "int | None" = None,
        height: "int | None" = None,
    ) -> bytes:
        """Awaitable :meth:`pdf` for large plots — renders off the GIL
        (see :meth:`svg_async` for the concurrency semantics)."""
        return await _render_off_loop(self._inner.pdf, width, height)

    async def save_async(
        self,
        path: str,
        width: "int | None" = None,
        height: "int | None" = None,
        dpi: "int | None" = None,
        physical: bool = False,
    ) -> None:
        """Awaitable :meth:`save` for large plots — renders off the GIL
        (see :meth:`svg_async` for the concurrency semantics); the file
        write happens after the render completes."""
        return await _render_off_loop(
            self._inner.save, path, width, height, dpi, physical
        )

    def show(self) -> None:
        """Render the plot, write it to a temp file and open it in the
        system browser (for non-Jupyter use)."""
        return self._inner.show()

    def display(self) -> None:
        """Display the plot in the current notebook or console.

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
