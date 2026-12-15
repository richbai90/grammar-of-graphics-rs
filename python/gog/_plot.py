"""Composable plot wrapper and its fluent API."""

from typing import Any, Sequence

from . import _native, colors, _cmap_scheme, _palette_name, _scheme_name
from . import _display_notebook, _render_off_loop
from ._theme import _UNSET, _theme_kwargs, theme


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



Plot.__module__ = "gog"
