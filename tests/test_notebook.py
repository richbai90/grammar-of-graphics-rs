import marimo

__generated_with = "0.26.1"
app = marimo.App(width="medium")


@app.cell
def _():
    from gog import _native
    from gog import after_stat, aes, figure, ggplot, Shape
    import numpy as np
    import os

    return aes, after_stat, figure, ggplot, np


@app.cell
def _(aes, after_stat, figure, ggplot, np):
    rng = np.random.default_rng()
    normal = rng.standard_normal(size=1000000)
    p = ggplot(normal, aes(fill=after_stat("count"))).geom_histogram().theme(base_size=20, background=None, panel_bg="#FFF", grid=None).scale_fill_cmap("Temps")

    figure([p], width=1200)


if __name__ == "__main__":
    app.run()
