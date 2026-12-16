//! The agent-client install manifests (T1054, `spec/mcp-server`, "Installing
//! in agent clients"): the Claude Code marketplace and plugin, the Cursor
//! plugin, the Gemini CLI extension and the Claude Desktop MCPB manifest. Each
//! is checked as JSON with its required fields; every MCP server it starts is
//! `vix` (for Claude Desktop, through the bundle's launcher) with flags
//! `vix --help` lists and the client's own workspace placeholder; every
//! version is the workspace version; and the tools they advertise are the
//! server's own ten.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The repository root (the parent of `tui/`).
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

/// The Claude Code marketplace, at the root where `claude plugin marketplace
/// add` looks for it.
const CLAUDE_MARKETPLACE: &str = ".claude-plugin/marketplace.json";
/// The Claude Code plugin manifest.
const CLAUDE_PLUGIN: &str = "plugins/vix/.claude-plugin/plugin.json";
/// The Claude Code plugin's MCP servers.
const CLAUDE_MCP: &str = "plugins/vix/.mcp.json";
/// The Cursor marketplace, at the root.
const CURSOR_MARKETPLACE: &str = ".cursor-plugin/marketplace.json";
/// The Cursor plugin manifest (its MCP server inline).
const CURSOR_PLUGIN: &str = "plugins/vix/.cursor-plugin/plugin.json";
/// The Gemini CLI extension, at the root where `gemini extensions install`
/// looks for it.
const GEMINI_EXTENSION: &str = "gemini-extension.json";
/// The Claude Desktop MCPB manifest.
const MCPB_MANIFEST: &str = "plugins/vix/mcpb/manifest.json";
/// The skill the plugins carry.
const SKILL: &str = "plugins/vix/skills/vix/SKILL.md";

/// Every manifest, for the checks that apply to all of them.
const ALL: [&str; 7] = [
    CLAUDE_MARKETPLACE,
    CLAUDE_PLUGIN,
    CLAUDE_MCP,
    CURSOR_MARKETPLACE,
    CURSOR_PLUGIN,
    GEMINI_EXTENSION,
    MCPB_MANIFEST,
];

/// The manifest at `rel`, parsed.
fn manifest(rel: &str) -> Value {
    let text = std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{rel} is not JSON: {e}"))
}

/// The string at the JSON pointer `ptr` of the manifest `rel`, which must be
/// there and not empty.
fn required_str<'a>(rel: &str, v: &'a Value, ptr: &str) -> &'a str {
    let s = v
        .pointer(ptr)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{rel}: {ptr} is missing or not a string"));
    assert!(!s.trim().is_empty(), "{rel}: {ptr} is empty");
    s
}

/// `workspace.package.version` from the root `Cargo.toml`.
fn workspace_version() -> String {
    let text = std::fs::read_to_string(root().join("Cargo.toml")).unwrap();
    let cargo: toml::Table = toml::from_str(&text).unwrap();
    cargo
        .get("workspace")
        .and_then(|w| w.get("package"))
        .and_then(|p| p.get("version"))
        .and_then(toml::Value::as_str)
        .unwrap()
        .to_owned()
}

/// The MCP servers (name, entry) a manifest starts.
fn servers(rel: &str, v: &Value) -> Vec<(String, Value)> {
    if rel == MCPB_MANIFEST {
        let config = v
            .pointer("/server/mcp_config")
            .unwrap_or_else(|| panic!("{rel}: server.mcp_config is missing"));
        return vec![("vix".to_owned(), config.clone())];
    }
    v.get("mcpServers")
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("{rel}: mcpServers is missing or not an object"))
        .iter()
        .map(|(name, entry)| (name.clone(), entry.clone()))
        .collect()
}

/// The manifests that start an MCP server, each with the placeholder its
/// client fills in with the workspace folder: Claude Code's documented
/// `${CLAUDE_PROJECT_DIR}`, Cursor's `${workspaceFolder}`, Gemini CLI's
/// `${workspacePath}` and the MCPB manifest's own `workspace` setting.
const WITH_SERVERS: [(&str, &str); 4] = [
    (CLAUDE_MCP, "${CLAUDE_PROJECT_DIR}"),
    (CURSOR_PLUGIN, "${workspaceFolder}"),
    (GEMINI_EXTENSION, "${workspacePath}"),
    (MCPB_MANIFEST, "${user_config.workspace}"),
];

/// The MCPB bundle's folder: `mcpb pack` packs it, and the launchers in it
/// run the installed `vix`.
const MCPB_DIR: &str = "plugins/vix/mcpb";
/// The Unix launcher, the MCPB `entry_point`.
const MCPB_LAUNCHER: &str = "server/vix-mcp";
/// The Windows launcher, the `win32` platform override.
const MCPB_LAUNCHER_CMD: &str = "server/vix-mcp.cmd";

/// The command an entry runs: `vix` itself, or the MCPB launcher (checked
/// to exec `vix` in `the_mcpb_launchers_run_the_installed_vix`).
fn runs_vix(rel: &str, command: Option<&str>) -> bool {
    if rel == MCPB_MANIFEST {
        command == Some(format!("${{__dirname}}/{MCPB_LAUNCHER}").as_str())
    } else {
        command == Some("vix")
    }
}

#[test]
fn every_manifest_is_json_with_its_required_fields() {
    for rel in [CLAUDE_MARKETPLACE, CURSOR_MARKETPLACE] {
        let v = manifest(rel);
        required_str(rel, &v, "/name");
        required_str(rel, &v, "/owner/name");
        let plugins = v.get("plugins").and_then(Value::as_array).unwrap();
        assert_eq!(plugins.len(), 1, "{rel}: one plugin, vix");
        let plugin = plugins.first().unwrap();
        assert_eq!(required_str(rel, plugin, "/name"), "vix");
        let source = required_str(rel, plugin, "/source");
        assert!(source.starts_with("./"), "{rel}: a relative source");
        assert!(
            root().join(source).is_dir(),
            "{rel}: the source {source} is not a folder"
        );
    }
    for rel in [CLAUDE_PLUGIN, CURSOR_PLUGIN, GEMINI_EXTENSION] {
        let v = manifest(rel);
        assert_eq!(required_str(rel, &v, "/name"), "vix");
        required_str(rel, &v, "/version");
        required_str(rel, &v, "/description");
    }
    // Gemini loads its context file from the extension's folder (the root).
    let gemini = manifest(GEMINI_EXTENSION);
    let context = required_str(GEMINI_EXTENSION, &gemini, "/contextFileName");
    assert!(root().join(context).is_file(), "{context} is missing");
    // The Cursor plugin's skills folder is the one the Claude Code plugin uses.
    let cursor = manifest(CURSOR_PLUGIN);
    let skills = required_str(CURSOR_PLUGIN, &cursor, "/skills");
    assert!(
        root()
            .join("plugins/vix")
            .join(skills)
            .join("vix/SKILL.md")
            .is_file()
    );

    let mcpb = manifest(MCPB_MANIFEST);
    assert_eq!(
        required_str(MCPB_MANIFEST, &mcpb, "/manifest_version"),
        "0.3"
    );
    for ptr in [
        "/name",
        "/version",
        "/description",
        "/author/name",
        "/server/entry_point",
    ] {
        required_str(MCPB_MANIFEST, &mcpb, ptr);
    }
    assert_eq!(required_str(MCPB_MANIFEST, &mcpb, "/server/type"), "binary");
    // The workspace folder is a required directory setting.
    let workspace = mcpb.pointer("/user_config/workspace").unwrap();
    assert_eq!(
        workspace.get("type").and_then(Value::as_str),
        Some("directory")
    );
    assert_eq!(
        workspace.get("required").and_then(Value::as_bool),
        Some(true)
    );
    required_str(MCPB_MANIFEST, workspace, "/title");
}

#[test]
fn every_version_is_the_workspace_version() {
    let want = workspace_version();
    for rel in ALL {
        let v = manifest(rel);
        let mut versions: Vec<&Value> = ["/version", "/metadata/version"]
            .iter()
            .filter_map(|ptr| v.pointer(ptr))
            .collect();
        if let Some(plugins) = v.get("plugins").and_then(Value::as_array) {
            versions.extend(plugins.iter().filter_map(|p| p.get("version")));
        }
        // `claude plugin validate` warns when a marketplace entry repeats
        // the plugin's version (plugin.json wins), so it does not.
        if rel == CLAUDE_MARKETPLACE {
            let entries = v.get("plugins").and_then(Value::as_array).unwrap();
            assert!(
                entries.iter().all(|p| p.get("version").is_none()),
                "{rel}: the version belongs in plugin.json"
            );
        }
        for version in versions {
            assert_eq!(
                version.as_str(),
                Some(want.as_str()),
                "{rel}: version {version} is not the workspace version {want} (bump it with Cargo.toml; docs/release)"
            );
        }
    }
    for rel in [
        CLAUDE_PLUGIN,
        CURSOR_PLUGIN,
        GEMINI_EXTENSION,
        MCPB_MANIFEST,
    ] {
        assert!(manifest(rel).get("version").is_some(), "{rel}: no version");
    }
}

#[test]
fn every_server_runs_vix_with_flags_it_has() {
    let out = Command::new(env!("CARGO_BIN_EXE_vix"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(out.status.success(), "vix --help failed");
    let help = String::from_utf8(out.stdout).unwrap();
    // A client fills in the workspace folder itself; any other placeholder
    // would reach vix unexpanded.
    for (rel, placeholder) in WITH_SERVERS {
        let v = manifest(rel);
        let servers = servers(rel, &v);
        assert_eq!(servers.len(), 1, "{rel}: one server");
        for (name, entry) in servers {
            assert_eq!(name, "vix", "{rel}: the server is named vix");
            assert!(
                runs_vix(rel, entry.get("command").and_then(Value::as_str)),
                "{rel}: the command is not the installed vix"
            );
            let args: Vec<&str> = entry
                .get("args")
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("{rel}: args is missing"))
                .iter()
                .map(|a| a.as_str().unwrap())
                .collect();
            assert_eq!(args.first(), Some(&"--mcp"), "{rel}: starts vix --mcp");
            for arg in args {
                if arg.starts_with('-') {
                    assert!(
                        help.lines().any(|line| line
                            .split_whitespace()
                            .any(|w| w.trim_end_matches(',') == arg)),
                        "{rel}: vix --help has no flag {arg}"
                    );
                } else {
                    assert_eq!(
                        arg, placeholder,
                        "{rel}: {arg} is neither a vix flag nor the client's workspace folder"
                    );
                }
            }
        }
    }
}

#[test]
fn advertised_tools_are_the_servers_tools() {
    let list = vix_mcp_server::tools::list();
    let mut real: Vec<&str> = list
        .get("tools")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .map(|t| t.get("name").and_then(Value::as_str).unwrap())
        .collect();
    real.sort_unstable();
    assert_eq!(real.len(), 10, "spec/mcp-server lists ten tools");

    let mcpb = manifest(MCPB_MANIFEST);
    let mut advertised: Vec<&str> = mcpb
        .get("tools")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .map(|t| required_str(MCPB_MANIFEST, t, "/name"))
        .collect();
    advertised.sort_unstable();
    assert_eq!(advertised, real, "{MCPB_MANIFEST}: tools");

    let skill = std::fs::read_to_string(root().join(SKILL)).unwrap();
    assert!(
        skill.starts_with("---\nname: vix\ndescription: "),
        "{SKILL}: front matter"
    );
    for name in real {
        assert!(
            skill.contains(&format!("`{name}`")),
            "{SKILL} does not name {name}"
        );
    }
}

#[test]
fn the_cursor_install_link_in_the_docs_matches_the_plugin() {
    let docs = std::fs::read_to_string(root().join("docs/mcp-server/index.md")).unwrap();
    let marker = "cursor://anysphere.cursor-deeplink/mcp/install?name=vix&config=";
    let start = docs
        .find(marker)
        .expect("docs/mcp-server gives the Cursor install link");
    let encoded: String = docs
        .get(start..)
        .and_then(|rest| rest.get(marker.len()..))
        .unwrap()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='))
        .collect();
    let config: Value = serde_json::from_str(&vix_base64_tool::decode(&encoded).unwrap()).unwrap();
    let cursor = manifest(CURSOR_PLUGIN);
    assert_eq!(Some(&config), cursor.pointer("/mcpServers/vix"));
}

#[test]
fn the_mcpb_launchers_run_the_installed_vix() {
    let mcpb = manifest(MCPB_MANIFEST);
    // `mcpb pack` refuses an entry point that is not in the bundle.
    assert_eq!(
        required_str(MCPB_MANIFEST, &mcpb, "/server/entry_point"),
        MCPB_LAUNCHER
    );
    assert_eq!(
        mcpb.pointer("/server/mcp_config/platform_overrides/win32/command")
            .and_then(Value::as_str),
        Some(format!("${{__dirname}}/{MCPB_LAUNCHER_CMD}").as_str()),
        "{MCPB_MANIFEST}: the Windows launcher"
    );
    let dir = root().join(MCPB_DIR);
    let launcher = std::fs::read_to_string(dir.join(MCPB_LAUNCHER)).unwrap();
    assert!(
        launcher.starts_with("#!/bin/sh\n"),
        "{MCPB_LAUNCHER}: a sh script"
    );
    assert!(
        launcher.lines().any(|line| line == "exec vix \"$@\""),
        "{MCPB_LAUNCHER} does not exec vix"
    );
    let cmd = std::fs::read_to_string(dir.join(MCPB_LAUNCHER_CMD)).unwrap();
    assert!(
        cmd.lines().any(|line| line.trim() == "@vix %*"),
        "{MCPB_LAUNCHER_CMD} does not run vix"
    );
    // `mcpb pack` needs the executable bit on Unix, so git must keep it.
    let path = format!("{MCPB_DIR}/{MCPB_LAUNCHER}");
    let out = Command::new("git")
        .args(["ls-files", "-s", "--", &path])
        .current_dir(root())
        .output()
        .unwrap();
    let index = String::from_utf8(out.stdout).unwrap();
    assert!(
        index.starts_with("100755 "),
        "{path} is not executable in git: {index:?}"
    );
}
