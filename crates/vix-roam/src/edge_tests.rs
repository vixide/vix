//! Edges of `lib.rs`'s helpers that its own tests did not reach.

use super::{add_or, graph, headline_stars, sub_or};

/// The checked helpers fall back only when the result does not fit.
#[test]
fn checked_helpers_fall_back_only_on_overflow() {
    assert_eq!(sub_or(5, 2, 9), 3);
    assert_eq!(sub_or(1, 2, 9), 9);
    assert_eq!(add_or(2, 3, 0), 5);
    assert_eq!(add_or(usize::MAX, 1, 7), 7);
}

/// A headline is stars and then a space.
#[test]
fn headline_stars_need_a_space() {
    assert_eq!(headline_stars("* x"), Some(1));
    assert_eq!(headline_stars("** "), Some(2));
    assert_eq!(headline_stars("*x"), None);
    assert_eq!(headline_stars("x *"), None);
    assert_eq!(headline_stars(""), None);
    assert_eq!(headline_stars(" x"), None, "a space with no stars");
}

/// A control character in a node title becomes a space in the graph.
#[test]
fn graph_labels_lose_control_characters() {
    let files = vec![(
        "a.org".to_string(),
        ":PROPERTIES:\n:ID: a1\n:END:\n#+title: A\u{7}B\n".to_string(),
    )];
    let out = graph(&files);
    assert!(out.contains("n0[\"A B\"]"), "{out}");
}
