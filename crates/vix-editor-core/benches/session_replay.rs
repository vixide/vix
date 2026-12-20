//! A replayed editing session (T1024): the fixed trace of
//! `support/session_trace.rs` (typing, deleting, multi-caret edits, paste,
//! undo, redo, fold, unfold and diagnostics) over a 10,000-line Unicode
//! file. Criterion times the whole replay (`editor_core/session_replay`);
//! before that, the bench replays it a few times untimed by Criterion and
//! prints the median, p99 and slowest single step, since one slow action is
//! what a user feels. `tests/session_replay.rs` checks the same trace
//! against a `String` model. Run with
//! `cargo bench -p vix-editor-core --bench session_replay`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

#[path = "support/session_trace.rs"]
mod session_trace;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use std::hint::black_box;
use std::time::{Duration, Instant};

/// Untimed-by-Criterion replays whose per-step times give the percentiles.
const SAMPLE_REPLAYS: usize = 5;

fn percentile(sorted: &[Duration], pct: usize) -> Duration {
    let last = sorted.len().saturating_sub(1);
    sorted[(last * pct).div_ceil(100).min(last)]
}

fn single_steps(text: &str, steps: &[session_trace::Step]) {
    let mut times = Vec::with_capacity(steps.len() * SAMPLE_REPLAYS);
    for _ in 0..SAMPLE_REPLAYS {
        let mut ed = session_trace::open(text);
        for step in steps {
            let start = Instant::now();
            session_trace::play(&mut ed, step);
            times.push(start.elapsed());
        }
        black_box(ed.get_content().len());
    }
    times.sort_unstable();
    println!(
        "editor_core/session_replay: {} steps x {SAMPLE_REPLAYS} replays; single step median {:?}, p99 {:?}, max {:?}",
        steps.len(),
        percentile(&times, 50),
        percentile(&times, 99),
        times.last().copied().unwrap_or_default(),
    );
}

fn session_replay(c: &mut Criterion) {
    let text = session_trace::source();
    let steps = session_trace::trace(&text);
    single_steps(&text, &steps);
    let mut group = c.benchmark_group("editor_core/session_replay");
    group.sample_size(10);
    group.bench_function(session_trace::LINES.to_string(), |b| {
        b.iter_batched(
            || session_trace::open(&text),
            |mut ed| {
                for step in &steps {
                    session_trace::play(&mut ed, step);
                }
                ed
            },
            BatchSize::LargeInput,
        );
    });
    group.finish();
}

criterion_group!(benches, session_replay);
criterion_main!(benches);
