//! Discovery of go-task `Taskfile.yml` tasks.

use crate::task::{NamedTask, TaskSource};

/// Parse the top-level `tasks:` mapping of a go-task `Taskfile.yml`: each
/// key under it becomes a task name, command `task NAME`, prefixed `task:`.
/// Uses `serde_norway` (already a workspace dependency) rather than a
/// hand-rolled scanner, so this handles any valid YAML shape for the
/// `tasks` mapping (flow or block style, quoted or unquoted keys). Malformed
/// YAML, a missing `tasks` key, or a non-mapping `tasks` value all return an
/// empty vector.
#[must_use]
pub fn discover_taskfile_tasks(taskfile_yml: &str) -> Vec<NamedTask> {
    let Ok(value) = serde_norway::from_str::<serde_norway::Value>(taskfile_yml) else {
        return Vec::new();
    };
    let Some(tasks) = value.get("tasks").and_then(serde_norway::Value::as_mapping) else {
        return Vec::new();
    };
    tasks
        .keys()
        .filter_map(|k| k.as_str())
        .filter_map(|name| {
            Some(NamedTask {
                name: format!("task:{name}"),
                command: format!("task {}", crate::shell_word::task(name)?),
                source: TaskSource::Discovered,
                matcher: None,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_taskfile_tasks_with_prefix() {
        let yml = "version: '3'\ntasks:\n  build:\n    cmds:\n      - go build ./...\n  test:\n    cmds:\n      - go test ./...\n";
        let tasks = discover_taskfile_tasks(yml);
        assert_eq!(tasks.len(), 2);
        assert!(
            tasks
                .iter()
                .any(|t| t.name == "task:build" && t.command == "task build")
        );
        assert!(tasks.iter().any(|t| t.name == "task:test"));
    }

    #[test]
    fn malformed_or_missing_tasks_is_empty() {
        assert_eq!(discover_taskfile_tasks("tasks: [1, 2"), []);
        assert_eq!(discover_taskfile_tasks("version: '3'\n"), []);
        assert_eq!(discover_taskfile_tasks("tasks: not-a-mapping\n"), []);
    }

    #[test]
    fn empty_input_is_empty() {
        assert_eq!(discover_taskfile_tasks(""), []);
    }
}
