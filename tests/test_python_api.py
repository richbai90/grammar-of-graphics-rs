"""Python API tests for the gog bindings (stdlib unittest; pytest-compatible).

Run with the built extension installed:  maturin develop && python -m unittest tests/test_python_api.py
"""
import base64
import os
import re
import tempfile
import unittest
from pathlib import Path

from gog import _native

from gog import after_stat, aes, figure, ggplot

DF = {"x": [1, 2, 3, 4], "y": [2.0, 1.5, 3.3, 3.0], "g": ["a", "a", "b", "b"]}


class TestStubsAndDocs(unittest.TestCase):
    """Type stubs ship with the package and every binding is documented."""

    def test_py_typed_marker_present(self):
        pkg = Path(__file__).resolve().parent.parent / "python" / "gog"
        self.assertTrue((pkg / "py.typed").is_file(), "PEP 561 py.typed missing")

    def test_stub_file_parses(self):
        import ast

        stub = Path(__file__).resolve().parent.parent / "python" / "gog" / "_native.pyi"
        self.assertTrue(stub.is_file())
        tree = ast.parse(stub.read_text())
        names = {
            n.name
            for n in ast.walk(tree)
            if isinstance(n, (ast.ClassDef, ast.FunctionDef))
        }
        self.assertIn("Plot", names)
        self.assertIn("aes", names)
        self.assertIn("AfterStat", names)
        self.assertIn("after_stat", names)

    def test_stub_covers_every_plot_method(self):
        import ast
        from pathlib import Path

        from gog import _native

        stub = Path(_native.__file__).parent / "_native.pyi"
        tree = ast.parse(stub.read_text())
        stub_methods = {
            n.name
            for c in ast.walk(tree)
            if isinstance(c, ast.ClassDef) and c.name == "Plot"
            for n in c.body
            if isinstance(n, (ast.FunctionDef, ast.AsyncFunctionDef))
        }
        # Every runtime method of the pyo3 class (dir() includes generic
        # object dunders) must be stubbed.
        runtime = set(dir(_native.Plot))
        def is_native(name: str) -> bool:
            attr = getattr(_native.Plot, name, None)
            qual = getattr(attr, "__qualname__", "") or ""
            return ".Plot." in qual

        missing = sorted(n for n in runtime - stub_methods if is_native(n))
        self.assertEqual(missing, [])

    def test_every_binding_documented(self):
        from gog import _native

        self.assertTrue((_native.__doc__ or "").strip(), "module docstring missing")
        for cls in (_native.Plot, _native.aes, _native.AfterStat):
            self.assertTrue((cls.__doc__ or "").strip(), f"{cls.__name__} doc missing")
        undocumented = [
            name
            for name in dir(_native.Plot)
            if not name.startswith("__")
            and not (getattr(_native.Plot, name).__doc__ or "").strip()
        ]
        self.assertEqual(undocumented, [])

    def test_public_api_is_documented_python(self):
        """The public wrapper layer is plain Python with docstrings, so
        every editor and help() shows documentation without reading the
        compiled module."""
        import inspect

        import gog

        for obj in (
            gog.ggplot,
            gog.aes,
            gog.after_stat,
            gog.Plot,
            gog.Plot.geom_point,
            gog.Plot.geom_histogram,
            gog.Plot.stat_smooth,
            gog.Plot.scale_color_manual,
            gog.Plot.scale_size,
            gog.Plot.facet_wrap,
            gog.Plot.facet_grid,
            gog.Plot.coord_polar,
            gog.Plot.coord_log,
            gog.Plot.save,
        ):
            self.assertTrue((obj.__doc__ or "").strip(), f"{obj} doc missing")

        # Plain Python source means inspect.getsource works everywhere.
        source = inspect.getsource(gog.Plot.geom_point)
        self.assertIn("Add a point layer", source)

    def test_wrapper_delegates_and_immutability(self):
        import gog

        df = {"x": [1, 2], "y": [1.0, 2.0]}
        base = gog.ggplot(df, gog.aes(x="x", y="y")).geom_point()
        extra = base.geom_line()
        self.assertIn("1 layer", repr(base))
        self.assertIn("2 layer", repr(extra))
        # The wrapper keeps the native spec it wraps.
        self.assertIsInstance(base._inner, _native.Plot)


class TestEditorHover(unittest.TestCase):
    """Static analysis resolves the public API with documentation.

    These checks mirror what IDE hover does: resolve `gog` imports and
    confirm docstrings are attached to the resolved symbols.
    """

    def test_jedi_resolves_docs(self):
        """jedi (pylsp's hover engine) resolves the API with docs when it
        runs against the project venv."""
        try:
            import jedi
        except ImportError:
            self.skipTest("jedi not installed")

        source = (
            "from gog import ggplot, aes\n"
            "p = ggplot({'x': [1]}, aes(x='x'))\n"
            "p.geom_point()\n"
        )
        script = jedi.Script(code=source, path="probe.py")
        names = script.infer(1, len("from gog import g"))
        self.assertTrue(names, "ggplot did not resolve")
        self.assertTrue(
            (names[0].docstring() or "").strip(), "ggplot doc missing via jedi"
        )
        names = script.infer(3, 3)
        self.assertTrue(names, "Plot.geom_point did not resolve")
        self.assertIn("Add a point layer", names[0].docstring())


class TestGogPython(unittest.TestCase):
    def test_scatter_png(self):
        p = ggplot(DF, aes(x="x", y="y", color="g")).geom_point()
        self.assertEqual(p.png(400, 300)[:8], b"\x89PNG\r\n\x1a\n")

    def test_chain_immutability(self):
        base = ggplot(DF, aes(x="x", y="y")).geom_point()
        extra = base.geom_line()
        self.assertIn("1 layer", repr(base))
        self.assertIn("2 layer", repr(extra))

    def test_save_png_and_svg(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "out.png")
            p.save(path, 300, 200)
            self.assertGreater(os.path.getsize(path), 500)
            path2 = os.path.join(d, "out.svg")
            p.save(path2, 300, 200)
            with open(path2) as f:
                self.assertTrue(f.read().startswith("<svg"))

    def test_unknown_variable_is_value_error(self):
        with self.assertRaises(ValueError):
            ggplot(DF, aes(x="bogus")).geom_point().png(100, 100)

    def test_na_rows_dropped(self):
        d = {"x": [1.0, None, 3.0], "y": [None, 2.0, 3.0]}
        p = ggplot(d, aes(x="x", y="y")).geom_point()
        self.assertTrue(p.svg(200, 150).startswith("<svg"))

    def test_errorbar_requires_interval_stat(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_errorbar()
        with self.assertRaises(ValueError):
            p.png(200, 200)

    def test_position_jitter(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_jitter()
        self.assertTrue(p.svg(200, 150).startswith("<svg"))

    def test_manual_scale(self):
        p = (
            ggplot(DF, aes(x="x", y="y", color="g"))
            .geom_point()
            .scale_color_manual({"a": "red", "b": "#00FF00"})
        )
        self.assertTrue(p.svg(300, 200).startswith("<svg"))

    def test_repr_hooks(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        self.assertEqual(p._repr_png_()[:4], b"\x89PNG")
        self.assertTrue(p._repr_svg_().startswith("<svg"))

    def test_facets_and_scales_chain(self):
        p = (
            ggplot(DF, aes(x="x", y="y"))
            .geom_point()
            .facet_wrap("g", ncol=2)
            .scale_y_log10()
        )
        self.assertTrue(p.svg(500, 300).startswith("<svg"))

    def test_after_stat_guard(self):
        with self.assertRaises(ValueError):
            ggplot(DF, aes(x="x", y=after_stat("count"))).geom_point().png(100, 100)

    def test_scale_limits_breaks_labels(self):
        p = (
            ggplot(DF, aes(x="x", y="y"))
            .geom_point()
            .scale_y_continuous(limits=(0, 10), breaks=[1, 5, 10], labels=["1", "5", "10"])
        )
        self.assertTrue(p.svg(300, 200).startswith("<svg"))

    def test_dict_with_mixed_promotion(self):
        d = {"i": [1, 2], "f": [1.5, 2.5], "b": [True, False], "s": ["a", None]}
        p = ggplot(d, aes(x="i", y="f", color="s")).geom_point()
        self.assertTrue(p.svg(200, 150).startswith("<svg"))


# A 1x1 opaque red PNG, for image rendering tests without touching disk.
TINY_PNG = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC"
)


class TestImagesAndHeatmaps(unittest.TestCase):
    """Image geoms, 2d binning, image annotations and Jupyter hooks."""

    def test_geom_raster(self):
        df = {"gx": ["a", "a", "b", "b"], "gy": ["u", "v", "u", "v"], "v": [1, 2, 3, 4]}
        p = ggplot(df, aes(x="gx", y="gy", fill="v")).geom_raster()
        svg = p.svg(300, 200)
        self.assertTrue(svg.startswith("<svg"))
        self.assertIn("<rect", svg)
        self.assertEqual(p.png(300, 200)[:4], b"\x89PNG")

    def test_geom_tile(self):
        df = {"gx": ["a", "a", "b", "b"], "gy": ["u", "v", "u", "v"], "v": [1, 2, 3, 4]}
        p = ggplot(df, aes(x="gx", y="gy", fill="v")).geom_tile()
        self.assertIn("<rect", p.svg(300, 200))

    def test_stat_bin2d(self):
        df = {
            "x": [0.5, 1.5, 0.5, 1.5, 0.6, 1.4],
            "y": [0.5, 0.5, 1.5, 1.5, 0.6, 1.6],
        }
        p = ggplot(df, aes(x="x", y="y", fill=after_stat("count"))).stat_bin2d(bins=2)
        svg = p.svg(300, 200)
        self.assertTrue(svg.startswith("<svg"))
        self.assertIn("<rect", svg)

    def test_annotate_image_svg_embed(self):
        p = (
            ggplot(DF, aes(x="x", y="y"))
            .geom_point()
            .annotate_image(TINY_PNG, 1.0, 4.0, 1.5, 3.3)
        )
        svg = p.svg(300, 200)
        self.assertTrue(svg.startswith("<svg"))
        self.assertIn("<image", svg)
        self.assertEqual(p.png(300, 200)[:4], b"\x89PNG")

    def test_geom_image_with_file(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "stamp.png")
            with open(path, "wb") as f:
                f.write(TINY_PNG)
            df = {
                "x": [1.0, 2.0],
                "y": [1.0, 2.0],
                "img": [path, path],
            }
            p = ggplot(df, aes(x="x", y="y", image="img")).geom_image()
            svg = p.svg(300, 200)
            self.assertTrue(svg.startswith("<svg"))
            self.assertIn("<image", svg)
            # Constant image_path form.
            p2 = ggplot(
                {"x": [1.0, 2.0], "y": [1.0, 2.0]}, aes(x="x", y="y")
            ).geom_image(image_path=path)
            self.assertIn("<image", p2.svg(300, 200))

    def test_annotate_image_from_path(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "stamp.png")
            with open(path, "wb") as f:
                f.write(TINY_PNG)
            p = ggplot(DF, aes(x="x", y="y")).geom_point().annotate_image(
                path, 1.0, 4.0, 1.5, 3.3
            )
            self.assertIn("<image", p.svg(300, 200))

    def test_repr_html_and_mimebundle(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        html = p._repr_html_()
        self.assertIn("<svg", html)
        bundle = p._repr_mimebundle_()
        self.assertIn("image/svg+xml", bundle)
        self.assertIn("image/png", bundle)
        self.assertIsInstance(bundle["image/png"], bytes)
        filtered = p._repr_mimebundle_(exclude=["image/png"])
        self.assertNotIn("image/png", filtered)
        self.assertIn("image/svg+xml", filtered)
        empty = p._repr_mimebundle_(
            include=["text/html"], exclude=["text/html"]
        )
        self.assertIn("text/plain", empty)

    def test_display_falls_back_to_show(self):
        import gog

        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        # No IPython in the venv: display() falls back to show(), which
        # writes a PNG to the temp dir (webbrowser open is best-effort).
        p.display()


try:
    import numpy as np

    HAS_NUMPY = True
except ImportError:  # pragma: no cover - numpy is expected in the venv
    HAS_NUMPY = False


@unittest.skipUnless(HAS_NUMPY, "numpy not installed")
class TestNdarrayInput(unittest.TestCase):
    """Native ndarray data and imshow-style geom_raster rendering."""

    def test_dict_with_ndarray_columns(self):
        df = {
            "x": np.arange(6, dtype=np.float32),
            "y": np.arange(6) * 2.0,
            "g": np.array(["a", "b"] * 3),
        }
        p = ggplot(df, aes(x="x", y="y", color="g")).geom_point()
        self.assertTrue(p.svg(300, 200).startswith("<svg"))

    def test_ndarray_layer_data_kwarg(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point(
            data={"x": np.arange(4), "y": np.arange(4)}
        )
        self.assertTrue(p.svg(300, 200).startswith("<svg"))

    def test_one_dim_array_data(self):
        p = ggplot(np.arange(20), aes(x="value")).geom_histogram()
        self.assertTrue(p.svg(300, 200).startswith("<svg"))

    def test_two_dim_array_data_is_image(self):
        img = np.arange(12, dtype=np.uint8).reshape(3, 4)
        p = ggplot(img).geom_raster()
        svg = p.svg(300, 200)
        self.assertTrue(svg.startswith("<svg"))
        self.assertIn("<rect", svg)
        self.assertEqual(p.png(300, 200)[:4], b"\x89PNG")

    def test_geom_raster_image_kwarg(self):
        img = np.arange(12, dtype=np.uint8).reshape(3, 4)
        p = ggplot().geom_raster(image=img)
        self.assertIn("<rect", p.svg(300, 200))

    def test_geom_raster_nested_list_image(self):
        p = ggplot().geom_raster(image=[[1, 2], [3, 4]])
        self.assertIn("<rect", p.svg(300, 200))

    def test_geom_raster_row_order_origin_upper(self):
        # Row 0 (value 0, dark gradient end) must render ABOVE row 1
        # (value 255, light end): SVG y grows downward, so row 0's cell
        # rect must have the smaller y.
        img = np.array([[0], [255]], dtype=np.uint8)
        svg = ggplot().geom_raster(image=img).svg(200, 200)
        cells = []
        for m in re.finditer(r"<rect ([^>]+)/>", svg):
            attrs = dict(re.findall(r'(\w+)="([^"]*)"', m.group(1)))
            fill = attrs.get("fill", "")
            if (
                fill.startswith("#")
                and fill not in ("#FFFFFF", "#EBF0F5")
                and float(attrs["width"]) > 5
                and float(attrs["height"]) > 5
            ):
                cells.append((float(attrs["y"]), fill))
        self.assertEqual(len(cells), 2, svg)
        self.assertLess(cells[0][0], cells[1][0])
        self.assertNotEqual(cells[0][1], cells[1][1])

    def test_geom_raster_rgb_true_color(self):
        img = np.zeros((2, 3, 3), dtype=np.uint8)
        img[:, :, 0] = 255  # red
        p = ggplot().geom_raster(image=img)
        svg = p.svg(300, 200)
        # True-color path embeds a bitmap instead of per-cell rects.
        self.assertIn("<image", svg)
        self.assertEqual(p.png(300, 200)[:4], b"\x89PNG")

    def test_geom_raster_origin_lower(self):
        img = np.array([[0], [255]], dtype=np.uint8)
        p = ggplot().geom_raster(image=img, origin="lower")
        self.assertTrue(p.svg(200, 200).startswith("<svg"))

    def test_geom_raster_rejects_bad_origin(self):
        with self.assertRaises(ValueError):
            ggplot().geom_raster(image=np.zeros((2, 2)), origin="sideways")

    def test_geom_raster_image_rejects_data_kwarg(self):
        with self.assertRaises(ValueError):
            ggplot().geom_raster(image=np.zeros((2, 2)), data={"x": [1]})

    def test_geom_raster_rgb_rejects_kwargs(self):
        with self.assertRaises(ValueError):
            ggplot().geom_raster(image=np.zeros((2, 2, 3), dtype=np.uint8), fill="v")

    def test_three_dim_array_as_data_errors(self):
        with self.assertRaises(TypeError):
            ggplot(np.zeros((2, 2, 3), dtype=np.uint8))

    def test_geom_raster_one_dim_data_errors_at_chain_time(self):
        # A 1-D array becomes a single "value" column and cannot be drawn
        # as an image; the error must surface at chain time with guidance,
        # not as a cryptic "missing x aesthetic" at render time.
        with self.assertRaises(ValueError) as ctx:
            ggplot(np.arange(8)).geom_raster()
        self.assertIn("image-shaped data", str(ctx.exception))

    def test_geom_raster_dict_without_positions_errors_at_chain_time(self):
        with self.assertRaises(ValueError) as ctx:
            ggplot({"v": [1, 2, 3]}).geom_raster()
        self.assertIn("[v]", str(ctx.exception))

    def test_geom_raster_without_data_errors_at_chain_time(self):
        # ggplot(None) — e.g. a None image slipping into a list — must
        # fail at chain time naming the actual problem.
        with self.assertRaises(ValueError) as ctx:
            ggplot(None).geom_raster()
        self.assertIn("no data", str(ctx.exception))

    def test_nested_column_errors(self):
        with self.assertRaises(TypeError):
            ggplot({"x": [[1, 2], [3, 4]]})


class TestColorbar(unittest.TestCase):
    """colorbar() position, color scheme, height and width options."""

    def _svg(self, **kwargs):
        return (
            ggplot([[0, 128], [255, 64]])
            .geom_raster()
            .colorbar(**kwargs)
            .svg(300, 300)
        )

    def test_position_none_hides_legends(self):
        svg = self._svg(position="none")
        self.assertNotIn("value", svg)  # legend title gone
        self.assertNotIn('width="18"', svg)  # colorbar bar gone

    def test_width_px(self):
        self.assertIn('width="40"', self._svg(width=40))

    def test_width_fraction(self):
        # 0.25 of a 300px-wide figure → 75px bar.
        self.assertIn('width="75"', self._svg(width=0.25))

    def test_px_fractional_truncates(self):
        self.assertIn('width="18"', self._svg(width=18.7))

    def test_height_fraction(self):
        svg = self._svg(height=0.5)
        ys = [
            int(m.group(1))
            for m in re.finditer(r'<rect x="\d+" y="(\d+)" width="18" ', svg)
        ]
        span = max(ys) + 1 - min(ys)
        self.assertGreater(span, 60)
        self.assertLess(span, 200)

    def test_height_absolute_px(self):
        svg = self._svg(height=120)
        ys = [
            int(m.group(1))
            for m in re.finditer(r'<rect x="\d+" y="(\d+)" width="18" ', svg)
        ]
        span = max(ys) + 1 - min(ys)
        self.assertEqual(span, 120)

    def test_scheme_viridis(self):
        svg = self._svg(scheme="viridis")
        # Viridis endpoints as sampled from prismatica's LUT: dark purple
        # at the bottom, yellow at the top.
        self.assertIn("#440256", svg)
        self.assertIn("#FDE725", svg)

    def test_scheme_via_scale_fill_cmap(self):
        p = ggplot([[0, 128], [255, 64]]).geom_raster().scale_fill_cmap("magma")
        svg = p.svg(300, 300)
        # Magma endpoints: near-black bottom, pale top.
        self.assertIn("#010005", svg)
        self.assertIn("#FCFDBF", svg)

    def test_scheme_crameri_and_normalization(self):
        # Crameri maps resolve, and case/underscore variants normalize.
        self.assertTrue(self._svg(scheme="Batlow").startswith("<svg"))
        self.assertTrue(
            ggplot([[0, 128], [255, 64]]).geom_raster().scale_fill_cmap("bat_low")
            .svg(300, 300)
            .startswith("<svg")
        )

    def test_position_left_renders(self):
        self.assertTrue(self._svg(position="left").startswith("<svg"))

    def test_invalid_position_rejected(self):
        with self.assertRaises(ValueError):
            self._svg(position="bottom")

    def test_invalid_scheme_rejected(self):
        with self.assertRaises(ValueError):
            self._svg(scheme="jet")

    def test_nonpositive_dimension_rejected(self):
        with self.assertRaises(ValueError):
            self._svg(height=0)
        with self.assertRaises(ValueError):
            self._svg(width=-5)


class TestFigure(unittest.TestCase):
    """figure() composition and gather_scales()."""

    def _plots(self):
        return [
            ggplot([[v, v], [v, v]]).geom_raster().scale_y_reverse()
            for v in (0, 128, 255)
        ]

    def test_three_plots_side_by_side(self):
        svg = figure(self._plots(), ncol=3).svg(900, 400)
        self.assertTrue(svg.startswith("<svg"))
        self.assertEqual(svg.count('<g transform="translate('), 3)

    def test_grid_wrap_and_title(self):
        plots = self._plots() + [ggplot([[1]]).geom_raster()]
        svg = figure(plots, ncol=2, title="grid").svg(700, 600)
        self.assertIn("grid", svg)
        self.assertEqual(svg.count('<g transform="translate('), 4)

    def test_gather_scales_unifies_legend(self):
        # Identical data and scales on all subplots: one shared colorbar
        # instead of three per-subplot legends.
        img = [[0, 64], [128, 255]]
        plots = [ggplot(img).geom_raster().scale_y_reverse() for _ in range(3)]
        fig = figure(plots, ncol=3).gather_scales("fill")
        svg = fig.svg(900, 400)
        self.assertEqual(svg.count("value"), 1)

    def test_gather_scales_rejects_mismatch(self):
        # Different trained ranges: refuse instead of normalizing.
        plots = [
            ggplot([[0, 255]]).geom_raster(),
            ggplot([[0, 100]]).geom_raster(),
        ]
        with self.assertRaises(ValueError) as ctx:
            figure(plots, ncol=2).gather_scales("fill").svg(600, 300)
        self.assertIn("differs from subplot 1", str(ctx.exception))

    def test_gather_scales_rejects_missing(self):
        plots = [
            ggplot([[0, 1]]).geom_raster(),
            ggplot({"x": [1], "y": [1]}, aes(x="x", y="y")).geom_point(),
        ]
        with self.assertRaises(ValueError) as ctx:
            figure(plots, ncol=2).gather_scales("fill").svg(600, 300)
        self.assertIn("no fill scale", str(ctx.exception))

    def test_gather_scales_tolerates_floating_point_noise(self):
        # Trained ranges that differ only by floating point noise count
        # as equivalent (the user's exact case: 0.0 vs 5.55e-17 vs
        # -1.11e-16 at the low end).
        datasets = [
            [np.float64(0.0), np.float64(1.0)],
            [np.float64(5.551115123125783e-17), np.float64(1.0)],
            [np.float64(-1.1102230246251565e-16), np.float64(1.0)],
        ]
        plots = [ggplot([list(v)]).geom_raster() for v in datasets]
        fig = figure(plots, ncol=3).gather_scales("fill")
        svg = fig.svg(900, 400)
        self.assertEqual(svg.count("value"), 1)

    def test_gather_scales_rejects_real_mismatch(self):
        # A genuinely different range still errors.
        plots = [
            ggplot([[0, 1]]).geom_raster(),
            ggplot([[0, 2]]).geom_raster(),
        ]
        with self.assertRaises(ValueError) as ctx:
            figure(plots, ncol=2).gather_scales("fill").svg(600, 300)
        self.assertIn("differs from subplot 1", str(ctx.exception))

    def test_gather_scales_rejects_position(self):
        with self.assertRaises(ValueError):
            figure(self._plots()).gather_scales("x")

    def test_figure_dimensions(self):
        plots = self._plots()[:2]
        svg = figure(plots, ncol=2, width=600, height=300).svg()
        self.assertIn('width="600"', svg.split(">")[0])
        self.assertIn('height="300"', svg.split(">")[0])
        # repr hooks render at the configured size
        self.assertIn('width="600"', figure(plots, width=600)._repr_html_())
        # explicit override wins
        small = figure(plots, width=600).svg(400, 200)
        self.assertIn('width="400"', small.split(">")[0])
        with self.assertRaises(ValueError):
            figure(plots, width=0)

    def test_gather_scales_with_matching_limits(self):
        # Different data ranges but identical explicit limits: the scales
        # match and the figure draws one shared colorbar.
        plots = [
            ggplot([[0, 30]]).geom_raster().scale_fill_continuous(limits=(0, 255)),
            ggplot([[0, 120]]).geom_raster().scale_fill_continuous(limits=(0, 255)),
            ggplot([[0, 200]]).geom_raster().scale_fill_continuous(limits=(0, 255)),
        ]
        fig = figure(plots, ncol=3).gather_scales("fill")
        svg = fig.svg(900, 400)
        self.assertEqual(svg.count("value"), 1)


if __name__ == "__main__":
    unittest.main()
