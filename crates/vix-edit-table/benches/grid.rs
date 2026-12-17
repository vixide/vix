//! Criterion benchmarks for the Table Editor over the shared grid view
//! (`vix-data-grid`, T1029): open a 1,000,000-row, 20-column CSV and draw its
//! first frame, then draw a frame after one row down, after one page down, and
//! with nothing changed. With virtual scrolling a frame reads only the rows on
//! screen, so the scroll, page and idle frames do not grow with the row count.
//! Inputs are generated in code. Run with
//! `cargo bench -p vix-edit-table --bench grid`.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "benches, examples and tests fail loudly on a broken fixture"
)]

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use std::fmt::Write as _;
use std::hint::black_box;
use vix_data_grid::{Buffer, Look, Rect};
use vix_edit_table::Grid;
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

/// Rows of the large table.
const ROWS: usize = 1_000_000;
/// Columns of the large table.
const COLS: usize = 20;
/// The terminal the frames are drawn into.
const AREA: Rect = Rect {
    x: 0,
    y: 0,
    width: 200,
    height: 50,
};

/// A CSV of `rows` data rows and `cols` columns of mixed-width cells.
fn csv(rows: usize, cols: usize) -> String {
    let mut out = String::with_capacity(rows * cols * 10);
    let header: Vec<String> = (0..cols).map(|c| format!("column{c}")).collect();
    out.push_str(&header.join(","));
    out.push('\n');
    for r in 0..rows {
        for c in 0..cols {
            if c > 0 {
                out.push(',');
            }
            match c % 4 {
                0 => out.push_str(&r.to_string()),
                1 => write!(out, "name {}", r % 997).unwrap(),
                2 => write!(out, "{}.{:02}", r % 10_000, r % 100).unwrap(),
                _ => out.push_str(&"x".repeat(1 + (r * 7 + c) % 30)),
            }
        }
        out.push('\n');
    }
    out
}

/// Draw one frame of `grid`.
fn frame(grid: &mut Grid, buf: &mut Buffer) {
    grid.draw(&Look::default(), AREA, buf);
}

/// Press `code`, back to the top when the cursor reached the last row.
fn press(grid: &mut Grid, code: KeyCode, page: usize) {
    if grid.row() + 1 >= grid.row_count() {
        grid.handle_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE), page);
    }
    grid.handle_key(KeyEvent::new(code, KeyModifiers::NONE), page);
}

fn bench_grid(c: &mut Criterion) {
    let text = csv(ROWS, COLS);
    let page = usize::from(AREA.height) - 1;
    let mut group = c.benchmark_group("table_editor");
    group.sample_size(10);
    group.bench_with_input(BenchmarkId::new("open", ROWS), &text, |b, text| {
        let mut buf = Buffer::empty(AREA);
        b.iter(|| {
            let mut grid = Grid::from_text(black_box(text), false);
            frame(&mut grid, &mut buf);
            grid
        });
    });
    group.finish();

    let mut group = c.benchmark_group("table_editor/frame");
    let mut grid = Grid::from_text(&text, false);
    let mut buf = Buffer::empty(AREA);
    frame(&mut grid, &mut buf);
    group.bench_function(BenchmarkId::new("idle", ROWS), |b| {
        b.iter(|| frame(&mut grid, &mut buf));
    });
    group.bench_function(BenchmarkId::new("scroll", ROWS), |b| {
        b.iter(|| {
            press(&mut grid, KeyCode::Down, page);
            frame(&mut grid, &mut buf);
        });
    });
    group.bench_function(BenchmarkId::new("page", ROWS), |b| {
        b.iter(|| {
            press(&mut grid, KeyCode::PageDown, page);
            frame(&mut grid, &mut buf);
        });
    });
    group.finish();
}

criterion_group!(benches, bench_grid);
criterion_main!(benches);
