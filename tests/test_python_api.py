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

from gog import (
    LineType,
    Position,
    Shape,
    after_stat,
    aes,
    available_palettes,
    available_schemes,
    available_schemes_by_kind,
    figure,
    ggplot,
    theme,
)
from gog.colors import (
    categorical,
    continuous,
    cyclic,
    divergent,
    multi_sequential,
)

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

    def test_manual_scale_rgba_values(self):
        p = (
            ggplot(DF, aes(x="x", y="y", color="g"))
            .geom_point()
            .scale_color_manual({"a": (0.9, 0.1, 0.1), "b": (0, 255, 0)})
        )
        svg = p.svg(300, 200)
        self.assertTrue(svg.startswith("<svg"))
        self.assertIn("#E61A1A", svg)  # (0.9, 0.1, 0.1)
        self.assertIn("#00FF00", svg)  # (0, 255, 0)

    def test_manual_scale_rejects_none(self):
        with self.assertRaises(ValueError):
            ggplot(DF, aes(x="x", y="y", color="g")).geom_point().scale_color_manual(
                {"a": None}
            )

    def test_aes_constant_rgba(self):
        svg = (
            ggplot(DF, aes(x="x", y="y", color=(0.9, 0.1, 0.1)))
            .geom_point()
            .svg(300, 200)
        )
        self.assertTrue(svg.startswith("<svg"))
        self.assertIn("#E61A1A", svg)

    def test_geom_kwarg_rgba(self):
        svg = ggplot(DF, aes(x="x", y="y")).geom_point(color=(0, 0, 255)).svg(300, 200)
        self.assertTrue(svg.startswith("<svg"))
        self.assertIn("#0000FF", svg)

    def test_invalid_rgba_rejected(self):
        with self.assertRaises(ValueError):
            ggplot(DF, aes(x="x", y="y")).geom_point(color=(1, 0)).svg(200, 200)
        with self.assertRaises(ValueError):
            ggplot(DF, aes(x="x", y="y")).geom_point(color=(2.0, 0, 0)).svg(200, 200)
        with self.assertRaises(ValueError):
            ggplot(DF, aes(x="x", y="y")).geom_point(color=(300, 0, 0)).svg(200, 200)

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

    def test_one_dim_array_infers_index_x_value_y(self):
        # A bare 1-D array plots matplotlib-style: x = row index,
        # y = value, so geom_point draws one point per element.
        p = ggplot(np.arange(8.0)).geom_point()
        svg = p.svg(300, 200)
        self.assertTrue(svg.startswith("<svg"))
        circles = [m for m in re.finditer(r"<circle", svg)]
        self.assertEqual(len(circles), 8)

    def test_one_dim_list_data_infers_index_x_value_y(self):
        # Plain lists take the same path as ndarrays.
        svg = ggplot([3.0, 1.0, 4.0]).geom_line().svg(300, 200)
        self.assertTrue(svg.startswith("<svg"))

    def test_one_dim_array_line_y_positions(self):
        # y = value must map to the panel: value 0 near the bottom of the
        # drawing area, value 9 near the top (linear scale, expanded).
        svg = ggplot(np.arange(10.0)).geom_point().svg(300, 200)
        ys = [float(m) for m in re.findall(r'cy="([\d.]+)"', svg)]
        self.assertEqual(len(ys), 10)
        # SVG y grows downward, so value growing with index renders as
        # descending cy coordinates.
        self.assertEqual(ys, sorted(ys, reverse=True))

    def test_one_dim_array_histogram_defaults_to_values(self):
        # Without aes(), a histogram bins the values themselves (0..19),
        # not the row indices (which would give 30 bins of height 1).
        svg = ggplot(np.arange(20.0)).geom_histogram().svg(300, 200)
        self.assertTrue(svg.startswith("<svg"))

    def test_one_dim_array_density_and_qq_defaults(self):
        self.assertTrue(ggplot(np.arange(50.0)).geom_density().svg(300, 200).startswith("<svg"))
        self.assertTrue(ggplot(np.arange(50.0)).stat_qq().svg(300, 200).startswith("<svg"))

    def test_one_dim_array_explicit_aes_wins(self):
        # Explicit mappings always override the index/value inference.
        p = ggplot(np.arange(20), aes(x="value")).geom_histogram()
        self.assertTrue(p.svg(300, 200).startswith("<svg"))
        svg = ggplot(np.arange(20.0), aes(x="index", y="value")).geom_point().svg(300, 200)
        self.assertTrue(svg.startswith("<svg"))

    def test_one_dim_array_layer_data_kwarg_inference(self):
        svg = ggplot().geom_point(data=np.arange(6.0)).svg(300, 200)
        self.assertTrue(svg.startswith("<svg"))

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
        # A 1-D array becomes "index"/"value" columns and cannot be drawn
        # as an image; the error must surface at chain time with guidance,
        # not as a cryptic "missing x aesthetic" at render time. The
        # index/value position inference must not paper over it.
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


class TestGeomMatrix(unittest.TestCase):
    """geom_matrix: confidence matrices, cross-correlations and labels."""

    CORR = {
        "x": ["a", "a", "a", "b", "b", "b", "c", "c", "c"],
        "y": ["u", "v", "w", "u", "v", "w", "u", "v", "w"],
        "conf": [0.075, 0.85, 0.5, 0.3, 1.0, 0.0, -0.25, 0.6, 0.9],
    }

    @staticmethod
    def _texts(svg: str) -> str:
        """All SVG text content with tags stripped (cell labels, axis
        labels, legend titles)."""
        return re.sub(r"<[^>]*>", "", svg)

    def test_geom_matrix_renders_cells(self):
        p = ggplot(self.CORR, aes(x="x", y="y", fill="conf")).geom_matrix()
        svg = p.svg(400, 300)
        self.assertTrue(svg.startswith("<svg"))
        self.assertIn("<rect", svg)
        texts = self._texts(svg)
        for level in ("a", "b", "c", "u", "v", "w"):
            self.assertIn(f"\n{level}\n", texts)

    def test_geom_matrix_2d_array_auto_map(self):
        # ggplot(matrix_2d) auto-maps x/y/value like geom_raster.
        svg = ggplot([[1.0, 0.85], [0.85, 1.0]]).geom_matrix().svg(300, 250)
        self.assertTrue(svg.startswith("<svg"))
        self.assertIn("<rect", svg)

    def test_geom_matrix_labels_true(self):
        p = ggplot(self.CORR, aes(x="x", y="y", fill="conf")).geom_matrix(labels=True)
        texts = self._texts(p.svg(400, 300))
        # Formatted fill values appear as cell annotations.
        self.assertIn("0.85", texts)
        self.assertIn("0.075", texts)

    def test_geom_matrix_labels_percent(self):
        p = ggplot(self.CORR, aes(x="x", y="y", fill="conf")).geom_matrix(labels="percent")
        texts = self._texts(p.svg(400, 300))
        # Percentages: 0.075 → 7.5%, -0.25 → -25%, 0 → 0% (no "-0%").
        self.assertIn("7.5%", texts)
        self.assertIn("-25%", texts)
        self.assertIn("\n0%\n", texts)
        self.assertNotIn("-0%", texts)

    def test_geom_matrix_labels_false_disables(self):
        p = ggplot(self.CORR, aes(x="x", y="y", fill="conf")).geom_matrix(labels=False)
        self.assertNotIn("0.85", self._texts(p.svg(400, 300)))

    def test_geom_matrix_aes_label_after_stat_percent(self):
        # The reserved after-stat is usable through aes() directly.
        p = ggplot(
            self.CORR, aes(x="x", y="y", fill="conf", label=after_stat("percent"))
        ).geom_matrix()
        self.assertIn("7.5%", self._texts(p.svg(400, 300)))

    def test_geom_matrix_aes_label_numeric_column(self):
        # A plain numeric label column annotates formatted values.
        p = ggplot(self.CORR, aes(x="x", y="y", fill="conf", label="conf")).geom_matrix()
        self.assertIn("0.85", self._texts(p.svg(400, 300)))

    def test_geom_matrix_labels_true_requires_fill(self):
        with self.assertRaises(ValueError) as ctx:
            ggplot(self.CORR, aes(x="x", y="y")).geom_matrix(labels=True)
        self.assertIn("fill", str(ctx.exception))

    def test_geom_matrix_labels_rejects_unknown_text(self):
        with self.assertRaises(ValueError) as ctx:
            ggplot(self.CORR, aes(x="x", y="y", fill="conf")).geom_matrix(labels="bogus")
        self.assertIn("percent", str(ctx.exception))

    def test_geom_matrix_labels_rejects_number(self):
        with self.assertRaises(TypeError):
            ggplot(self.CORR, aes(x="x", y="y", fill="conf")).geom_matrix(labels=3)

    def test_geom_matrix_percent_dot_syntax(self):
        # ..percent.. is the ..name.. spelling of the same after-stat.
        p = ggplot(
            self.CORR, aes(x="x", y="y", fill="conf", label="..percent..")
        ).geom_matrix()
        self.assertIn("85%", self._texts(p.svg(400, 300)))

    def test_geom_matrix_layer_data_override(self):
        # Per-layer data (Minard-style) with layer-kwarg mappings works
        # like any other geom.
        p = ggplot().geom_matrix(data=self.CORR, x="x", y="y", fill="conf")
        self.assertTrue(p.svg(400, 300).startswith("<svg"))

    def test_geom_matrix_labels_centered_with_axis_scales(self):
        # Regression: a breaks-only scale_x/y_continuous call used to wipe
        # the cell-grid pinning geom_matrix applies to the position scales,
        # so with expand=(0, 0) the retrained [0, 1] domain put cell centers
        # on the panel edges — labels shifted into the corners (visible
        # with scale_y_reverse + breaks=[0, 1]). Omitted limits must keep
        # the pinned cell-grid limits.
        matrix = [[0.2, 0.4], [0.6, 0.8]]
        p = (
            ggplot(matrix, aes(label=after_stat("percent"), fill="value"))
            .geom_matrix()
            .colorbar(position="none")
            .scale_fill_continuous(limits=[0, 1])
            .scale_x_continuous(breaks=[0, 1])
            .scale_y_continuous(breaks=[0, 1])
            .scale_y_reverse()
        )
        svg = p.svg(400, 300)
        cells = []
        for m in re.finditer(r"<rect ([^>]+)/>", svg):
            attrs = dict(re.findall(r'(\w+)="([^"]*)"', m.group(1)))
            w, h = float(attrs["width"]), float(attrs["height"])
            fill = attrs.get("fill", "")
            if w > 5 and h > 5 and fill.startswith("#") and fill not in ("#FFFFFF", "#EBF0F5"):
                cells.append((float(attrs["x"]), float(attrs["y"]), w, h))
        self.assertEqual(len(cells), 4, svg)
        labels = []
        for m in re.finditer(r"<text ([^>]*)>([^<]*)</text>", svg):
            attrs = dict(re.findall(r'(\w+)="([^"]*)"', m.group(1)))
            text = m.group(2).strip()
            if "%" in text:
                labels.append((float(attrs["x"]), float(attrs["y"]), text))
        self.assertEqual(
            sorted(text for _, _, text in labels), ["20%", "40%", "60%", "80%"], svg
        )
        for x, y, text in labels:
            inside = [
                (cx, cy, cw, ch)
                for cx, cy, cw, ch in cells
                if cx < x < cx + cw and cy < y < cy + ch
            ]
            self.assertTrue(inside, f"label {text} at ({x}, {y}) not inside any cell")
            cx, cy, cw, ch = inside[0]
            self.assertLess(
                abs(x - (cx + cw / 2)), cw / 4, f"label {text} not centered in its cell"
            )
            self.assertLess(
                abs(y - (cy + ch / 2)), ch / 4, f"label {text} not centered in its cell"
            )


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

    def test_scheme_via_scale_fill_scheme(self):
        p = ggplot([[0, 128], [255, 64]]).geom_raster().scale_fill_scheme("magma")
        svg = p.svg(300, 300)
        # Magma endpoints: near-black bottom, pale top.
        self.assertIn("#010005", svg)
        self.assertIn("#FCFDBF", svg)

    def test_scheme_crameri_and_normalization(self):
        # Crameri maps resolve, and case/underscore variants normalize.
        self.assertTrue(self._svg(scheme="Batlow").startswith("<svg"))
        self.assertTrue(
            ggplot([[0, 128], [255, 64]]).geom_raster().scale_fill_scheme("bat_low")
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


class TestFullPaletteRegistry(unittest.TestCase):
    """The full prismatica registry: 300+ schemes, 70 qualitative
    palettes, enumeration and categorical scales."""

    def test_available_schemes_full_registry(self):
        schemes = available_schemes()
        self.assertGreaterEqual(len(schemes), 300)
        for name in ("viridis", "batlow", "batlowK", "romaO", "CET-C1", "haline"):
            self.assertIn(name, schemes)
        self.assertEqual(schemes, sorted(schemes, key=str.lower))

    def test_available_palettes_full_registry(self):
        palettes = available_palettes()
        self.assertGreaterEqual(len(palettes), 70)
        for name in ("Set1", "Set2", "Dark2", "Paired", "Tableau10"):
            self.assertIn(name, palettes)

    def test_mixed_case_and_separator_lookup(self):
        # Canonical mixed-case names resolve, as do separator variants.
        svg = (
            ggplot([[0, 128], [255, 64]])
            .geom_raster()
            .scale_fill_scheme("BatlowK")
            .svg(300, 300)
        )
        self.assertTrue(svg.startswith("<svg"))
        self.assertTrue(
            ggplot([[0, 128], [255, 64]]).geom_raster().scale_fill_scheme("roma-o")
            .svg(300, 300)
            .startswith("<svg")
        )

    def test_scheme_scale_renders_qualitative_palette(self):
        p = (
            ggplot(DF, aes(x="x", y="y", color="g"))
            .geom_point()
            .scale_color_scheme("Set1")
        )
        svg = p.svg(300, 300)
        self.assertTrue(svg.startswith("<svg"))
        # Set1's first color is the matplotlib-red #E41A1C.
        self.assertIn("#E41A1C", svg)

    def test_scheme_fill_raster(self):
        p = (
            ggplot([[0, 128], [255, 64]])
            .geom_raster()
            .scale_fill_scheme("Tableau10")
        )
        self.assertTrue(p.svg(300, 300).startswith("<svg"))

    def test_qualitative_palette_cycles_for_excess_levels(self):
        # 12 levels over Tableau10's 10 colors: still renders.
        data = {
            "x": list(range(12)),
            "y": [1.0] * 12,
            "g": [f"c{i}" for i in range(12)],
        }
        p = (
            ggplot(data, aes(x="x", y="y", color="g"))
            .geom_point()
            .scale_color_scheme("tableau10")
        )
        self.assertTrue(p.svg(400, 300).startswith("<svg"))

    def test_unknown_scheme_lists_both_registries(self):
        with self.assertRaises(ValueError) as ctx:
            ggplot(DF, aes(x="x", y="y", color="g")).scale_color_scheme("nope")
        msg = str(ctx.exception)
        self.assertIn("Set1", msg)
        self.assertIn("Tableau10", msg)
        self.assertIn("viridis", msg)

    def test_unknown_scheme_error_lists_full_registry(self):
        with self.assertRaises(ValueError) as ctx:
            ggplot([[0, 128], [255, 64]]).geom_raster().scale_fill_scheme("jet")
        msg = str(ctx.exception)
        self.assertIn("batlow", msg)
        self.assertIn("CET-C1", msg)


class TestColorEnums(unittest.TestCase):
    """gog.colors: typed scheme enums generated from the registry — every
    member resolves through the native lookup, the ramp enums partition the
    continuous registry exactly, and the unified scale entry point accepts
    every kind (the kind selects the palette variant, not validity)."""

    _RAMPS = (continuous, divergent, cyclic, multi_sequential)

    def test_every_member_resolves_in_the_native_lookup(self):
        # The drift guard: if the registry changes, this fails until
        # `python -m gog._gen_colors` regenerates the module.
        schemes = set(available_schemes())
        for enum_class in self._RAMPS:
            for member in enum_class:
                self.assertIn(member.value, schemes)
        palettes = set(available_palettes())
        for member in categorical:
            self.assertIn(member.value, palettes)

    def test_ramp_enums_partition_the_registry(self):
        members = [member.value for enum_class in self._RAMPS for member in enum_class]
        self.assertEqual(len(members), len(set(members)), "a name in two enums")
        # The ramp enums cover every continuous colormap except the
        # registry's `qualitative` group, whose names all also appear as
        # discrete palettes (`categorical` covers them).
        qualitative = set(available_schemes_by_kind()["qualitative"])
        self.assertTrue(qualitative <= set(available_palettes()))
        self.assertEqual(
            set(members) | qualitative,
            set(available_schemes()),
        )

    def test_members_are_strings_with_the_registry_value(self):
        self.assertEqual(continuous.viridis, "viridis")
        self.assertEqual(continuous.viridis.value, "viridis")
        self.assertEqual(str(divergent.RdBu), "RdBu")
        # Separator-normalized member names mirror the canonical name.
        self.assertEqual(cyclic.CET_C1.value, "CET-C1")

    def test_scheme_scale_accepts_enum_members(self):
        # The member routes to the same ramp as its string equivalent
        # (same viridis endpoint anchors the string-based colorbar test).
        p = (
            ggplot([[0, 128], [255, 64]])
            .geom_raster()
            .scale_fill_scheme(continuous.viridis)
        )
        svg = p.svg(300, 300)
        self.assertIn("#440256", svg)
        self.assertIn("#FDE725", svg)

    def test_divergent_member_on_color_scale(self):
        p = (
            ggplot(DF, aes(x="x", y="y", color="y"))
            .geom_point()
            .scale_color_scheme(divergent.RdBu)
        )
        self.assertTrue(p.svg(300, 300).startswith("<svg"))

    def test_colorbar_accepts_enum_scheme(self):
        svg = (
            ggplot([[0, 128], [255, 64]])
            .geom_raster()
            .colorbar(scheme=continuous.viridis)
            .svg(300, 300)
        )
        self.assertIn("#440256", svg)

    def test_scheme_accepts_categorical_member(self):
        p = (
            ggplot(DF, aes(x="g", fill="g"))
            .geom_bar()
            .scale_fill_scheme(categorical.Set1)
        )
        svg = p.svg(300, 300)
        # Set1's first color (the same anchor the string-based test uses).
        self.assertIn("#E41A1C", svg)

    def test_ramp_on_discrete_domain_samples_evenly(self):
        # The unified entry point lets a continuous colormap drive a
        # discrete domain: levels sample the ramp evenly (ggplot2's
        # viridis_d), so two levels land on opposite ramp ends.
        p = (
            ggplot(DF, aes(x="g", fill="g"))
            .geom_bar()
            .scale_fill_scheme(continuous.viridis)
        )
        svg = p.svg(300, 300)
        self.assertIn("#440256", svg)
        self.assertIn("#FDE725", svg)

    def test_palette_on_continuous_domain_steps_through_colors(self):
        # And a qualitative palette on a continuous domain steps through
        # its fixed colors (matplotlib ListedColormap semantics).
        p = (
            ggplot([[0, 128], [255, 64]])
            .geom_raster()
            .scale_fill_scheme(categorical.Set1)
        )
        self.assertTrue(p.svg(300, 300).startswith("<svg"))

    def test_non_string_scheme_rejected(self):
        p = ggplot([[0, 128], [255, 64]]).geom_raster()
        with self.assertRaises(TypeError):
            p.scale_fill_scheme(3.5)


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


class TestThemeAndDpi(unittest.TestCase):
    """Theme, dpi density and physical print units."""

    def _png_dims(self, png: bytes) -> tuple[int, int]:
        # IHDR: width and height are big-endian u32s at byte 16.
        return (
            int.from_bytes(png[16:20], "big"),
            int.from_bytes(png[20:24], "big"),
        )

    def _png_phys(self, png: bytes) -> tuple[int, int, int] | None:
        i = 8
        while i + 8 <= len(png):
            length = int.from_bytes(png[i : i + 4], "big")
            if png[i + 4 : i + 8] == b"pHYs":
                x = int.from_bytes(png[i + 8 : i + 12], "big")
                y = int.from_bytes(png[i + 12 : i + 16], "big")
                return (x, y, png[i + 16])
            i += 12 + length
        return None

    def test_theme_changes_font_sizes(self):
        p = (
            ggplot(DF, aes(x="x", y="y"))
            .geom_point()
            .ggtitle("T")
            .xlab("X")
            .ylab("Y")
        )
        base = p.svg(400, 300)
        self.assertIn(f'font-size="{18 / 1.24}"', base)
        big = p.theme(base_size=24).svg(400, 300)
        self.assertIn(f'font-size="{36 / 1.24}"', big)  # title 1.5×24
        self.assertIn(f'font-size="{22 / 1.24}"', big)  # ticks 0.9×24
        self.assertIn(f'font-size="{26 / 1.24}"', big)  # axis titles 1.1×24

    def test_theme_override_and_family(self):
        p = (
            ggplot(DF, aes(x="x", y="y"))
            .geom_point()
            .ggtitle("T")
            .theme(base_size=12, family="serif", title_size=30)
        )
        svg = p.svg(400, 300)
        self.assertIn('font-family="serif"', svg)
        self.assertIn(f'font-size="{30 / 1.24}"', svg)

    def test_default_theme_output_unchanged(self):
        p = ggplot(DF, aes(x="x", y="y", color="g")).geom_point().ggtitle("T")
        themed = p.theme().svg(400, 300)
        self.assertEqual(themed, p.svg(400, 300))

    def test_theme_chaining_keeps_spec(self):
        base = ggplot(DF, aes(x="x", y="y")).geom_point()
        themed = base.theme(base_size=16)
        self.assertIn("1 layer", repr(base))
        self.assertIn("1 layer", repr(themed))
        # Unspecified fields keep current values across calls.
        p = base.theme(family="serif").theme(base_size=16)
        svg = p.svg(400, 300)
        self.assertIn('font-family="serif"', svg)
        self.assertIn(f'font-size="{14 / 1.24}"', svg)  # ticks 0.9×16

    def test_theme_validates_base_size(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        for bad in (0, -3.0):
            with self.assertRaises(ValueError):
                p.theme(base_size=bad).png(100, 100)

    def test_dpi_scales_png_dims(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        png96 = p.png(200, 150)
        self.assertEqual(self._png_dims(png96), (200, 150))
        png300 = p.png(200, 150, dpi=300)
        w, h = self._png_dims(png300)
        self.assertEqual(w, round(200 * 300 / 96))
        self.assertEqual(h, round(150 * 300 / 96))
        # The physical size is unchanged: w/dpi must agree.
        self.assertAlmostEqual(
            self._png_dims(png96)[0] / 96, self._png_dims(png300)[0] / 300, places=6
        )
        # Default dpi is 96.
        self.assertEqual(self._png_dims(p.png(200, 150, dpi=96)), (200, 150))

    def test_png_carries_phys_density(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        self.assertEqual(self._png_phys(p.png(200, 150)), (3780, 3780, 1))
        self.assertEqual(self._png_phys(p.png(200, 150, dpi=300)), (11811, 11811, 1))

    def test_dpi_validation(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        with self.assertRaises(ValueError):
            p.png(200, 150, dpi=0)
        with self.assertRaises(ValueError):
            p.png(200, 150, dpi=9601)
        # Boundary value is accepted.
        self.assertTrue(p.png(50, 50, dpi=9600))

    def test_dpi_scales_saved_png(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "out.png")
            p.save(path, 200, 150, dpi=300)
            with open(path, "rb") as f:
                self.assertEqual(self._png_dims(f.read()), (625, 469))

    def _pdf_page_pt(self, pdf: bytes) -> tuple[int, int]:
        text = pdf.decode("latin-1")
        i = text.find("/MediaBox [0 0")
        self.assertGreaterEqual(i, 0, "pdf has no MediaBox")
        nums = text[i + 14 :].split()
        return int(nums[0]), int(nums[1].rstrip("]"))

    def test_pdf_is_vector_single_page(self):
        p = ggplot(DF, aes(x="x", y="y", color="g")).geom_point().ggtitle("A plot")
        pdf = p.pdf(800, 600)
        self.assertTrue(pdf.startswith(b"%PDF-1."))
        self.assertIn(b"%%EOF", pdf[-64:])
        # 800×600 px at the 96 dpi reference → 600×450 pt = px/96 inch.
        self.assertEqual(self._pdf_page_pt(pdf), (600, 450))
        # Text is embedded as selectable glyphs, not outlined paths.
        self.assertIn(b"/FontFile", pdf)

    def test_pdf_save_dispatch(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "out.pdf")
            p.save(path, 400, 300)
            with open(path, "rb") as f:
                data = f.read()
            self.assertTrue(data.startswith(b"%PDF-1."))
            self.assertEqual(self._pdf_page_pt(data), (300, 225))

    def test_figure_pdf(self):
        plots = [
            ggplot(DF, aes(x="x", y="y")).geom_point(),
            ggplot(DF, aes(x="y", y="x")).geom_point(),
        ]
        fig = figure(plots, ncol=2, title="Composed")
        pdf = fig.pdf(900, 600)
        self.assertTrue(pdf.startswith(b"%PDF-1."))
        self.assertEqual(self._pdf_page_pt(pdf), (675, 450))
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "fig.pdf")
            fig.save(path)
            with open(path, "rb") as f:
                self.assertTrue(f.read().startswith(b"%PDF-1."))

    def test_physical_svg_units(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        root = p.svg(400, 300, physical=True).split(">")[0]
        self.assertIn('width="300pt"', root)
        self.assertIn('height="225pt"', root)
        self.assertIn('viewBox="0 0 400 300"', root)
        # Logical output stays in px.
        logical = p.svg(400, 300)
        self.assertIn('width="400"', logical)
        self.assertNotIn("pt\"", logical)

    def test_physical_units_via_save(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "out.svg")
            p.save(path, 400, 300, physical=True)
            with open(path) as f:
                self.assertIn('width="300pt"', f.read().split(">")[0])

    def test_positional_save_backcompat(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "out.png")
            p.save(path, 320, 240)
            with open(path, "rb") as f:
                self.assertEqual(self._png_dims(f.read()), (320, 240))

    def test_figure_theme_reaches_subplots(self):
        plots = [
            ggplot(DF, aes(x="x", y="y")).geom_point().ggtitle("S1"),
            ggplot(DF, aes(x="y", y="x")).geom_point().ggtitle("S2"),
        ]
        from gog import theme

        fig = figure(plots, ncol=2, theme=theme(base_size=24))
        svg = fig.svg(800, 400)
        # Subplot titles grow to 1.5 × 24.
        self.assertIn(f'font-size="{36 / 1.24}"', svg)
        # Without a figure theme the subplot keeps its own default.
        default = figure(plots, ncol=2).svg(800, 400)
        self.assertIn(f'font-size="{18 / 1.24}"', default)

    def test_figure_theme_chrome(self):
        from gog import theme

        plots = [ggplot(DF, aes(x="x", y="y")).geom_point()]
        fig = figure(plots, title="Fig", theme=theme(base_size=24))
        svg = fig.svg(800, 400)
        self.assertIn('font-size="29"', svg)  # figure title 1.2 × 24

    def test_figure_dpi_and_physical(self):
        plots = [ggplot(DF, aes(x="x", y="y")).geom_point()]
        fig = figure(plots)
        w, h = self._png_dims(fig.png(600, 300, dpi=200))
        self.assertEqual(w, round(600 * 200 / 96))
        self.assertEqual(h, round(300 * 200 / 96))
        root = fig.svg(600, 300, physical=True).split(">")[0]
        self.assertIn('width="450pt"', root)
        self.assertIn('height="225pt"', root)
        self.assertIn('viewBox="0 0 600 300"', root)
        with self.assertRaises(ValueError):
            fig.png(600, 300, dpi=0)


class TestChromeAndTomlTheme(unittest.TestCase):
    """Chrome colors (background/panel/grid/text) and flat TOML theme files."""

    def test_chrome_colors_render(self):
        svg = (
            ggplot(DF, aes(x="x", y="y"))
            .geom_point()
            .theme(
                background="#101010",
                panel_bg="white",
                grid="grey25",
                text="#FFFFFF",
            )
            .svg(400, 300)
        )
        self.assertIn('fill="#101010"', svg)  # canvas
        self.assertIn('fill="#FFFFFF"', svg)  # panel
        self.assertIn('stroke="#3F3F3F"', svg)  # grey25 gridlines
        self.assertIn('fill="#FFFFFF"', svg)  # white text

    def test_chrome_defaults_unchanged(self):
        plain = ggplot(DF, aes(x="x", y="y")).geom_point().svg(400, 300)
        themed = ggplot(DF, aes(x="x", y="y")).geom_point().theme().svg(400, 300)
        self.assertEqual(plain, themed)
        self.assertIn("EBF0F5", plain.upper())  # historical panel grey

    def test_chrome_validates_bad_color(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        with self.assertRaises(ValueError) as ctx:
            p.theme(panel_bg="notacolor").png(100, 100)
        self.assertIn("panel_bg", str(ctx.exception))

    def test_none_blanks_gridlines(self):
        base = ggplot(DF, aes(x="x", y="y")).geom_point().svg(400, 300)
        self.assertIn('stroke="#FFFFFF"', base)  # default white gridlines
        blanked = (
            ggplot(DF, aes(x="x", y="y")).geom_point().theme(grid=None).svg(400, 300)
        )
        self.assertNotIn('stroke="#FFFFFF"', blanked)
        # The string form is equivalent.
        self.assertEqual(
            blanked,
            ggplot(DF, aes(x="x", y="y")).geom_point().theme(grid="none").svg(400, 300),
        )

    def test_none_blanks_panel_and_canvas(self):
        svg = (
            ggplot(DF, aes(x="x", y="y"))
            .geom_point()
            .theme(panel_bg=None, background=None)
            .svg(400, 300)
        )
        self.assertNotIn("EBF0F5", svg.upper())  # panel fill gone
        # Only blanked panels/canvas lose their fills; text stays.

    def test_rgba_tuple_theme(self):
        svg = (
            ggplot(DF, aes(x="x", y="y"))
            .geom_point()
            .theme(panel_bg=(0.2, 0.4, 0.8), background=(16, 17, 18))
            .svg(400, 300)
        )
        self.assertIn('fill="#3366CC"', svg)  # (0.2, 0.4, 0.8)
        self.assertIn('fill="#101112"', svg)  # (16, 17, 18)

    def test_rgba_with_alpha(self):
        svg = (
            ggplot(DF, aes(x="x", y="y"))
            .geom_point()
            .theme(panel_bg=(1.0, 0.0, 0.0, 0.5))
            .svg(400, 300)
        )
        self.assertIn("#FF0000", svg)
        self.assertIn('opacity="0.5', svg)  # alpha carried into the fill

    def test_theme_color_getters(self):
        self.assertIsNone(theme().grid)  # unspecified
        self.assertEqual(theme(grid=None).grid, "none")  # blanked
        self.assertEqual(theme(panel_bg=(0.2, 0.4, 0.8)).panel_bg, "#3366CC")
        self.assertEqual(theme(text="#101010").text, "#101010")

    def test_none_overrules_toml_theme(self):
        with tempfile.TemporaryDirectory() as d:
            path = self._toml_theme(
                d,
                'grid = "#3E4A61"\nbase_size = 12\n',
            )
            # Explicit keyword arguments overrule the file — including None.
            t = theme(path, grid=None)
            self.assertEqual(t.grid, "none")
            svg = (
                ggplot(DF, aes(x="x", y="y"))
                .geom_point()
                .theme(path, grid=None)
                .svg(400, 300)
            )
            self.assertNotIn('stroke="#3E4A61"', svg)

    def test_theme_toml_rgba_and_none(self):
        with tempfile.TemporaryDirectory() as d:
            path = self._toml_theme(
                d,
                'grid = "none"\npanel_bg = [0.1, 0.2, 0.3]\n',
            )
            t = theme(path)
            self.assertEqual(t.grid, "none")
            self.assertEqual(t.panel_bg, "#1A334D")
            svg = ggplot(DF, aes(x="x", y="y")).geom_point().theme(path).svg(400, 300)
            self.assertIn('fill="#1A334D"', svg)
            self.assertNotIn('stroke="#FFFFFF"', svg)

    def test_theme_toml_bad_rgba_rejected(self):
        with tempfile.TemporaryDirectory() as d:
            path = self._toml_theme(d, "grid = [0.1, 0.2]\n")
            with self.assertRaises(ValueError) as ctx:
                theme(path)
            self.assertIn("grid", str(ctx.exception))

    def test_theme_leaves_tick_marks_visible(self):
        # The user scenario: transparent background, white panel, no
        # gridlines — the tick marks and labels must still render.
        import numpy as np

        rng = np.random.default_rng(7)
        data = rng.standard_normal(size=1000)
        svg = (
            ggplot(data)
            .geom_histogram()
            .theme(base_size=18, background="transparent", panel_bg="#FFF", grid=None)
            .svg(600, 400)
        )
        self.assertTrue(svg.startswith("<svg"))
        # X tick marks: filled black dashes below the panel edge.
        x_ticks = re.findall(r'<rect[^>]*width="2" height="4"[^>]*fill="#000000"', svg)
        self.assertGreaterEqual(len(x_ticks), 3, "x tick marks missing")
        # Y tick marks: filled black dashes left of the panel edge.
        y_ticks = re.findall(r'<rect[^>]*width="4" height="2"[^>]*fill="#000000"', svg)
        self.assertGreaterEqual(len(y_ticks), 2, "y tick marks missing")
        # Axis lines: 1px black spines along the bottom and left edges.
        x_line = re.search(r'<rect[^>]*width="(\d{3})" height="1"[^>]*fill="#000000"', svg)
        self.assertIsNotNone(x_line, "x axis line missing")
        y_line = re.search(r'<rect[^>]*width="1" height="(\d{3})"[^>]*fill="#000000"', svg)
        self.assertIsNotNone(y_line, "y axis line missing")
        # No canvas rect (transparent background).
        self.assertFalse(re.search(r'<rect x="0" y="0" width="600"', svg))

    @staticmethod
    def _axis_bars(svg: str) -> "list[tuple[int, int]]":
        """The axis bars (spines) in an SVG: (width, height) of every
        long thin black rect — tick marks are short, gridlines white."""
        bars = []
        for m in re.finditer(r"<rect ([^>]+)/>", svg):
            attrs = dict(re.findall(r'(\w+)="([^"]*)"', m.group(1)))
            if attrs.get("fill") != "#000000":
                continue
            w, h = float(attrs["width"]), float(attrs["height"])
            if (h <= 8 and w >= 50) or (w <= 8 and h >= 50):
                bars.append((int(w), int(h)))
        return bars

    def test_axis_line_size_removes_and_thickens(self):
        # The axis bars (spines) default to 1px; theme(axis_line_size=)
        # sets the thickness — 0 removes them entirely.
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        default = self._axis_bars(p.svg(400, 300))
        self.assertTrue(
            any((h == 1 and w >= 50) or (w == 1 and h >= 50) for w, h in default),
            f"default bars must be 1px: {default}",
        )
        self.assertEqual(
            self._axis_bars(
                ggplot(DF, aes(x="x", y="y")).geom_point().theme(axis_line_size=0).svg(400, 300)
            ),
            [],
            "axis_line_size=0 must remove the axis bars",
        )
        thick = self._axis_bars(
            ggplot(DF, aes(x="x", y="y"))
            .geom_point()
            .theme(axis_line_size=3)
            .svg(400, 300)
        )
        self.assertTrue(
            any((h == 3 and w >= 50) or (w == 3 and h >= 50) for w, h in thick),
            f"axis_line_size=3 must draw 3px bars: {thick}",
        )
        # Zero is a number, not "unspecified": it survives chaining after
        # an earlier theme call.
        chained = (
            ggplot(DF, aes(x="x", y="y"))
            .geom_point()
            .theme(base_size=14)
            .theme(axis_line_size=0)
            .svg(400, 300)
        )
        self.assertEqual(self._axis_bars(chained), [])
        with self.assertRaises(ValueError):
            ggplot(DF, aes(x="x", y="y")).geom_point().theme(axis_line_size=-1).svg(400, 300)

    def test_axis_line_size_toml(self):
        with tempfile.TemporaryDirectory() as d:
            path = self._toml_theme(d, "axis_line_size = 0\n")
            self.assertEqual(theme(path).axis_line_size, 0)
            svg = ggplot(DF, aes(x="x", y="y")).geom_point().theme(path).svg(400, 300)
            self.assertEqual(self._axis_bars(svg), [])

    @staticmethod
    def _ticks(svg: str) -> "list[tuple[int, int]]":
        """Filled black tick marks: small black rects (bars are long,
        gridlines are white strokes)."""
        ticks = []
        for m in re.finditer(r"<rect ([^>]+)/>", svg):
            attrs = dict(re.findall(r'(\w+)="([^"]*)"', m.group(1)))
            if attrs.get("fill") != "#000000":
                continue
            w, h = int(float(attrs["width"])), int(float(attrs["height"]))
            if w <= 8 and h <= 8:
                ticks.append((w, h))
        return ticks

    @staticmethod
    def _panel_rect(svg: str) -> "tuple[int, int, int, int]":
        """The panel background rect (x, y, width, height)."""
        for m in re.finditer(r"<rect ([^>]+)/>", svg):
            attrs = dict(re.findall(r'(\w+)="([^"]*)"', m.group(1)))
            if attrs.get("fill") != "#EBF0F5":
                continue
            w, h = float(attrs["width"]), float(attrs["height"])
            if w > 100 and h > 100:
                return (
                    int(float(attrs["x"])),
                    int(float(attrs["y"])),
                    int(w),
                    int(h),
                )
        return (0, 0, 0, 0)

    def test_theme_tick_and_layout_sizes(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        # Default tick marks exist (2px thick, 4px long).
        self.assertTrue(self._ticks(p.svg(400, 300)))
        # Zero tick thickness or length removes the marks.
        self.assertEqual(self._ticks(p.theme(axis_tick_size=0).svg(400, 300)), [])
        self.assertEqual(self._ticks(p.theme(axis_tick_length=0).svg(400, 300)), [])
        # A 5px tick thickness renders 5px-thick marks.
        thick = self._ticks(p.theme(axis_tick_size=5).svg(400, 300))
        self.assertTrue(
            any((w, h) in ((5, 4), (4, 5)) for w, h in thick),
            f"axis_tick_size=5 must draw 5px-thick marks: {thick}",
        )
        # grid_size=0 removes the gridlines like grid=None.
        self.assertNotIn('stroke="#FFFFFF"', p.theme(grid_size=0).svg(400, 300))
        self.assertIn('stroke="#FFFFFF"', p.theme(grid_size=2).svg(400, 300))
        # Getters round-trip.
        t = theme(
            axis_tick_size=3,
            axis_tick_length=5,
            tick_label_margin=10,
            plot_margin=30,
            panel_spacing=20,
            grid_size=2,
        )
        self.assertEqual(
            (
                t.axis_tick_size,
                t.axis_tick_length,
                t.tick_label_margin,
                t.plot_margin,
                t.panel_spacing,
                t.grid_size,
            ),
            (3, 5, 10, 30, 20, 2),
        )
        # Negative values are rejected.
        for bad in ("plot_margin", "axis_tick_size", "tick_label_margin"):
            with self.assertRaises(ValueError):
                p.theme(**{bad: -1}).svg(400, 300)

    def test_theme_plot_margin_and_tick_label_margin_layout(self):
        base = ggplot(DF, aes(x="x", y="y")).geom_point()
        panel = self._panel_rect(base.svg(400, 300))
        # Bigger outer padding shrinks the panel on both axes.
        padded = self._panel_rect(
            ggplot(DF, aes(x="x", y="y")).geom_point().theme(plot_margin=40).svg(400, 300)
        )
        self.assertLess(padded[2], panel[2])
        self.assertGreater(padded[0], panel[0])
        # A wider tick label margin grows both axis bands by the delta
        # from the 6px default: the panel loses 14px on both axes.
        shifted = self._panel_rect(
            ggplot(DF, aes(x="x", y="y"))
            .geom_point()
            .theme(tick_label_margin=20)
            .svg(400, 300)
        )
        self.assertEqual(shifted[2], panel[2] - 14)
        self.assertEqual(shifted[3], panel[3] - 14)

    def _toml_theme(self, d: str, body: str) -> str:
        path = os.path.join(d, "theme.toml")
        with open(path, "w") as f:
            f.write(body)
        return path

    def test_theme_toml_file_loads(self):
        with tempfile.TemporaryDirectory() as d:
            path = self._toml_theme(
                d,
                """
                # a minimal dark theme
                base_size = 12
                family = "serif"
                background = "#101010"
                panel_bg = "#1A1A2E"
                grid = "#3E4A61"
                text = "#E0E0E0"
                """,
            )
            t = theme(path)
            self.assertEqual(t.background, "#101010")
            self.assertEqual(t.panel_bg, "#1A1A2E")
            self.assertEqual(t.grid, "#3E4A61")
            self.assertEqual(t.text, "#E0E0E0")
            self.assertEqual(t.family, "serif")
            self.assertEqual(t.base_size, 12.0)

    def test_theme_toml_coded_overrules(self):
        with tempfile.TemporaryDirectory() as d:
            path = self._toml_theme(
                d,
                'panel_bg = "#1A1A2E"\nbase_size = 12\nfamily = "serif"\n',
            )
            t = theme(path, panel_bg="#FF0000", base_size=14)
            self.assertEqual(t.panel_bg, "#FF0000")
            self.assertEqual(t.base_size, 14.0)
            self.assertEqual(t.family, "serif")  # untouched toml value
            # Plot chain: same precedence.
            svg = (
                ggplot(DF, aes(x="x", y="y"))
                .geom_point()
                .theme(path, panel_bg="#FF0000")
                .svg(400, 300)
            )
            self.assertIn('fill="#FF0000"', svg)
            # base_size from the file reached the plot (ticks 0.9 × 12).
            self.assertIn(f'font-size="{11 / 1.24}"', svg)

    def test_plot_theme_toml_renders_dark(self):
        with tempfile.TemporaryDirectory() as d:
            path = self._toml_theme(
                d,
                'background = "#101010"\npanel_bg = "white"\ntext = "#E0E0E0"\n',
            )
            svg = ggplot(DF, aes(x="x", y="y")).geom_point().theme(path).svg(400, 300)
            self.assertIn('fill="#101010"', svg)
            # Ticks are filled chrome-colored marks on both axes now.
            x_ticks = re.findall(r'<rect[^>]*width="2" height="4"[^>]*fill="#E0E0E0"', svg)
            self.assertGreaterEqual(len(x_ticks), 3)
            y_ticks = re.findall(r'<rect[^>]*width="4" height="2"[^>]*fill="#E0E0E0"', svg)
            self.assertGreaterEqual(len(y_ticks), 2)

    def test_theme_toml_unknown_key_rejected(self):
        with tempfile.TemporaryDirectory() as d:
            path = self._toml_theme(d, "bogus = 3\nbase_size = 12\n")
            with self.assertRaises(ValueError) as ctx:
                theme(path)
            self.assertIn("bogus", str(ctx.exception))
            self.assertIn("base_size", str(ctx.exception))

    def test_theme_toml_bad_color_rejected(self):
        with tempfile.TemporaryDirectory() as d:
            path = self._toml_theme(d, "grid = 'notacolor'\n")
            with self.assertRaises(ValueError) as ctx:
                theme(path)
            self.assertIn("grid", str(ctx.exception))

    def test_theme_toml_missing_file_rejected(self):
        with self.assertRaises(ValueError):
            theme("/nonexistent/path/theme.toml")

    def test_figure_theme_toml_path(self):
        plots = [
            ggplot(DF, aes(x="x", y="y")).geom_point(),
            ggplot(DF, aes(x="y", y="x")).geom_point(),
        ]
        with tempfile.TemporaryDirectory() as d:
            path = self._toml_theme(d, 'background = "#101010"\npanel_bg = "white"\n')
            svg = figure(plots, ncol=2, theme=path).svg(600, 300)
        self.assertIn('fill="#101010"', svg)
        self.assertIn('fill="#FFFFFF"', svg)


class TestAsyncRender(unittest.TestCase):
    """Async render API: awaits off the GIL so the loop stays live."""

    def _heavy_scatter(self, n=300_000):
        import numpy as np

        rng = np.random.default_rng(11)
        data = {"x": rng.standard_normal(n), "y": rng.standard_normal(n)}
        return ggplot(data, aes(x="x", y="y")).geom_point()

    def test_svg_async_matches_sync(self):
        import asyncio

        p = ggplot(DF, aes(x="x", y="y")).geom_point()

        async def run():
            return await p.svg_async(300, 200)

        svg = asyncio.run(run())
        self.assertEqual(svg, p.svg(300, 200))

    def test_png_async_bytes(self):
        import asyncio

        p = ggplot(DF, aes(x="x", y="y")).geom_point()

        async def run():
            return await p.png_async(300, 200)

        png = asyncio.run(run())
        self.assertEqual(png[:4], b"\x89PNG")

    def test_save_async_writes_file(self):
        import asyncio
        import os

        p = ggplot(DF, aes(x="x", y="y")).geom_point()

        async def run():
            path = os.path.join(tempfile.mkdtemp(), "async.svg")
            await p.save_async(path, 300, 200)
            return path

        path = asyncio.run(run())
        self.assertGreater(os.path.getsize(path), 100)

    def test_save_async_rejects_bad_dims(self):
        import asyncio

        p = ggplot(DF, aes(x="x", y="y")).geom_point()

        async def run():
            await p.save_async("/nonexistent/dir/x.svg", 0, 200)

        with self.assertRaises(ValueError):
            asyncio.run(run())

    def test_event_loop_stays_live_during_render(self):
        import asyncio

        p = self._heavy_scatter()

        async def run():
            ticks = 0

            async def tick():
                nonlocal ticks
                while True:
                    await asyncio.sleep(0.005)
                    ticks += 1

            counter = asyncio.create_task(tick())
            try:
                svg = await p.svg_async(1000, 800)
            finally:
                counter.cancel()
            self.assertTrue(svg.startswith("<svg"))
            return ticks

        ticks = asyncio.run(run())
        # A GIL-blocked render would starve the loop (ticks ~0-1); with
        # the render off the GIL the 5ms ticker keeps firing.
        self.assertGreaterEqual(ticks, 3, f"event loop starved (ticks={ticks})")

    def test_figure_svg_async(self):
        import asyncio

        fig = figure(
            [
                ggplot(DF, aes(x="x", y="y")).geom_point(),
                ggplot(DF, aes(x="y", y="x")).geom_point(),
            ],
            ncol=2,
        )

        async def run():
            return await fig.svg_async(600, 300)

        svg = asyncio.run(run())
        self.assertTrue(svg.startswith("<svg"))

    def test_pdf_async(self):
        import asyncio

        p = ggplot(DF, aes(x="x", y="y")).geom_point()

        async def run():
            return await p.pdf_async(300, 200)

        pdf = asyncio.run(run())
        self.assertEqual(pdf[:5], b"%PDF-")


class TestNotebookDisplay(unittest.TestCase):
    """Display hooks: dense plots fall back to PNG so notebook
    frontends never parse megabyte-scale SVGs."""

    def test_repr_html_dense_falls_back_to_png(self):
        import numpy as np

        rng = np.random.default_rng(0)
        data = {"x": rng.standard_normal(100_000), "y": rng.standard_normal(100_000)}
        p = ggplot(data, aes(x="x", y="y")).geom_point()
        html = p._repr_html_()
        self.assertTrue(html.startswith('<img src="data:image/png;base64,'), html[:60])
        self.assertLess(len(html), 300_000, "dense display should be compact")

    def test_repr_html_light_keeps_svg(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        html = p._repr_html_()
        self.assertTrue(html.startswith("<svg"))

    def test_mime_bundle_dense_serves_png_only(self):
        import numpy as np

        rng = np.random.default_rng(0)
        data = {"x": rng.standard_normal(100_000), "y": rng.standard_normal(100_000)}
        p = ggplot(data, aes(x="x", y="y")).geom_point()
        bundle = p._repr_mimebundle_()
        self.assertIn("image/png", bundle)
        self.assertNotIn("image/svg+xml", bundle)
        self.assertLess(len(bundle["image/png"]), 300_000)

    def test_mime_bundle_light_keeps_both(self):
        p = ggplot(DF, aes(x="x", y="y")).geom_point()
        bundle = p._repr_mimebundle_()
        self.assertIn("image/svg+xml", bundle)
        self.assertIn("image/png", bundle)

    def test_mime_bundle_explicit_svg_include_survives_density(self):
        import numpy as np

        rng = np.random.default_rng(0)
        data = {"x": rng.standard_normal(100_000), "y": rng.standard_normal(100_000)}
        p = ggplot(data, aes(x="x", y="y")).geom_point()
        bundle = p._repr_mimebundle_(include=["image/svg+xml"])
        self.assertIn("image/svg+xml", bundle)
        self.assertNotIn("image/png", bundle)

    def test_dense_png_honors_marker_shape(self):
        """The heavy-point raster fast path must respect shape=: before the
        fix it stamped circles for every shape, so Square/Circle/Star PNGs
        came out byte-identical."""
        import numpy as np

        rng = np.random.default_rng(3)
        data = {"x": rng.standard_normal(100_000), "y": rng.standard_normal(100_000)}
        pngs = [
            ggplot(data, aes(x="x", y="y")).geom_point(shape=Shape.Square).png(),
            ggplot(data, aes(x="x", y="y")).geom_point(shape=Shape.Circle).png(),
            ggplot(data, aes(x="x", y="y")).geom_point(shape=Shape.Star).png(),
        ]
        # Same data and layout: the only difference is the stamped glyph.
        self.assertEqual(len(set(pngs)), 3, "shapes rendered identical dense PNGs")
        # Deterministic rerun for one shape.
        again = ggplot(data, aes(x="x", y="y")).geom_point(shape=Shape.Square).png()
        self.assertEqual(again, pngs[0])


class TestClosedSetEnums(unittest.TestCase):
    """Closed-set aesthetics: gog.Shape / gog.LineType / gog.Position
    are native enum classes (discoverable via list()), enum members are
    validated constant glyphs/styles, and plain strings keep mapping
    columns whose levels cycle through the set."""

    def test_enum_members_match_documented_names(self):
        shape_names = ("Circle", "Square", "Triangle", "Cross", "Diamond", "Star")
        self.assertEqual([getattr(Shape, n).value for n in shape_names],
                         ["circle", "square", "triangle", "cross", "diamond", "star"])
        lt_names = ("Solid", "Dashed", "Dotted", "DashDot", "LongDash", "TwoDash")
        self.assertEqual([getattr(LineType, n).value for n in lt_names],
                         ["solid", "dashed", "dotted", "dashdot", "longdash", "twodash"])
        self.assertEqual([getattr(Position, n).value
                          for n in ("Identity", "Stack", "Dodge", "Jitter")],
                         ["identity", "stack", "dodge", "jitter"])

    def test_shape_enum_member_renders(self):
        p = ggplot(DF, aes(x="x", y="y", shape=Shape.Triangle)).geom_point()
        self.assertIn("<polygon", p.svg())  # triangle glyphs are polygons

    def test_shape_column_mapping_cycles_glyphs(self):
        p = ggplot(DF, aes(x="x", y="y", shape="g")).geom_point()
        self.assertIn("<circle", p.svg())
        self.assertIn("<rect", p.svg())  # second level gets the square glyph

    def test_unknown_shape_column_is_an_error(self):
        # Plain strings name columns; a missing column stays an error.
        p = ggplot(DF, aes(x="x", y="y", shape="cirlce")).geom_point()
        with self.assertRaises(ValueError) as ctx:
            p.svg()
        self.assertIn("unknown variable", str(ctx.exception))

    def test_position_enum_accepted(self):
        # geom_bar computes y itself (after_stat("count")); x only.
        p = ggplot(DF, aes(x="g")).geom_bar(position=Position.Stack)
        self.assertIn("<svg", p.svg()[:200])


if __name__ == "__main__":
    unittest.main()
