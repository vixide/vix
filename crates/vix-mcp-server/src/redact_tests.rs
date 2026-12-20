//! One test per pattern family (T1067). Every secret-shaped value is built
//! at run time, so this file holds none (the repository's own secret scan
//! reads it).

use super::*;

fn dashes() -> String {
    "-".repeat(5)
}

#[test]
fn tokens_of_each_rule_are_redacted() {
    let gh = format!("gh{}_{}", "p", "A1b2".repeat(9));
    let aws = format!("AKI{}{}", "A", "ABCDEFGHIJ012345");
    let slack = format!("xox{}-{}-{}", "b", "1234567", "abcdEFGH1234");
    let anthropic = format!("sk-{}-{}", "ant", "a1B2".repeat(9));
    let openai = format!("sk-{}", "a1B2c3D4".repeat(6));
    for (secret, name) in [
        (&gh, "GitHub token"),
        (&aws, "AWS access key id"),
        (&slack, "Slack token"),
        (&anthropic, "Anthropic API key"),
        (&openai, "OpenAI-style API key"),
    ] {
        let (out, n) = redact(&format!("token here: {secret} end"));
        assert_eq!(n, 1, "{name}: {out}");
        assert!(!out.contains(secret.as_str()), "{name}");
        assert!(out.contains(&format!("[redacted by vix: {name}]")), "{out}");
    }
}

#[test]
fn a_private_key_block_goes_and_keeps_its_lines() {
    let d = dashes();
    let text =
        format!("a\n{d}BEGIN RSA PRIVATE KEY{d}\nMIIEow\nxyz\n{d}END RSA PRIVATE KEY{d}\nb\n");
    let (out, n) = redact(&text);
    assert_eq!(n, 1);
    assert!(!out.contains("MIIEow"));
    assert_eq!(out.lines().count(), text.lines().count(), "{out}");
    assert_eq!(out.lines().last(), Some("b"));
}

#[test]
fn password_assignments_lose_their_value_but_code_keeps_its_types() {
    let (out, n) = redact("DB_PASSWORD=hunter22\npassword: \"s3cret!!\"\napi_key = 'abcd1234'\n");
    assert_eq!(n, 3, "{out}");
    assert!(
        !out.contains("hunter22") && !out.contains("s3cret") && !out.contains("abcd1234"),
        "{out}"
    );
    let code = "struct C {\n    password: String,\n}\nfn f(secret: &str) {}\n";
    assert_eq!(redact(code), (code.to_string(), 0));
}

#[test]
fn near_misses_are_left_alone() {
    // Too short, inside a longer word, or not random enough.
    let short = format!("gh{}_{}", "p", "short");
    let inside = format!("9AKI{}{}", "A", "ABCDEFGHIJ012345");
    let kebab = format!("sk-{}", "this-is-a-long-kebab-case-word-and-not-a-key");
    for text in [short, inside, kebab, "plain text".to_string()] {
        assert_eq!(redact(&text).1, 0, "{text}");
    }
}

/// The token rules match `scripts/secret-patterns` (when it is beside the
/// crate, as in the repository), so the two cannot drift.
#[test]
fn the_rules_are_those_of_the_secret_patterns_file() {
    let file =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/secret-patterns");
    let Ok(text) = std::fs::read_to_string(file) else {
        return; // a published crate, outside the repository
    };
    let theirs: Vec<(String, String)> = text
        .lines()
        .filter(|l| l.starts_with("rule\t"))
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            Some((f.get(1)?.to_string(), f.get(4)?.replace("AKI[A]", "AKIA")))
        })
        .filter(|(name, _)| name != "private key")
        .collect();
    let ours: Vec<(String, String)> = RULES
        .iter()
        .map(|r| (r.name.to_string(), r.shape.to_string()))
        .collect();
    assert_eq!(ours, theirs);
}
