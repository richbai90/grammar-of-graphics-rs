# Architecture

How the crate is organized and how a plot flows through it. Read
python-usage.md or rust-usage.md first if you only want to use the
library; this document is for changing it.

Claims cite the files they describe (checks dated 2026-12-10, commit
99c8eb5).

## The one invariant: the pipeline order

`src/build.rs` compiles a `PlotSpec` into a `BuiltPlot` in a fixed
order (src/build.rs:276, paper §2.2):

1. materialize mapped columns per layer
2. scale transform
3. facet split
4. stat (per facet subset)
5. global scale training (across all layers and panels)
6. scale mapping
7. position adjustment

The coordinate transform is step 8 and runs at render time (paper
§6.3), which is why `coord_log` curves straight geoms while
`scale_x_log10` reshapes the data before statistics. Behavior changes
belong in the stage that owns them; adding a stat transform at draw
time, for example, would contradict stage 4.

The compiler also resolves the paper's hierarchy of defaults (§4):
layers inherit the plot mapping per aesthetic, geoms get default stats
(a histogram gets `bin`), and unmapped y defaults to
`after_stat("count")` for bars and histograms (src/build.rs:294).

## Module map

| Module | Owns |
|---|---|
| `src/data.rs` | Columnar `Data` (Float/Int/Str/Bool/Ordered), missing masks, Arrow import (`Data::from_record_batch`, `Column::from_arrow`) |
| `src/mapping.rs` | `Aesthetic`, `Mapping` with merge rules, `AesSpec` (column, constant, after-stat), `Value` |
| `src/scale.rs` | Transform, train, map; palettes (HCL, hues, manual, named colormaps via prismatica); breaks, labels, limits |
| `src/stat.rs` | The paper's Table 7 statistics and `StatParams` |
| `src/geom.rs` | `GeomKind` classification and `Geom` |
| `src/position.rs` | identity, stack, dodge, jitter |
| `src/coord.rs` | `Coord`: Cartesian, Polar, SemiLog; `ThetaAxis` |
| `src/facet.rs` | `Facet`: None, Wrap, Grid |
| `src/layer.rs` | `Layer`: geom, optional stat, stat params, per-layer mapping and data |
| `src/build.rs` | The compiler: pipeline, defaults, validation, `BuiltPlot` |
| `src/render.rs` | SVG and PNG renderers over plotters, legends (`draw_legends`), image embedding |
| `src/figure.rs` | `FigureSpec` composition, subplot layout, `gather_scales` |
| `src/error.rs` | `GogError` variants: Data, Spec, UnknownVariable, Scale, Render |
| `src/lib.rs` | Module declarations |
| `src/python/mod.rs` | PyO3 bindings (behind the `python` feature) |

Dependencies worth knowing (Cargo.toml): plotters draws, arrow crates
carry the data, the `image` crate decodes bitmaps, prismatica supplies
the 48 named colormaps, and plotters-svg's `image` feature is what
embeds bitmaps directly in SVG instead of per-pixel fallbacks.

## src/build.rs is a module, not a Cargo build script

The filename collides with Cargo's build-script convention, but the
crate compiles it as an ordinary module: Cargo.toml declares no
`build` key and no build-dependencies. Do not rename it and do not add
a build script.

## The Python binding pattern

The public package is plain Python wrapping compiled classes
(python/gog/__init__.py):

- `gog.Plot` holds a `gog._native.Plot` and delegates every method;
  `ggplot()`, `aes()` and `after_stat()` are thin functions over the
  native constructors;
- `python/gog/_native.pyi` stubs the compiled classes, and a
  `py.typed` marker ships the types;
- `src/python/mod.rs` maps `GogError` to exceptions: Render becomes
  `RuntimeError`, the rest become `ValueError`.

Three tests keep the surface honest (tests/test_python_api.py):
`test_stub_covers_every_plot_method` fails when a native binding lacks
a stub, `test_every_binding_documented` fails when a binding lacks a
docstring, and `test_public_api_is_documented_python` pins the wrapper
layer. Adding a method means touching all four places: the binding,
the wrapper, the stub, and a test.

## Adding a geom end to end

A new geom touches, in this order:

1. `src/geom.rs`: add the `GeomKind` variant;
2. `src/stat.rs`: a stat if the geom needs computed columns, plus
   `StatParams` fields for its parameters;
3. `src/build.rs`: defaults (stat resolution, required aesthetics,
   mapping fixes) and validation, with inline unit tests;
4. `src/render.rs`: the draw path, including the legend key glyph;
5. `src/python/mod.rs`: the `Plot` binding;
6. `python/gog/__init__.py` and `python/gog/_native.pyi`: wrapper and
   stub with docstrings;
7. `tests/test_python_api.py`: coverage and behavior tests;
8. `CHANGELOG.md`: an entry under Unreleased.

Run the full verification pass afterwards (AGENTS.md lists it).

## Tests

- Rust unit tests are inline in each module (`#[cfg(test)]`; scale.rs
  carries 22, stat.rs 20, build.rs 18, render.rs 12, data.rs 10, the
  rest fewer), counted by `cargo test` at 103 on 2026-12-10;
- `tests/perf_1m_rows.rs` is the release performance gate: a 1M-row
  Arrow table through convert, build and PNG with a 1 s budget (measured
  0.49 s at commit 99c8eb5 on the development machine);
- `tests/test_python_api.py` is the Python API suite (68 tests,
  stdlib unittest, pytest-compatible) and needs `maturin develop` first;
- `examples/gallery.rs` and `python/gog/gallery.py` render the paper's
  running examples; they double as compile and render smoke tests.

## CHANGELOG practice

User-visible changes get an entry under `## Unreleased` in
CHANGELOG.md, grouped under the headings already in use (grammar core,
rendering, Python bindings, ...). The file describes what the system
does now, entry by entry; git history stays in git.
