import marimo

__generated_with = "0.26.1"
app = marimo.App(width="medium")


@app.cell
def _():
    from gog import _native
    from gog import after_stat, aes, figure, ggplot
    import numpy as np
    import os
    os.environ["MARIMO_RUNTIME_OUTPUT_MAX_BYTES"] = "1000000000"
    return ggplot, np


@app.cell
def _(ggplot, np):

    rng = np.random.default_rng()
    normal = rng.standard_normal(size=100000)
    ggplot(normal).geom_point().theme(base_size=18, background="transparent", panel_bg="#FFF", grid=None)


if __name__ == "__main__":
    app.run()
