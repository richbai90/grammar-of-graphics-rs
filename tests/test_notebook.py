import marimo

__generated_with = "0.26.1"
app = marimo.App(width="medium")


@app.cell
def _():
    from gog import _native
    from gog import after_stat, aes, figure, ggplot, Shape
    from gog.colors import categorical, divergent,continuous,cyclic
    import numpy as np
    import os

    return aes, after_stat, continuous, figure, ggplot, np


@app.cell
def _():
    import gog.colors
    dir(gog.colors)


@app.cell
def _(aes, after_stat, continuous, figure, ggplot, np):
    rng = np.random.default_rng()
    normal = rng.standard_normal(size=1000000)
    p = ggplot(normal, aes(fill=after_stat("count"))).geom_histogram().theme(base_size=20, background=None, panel_bg="#FFF", grid=None).scale_fill_scheme(continuous.ag_Sunset)

    figure([p], width=1200)
    return (rng,)


@app.cell
def _(aes, after_stat, continuous, ggplot, rng):
    matrix = rng.random((2, 2))

    (
        ggplot(matrix, aes(label=after_stat("percent"), fill="value"))
        .geom_matrix()
        .colorbar(position="none")
        .scale_fill_scheme(continuous.magma)
        .scale_fill_continuous(limits=[0, 1])
        .scale_x_continuous(breaks=[0, 1], labels=["A", "B"])
        .scale_y_continuous(breaks=[0, 1], labels=["A", "B"])
        .scale_y_reverse()
        .xlab("")
        .ylab("")
        .theme(
            base_size=20,
            grid=None,
            axis_line_size=0,
            axis_tick_size=0,
            tick_label_margin=15,
            background=None,
        )
    )


@app.cell
def _(ggplot, rng):
    line = rng.rayleigh(size=400)

    (
        ggplot(line)
        .geom_line()
        .scale_color_manual({"value": (0.5, 0.2, 0.3)})
    )


if __name__ == "__main__":
    app.run()
