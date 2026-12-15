"""Gallery: the paper's running examples through the Python API.

Run:  maturin develop && python python/gog/gallery.py [output-dir]
Writes SVG files: fig03_facets.svg, fig10_histograms.svg, fig13_smooth.svg,
fig12_minard.svg, plus a quick tour of the stat family.
"""
import math
import random
import sys
from typing import Any
from pathlib import Path

# Note: the gallery is exercised in scripts; strict typing lives in the
# library. Type aliases keep mypy --strict green for the example code.
Data = dict[str, "list[Any]"]

from gog import aes, after_stat, figure, ggplot


def fig03(dirpath: Path) -> None:
    """Fig. 3: scatter colored + facetted by D (Table 1 data)."""
    df = {
        "A": [2.0, 1.0, 4.0, 9.0],
        "B": [3.0, 2.0, 5.0, 10.0],
        "C": [4.0, 1.0, 15.0, 80.0],
        "D": ["a", "a", "b", "b"],
    }
    p = (
        ggplot(df, aes(x="A", y="C", color="D"))
        .geom_point()
        .facet_wrap("D", ncol=2)
        .ggtitle("Fig. 3 - facets + color")
    )
    dirpath.joinpath("fig03_facets.svg").write_text(p.svg(600, 450))


def fig10(dirpath: Path) -> None:
    """Fig. 10: facetted histograms with a shared x range."""
    random.seed(99)
    x = []
    g = []
    for i in range(400):
        x.append((0.0 if i % 2 == 0 else 10.0) + (random.random() - 0.5) * 6)
        g.append("left" if i % 2 == 0 else "right")
    p = (
        ggplot({"x": x, "g": g}, aes(x="x"))
        .geom_histogram(bins=15)
        .facet_wrap("g", ncol=2)
        .ggtitle("Fig. 10 - facetted histograms, shared x range")
    )
    dirpath.joinpath("fig10_histograms.svg").write_text(p.svg(600, 450))


def fig13(dirpath: Path) -> None:
    """Fig. 13: smoother with the standard-error band."""
    random.seed(55)
    df = {
        "x": [random.random() * 10 for _ in range(80)],
        "y": [],
    }
    df["y"] = [1.0 + 0.8 * xv + (random.random() - 0.5) * 4 for xv in df["x"]]
    p = (
        ggplot(df, aes(x="x", y="y"))
        .geom_point()
        .stat_smooth()
        .ggtitle("Fig. 13 - smoother with se band")
    )
    dirpath.joinpath("fig13_smooth.svg").write_text(p.svg(600, 450))


def fig12(dirpath: Path) -> None:
    """Fig. 12 / §5: Minard's march - per-layer data + manual scales."""
    troops = {
        "long": [24.0, 24.5, 25.0, 26.0, 27.0, 28.0, 29.0, 30.0, 31.0, 33.0, 34.0, 35.0, 37.0],
        "lat": [55.3, 54.9, 54.4, 54.3, 54.8, 54.9, 55.0, 55.2, 54.7, 54.6, 55.1, 55.2, 55.6],
        "survivors": [340.0, 300.0, 280.0, 210.0, 175.0, 145.0, 140.0, 127.0, 100.0, 90.0, 55.0, 37.0, 24.0],
        "direction": ["retreat"] * 13,
        "group": [1] * 13,
    }
    cities = {
        "long": [24.03, 27.5, 30.3, 33.5, 37.3],
        "lat": [55.37, 54.85, 55.33, 55.42, 55.75],
        "city": ["Kowno", "Witebsk", "Smolensk", "Wixma", "Moscow"],
    }
    p = (
        ggplot(troops, aes(x="long", y="lat"))
        .geom_path(size="survivors", color="direction", group="group")
        .geom_text(data=cities, label="city", size=4)
        .scale_size(range=(1, 10), breaks=[50, 200, 340], labels=["50k", "200k", "340k"],
                    limits=(24, 340))
        .scale_color_manual({"retreat": "#73332E"})
        .xlab("Longitude")
        .ylab("Latitude")
        .ggtitle("Fig. 12 - Minard's march (illustrative)")
    )
    dirpath.joinpath("fig12_minard.svg").write_text(p.svg(900, 500))


def stat_tour(dirpath: Path) -> None:
    """A quick tour of the stat family."""
    random.seed(4)
    groups = ["a", "b", "c", "d"]
    xs = []
    ys = []
    gs = []
    for g in random.choices(groups, k=600):
        xs.append(g)
        ys.append(random.gauss({"a": 20, "b": 35, "c": 30, "d": 50}[g], 8))
        gs.append(g)
    box = (
        ggplot({"x": xs, "y": ys}, aes(x="x", y="y"))
        .geom_boxplot()
        .ggtitle("geom_boxplot")
    )
    dirpath.joinpath("tour_boxplot.svg").write_text(box.svg(500, 350))

    norm = {"x": [random.gauss(0, 1) for _ in range(2000)]}
    dens = ggplot(norm, aes(x="x")).geom_density().ggtitle("geom_density")
    dirpath.joinpath("tour_density.svg").write_text(dens.svg(500, 350))

    qq = ggplot(norm, aes(x="x")).stat_qq().ggtitle("stat_qq")
    dirpath.joinpath("tour_qq.svg").write_text(qq.svg(450, 450))

    contour = {
        "x": [random.gauss(0, 1) for _ in range(800)],
        "y": [random.gauss(0, 1.5) for _ in range(800)],
    }
    cnt = (
        ggplot(contour, aes(x="x", y="y"))
        .geom_contour(n=30)
        .ggtitle("geom_contour")
    )
    dirpath.joinpath("tour_contour.svg").write_text(cnt.svg(450, 450))

    pie = {
        "g": [random.choice(["a", "b", "c"]) for _ in range(3000)],
    }
    polar = (
        ggplot(pie, aes(x="", fill="g"))
        .geom_bar(width=1.0)
        .coord_polar("y")
        .ggtitle("coord_polar pie")
    )
    dirpath.joinpath("tour_pie.svg").write_text(polar.svg(400, 400))

    _ = after_stat  # documented in the README


def heatmap_tour(dirpath: Path) -> None:
    """Images and heatmaps: 2d binning, a matrix raster, an annotation."""
    random.seed(7)
    # stat_bin2d heatmap: counts over a correlated pair of variables.
    binned = {
        "x": [random.gauss(0, 1) for _ in range(3000)],
        "y": [
            random.gauss(0.6 * xv, 1.0) for xv in [
                random.gauss(0, 1) for _ in range(3000)
            ]
        ],
    }
    heat = (
        ggplot(binned, aes(x="x", y="y", fill=after_stat("count")))
        .stat_bin2d(bins=16)
        .ggtitle("stat_bin2d heatmap")
    )
    dirpath.joinpath("tour_heatmap_bin2d.svg").write_text(heat.svg(500, 400))

    # Matrix raster: discrete x/y grid with a continuous fill.
    letters = ["a", "b", "c", "d", "e"]
    raster: Data = {"col": [], "row": [], "v": []}
    for i, cx in enumerate(letters):
        for j, cy in enumerate(letters):
            raster["col"].append(cx)
            raster["row"].append(cy)
            raster["v"].append(random.random() * (i + 1) * (j + 1))
    mat = (
        ggplot(raster, aes(x="col", y="row", fill="v"))
        .geom_raster()
        .ggtitle("geom_raster matrix")
    )
    dirpath.joinpath("tour_raster_matrix.svg").write_text(mat.svg(450, 400))

    # An ndarray rendered imshow-style: geom_raster(image=...) with row 0
    # at the top and pixel-grid axes (no numpy needed — nested lists work).
    size = 48
    image = [
        [
            int(255 * ((cx / (size - 1)) + (1 - cy / (size - 1))) / 2)
            for cx in range(size)
        ]
        for cy in range(size)
    ]
    imshow = (
        ggplot().geom_raster(image=image).ggtitle("geom_raster image array")
    )
    dirpath.joinpath("tour_raster_image.svg").write_text(imshow.svg(420, 400))


def matrix_tour(dirpath: Path) -> None:
    """geom_matrix: a cross-correlation matrix with percentage labels."""
    random.seed(11)
    names = ["A", "B", "C", "D", "E"]
    corr: Data = {"x": [], "y": [], "corr": []}
    for i, cx in enumerate(names):
        for j, cy in enumerate(names):
            corr["x"].append(cx)
            corr["y"].append(cy)
            if i == j:
                corr["corr"].append(1.0)
            else:
                corr["corr"].append(random.uniform(-0.4, 0.95))
    mat = (
        ggplot(corr, aes(x="x", y="y", fill="corr"))
        .geom_matrix(labels="percent")
        .scale_fill_continuous(name="r")
        .ggtitle("geom_matrix - cross-correlation with percent labels")
    )
    dirpath.joinpath("tour_matrix_correlation.svg").write_text(mat.svg(520, 420))


def compose_tour(dirpath: Path) -> None:
    """Composition: independent subplots on one canvas with a unified
    legend (figure + gather_scales). The channels share one value range
    so their fill scales match exactly — gathered scales are never
    normalized."""
    size = 32
    span = size - 1

    def radial(cx: int, cy: int) -> float:
        r = math.sqrt((cx / span) ** 2 + (cy / span) ** 2) / math.sqrt(2.0)
        return 1.0 - r

    def sweep(cx: int, cy: int) -> float:
        return 1 - (cx + cy) / (2 * span)

    def wave(cx: int, cy: int) -> float:
        return 0.5 + 0.5 * ((cx + cy) / span * 6.28)

    channels = {}
    for name, fn in (("blue", radial), ("green", sweep), ("red", wave)):
        grid = [
            [int(255 * max(0.0, min(1.0, fn(cx, cy)))) for cx in range(size)]
            for cy in range(size)
        ]
        # Gathered scales must share one trained range, so every channel
        # is normalized to [0, 255] (the library refuses mismatched
        # scales instead of normalizing for you).
        lo = min(min(row) for row in grid)
        hi = max(max(row) for row in grid)
        grid = [
            [int(255 * (v - lo) / (hi - lo)) for v in row] for row in grid
        ]
        channels[name] = grid
    plots = [
        ggplot(grid).geom_raster().scale_y_reverse().ggtitle(name)
        for name, grid in channels.items()
    ]
    fig = figure(plots, ncol=3, widths=[1, 1, 1], title="PSF channels").gather_scales(
        "fill"
    )
    dirpath.joinpath("tour_figure.svg").write_text(fig.svg(780, 360))


def main() -> None:
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("gallery")
    out.mkdir(parents=True, exist_ok=True)
    fig03(out)
    fig10(out)
    fig13(out)
    fig12(out)
    stat_tour(out)
    heatmap_tour(out)
    matrix_tour(out)
    compose_tour(out)
    print(f"gallery written to {out}/")


if __name__ == "__main__":
    main()
