//! Edge cases a mutation pass (`cargo mutants`) found untested: duplicate
//! keys inside arrays and tagged values, plain `r` not redoing, and a YAML
//! file's NEL left to the YAML reader. (In `activate`, the container guard as
//! `true` survives: a row is a scalar or a container, nothing else.)

use super::*;
use vix_input::{KeyCode, KeyEvent, KeyModifiers};

fn duplicated() -> Val {
    let k = Key {
        raw: serde_norway::Value::String("k".into()),
        label: "k".into(),
    };
    Val::Obj {
        entries: vec![(k.clone(), Val::Null), (k, Val::Null)],
        collapsed: false,
    }
}

#[test]
fn duplicate_keys_are_found_inside_arrays_and_tags() {
    let in_array = Val::Arr {
        collapsed: false,
        items: vec![Val::Null, duplicated()],
    };
    let tagged = Val::Tagged {
        tag: serde_norway::value::Tag::new("t"),
        value: Box::new(duplicated()),
    };
    for (name, val) in [("array", &in_array), ("tagged", &tagged)] {
        assert!(
            matches!(check_json_keys(val), Err(SaveError::DuplicateKey { .. })),
            "{name}"
        );
        assert!(
            matches!(check_yaml_keys(val), Err(SaveError::DuplicateKey { .. })),
            "{name}"
        );
    }
}

#[test]
fn plain_r_does_not_redo() {
    let mut t = Tree::from_text(r#"{"a": 1}"#, Format::Json).unwrap();
    let press = |t: &mut Tree, code: KeyCode, mods: KeyModifiers| {
        t.handle_key(KeyEvent::new(code, mods), 8);
    };
    press(&mut t, KeyCode::Down, KeyModifiers::NONE);
    press(&mut t, KeyCode::Enter, KeyModifiers::NONE);
    press(&mut t, KeyCode::Backspace, KeyModifiers::NONE);
    press(&mut t, KeyCode::Char('7'), KeyModifiers::NONE);
    press(&mut t, KeyCode::Enter, KeyModifiers::NONE);
    press(&mut t, KeyCode::Char('u'), KeyModifiers::NONE);
    assert_eq!(t.value(1), "1");
    press(&mut t, KeyCode::Char('r'), KeyModifiers::NONE);
    assert_eq!(t.value(1), "1", "plain r is unbound");
    press(&mut t, KeyCode::Char('r'), KeyModifiers::CONTROL);
    assert_eq!(t.value(1), "7");
}

#[test]
fn yaml_that_is_not_json_is_never_escaped() {
    // Not JSON, so the YAML reader reads it as written: the NEL is a line
    // break it folds, never an escape sequence spelled out in the value.
    let t = Tree::from_text("k: 'x\u{85}y'\n", Format::Yaml).unwrap();
    assert!(!t.value(1).contains("u0085"), "{:?}", t.value(1));
}
