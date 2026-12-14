# AGENTS.md — `grammar-of-graphics-rs`

This file provides guidance for AI coding agents working on `richbai90/grammar-of-graphics-rs`, a Rust implementation of Hadley Wickham's *A Layered Grammar of Graphics* with Python bindings.

---

## 1. Repository Overview & Architecture

The project is a hybrid Rust + Python library (`gog`) that builds and renders declarative statistical graphics (primarily outputting SVG, with support for heatmaps, images, and Jupyter display).

### Core Rust Modules (`src/`)
- `src/lib.rs`: Public crate exports.
- `src/data.rs`: Tabular data structures, column types, and ingestion.
- `src/mapping.rs`: Aesthetic mappings (`aes`: x, y, color, fill, size, shape, alpha, etc.).
- `src/layer.rs`: Plot layer definitions combining data, mappings, geoms, stats, and positions.
- `src/stat.rs`: Statistical transformations (binning, smoothing, density, contours, boxplots, QQ, etc.).
- `src/geom.rs`: Geometric objects (points, lines, bars, areas, tiles/heatmaps, pie/polar geoms, etc.).
- `src/position.rs`: Position adjustments (identity, stack, dodge, jitter, fill).
- `src/scale.rs`: Continuous, discrete, color, and transformed scales + guides/legends.
- `src/coord.rs`: Coordinate systems (Cartesian, flipped, fixed, polar).
- `src/facet.rs`: Faceting layouts (`facet_wrap`, `facet_grid`).
- `src/build.rs`: **Core pipeline engine** — orchestrates data prep, faceting, stat transformations, scale training/mapping, and geometry preparation.
- `src/render.rs`: **SVG/Graphics backend** — renders the built plot specification into SVG/visual output.
- `src/figure.rs`: High-level figure composition, themes, titles, and layout sizing.
- `src/error.rs`: Crate-level error types.
- `src/python/mod.rs`: PyO3 bindings exposing the Rust core to Python as `gog._native`.

### Python Package (`python/gog/`)
- `python/gog/__init__.py`: Idiomatic Python user-facing API wrapping `gog._native` (ggplot-style builder pattern, Jupyter `_repr_svg_`, etc.).
- `python/gog/_native.pyi`: **Type stubs** for the compiled Rust extension module.
- `python/gog/py.typed`: PEP 561 marker indicating inline type support.
- `python/gog/gallery.py` & `python/gallery/*.svg`: Reference gallery scripts and SVG outputs.

### Tests, Examples & Resources
- `tests/perf_1m_rows.rs`: Rust performance benchmark/test verifying 1M-row rendering speed and memory behavior.
- `tests/test_python_api.py`: End-to-end Python API test suite.
- `examples/gallery.rs`: Rust gallery generator showcasing supported plot types.
- `resources/`: Reference text and figures from *A Layered Grammar of Graphics* (Wickham, 2010). Use `resources/A Layered Grammar of Graphics.txt` when verifying theoretical behavior of layers, stats, scales, or coordinate systems.
- `.kilo/plans/`: Design documents and implementation plans (helpful context for recent architectural decisions).

---

## 2. Build, Test, and Development Commands

This repository uses **Cargo** for Rust and **uv** / **maturin** (see `pyproject.toml` and `uv.lock`) for Python packaging and extension builds.

### Rust Workflow
- **Check / Build:** `cargo check` / `cargo build`
- **Run Rust tests & 1M-row perf test:** `cargo test` (or `cargo test --release --test perf_1m_rows` for accurate performance metrics)
- **Run Rust gallery example:** `cargo run --example gallery`
- **Lint & Format:** `cargo clippy --all-targets` and `cargo fmt --check`

### Python & Mixed Rust/Python Workflow
- **Sync environment & build native extension:**
  ```bash
  uv sync
  uv run maturin develop
  ```
  *(Note: Any change to `src/` requires re-running `uv run maturin develop` before testing in Python.)*
- **Run Python test suite:**
  ```bash
  uv run pytest tests/test_python_api.py
  ```
- **Regenerate Python gallery SVGs:**
  ```bash
  uv run python -m gog.gallery
  ```

---

## 3. Critical Synchronization Rules

When modifying features, keep these boundaries synchronized:

1. **Rust Core $\leftrightarrow$ PyO3 Bindings (`src/python/mod.rs`):**
   - If you add a new `Geom`, `Stat`, `Scale`, `Coord`, `Facet`, or `Position` variant in Rust, expose its constructor/options in `src/python/mod.rs`.
2. **PyO3 Bindings $\leftrightarrow$ Type Stubs (`python/gog/_native.pyi`):**
   - `python/gog/_native.pyi` manually mirrors the Rust PyO3 API. **Always update `_native.pyi`** whenever you add, remove, or change signatures in `src/python/mod.rs`.
3. **Native Extension $\leftrightarrow$ Python Wrapper (`python/gog/__init__.py`):**
   - Expose new functionality cleanly in `python/gog/__init__.py` with full Python type annotations and docstrings consistent with existing classes/functions.
4. **Gallery & Visual Verification:**
   - When modifying rendering logic (`src/render.rs`) or layout calculations (`src/build.rs`), check whether `python/gallery/*.svg` outputs are affected and add test coverage in `tests/test_python_api.py`.

---

## 4. Coding Conventions & Performance Guidelines

- **Performance Sensitivity:** The library is explicitly tested against 1,000,000-row datasets (`tests/perf_1m_rows.rs`). Avoid unnecessary cloning of large data columns in `src/data.rs`, `src/stat.rs`, `src/build.rs`, and `src/render.rs`. Prefer slice references, iterators, and pre-allocated buffers.
- **Layered Grammar Fidelity:** Follow the strict pipeline order in `src/build.rs`:
  1. Layer data & aesthetic evaluation (`mapping.rs`)
  2. Facet panel assignment (`facet.rs`)
  3. Scale transformation (pre-stat)
  4. Statistical transformation (`stat.rs`)
  5. Position adjustment (`position.rs`)
  6. Scale training & aesthetic mapping (`scale.rs`)
  7. Coordinate transformation (`coord.rs`) & rendering (`render.rs`)
- **Error Handling:** Return `Result<_, GogError>` (`src/error.rs`) in Rust rather than panicking (`unwrap()`/`expect()`), and convert errors cleanly to Python exceptions (`PyValueError`, `PyRuntimeError`, etc.) in `src/python/mod.rs`.
- **Keep `CHANGELOG.md` Updated:** For user-facing features or bug fixes, add an entry under the unreleased section of `CHANGELOG.md` if appropriate.