use super::*;

fn of(cells: &[&str]) -> Summary {
    let mut tally = Tally::default();
    for cell in cells {
        tally.add(cell);
    }
    tally.finish()
}

fn values(s: &Summary) -> [&str; 4] {
    [&s.sum, &s.average, &s.minimum, &s.maximum].map(|v| v.as_deref().unwrap_or("-"))
}

#[test]
fn numbers_text_and_empty_cells_are_told_apart() {
    let s = of(&[" 4 ", "x", "", "  ", "-1", "inf", "NaN", "1,5"]);
    assert_eq!((s.count, s.empty, s.numbers), (6, 2, 2));
    assert_eq!(values(&s), ["3", "1.5", "-1", "4"]);
    let s = of(&["a", ""]);
    assert_eq!((s.count, s.empty, s.numbers), (1, 1, 0));
    assert_eq!(values(&s), ["-"; 4]);
    assert_eq!(of(&[]), Summary::default());
}

#[test]
fn decimals_and_large_integers_are_exact() {
    assert_eq!(values(&of(&["0.1", "0.2"])), ["0.3", "0.15", "0.1", "0.2"]);
    // Past f64's 2^53, where the two would be equal.
    let s = of(&["9007199254740993", "9007199254740992"]);
    assert_eq!(
        values(&s),
        [
            "18014398509481985",
            "9007199254740992.5",
            "9007199254740992",
            "9007199254740993"
        ]
    );
    assert_eq!(values(&of(&["-0.50", "+.25", "5."]))[0], "4.75");
    assert_eq!(values(&of(&["-1.5", "1.5"]))[0], "0");
    assert_eq!(values(&of(&["-0.05"]))[0], "-0.05");
}

#[test]
fn an_average_that_does_not_end_is_rounded_and_marked() {
    assert_eq!(values(&of(&["1", "1", "2"]))[1], "\u{2248}1.333333");
    assert_eq!(values(&of(&["-1", "-1", "-3"]))[1], "\u{2248}-1.666667");
}

#[test]
fn what_does_not_fit_exactly_is_approximate_or_said_to_be_too_large() {
    let s = of(&["1e3", "1"]);
    assert_eq!(values(&s), ["\u{2248}1001", "\u{2248}500.5", "1", "1e3"]);
    // More than i128 holds.
    let max = i128::MAX.to_string();
    let s = of(&[&max, &max]);
    assert_eq!(values(&s)[0], "\u{2248}3.402824e38");
    assert_eq!(values(&s)[1], "\u{2248}1.701412e38");
    assert_eq!(
        values(&s)[2],
        "\u{2248}1.701412e38",
        "a long cell is rounded"
    );
    // Past f64: the sum has no value, the mean still does.
    let s = of(&["1e308", "1e308"]);
    assert_eq!(s.sum, None);
    assert_eq!(s.average.as_deref(), Some("\u{2248}1e308"));
    assert!(
        s.text()
            .contains(&t!("status.grid_summary_sum_too_large").to_string())
    );
    // Too large for f64 at all: text, as the sort has it.
    assert_eq!(of(&["1e999"]).numbers, 0);
}

#[test]
fn the_text_says_only_the_counts_that_tell_something() {
    let all = of(&["1", "2"]).text();
    assert_eq!(all, "sum 3  avg 1.5  min 1  max 2  count 2");
    let mixed = of(&["1", "x", ""]).text();
    assert_eq!(
        mixed,
        "sum 1  avg 1  min 1  max 1  count 2  numbers 1  empty 1"
    );
    assert_eq!(of(&["x"]).text(), "count 1");
}

#[test]
fn a_summary_is_read_again_only_when_the_cells_or_the_selection_change() {
    use std::cell::Cell;
    let reads = Cell::new(0);
    let mut cache = Cache::default();
    let mut selection = Selection::new();
    let mut ask = |selection: &Selection, revision, col| {
        cache
            .summary(selection, revision, col, |_, tally| {
                reads.set(reads.get() + 1);
                tally.add("1");
            })
            .map(|s| s.count)
    };
    assert_eq!(ask(&selection, 0, 0), None, "nothing selected");
    selection.insert(1);
    for _ in 0..3 {
        assert_eq!(ask(&selection, 0, 0), Some(1));
        ask(&selection, 0, 1);
    }
    assert_eq!(reads.get(), 2, "once per column");
    // Selecting what is selected changes nothing.
    selection.insert(1);
    selection.replace([1]);
    selection.retain(|_| true);
    ask(&selection, 0, 0);
    assert_eq!(reads.get(), 2);
    ask(&selection, 1, 0);
    assert_eq!(reads.get(), 3, "the cells changed");
    // Another selection of the same size is not the same selection.
    selection.replace([2]);
    ask(&selection, 1, 0);
    assert_eq!(reads.get(), 4);
    selection.toggle(3);
    ask(&selection, 1, 0);
    selection.toggle_all(&[4]);
    ask(&selection, 1, 0);
    selection.retain(|id| id != 4);
    ask(&selection, 1, 0);
    assert_eq!(reads.get(), 7);
    selection.clear();
    assert_eq!(ask(&selection, 1, 0), None);
    // Selected again after clearing: read again.
    selection.insert(2);
    ask(&selection, 1, 0);
    assert_eq!(reads.get(), 8);
}
