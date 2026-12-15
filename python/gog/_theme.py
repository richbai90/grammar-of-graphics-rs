"""Theme construction and TOML configuration."""

from typing import Any, Sequence

from . import _native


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


