//! The replayed editing session (T1024) checked step by step: after every
//! step of the trace the editor's text, carets (when known), folds and
//! diagnostics match a plain `String` model. `benches/session_replay.rs`
//! times the same trace.

#[path = "../benches/support/session_trace.rs"]
mod session_trace;

use session_trace::{Model, Step, differences, open, play, source, trace};

#[test]
fn the_replayed_session_matches_the_string_model_after_every_step() {
    let text = source();
    let steps = trace(&text);
    let mut ed = open(&text);
    let mut model = Model::new(&text);
    for (i, step) in steps.iter().enumerate() {
        play(&mut ed, step);
        model.apply(step);
        let diff = differences(&ed, &model);
        assert!(diff.is_empty(), "after step {i} ({step:?}): {diff:?}");
    }
    assert!(
        model.carets.is_some(),
        "the trace ends with the caret known"
    );
    assert_eq!(model.folds.len(), 2, "the last round leaves two folds");
}

#[test]
fn a_step_the_model_missed_is_reported() {
    let text = source();
    let steps = trace(&text);
    let mut ed = open(&text);
    let mut model = Model::new(&text);
    play(&mut ed, &steps[0]);
    assert!(
        !differences(&ed, &model).is_empty(),
        "a typed word the model lacks"
    );
    model.apply(&steps[0]);
    assert_eq!(differences(&ed, &model), Vec::<String>::new());
    model.folds.push((10, 12));
    assert!(
        differences(&ed, &model)
            .iter()
            .any(|d| d.contains("hidden")),
        "a fold the editor lacks"
    );
}

#[test]
fn the_trace_covers_every_kind_of_step() {
    let steps = trace(&source());
    let has = |f: fn(&Step) -> bool| steps.iter().any(f);
    assert!(has(|s| matches!(s, Step::Type { .. })));
    assert!(has(|s| matches!(s, Step::Backspace { .. })));
    assert!(has(
        |s| matches!(s, Step::MultiType { at, .. } if at.len() > 1)
    ));
    assert!(has(|s| matches!(s, Step::Paste { .. })));
    assert!(has(|s| matches!(s, Step::Undo)));
    assert!(has(|s| matches!(s, Step::Redo)));
    assert!(has(|s| matches!(s, Step::Fold { .. })));
    assert!(has(|s| matches!(s, Step::Unfold { .. })));
    assert!(has(|s| matches!(s, Step::Diagnostics { .. })));
    assert!(steps.len() > 500, "{} steps", steps.len());
}

#[test]
fn the_source_is_ten_thousand_lines_of_mixed_scripts() {
    let text = source();
    assert_eq!(text.lines().count(), session_trace::LINES);
    assert!(text.contains('🦀') && text.contains('数') && text.contains('λ') && text.contains('é'));
}
