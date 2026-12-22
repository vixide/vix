//! Edges of the dependency scanner a mutation pass found untested.

use super::*;

#[test]
fn toml_keys_are_quoted_unless_bare() {
    assert_eq!(toml_key("a-b_c1"), "a-b_c1");
    assert_eq!(toml_key("cfg(unix)"), "'cfg(unix)'");
    assert_eq!(toml_key(""), "''");
}

#[test]
fn npm_workspaces_may_be_an_object_with_packages() {
    assert_eq!(
        npm_workspaces(r#"{"workspaces":{"packages":["a","b/*"]}}"#),
        ["a", "b/*"]
    );
}

#[test]
fn go_sum_prefers_the_required_version() {
    let sum = "m v1.0.0 h1:x\nm v1.2.0 h1:y\nm v1.2.0/go.mod h1:z\n";
    assert_eq!(
        go_sum_version(sum, "m", "v1.2.0").as_deref(),
        Some("v1.2.0")
    );
}

#[test]
fn poetry_tables_and_arrays_of_tables_give_a_version() {
    let text = "[tool.poetry.dependencies]\npython = \"^3.9\"\nx = { version = \"^2\" }\ny = [{ version = \"^1\", python = \"<3.9\" }, { version = \"^3\" }]\n";
    let deps = parse_pyproject("pyproject.toml", text);
    let req: Vec<(&str, &str)> = deps
        .iter()
        .map(|d| (d.name.as_str(), d.requirement.as_str()))
        .collect();
    assert!(req.contains(&("x", "^2")), "{req:?}");
    assert!(req.contains(&("y", "^1")), "{req:?}");
}
