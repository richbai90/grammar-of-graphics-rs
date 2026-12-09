# Plan: Rust layered-grammar-of-graphics library with Python bindings

## Goal

Implement a ggplot2-style plotting engine in Rust following Wickham's *"A Layered Grammar of Graphics"* (JCGS 2010, in `resources/`), exposed to Python as a compiled extension module. The engine builds plots as declarative specs, compiles them into scaled data ("build"), and renders with `plotters` to static SVG/PNG.

Current state: empty skeleton (`src/layers/*.rs`, `src/python/mod.rs`), `Cargo.toml` with `ndarray`, `plotters`, `polars`, `pyo3`, edition 2024, no git history.

## Decisions (resolved with user)

1. **Binding layout** — single crate `gog-rs`, pure-Rust core; PyO3 bindings compiled only behind a `python` cargo feature; wheels built with maturin. `cargo build/test/clippy` work without a Python interpreter.
2. **Data interop** — Arrow-first. Core defines its own columnar `Data` type; conversions from Arrow arrays. Python accepts anything exposing the Arrow C stream interface (`__arrow_c_stream__`: polars, pandas ≥ 2.2, pyarrow), falling back to dict-of-lists. No hard Python-side dependencies.
3. **Python API** — fluent chaining (not `+`): `ggplot(df, aes(x=..., y=...)).geom_point(...).scale_x_log10().facet_wrap(...)`.
4. **Render target** — SVG and PNG bytes via plotters; `.save(path)`, `.png()/.svg()`, `.show()` and Jupyter display hooks. Static images only in v1.
5. **Scope** — full paper coverage: all geoms named in the paper, all Table 7 stats, scales/guides, Cartesian + polar + semi-log coords, faceting.
6. **Module layout** — flatten `src/layers/` into top-level grammar modules (paper: scales/coords/facets are plot-level, only data+mappings+stat+geom+position form a layer). Keep existing file names where possible.

## Architecture

Top-level modules under `src/`:

- `data.rs` — `Data` (column store), `Column` enum (`Float`, `Int`, `Str`, `Bool`, `Ordered`), missing-value (null mask) handling, `DType`/semantic classification (continuous/discrete/ordered), Arrow array conversion. Moves/replaces `layers/data.rs`.
- `mapping.rs` — `Aesthetic` enum (`X, Y, Color, Fill, Shape, Size, Alpha, Linetype, Weight, Label, Group`), `Mapping` (var name → aesthetic(s)), `after_stat("count")` references to stat-computed variables. From `layers/mapping.rs`.
- `layer.rs` — `Layer { data: Option<Data>, mapping: Option<Mapping>, geom: Geom, stat: Stat, position: Position }`. Per the paper, one geom + one stat + one position per layer; plot-level defaults fill omissions.
- `geom.rs` — `GeomKind`: point, text (0d); path, line (1d); polygon, interval (2d) + aliases histogram (= bar/interval) and boxplot/density/errorbar/ribbon renderings of interval. Each geom declares required/optional aesthetics and a default stat. Location-based parameterization internally (paper §3.1.3).
- `stat.rs` — `StatKind` per Table 7: `bin, boxplot, contour, density, identity, jitter, qq, quantile, smooth, summary, unique`, each with `compute(&Data) -> Data` producing documented computed variables (bin→`count,density`; boxplot→`ymin,lower,middle,upper,ymax`; smooth→`y,se`; qq→`x,y`; contour→`level`; etc.). Stats must be location-scale invariant.
- `position.rs` — `identity, stack, dodge, jitter` adjustments applied to scaled positions.
- `scale.rs` — per-aesthetic scales: transform (identity, log10/log, sqrt, reverse), train (accumulate ranges across ALL layers and facets — paper Tables 5–6: global training), map (data → aesthetic units), inverse for guides; default-scale selection by aesthetic + variable type (paper §4); palettes (HCL path for continuous color, evenly spaced hues discrete); break/label generation for axes and legends. Two-pass: scale transform happens **before** stats, mapping **after** (paper §3.2).
- `coord.rs` — `cartesian` (aspect, expand), `polar(theta = "x"|"y", start, direction)` for pie/Coxcomb (paper §6.2), `semi-log`. Coord transform is the **last** step before drawing and reshapes geoms (bar → pie slice).
- `facet.rs` — `FacetWrap(vars, ncol)`, `FacetGrid(rows, cols)`; splits data into panel subsets; stats computed per subset; scales trained globally in v1.
- `build.rs` — the compiler: spec → `BuiltPlot { panels, per-layer scaled data, trained scales, guides }`, implementing the paper's pipeline (below).
- `render.rs` — plotters drawing: panel backgrounds/grids per coord, axes and legends from trained scales (legend keys respond to geom types, paper Fig. 7), geom drawing per coord system, plot annotations (title/labels).
- `python/mod.rs` (feature `python`) — PyO3 classes `Plot`, `Aes`, data conversion, `.save/.png/.svg/.show`, `__repr_svg__`/`__repr_png__` for Jupyter.

**Build pipeline order (paper §2.2, §3):**
per layer: materialize mapped columns → scale transform → facet split → stat compute (per subset) → scale training (global, across layers+panels) → scale map to aesthetic units → position adjustment → coord transform (at render) → draw.

## Performance gate (user requirement)

A **1M-row render benchmark** is a first-class, must-pass test — the user explicitly wants this verified early:

- **Dataset**: randomly generated Arrow table with 1,000,000 rows, fixed seed (`rand::rngs::StdRng::seed_from_u64`, dev-dependency `rand`): `x` f64 ~ Uniform(0, 100), `y` f64 ~ correlated noise, `cat` string from 8 labels (representative scatterplot input).
- **Timed span**: end-to-end — Arrow table → `Data` conversion → build (scales, identity stat) → render to PNG bytes (800×600). This is the wait a Python user experiences on `.png()`/`.save()`. SVG is timed and printed informationally, but the gate applies to PNG.
- **Pass criterion**: elapsed wall time ≤ **1.0s**; print per-stage timings (convert / build / render) so regressions localize quickly.
- **Form**: Rust integration test `tests/perf_1m_rows.rs` run by `cargo test` (default-on, not `#[ignore]`); optional env override `GOG_PERF_BUDGET_MS` for slower CI hardware. Re-run manually after M2 and every milestone touching `build.rs`/`render.rs`/`data.rs`.

**Design-for-perf implications** (needed to make the gate achievable):
- Columnar `Vec<f64>` fast paths; no per-row boxing/allocations in build; single-pass scale mapping over slices.
- Preallocated draw buffers; point geom draws via primitive pixel/circle ops, no per-point context setup.
- Conversion consumes Arrow buffers directly (zero-copy where dtype matches), no intermediate Python objects.
- If plotters per-element drawing is too slow at 1M points, fall back to batched pixel-backend rendering or direct `tiny-skia`-style rasterization; keep the render API stable so the backend can be swapped.

## Dependency changes

- `pyo3`: make optional, gated behind `python` feature (`extension-module` when building wheels). Add `crate-type = ["cdylib", "rlib"]`.
- Add `arrow-array`/`arrow-cast` (or `arrow`) for `data.rs` conversions; add `rand` as a dev-dependency for the seeded 1M-row perf-test dataset.
- Add `palette` (or minimal color math) for RGB/HCL palettes.
- Keep `ndarray` (stat math: KDE, marching squares, regression), `plotters` (enable `svg`, `bitmap` backends + font features; verify with `cargo tree`), `polars` optional or dropped (Arrow-first makes it unnecessary in core — decide during M0).
- Add `pyproject.toml` (maturin backend) at repo root for wheel builds.

## Python surface (fluent chaining)

```python
from gog import ggplot, aes

(ggplot(diamonds, aes(x="carat", y="price", color="clarity"))
    .geom_point()
    .stat_smooth(method="lm")
    .scale_x_log10()
    .facet_wrap("clarity")
    .save("out.png", width=800, height=600))

(ggplot(df, aes(x="price")).geom_histogram(bin_width=50)).show()   # paper §6.1
ggplot(df, aes(x="", fill="clarity")).geom_bar().coord_polar("y")  # pie, §6.2
```

- `aes()` positional/keyword mapping constructor; `after_stat("count")` for stat variables.
- Every chain method returns the plot spec (cheap internal clones), so specs stay composable and inspectable.
- Release the GIL for the entire build+render path (`pyo3::py_allow_threads`).
- Map Rust errors to typed Python exceptions.

## Task list (ordered)

**M0 — Scaffolding**
1. Flatten `src/layers/*` to top-level modules (keep file names: `data.rs`, `mapping.rs`, `geom.rs`, `stat.rs`, `position.rs`, `scale.rs`, `coord.rs`, `facet.rs`; add `layer.rs`, `build.rs`, `render.rs`), update `lib.rs`, delete `layers/mod.rs`.
2. Cargo: optional `pyo3`, `python` feature, `crate-type`, add arrow + palette deps; `cargo build`/`clippy`/`fmt` clean.
3. `pyproject.toml` for maturin; `python` feature builds with `maturin develop`.

**M1 — Data, mapping, scales, build skeleton**
4. `Data`/`Column` + missing values + Arrow conversion; dict-of-lists tests.
5. `Aesthetic` + `Mapping` merge rules (plot defaults, layer overrides).
6. Scales: transform, train (global), map, inverse; default-scale picker; breaks/labels.
7. `build.rs` with identity stat, single panel, cartesian coord → `BuiltPlot`.

**M2 — First render**
8. `render.rs`: plotters SVG + PNG backends, panel/axis drawing, geom point/text/path/line/polygon.
9. `python/mod.rs`: `ggplot`, `aes`, chain methods, data conversion, `.save/.png/.svg`, Jupyter reprs.
10. **Perf gate (user requirement)**: `tests/perf_1m_rows.rs` — seeded 1M-row random Arrow table → end-to-end PNG render ≤ 1s, per-stage timings printed; optimize until passing (see "Performance gate" above). Keep it passing at every later milestone.

**M3 — Core stats, positions, bar/histogram**
11. Stats: `identity, bin, count, unique, jitter, summary, smooth` (lm + loess-style); `after_stat` variable resolution in mapping.
12. Positions: `stack, dodge`; geoms: interval/bar, histogram alias with default bin-width warning (paper §6.1); weight aesthetic for bin counting.
13. Legends: per-scale keys reflecting geoms.

**M4 — Faceting + non-Cartesian coords**
14. `FacetWrap`/`FacetGrid`, panel layout + strip labels, global scale training (paper Tables 4–6).
15. `coord_polar` (pie, bullseye, Coxcomb — paper §6.2), `coord_semi_log`/log coord (paper §6.3: scale-vs-coord transform semantics).

**M5 — Remaining paper stats**
16. `density` (KDE), `boxplot` + boxplot geom, `qq`, `quantile`, `contour` (2D density + marching squares) with `level` mapping (paper §3.1.2); ribbon/errorbar interval renderings (paper Fig. 6).

**M6 — Polish**
17. Examples reproducing paper figures (scatter+smooth Fig. 10, histogram Fig. 13/14, faceted Fig. 3, Minard Fig. 12 with two layers + text + manual scales) as a smoke gallery + docs.
18. Package naming/versioning, README, changelog.

## Validation

- `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test` (allowed locally).
- **1M-row perf gate** (see "Performance gate"): seeded random Arrow table, end-to-end PNG render ≤ 1s, per-stage timings printed; runs by default with every `cargo test`; budget overridable via `GOG_PERF_BUDGET_MS` on slower hardware.
- Python-side timing smoke test: same 1M-row table through `ggplot(...).geom_point().png()` to confirm binding overhead stays negligible relative to the Rust gate.
- Unit tests per stat against hand-computed values (bin counts, density ∫=1, boxplot fences, smooth fit on linear data, QQ against known quantiles).
- Build-pipeline integration test reproducing the paper's Tables 1→2→3 (x∈[0,200], y∈[0,300]) and faceted Table 6 exactly.
- Golden SVG/PNG snapshots for the gallery (regenerate on demand, compare on CI/local).
- Python-side tests: dict input, polars (if installed), pandas (if installed); Jupyter repr smoke test.
- Manual review: `maturin develop` + run gallery script; verify SVG opens and PNG is well-formed.

## Risks

- **1M-point render speed** — plotters' per-element draw calls may miss the ≤1s gate; mitigation ladder: batch drawing, pixel-backend fast path, backend swap behind a stable `render.rs` API. Gate is wired in at M2 so this surfaces immediately, not at the end.
- **plotters limits** (polar grids, fonts, per-backend AA differences) — may need custom panel/axis drawing on top of the drawing context; budget for it in M2/M4.
- **Stat math volume** (loess, quantile regression, marching squares) — implement pragmatic defaults first (lm; linear interpolation quantiles), keep parameters extensible.
- **pyo3 0.30 + edition 2024** — pin only what compiles; verify early in M0.
- **pandas Arrow stream availability** — keep the dict fallback; document version support.
- **Golden-image tests** can be flaky across platforms — compare scaled-data snapshots where possible; images only for a small fixed set.
- **Timing-test flakiness** on shared CI hardware — budget override env var; report timings rather than silently failing.

## Open questions (none blocking)

- Keep `polars` as a dependency? Arrow-first makes it unused in core; likely drop or move to dev-dependency for tests. Decide in M0.
- Import name for the wheel (`gog` vs something else) — default to `gog` matching the crate name.