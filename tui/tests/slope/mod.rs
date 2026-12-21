//! T999: slope probes. A probe times one operation at a size N and at 8N
//! (a buffer's lines, an undo history's edits) and fails when the ratio is
//! over the bound for the cost the operation should have: typing into a
//! buffer must not get slower as the buffer grows, an edit must not get
//! slower as the session's history grows. A cost that grows with size or
//! history is a defect even when each step is fast today (Romacs's rule).
//!
//! Time is the only measure these operations expose, so each figure is the
//! fastest of [`ROUNDS`] runs, N and 8N interleaved so a slow spell hits
//! both, and a machine whose 1-minute load is over [`LOAD_LIMIT`] (T886's
//! limit) gives no result rather than a verdict. Each probe is one file
//! here; `spec/test` ("Slope probes") says how to add one.

use std::time::{Duration, Instant};

mod messages;
mod notes;
mod org;
mod tabs;
mod typing;
mod undo;

/// How the cost of an operation may grow with its size.
#[derive(Clone, Copy, Debug)]
pub enum Class {
    /// The same at any size (typing into a rope, one more undo entry).
    Constant,
    /// Up to proportional to the size.
    Linear,
}

impl Class {
    /// The largest 8N/N ratio this class accepts: room for noise and cache
    /// effects above the ideal (1 or 8), and well under the next class up
    /// (8 for linear, 64 for quadratic).
    pub const fn bound(self) -> f64 {
        match self {
            Self::Constant => 3.0,
            Self::Linear => 24.0,
        }
    }
}

/// Runs of each size; the fastest counts.
const ROUNDS: usize = 7;

/// T886's load limit: above it a time is no result.
const LOAD_LIMIT: f64 = 10.0;

/// The fastest of `ROUNDS` timings of the operation `setup(n)` returns,
/// for `n` and `8 * n` interleaved. Setting up is not timed.
fn fastest<F: FnMut()>(setup: impl Fn(usize) -> F, n: usize) -> (Duration, Duration) {
    let mut small = Duration::MAX;
    let mut large = Duration::MAX;
    for _ in 0..ROUNDS {
        for (size, best) in [(n, &mut small), (8 * n, &mut large)] {
            let mut op = setup(size);
            let start = Instant::now();
            op();
            *best = (*best).min(start.elapsed());
        }
    }
    (small, large)
}

/// The verdict for `name`: `Ok(Some(ratio))` within the bound,
/// `Ok(None)` for no result on a loaded machine, `Err` over the bound.
pub fn check<F: FnMut()>(
    name: &str,
    class: Class,
    n: usize,
    setup: impl Fn(usize) -> F,
) -> Result<Option<f64>, String> {
    let load = sysinfo::System::load_average().map_or(0.0, |l| l.one);
    if load > LOAD_LIMIT {
        eprintln!("slope probe {name}: no result, the 1-minute load is {load:.1}");
        return Ok(None);
    }
    let (small, large) = fastest(setup, n);
    let ratio = large.as_secs_f64() / small.as_secs_f64().max(1e-9);
    if ratio > class.bound() {
        return Err(format!(
            "slope probe {name}: {small:?} at N={n}, {large:?} at 8N, ratio {ratio:.1} over the {class:?} bound {}",
            class.bound()
        ));
    }
    Ok(Some(ratio))
}

/// A probe whose cost is quadratic in N fails the linear bound, so the
/// harness can tell the classes apart.
#[test]
fn a_planted_quadratic_probe_fails() {
    let quadratic = |n: usize| {
        move || {
            let mut sum = 0_u64;
            for i in 0..n {
                for j in 0..n {
                    sum = sum.wrapping_add(std::hint::black_box((i ^ j) as u64));
                }
            }
            std::hint::black_box(sum);
        }
    };
    match check("planted quadratic", Class::Linear, 400, quadratic) {
        Err(e) => assert!(e.contains("over the Linear bound"), "{e}"),
        Ok(None) => {} // a loaded machine: no result either way
        Ok(Some(ratio)) => {
            panic!("a quadratic probe passed the linear bound with ratio {ratio:.1}")
        }
    }
}
