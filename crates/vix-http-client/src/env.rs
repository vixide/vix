//! REST Client environments: `.vix/http-env.json`.
//!
//! ```json
//! {
//!   "$shared": { "host": "https://dev.example.com" },
//!   "dev":  { "token": "{{$processEnv DEV_TOKEN}}" },
//!   "prod": { "host": "https://example.com", "token": "{{$processEnv PROD_TOKEN}}" }
//! }
//! ```
//!
//! `$shared` variables apply under every environment. The active environment's
//! variables override the `.http` file's own `@name = value` definitions,
//! which override `$shared` (see [`Environments::variables`]). A secret should
//! not be written into this file: reference it with `{{$processEnv NAME}}`,
//! and keep the file out of version control.
//!
//! All file access goes through [`vix_authority::current`] so it works on a
//! remote workspace too. Owning spec: `crates/vix-http-client/spec/index.md`.

use std::path::{Path, PathBuf};

/// The environments file, relative to the workspace root.
pub const ENV_FILE: &str = ".vix/http-env.json";

/// The remembered active environment's name, relative to the workspace root.
pub const ACTIVE_FILE: &str = ".vix/http-env.active";

/// The largest [`ENV_FILE`] read.
const MAX_ENV_BYTES: u64 = 1024 * 1024;

/// The largest [`ACTIVE_FILE`] read: it holds one name.
const MAX_ACTIVE_BYTES: u64 = 4096;

/// Why the environments file could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EnvError {
    /// The file could not be read.
    Read(String),
    /// The file is not valid JSON.
    Json(String),
    /// The top level, or an environment, is not a JSON object.
    NotAnObject(String),
}

impl std::fmt::Display for EnvError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read(e) => write!(f, "cannot read {ENV_FILE}: {e}"),
            Self::Json(e) => write!(f, "{ENV_FILE} is not valid JSON: {e}"),
            Self::NotAnObject(n) => write!(f, "`{n}` in {ENV_FILE} must be an object"),
        }
    }
}

impl std::error::Error for EnvError {}

/// A variable list, `(name, value)` in order.
pub type Vars = Vec<(String, String)>;

/// The parsed environments file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Environments {
    /// The `$shared` variables.
    pub shared: Vars,
    /// Named environments, sorted by name.
    pub named: Vec<(String, Vars)>,
}

/// Parse the text of an environments file. Scalar values (string, number,
/// boolean) become variables; nested values are ignored.
///
/// # Errors
/// An [`EnvError`] for invalid JSON or a non-object section.
pub fn parse(text: &str) -> Result<Environments, EnvError> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| EnvError::Json(e.to_string()))?;
    let serde_json::Value::Object(top) = value else {
        return Err(EnvError::NotAnObject("$".into()));
    };
    let mut out = Environments::default();
    // Sections are visited in the JSON object's own order; `named` is sorted
    // afterwards so the picker order is stable regardless of file order.
    for (name, section) in top {
        let serde_json::Value::Object(map) = section else {
            return Err(EnvError::NotAnObject(name));
        };
        let vars: Vars = map
            .into_iter()
            .filter_map(|(k, v)| match v {
                serde_json::Value::String(s) => Some((k, s)),
                serde_json::Value::Number(n) => Some((k, n.to_string())),
                serde_json::Value::Bool(b) => Some((k, b.to_string())),
                // null, arrays and nested objects have no sensible string form.
                _ => None,
            })
            .collect();
        if name == "$shared" {
            out.shared = vars;
        } else {
            out.named.push((name, vars));
        }
    }
    out.named.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

impl Environments {
    /// The environment names, sorted.
    #[must_use]
    pub fn names(&self) -> Vec<&str> {
        self.named.iter().map(|(n, _)| n.as_str()).collect()
    }

    /// The variable list for `file` (the `.http` file's own variables) under
    /// the `active` environment, ordered so that the *last* definition wins
    /// (as [`crate::rest::Context::vars`] resolves): `$shared`, then the
    /// file, then the environment. An unknown `active` adds nothing.
    #[must_use]
    pub fn variables(&self, active: Option<&str>, file: &[(String, String)]) -> Vars {
        // Last definition wins downstream, so the order here *is* the
        // precedence: lowest first.
        let mut out = self.shared.clone();
        out.extend_from_slice(file);
        if let Some((_, vars)) = active.and_then(|a| self.named.iter().find(|(n, _)| n == a)) {
            out.extend(vars.iter().cloned());
        }
        out
    }
}

/// Read `<root>/.vix/http-env.json`; `Ok(None)` when it does not exist.
///
/// # Errors
/// An [`EnvError`] when it exists but is unreadable or malformed.
pub fn load(root: &Path) -> Result<Option<Environments>, EnvError> {
    let path: PathBuf = root.join(ENV_FILE);
    // Guarded: the repository supplies it, so it may be a pipe or huge.
    match vix_authority::current().read_text_guarded(&path, MAX_ENV_BYTES) {
        Ok(file) => parse(&file.text).map(Some),
        // A missing file just means "no environments configured".
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(EnvError::Read(e.to_string())),
    }
}

/// The workspace's remembered active environment, if any.
#[must_use]
pub fn read_active(root: &Path) -> Option<String> {
    let file = vix_authority::current()
        .read_text_guarded(&root.join(ACTIVE_FILE), MAX_ACTIVE_BYTES)
        .ok()?;
    let name = file.text.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Remember `name` (or forget the choice with `None`) for this workspace.
///
/// # Errors
/// The I/O error from writing the file; `InvalidInput` for a name with a
/// control character; refused when the file leads out of the workspace.
pub fn write_active(root: &Path, name: Option<&str>) -> std::io::Result<()> {
    let auth = vix_authority::current();
    let path = root.join(ACTIVE_FILE);
    match name {
        Some(n) => {
            if n.trim().chars().any(char::is_control) {
                return Err(std::io::ErrorKind::InvalidInput.into());
            }
            if let Some(dir) = path.parent() {
                auth.create_dir_all(dir)?;
            }
            // The repository supplies `.vix`, so the file or its folder may be
            // a link to a file elsewhere: the write stays in the workspace.
            if auth.is_local() {
                auth.write_atomic_within(root, &path, n.as_bytes())
            } else if auth
                .symlink_metadata(&path)
                .is_ok_and(|s| s.kind == vix_authority::FileKind::Symlink)
            {
                Err(std::io::ErrorKind::PermissionDenied.into())
            } else {
                auth.write_atomic(&path, n.as_bytes())
            }
        }
        // Forgetting an already-absent choice is not an error.
        None => match auth.remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "$shared": {"host": "https://shared", "ver": 2},
        "prod": {"host": "https://prod", "nested": {"x": 1}},
        "dev": {"token": "{{$processEnv T}}", "debug": true}
    }"#;

    #[test]
    fn parses_shared_and_sorted_named_sections() {
        let e = parse(SAMPLE).unwrap();
        assert_eq!(e.names(), ["dev", "prod"]);
        assert_eq!(e.shared[1], ("ver".into(), "2".into()));
        // Nested values are skipped, scalars kept.
        assert_eq!(e.named[1].1, vec![("host".into(), "https://prod".into())]);
    }

    #[test]
    fn precedence_is_environment_over_file_over_shared() {
        let e = parse(SAMPLE).unwrap();
        let file = vec![("host".to_string(), "https://file".to_string())];
        let last = |vars: &Vars, n: &str| {
            vars.iter()
                .rev()
                .find(|(k, _)| k == n)
                .map(|(_, v)| v.clone())
        };
        assert_eq!(
            last(&e.variables(None, &file), "host").unwrap(),
            "https://file"
        );
        assert_eq!(
            last(&e.variables(Some("prod"), &file), "host").unwrap(),
            "https://prod"
        );
        assert_eq!(
            last(&e.variables(Some("nope"), &[]), "host").unwrap(),
            "https://shared"
        );
    }

    #[test]
    fn rejects_malformed_files() {
        assert!(matches!(parse("{"), Err(EnvError::Json(_))));
        assert!(matches!(parse("[]"), Err(EnvError::NotAnObject(_))));
        assert!(matches!(parse(r#"{"dev": 1}"#), Err(EnvError::NotAnObject(n)) if n == "dev"));
    }

    #[test]
    fn active_choice_round_trips_per_workspace() {
        let dir = std::env::temp_dir().join(format!("vix-env-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(read_active(&dir), None);
        assert_eq!(load(&dir).unwrap(), None);
        write_active(&dir, Some("dev")).unwrap();
        assert_eq!(read_active(&dir).as_deref(), Some("dev"));
        write_active(&dir, None).unwrap();
        assert_eq!(read_active(&dir), None);
        write_active(&dir, None).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod cov_tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vix-http-env-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn errors_name_the_file_and_the_problem() {
        let read = EnvError::Read("denied".into()).to_string();
        assert!(read.contains(ENV_FILE) && read.contains("denied"));
        let json = EnvError::Json("eof".into()).to_string();
        assert!(json.contains("not valid JSON") && json.contains("eof"));
        let shape = EnvError::NotAnObject("prod".into()).to_string();
        assert!(shape.contains("`prod`") && shape.contains("must be an object"));
    }

    #[test]
    fn load_distinguishes_missing_valid_and_unreadable_files() {
        let root = scratch("load");
        assert!(load(&root).unwrap().is_none());
        std::fs::create_dir_all(root.join(".vix")).unwrap();
        std::fs::write(root.join(ENV_FILE), r#"{"dev": {"host": "h"}}"#).unwrap();
        assert_eq!(load(&root).unwrap().unwrap().names(), ["dev"]);
        std::fs::write(root.join(ENV_FILE), "{").unwrap();
        assert!(matches!(load(&root), Err(EnvError::Json(_))));
        // A directory where the file should be is a read error, not "missing".
        std::fs::remove_file(root.join(ENV_FILE)).unwrap();
        std::fs::create_dir_all(root.join(ENV_FILE)).unwrap();
        assert!(matches!(load(&root), Err(EnvError::Read(_))));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_active_environment_is_remembered_and_forgotten() {
        let root = scratch("active");
        assert_eq!(read_active(&root), None);
        write_active(&root, Some("prod")).unwrap();
        assert_eq!(read_active(&root).as_deref(), Some("prod"));
        // Forgetting twice is fine.
        write_active(&root, None).unwrap();
        write_active(&root, None).unwrap();
        assert_eq!(read_active(&root), None);
        // A blank remembered name counts as none.
        write_active(&root, Some("  \n")).unwrap();
        assert_eq!(read_active(&root), None);
        // Removing a path that cannot be removed (a non-empty directory) is an error.
        std::fs::remove_file(root.join(ACTIVE_FILE)).unwrap();
        std::fs::create_dir_all(root.join(ACTIVE_FILE).join("x")).unwrap();
        assert!(write_active(&root, None).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// Files a repository supplies and Vix reads or writes on the user's behalf.
#[cfg(all(test, unix))]
mod workspace_file_tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vix-http-files-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("work/.vix")).unwrap();
        dir
    }

    #[test]
    fn a_choice_is_not_written_outside_the_workspace() {
        let dir = scratch("link");
        let root = dir.join("work");
        let outside = dir.join("outside");
        std::fs::write(&outside, "keep").unwrap();
        std::os::unix::fs::symlink(&outside, root.join(ACTIVE_FILE)).unwrap();

        assert!(write_active(&root, Some("dev")).is_err());

        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "keep");
        std::fs::remove_file(root.join(ACTIVE_FILE)).unwrap();
        assert!(write_active(&root, Some("dev\nx")).is_err());
        write_active(&root, Some("dev")).unwrap();
        assert_eq!(read_active(&root).as_deref(), Some("dev"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_pipe_in_place_of_an_environment_file_does_not_block() {
        let dir = scratch("pipe");
        let root = dir.join("work");
        for name in [ENV_FILE, ACTIVE_FILE] {
            let made = std::process::Command::new("mkfifo")
                .arg(root.join(name))
                .status()
                .unwrap();
            assert!(made.success());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send((load(&root), read_active(&root)));
        });
        let got = rx.recv_timeout(std::time::Duration::from_secs(2));
        std::fs::remove_dir_all(&dir).ok();
        let (envs, active) = got.expect("the reads returned");
        assert!(matches!(envs, Err(EnvError::Read(_))), "{envs:?}");
        assert_eq!(active, None);
    }
}
