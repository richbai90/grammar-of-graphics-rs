//! Performance gate (user requirement): a 1M-row dataset must convert,
//! build and render to PNG end-to-end within 1 second in release builds.
//!
//! Run: `cargo test --release --test perf_1m_rows`
//! (plain `cargo test` also runs it; debug builds get a scaled budget
//! because the unoptimized renderer is many times slower).
//!
//! The budget is overridable on slow CI hardware via `GOG_PERF_BUDGET_MS`.
use std::sync::Arc;
use std::time::Instant;

use gog_rs::build::{PlotSpec, build};
use gog_rs::data::Data;
use gog_rs::layer::Layer;
use gog_rs::mapping::{Aesthetic, Mapping};
use gog_rs::render::{render_png, render_svg};
use gog_rs::scale::Scale;

use arrow_array::{Float64Array, StringArray};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

const N_ROWS: usize = 1_000_000;
const N_CATEGORIES: usize = 8;

/// Generate the deterministic 1M-row dataset as Arrow arrays.
fn generate_arrow_table(n: usize) -> (Float64Array, Float64Array, StringArray) {
    let mut rng = StdRng::seed_from_u64(42);
    let mut xs = Vec::with_capacity(n);
    let mut ys = Vec::with_capacity(n);
    let mut cats = Vec::with_capacity(n);
    for i in 0..n {
        let x: f64 = rng.random_range(0.0..100.0);
        // Correlated noise: y ≈ 1.5x + gaussian-ish noise.
        let noise: f64 = (rng.random::<f64>() + rng.random::<f64>() - 1.0) * 10.0;
        ys.push(1.5 * x + noise);
        cats.push(format!("cat{}", i % N_CATEGORIES));
        xs.push(x);
    }
    (
        Float64Array::from(xs),
        Float64Array::from(ys),
        StringArray::from(cats),
    )
}

fn scatter_spec(data: Data) -> PlotSpec {
    let mut mapping = Mapping::new();
    mapping.set(Aesthetic::X, "x");
    mapping.set(Aesthetic::Y, "y");
    mapping.set(Aesthetic::Color, "cat");
    PlotSpec {
        data: Arc::new(data),
        mapping,
        layers: vec![Layer::new(gog_rs::geom::Geom::new(
            gog_rs::geom::GeomKind::Point,
        ))],
        scales: vec![Scale::log10(Aesthetic::X)],
        ..PlotSpec::default()
    }
}

#[test]
fn perf_1m_rows_end_to_end_png() {
    // Dataset generation is not timed: it models the user's data already
    // living in Arrow.
    let t0 = Instant::now();
    let (x, y, cat) = generate_arrow_table(N_ROWS);
    let gen_time = t0.elapsed();

    let fields = vec![
        arrow_schema::Field::new("x", arrow_schema::DataType::Float64, false),
        arrow_schema::Field::new("y", arrow_schema::DataType::Float64, false),
        arrow_schema::Field::new("cat", arrow_schema::DataType::Utf8, false),
    ];
    let batch = arrow_array::RecordBatch::try_new(
        Arc::new(arrow_schema::Schema::new(fields)),
        vec![Arc::new(x), Arc::new(y), Arc::new(cat)],
    )
    .expect("valid batch");

    // Stage 1: Arrow table → Data conversion.
    let t1 = Instant::now();
    let data = Data::from_record_batch(&batch).expect("convert");
    let convert = t1.elapsed();

    // Stage 2: build (scales, identity stat).
    let spec = scatter_spec(data);
    let t2 = Instant::now();
    let built = build(&spec).expect("build");
    let build_t = t2.elapsed();

    // Stage 3: render PNG (the gated wait the Python user experiences).
    let t3 = Instant::now();
    let png = render_png(&built, 96).expect("render png");
    let render_t = t3.elapsed();

    // Informational: SVG timing (the gate applies to PNG only).
    let t4 = Instant::now();
    let _svg = render_svg(&built, false).expect("render svg");
    let svg_t = t4.elapsed();

    let total = convert + build_t + render_t;
    let budget_ms: u128 = std::env::var("GOG_PERF_BUDGET_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(if cfg!(debug_assertions) {
            // Debug builds run the unoptimized renderer; scale the budget so
            // plain `cargo test` stays informative without a hard failure.
            20_000
        } else {
            1_000
        });

    println!("perf_1m_rows ({} rows, {}x{} png):", N_ROWS, 800, 600);
    println!(
        "  dataset gen (untimed): {gen_time:?} | svg (informational): {svg_t:?} | png bytes: {}",
        png.len()
    );
    println!("  convert: {convert:?}");
    println!("  build:   {build_t:?}");
    println!("  render:  {render_t:?}");
    println!(
        "  TOTAL:   {total:?} (budget {budget_ms} ms, {} profile)",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );

    assert_eq!(built.layers.len(), 1);
    assert!(
        total.as_millis() <= budget_ms,
        "1M-row end-to-end render took {total:?}, budget {budget_ms} ms"
    );
}
