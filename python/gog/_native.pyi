"""Type stubs for gog._native (the Rust extension module).

Values, breaks and labels accept numbers or strings depending on the
scale; layer kwargs accept aesthetic names (str values, numbers, bools
or `after_stat(...)`) plus the per-geom parameters documented on each
method.
"""

from typing import Any, Mapping, Sequence, Union

__version__: str

_AesValue = Union[str, int, float, bool, "AfterStat"]
_Color = str
_Number = Union[int, float]

class AfterStat:
    """Marker for a variable computed by a statistic; see `after_stat`."""

    name: str

    def __repr__(self) -> str: ...

def figure(
    plots: Sequence[Plot],
    ncol: int | None = None,
    nrow: int | None = None,
    widths: Sequence[float] | None = None,
    heights: Sequence[float] | None = None,
    title: str | None = None,
    width: int | None = None,
    height: int | None = None,
) -> Figure:
    """Compose independent plots onto one canvas: each subplot is a full
    `Plot` re-laid-out at its grid cell. `ncol`/`nrow` shape the grid
    (default: one row); `widths`/`heights` are relative weights per
    column/row; `title` labels the figure."""

class Figure:
    """A composed figure: independent plots arranged in a grid (see
    `figure`)."""

    def __init__(
        self,
        plots: Sequence[Plot],
        ncol: int | None = None,
        nrow: int | None = None,
        widths: Sequence[float] | None = None,
        heights: Sequence[float] | None = None,
        title: str | None = None,
        width: int | None = None,
        height: int | None = None,
    ) -> None: ...

    def save(
        self,
        path: str,
        width: int | None = None,
        height: int | None = None,
    ) -> None:
        """Render and write to `path`: a `.svg` suffix writes SVG,
        anything else writes PNG; width/height default to the figure's
        configured canvas size."""

    def png(self, width: int | None = None, height: int | None = None) -> bytes:
        """Render to PNG bytes."""

    def svg(self, width: int | None = None, height: int | None = None) -> str:
        """Render to an SVG string."""

    def show(self) -> None:
        """Write a temp PNG and open it in the system browser."""

    def gather_scales(self, aesthetics: Sequence[str]) -> Figure:
        """Collect one unified legend per named aesthetic across the
        subplots; every subplot must carry an identical scale (limits,
        breaks, labels, palette and trained range) or the figure errors
        instead of normalizing."""

    def _repr_png_(self) -> bytes: ...
    def _repr_svg_(self) -> str: ...
    def _repr_html_(self) -> str: ...
    def _repr_mimebundle_(
        self,
        include: Sequence[str] | None = None,
        exclude: Sequence[str] | None = None,
    ) -> dict[str, Any]: ...

def after_stat(name: str) -> AfterStat:
    """Reference a statistic-computed variable in an aesthetic mapping
    (paper §6.1), e.g. ``aes(y=after_stat("count"))``.
    """

class aes:
    """An aesthetic mapping: positional args fill x then y; keyword args
    name aesthetics directly (x, y, color, fill, shape, size, alpha,
    linetype, weight, label, group)."""

    def __init__(
        self,
        *args: _AesValue,
        **kwargs: _AesValue,
    ) -> None: ...

    def __repr__(self) -> str: ...

class Plot:
    """A composable plot specification.

    Every chain method returns a new independent `Plot`, so partial
    specs stay reusable. Render with `save`, `png`, `svg`, or let
    Jupyter call `_repr_png_` / `_repr_svg_` automatically.

    Layer kwargs shared by all geoms:

    - aesthetic names mapped to column names, numbers, bools or
      `after_stat(...)` values (``color="clarity"``, ``y=after_stat("count")``)
    - ``data=``: per-layer dataset override (Minard-style, paper §5)
    - ``position=``: "identity" (default), "stack", "dodge" or "jitter"
      ("stack" is the default for `geom_bar` / `geom_histogram`)
    """

    def __init__(
        self,
        data: Any | None = None,
        mapping: aes | None = None,
    ) -> None: ...

    # -- Layers -------------------------------------------------------------

    def geom_point(self, **kwargs: Any) -> Plot:
        """Add a point layer."""

    def geom_text(self, **kwargs: Any) -> Plot:
        """Add a text layer drawing the `label` aesthetic at each position."""

    def geom_path(self, **kwargs: Any) -> Plot:
        """Add a path layer connecting rows in data order, split by group."""

    def geom_line(self, **kwargs: Any) -> Plot:
        """Add a line layer (a path sorted by x within each group)."""

    def geom_polygon(self, **kwargs: Any) -> Plot:
        """Add a filled polygon layer, closed per group."""

    def geom_bar(self, **kwargs: Any) -> Plot:
        """Add a bar layer: counts per discrete x level (stacked by
        default), or identity bars when y is mapped. ``width=`` sets the
        slot fraction (1.0 fills the slot; required for full-circle pies)."""

    def geom_histogram(self, **kwargs: Any) -> Plot:
        """Add a histogram layer: bin stat + bar. ``bin_width=`` (paper
        §6.1), ``bins=`` (default 30) or ``breaks=[...]`` parameterize it."""

    def geom_boxplot(self, **kwargs: Any) -> Plot:
        """Add a boxplot layer: per-group five-number summaries."""

    def geom_errorbar(self, **kwargs: Any) -> Plot:
        """Add an error-bar layer; requires ymin/ymax interval columns."""

    def geom_ribbon(self, **kwargs: Any) -> Plot:
        """Add a ribbon (band) layer spanning ymin to ymax."""

    def geom_tile(self, **kwargs: Any) -> Plot:
        """Add a tile layer: rectangle cells centered at (x, y) with
        small gaps (``width=`` sets the cell fraction, default 0.9)."""

    def geom_raster(
        self,
        image: Any | None = None,
        origin: str | None = None,
        **kwargs: Any,
    ) -> Plot:
        """Add a raster layer: rectangle cells centered at (x, y)
        filling their extents completely. ``image=`` takes a 2-D numeric
        array (rendered like imshow: row 0 at top, value on the fill
        scale, pixel-grid axes) or a 3-D (H, W, 3|4) RGB(A) array (true
        colors); ``origin=`` is "upper" (default) or "lower"."""

    def geom_image(self, **kwargs: Any) -> Plot:
        """Add an image-stamp layer: ``image=`` (a column of file paths)
        or ``image_path=`` (a constant) picks an image per row, drawn
        centered at (x, y); ``size=`` sets the width in px (default 48)."""

    def geom_jitter(self, **kwargs: Any) -> Plot:
        """Add a jittered point layer; ``amount=`` controls the spread."""

    def geom_density(self, **kwargs: Any) -> Plot:
        """Add a Gaussian KDE layer as a filled ribbon; ``bandwidth=``
        overrides Silverman's rule, ``n=`` sets the grid resolution."""

    def geom_contour(self, **kwargs: Any) -> Plot:
        """Add 2d-KDE contour isolines (marching squares); needs x and y,
        ``n=`` sets the evaluation grid resolution (default 30)."""

    def stat_qq(self, **kwargs: Any) -> Plot:
        """Add a quantile-quantile layer: sample vs theoretical normal
        quantiles. The sample is the y aesthetic, or x when y is absent."""

    def stat_quantile(self, **kwargs: Any) -> Plot:
        """Add quantile-regression lines at ``quantiles=[0.25, 0.75]``."""

    def stat_smooth(self, se: bool | None = None, **kwargs: Any) -> Plot:
        """Add a least-squares smooth of y on x with a standard-error band
        (``se=False`` to hide); ``n=`` sets the evaluation grid size."""

    def stat_bin(
        self,
        bin_width: float | None = None,
        bins: int | None = None,
        breaks: Sequence[float] | None = None,
        **kwargs: Any,
    ) -> Plot:
        """Add an explicit bin + bar layer; bin widths resolve on the full
        data range so facetted histograms share edges."""

    def stat_bin2d(
        self,
        bins: int | None = None,
        bin_width: float | None = None,
        bin_height: float | None = None,
        **kwargs: Any,
    ) -> Plot:
        """Add a 2d-binned raster layer: rectangular binning of (x, y),
        one cell per non-empty bin with count/density on the fill scale."""

    # -- Annotations ----------------------------------------------------------

    def annotate_image(
        self,
        data: bytes,
        xmin: float,
        xmax: float,
        ymin: float,
        ymax: float,
    ) -> Plot:
        """Add an image annotation spanning a data-space rectangle, drawn
        under every layer in each panel; ``data`` is encoded image bytes."""

    # -- Scales -------------------------------------------------------------

    def scale_x_log10(self) -> Plot:
        """Log10-transform the x domain before statistics (paper §2.2)."""

    def scale_y_log10(self) -> Plot:
        """Log10-transform the y domain before statistics."""

    def scale_x_reverse(self) -> Plot:
        """Reverse the x axis direction."""

    def scale_y_reverse(self) -> Plot:
        """Reverse the y axis direction."""

    def scale_x_continuous(
        self,
        limits: tuple[float, float] | None = None,
        breaks: Sequence[float] | None = None,
        labels: Sequence[str] | None = None,
        name: str | None = None,
    ) -> Plot:
        """Configure the x scale: data-space limits, explicit breaks and
        labels, axis title."""

    def scale_y_continuous(
        self,
        limits: tuple[float, float] | None = None,
        breaks: Sequence[float] | None = None,
        labels: Sequence[str] | None = None,
        name: str | None = None,
    ) -> Plot:
        """Configure the y scale: data-space limits, explicit breaks and
        labels, axis title."""

    def scale_fill_continuous(
        self,
        limits: tuple[float, float] | None = None,
        breaks: Sequence[float] | None = None,
        labels: Sequence[str] | None = None,
        name: str | None = None,
    ) -> Plot:
        """Configure the fill scale: data-space limits, legend breaks and
        labels, legend title."""

    def scale_color_continuous(
        self,
        limits: tuple[float, float] | None = None,
        breaks: Sequence[float] | None = None,
        labels: Sequence[str] | None = None,
        name: str | None = None,
    ) -> Plot:
        """Configure the color scale (see `scale_fill_continuous`)."""

    def scale_color_manual(self, values: Mapping[str, _Color]) -> Plot:
        """Map discrete levels to colors by name, e.g.
        ``{"a": "red", "b": "#00FF00", "c": "grey50"}``."""

    def colorbar(
        self,
        position: str | None = None,
        scheme: str | None = None,
        height: float | None = None,
        width: float | None = None,
    ) -> Plot:
        """Configure the colorbar (continuous legend): `position=`
        "right" (default), "left", or "none" (hide all legends);
        `scheme=` a named scientific color scheme (viridis, magma,
        plasma, inferno, cividis, batlow, … — case-insensitive) for the
        fill aesthetic; `height=`/`width=` are dual-unit: ≤ 1.0 is a
        fraction of the figure height (resp. width), > 1.0 is absolute
        px (truncated)."""

    def scale_fill_cmap(self, name: str) -> Plot:
        """Map the fill aesthetic through a named scientific color scheme
        (viridis, magma, plasma, inferno, cividis, batlow, …)."""

    def scale_color_cmap(self, name: str) -> Plot:
        """Map the color aesthetic through a named scientific color
        scheme (see `scale_fill_cmap`)."""

    def scale_colour_manual(self, values: Mapping[str, _Color]) -> Plot:
        """Alias for `scale_color_manual`."""

    def scale_fill_manual(self, values: Mapping[str, _Color]) -> Plot:
        """Map discrete fill levels to colors by name."""

    def scale_size(
        self,
        range: tuple[float, float],
        breaks: Sequence[float] | None = None,
        labels: Sequence[str] | None = None,
        limits: tuple[float, float] | None = None,
    ) -> Plot:
        """Map a continuous variable to size in px (Minard:
        ``scale_size(range=(1, 10))``); breaks/labels customize the
        legend, limits clamp the domain."""

    # -- Labels -------------------------------------------------------------

    def xlab(self, label: str) -> Plot:
        """Set the x axis title."""

    def ylab(self, label: str) -> Plot:
        """Set the y axis title."""

    def ggtitle(self, title: str) -> Plot:
        """Set the plot title."""

    def labs(
        self,
        title: str | None = None,
        x: str | None = None,
        y: str | None = None,
    ) -> Plot:
        """Set title and axis labels in one call."""

    # -- Facets & coordinates ----------------------------------------------

    def facet_wrap(
        self,
        *vars: str,
        ncol: int | None = None,
        nrow: int | None = None,
    ) -> Plot:
        """Facet by one or more variables into panels laid out
        left-to-right, top-to-bottom."""

    def facet_grid(
        self,
        rows: str | Sequence[str] | None = None,
        cols: str | Sequence[str] | None = None,
    ) -> Plot:
        """Facet into a row × col panel matrix; empty panels are kept."""

    def coord_cartesian(self) -> Plot:
        """Use standard Cartesian coordinates (the default)."""

    def coord_polar(
        self,
        theta: str = "y",
        start: float = 0.0,
        direction: float = 1.0,
    ) -> Plot:
        """Use polar coordinates (paper §6.2): theta="y" maps bar height to
        angle (pies), theta="x" maps it to the radius (bullseyes); start is
        the opening angle in degrees, direction ±1 the winding."""

    def coord_log(
        self,
        log_x: bool = True,
        log_y: bool = False,
        base: float = 10.0,
    ) -> Plot:
        """Apply a log transform at draw time (paper §6.3): straight geoms
        curve. For log axis ticks prefer `scale_x_log10`."""

    # -- Output -------------------------------------------------------------

    def save(
        self,
        path: str,
        width: int = 800,
        height: int = 600,
    ) -> None:
        """Render and write to `path`: `.svg` writes SVG, anything else
        writes PNG."""

    def png(self, width: int = 800, height: int = 600) -> bytes:
        """Render to PNG bytes."""

    def svg(self, width: int = 800, height: int = 600) -> str:
        """Render to an SVG string."""

    def show(self) -> None:
        """Render to a temp file and open it in the system browser."""

    def _repr_png_(self) -> bytes:
        """Jupyter display hook: PNG bytes."""

    def _repr_svg_(self) -> str:
        """Jupyter display hook: SVG markup."""

    def _repr_html_(self) -> str:
        """Jupyter display hook: inline SVG markup (marimo checks this
        first)."""

    def _repr_mimebundle_(
        self,
        include: Sequence[str] | None = None,
        exclude: Sequence[str] | None = None,
    ) -> dict[str, Any]:
        """Rich-display mime bundle: SVG and PNG renditions filtered by
        include/exclude; falls back to text/plain when empty."""

    def __repr__(self) -> str:
        """One-line summary of the spec."""
