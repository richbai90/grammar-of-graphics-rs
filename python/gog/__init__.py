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
values), or an ndarray (1-D → a ``value`` column, 2-D → an image for
``geom_raster``). In Jupyter, plots render automatically via the
PNG/SVG repr hooks.

The public API here is plain, documented Python that wraps the compiled
:gmod:`gog._native` module, so editors and ``help()`` show complete
documentation without needing the binary inspected. The native classes
keep full type stubs in ``python/gog/_native.pyi``.
"""

from typing import Any, Sequence

from gog import _native
from gog._native import AfterStat, __version__

__all__ = [
    "AfterStat",
    "Figure",
    "Plot",
    "__version__",
    "aes",
    "after_stat",
    "figure",
    "ggplot",
]

__version__ = __version__


def aes(
    *args: "str | int | float | bool | AfterStat",
    **kwargs: "str | int | float | bool | AfterStat",
) -> "_native.aes":
    """Create an aesthetic mapping (the ``aes`` of the grammar).

    Positional arguments fill ``x`` then ``y``; keyword arguments name
    aesthetics directly: ``x``, ``y``, ``color``, ``fill``, ``shape``,
    ``size``, ``alpha``, ``linetype``, ``weight``, ``label`` and
    ``group``.

    Values may be column names (``color="clarity"``), constants
    (``x="", size=4``), or statistic-computed variables via
    :func:`after_stat` (``y=after_stat("count")``, paper §6.1).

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


def ggplot(data: Any | None = None, mapping: "_native.aes | None" = None) -> "Plot":
    """Create a new plot specification.

    Args:
        data: A dataframe exposing ``__arrow_c_stream__`` (polars,
            pandas ≥ 2.2, pyarrow), a dict of columns (values may be
            lists, tuples, 1-D numpy arrays or other ``tolist()``-able
            array-likes, with numbers, strings, bools or ``None`` for
            missing), or an ndarray: 1-D becomes a ``value`` column and
            2-D is treated as an image (``x`` = column index, ``y`` =
            row index, ``value`` = intensity) for `geom_raster`.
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

    - aesthetic names mapped to column names, constants or
      :func:`after_stat` values (``color="clarity"``,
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
        ``data=`` overrides the layer dataset; ``position=`` may be
        ``"identity"``, ``"stack"``, ``"dodge"`` or ``"jitter"``.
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

    def scale_color_manual(self, values: "dict[str, str]") -> "Plot":
        """Map discrete color levels by name, e.g.
        ``{"a": "red", "b": "#00FF00", "c": "grey50"}`` — keyed entries
        match by level name with positional fallback."""
        return Plot._from_inner(self._inner.scale_color_manual(values))

    def colorbar(
        self,
        position: "str | None" = None,
        scheme: "str | None" = None,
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
                aesthetic — any of the ~48 built-in colormaps
                (``"viridis"``, ``"magma"``, ``"plasma"``, ``"inferno"``,
                ``"cividis"``, ``"batlow"``, ``"mako"``, ``"rocket"``,
                …). Names are case-insensitive. Equivalent to
                :meth:`scale_fill_cmap`.
            height: Bar height as a fraction of the total figure height
                when ≤ 1.0 (default 1.0 — the full panel height), or
                absolute px when > 1.0. The bar is centered on the panel
                and clamped into the panel span.
            width: Bar width as a fraction of the total figure width when
                ≤ 1.0, or absolute px when > 1.0 (truncated; default 18).
        """
        return Plot._from_inner(
            self._inner.colorbar(
                position=position, scheme=scheme, height=height, width=width
            )
        )

    def scale_fill_cmap(self, name: str) -> "Plot":
        """Map the fill aesthetic through a named scientific color
        scheme: ``"viridis"``, ``"magma"``, ``"plasma"``, ``"inferno"``,
        ``"cividis"``, ``"batlow"``, ``"mako"``, ``"rocket"`` and more
        (48 built-in colormaps; case-insensitive)."""
        return Plot._from_inner(self._inner.scale_fill_cmap(name))

    def scale_color_cmap(self, name: str) -> "Plot":
        """Map the color aesthetic through a named scientific color
        scheme (see :meth:`scale_fill_cmap`)."""
        return Plot._from_inner(self._inner.scale_color_cmap(name))

    def scale_colour_manual(self, values: "dict[str, str]") -> "Plot":
        """Alias for `scale_color_manual`."""
        return Plot._from_inner(self._inner.scale_colour_manual(values))

    def scale_fill_manual(self, values: "dict[str, str]") -> "Plot":
        """Map discrete fill levels to colors by name."""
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

    # -- Output -------------------------------------------------------------

    def save(
        self,
        path: str,
        width: int = 800,
        height: int = 600,
    ) -> None:
        """Render and write to ``path``: a ``.svg`` suffix writes SVG,
        anything else writes PNG. ``width=``/``height=`` set the canvas
        size in pixels."""
        return self._inner.save(path, width, height)

    def png(self, width: int = 800, height: int = 600) -> bytes:
        """Render to PNG bytes (the GIL is released during
        rendering)."""
        return self._inner.png(width, height)

    def svg(self, width: int = 800, height: int = 600) -> str:
        """Render to an SVG string."""
        return self._inner.svg(width, height)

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
        first)."""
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
) -> "Figure":
    """Compose independent plots onto one canvas.

    A subplot is a complete :class:`Plot` — its own data, layers,
    scales and legends; composition sits one level above the grammar
    (where facets partition one graph, a figure juxtaposes finished
    graphs). Each subplot is re-laid-out at its cell size, so text stays
    crisp and every axis keeps its own range.

    Args:
        plots: The subplots, in row-major order.
        ncol: Columns per row (default: all plots in one row).
        nrow: Rows (default: derived from ``ncol`` and the plot count).
        widths: Relative column widths (default: equal); one value per
            column.
        heights: Relative row heights (default: equal); one value per
            row.
        title: Figure title drawn above the grid.
        width: Canvas width in px (default 900).
        height: Canvas height in px (default 600). The output methods
            (`save`/`png`/`svg`) and the notebook repr hooks render at
            this size unless overridden per call.

    Returns:
        A :class:`Figure` with `save`/`png`/`svg` and the notebook
        display hooks.
    """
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
    ) -> None:
        """Render and write to ``path``: a ``.svg`` suffix writes SVG,
        anything else writes PNG. ``width=``/``height=`` override the
        figure's configured canvas size."""
        return self._inner.save(path, width, height)

    def png(self, width: "int | None" = None, height: "int | None" = None) -> bytes:
        """Render to PNG bytes (the GIL is released during
        rendering)."""
        return self._inner.png(width, height)

    def svg(self, width: "int | None" = None, height: "int | None" = None) -> str:
        """Render to an SVG string."""
        return self._inner.svg(width, height)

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
        first)."""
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
