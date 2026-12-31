//! Replacing `{{...}}` references, which may name other references (T1142).

use super::{Context, MASK, SECRET_VARIABLES, VarError, add_or, response_part, system_variable};

/// Deepest chain of variables referring to variables.
const MAX_DEPTH: usize = 8;

/// Most references replaced for one text. A variable naming another several
/// times over, level on level, multiplies far faster than it nests.
const MAX_REFERENCES: usize = 10_000;

/// Longest text the replacements may build.
const MAX_EXPANDED: usize = 4 * 1024 * 1024;

/// [`super::expand`] from `depth` 0. With `secrets`, secret variables are masked
/// and recorded there instead of read.
pub(super) fn expand_all(
    text: &str,
    ctx: &Context<'_>,
    secrets: &mut Option<&mut Vec<String>>,
) -> Result<String, VarError> {
    Expansion {
        ctx,
        secrets,
        left: MAX_REFERENCES,
    }
    .text(text, 0)
}

/// One expansion in progress.
struct Expansion<'e, 'c, 's> {
    ctx: &'e Context<'c>,
    secrets: &'e mut Option<&'s mut Vec<String>>,
    /// References that may still be replaced.
    left: usize,
}

impl Expansion<'_, '_, '_> {
    /// Replace every reference in `text`, which is `depth` variables deep.
    fn text(&mut self, text: &str, depth: usize) -> Result<String, VarError> {
        let mut out = String::new();
        let mut rest = text;
        while let Some((before, after)) = rest.split_once("{{") {
            out.push_str(before);
            // A lone `{{` is an error rather than literal text, so a typo'd
            // variable fails loudly instead of being sent verbatim.
            let (inner, tail) = after.split_once("}}").ok_or(VarError::Unterminated)?;
            let name = inner.trim();
            if depth >= MAX_DEPTH {
                return Err(VarError::TooDeep(name.to_string()));
            }
            self.left = self.left.checked_sub(1).ok_or(VarError::TooLarge)?;
            out.push_str(&self.reference(name, depth)?);
            if out.len() > MAX_EXPANDED {
                return Err(VarError::TooLarge);
            }
            rest = tail;
        }
        out.push_str(rest);
        Ok(out)
    }

    /// Resolve one `{{name}}` body: system variable, named-response reference,
    /// or file/environment variable, in that order.
    fn reference(&mut self, name: &str, depth: usize) -> Result<String, VarError> {
        if let Some(sys) = name.strip_prefix('$') {
            if let Some(found) = self.secrets.as_deref_mut()
                && sys
                    .split_whitespace()
                    .next()
                    .is_some_and(|n| SECRET_VARIABLES.contains(&n))
            {
                let written = format!("${}", sys.split_whitespace().collect::<Vec<_>>().join(" "));
                if !found.contains(&written) {
                    found.push(written);
                }
                return Ok(MASK.to_string());
            }
            return system_variable(sys, name, self.ctx);
        }
        if let Some((req, tail)) = name.split_once(".response.") {
            let resp = self
                .ctx
                .named
                .get(req)
                .ok_or_else(|| VarError::NotSent(req.to_string()))?;
            return response_part(resp, tail)
                .ok_or_else(|| VarError::BadReference(name.to_string()));
        }
        // The last definition of a name wins.
        let value = self
            .ctx
            .vars
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
            .ok_or_else(|| VarError::Unknown(name.to_string()))?;
        self.text(value, add_or(depth, 1, usize::MAX))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::super::expand;
    use super::*;

    fn expanded(vars: &[(String, String)], text: &str) -> Result<String, VarError> {
        let named = HashMap::new();
        let ctx = Context {
            vars,
            named: &named,
            base_dir: None,
            now_ms: 0,
            local_offset_min: 0,
        };
        expand(text, &ctx)
    }

    /// Each level names the next `width` times; the last is `leaf`.
    fn levels(width: usize, leaf: &str) -> Vec<(String, String)> {
        let mut vars: Vec<(String, String)> = (0..6)
            .map(|i| (format!("v{i}"), format!("{{{{v{}}}}}", i + 1).repeat(width)))
            .collect();
        vars.push(("v6".to_string(), leaf.to_string()));
        vars
    }

    #[test]
    fn expansion_that_multiplies_is_stopped() {
        assert_eq!(expanded(&levels(2, "x"), "{{v0}}").map(|t| t.len()), Ok(64));
        // Ten million references, each to nothing.
        assert_eq!(expanded(&levels(15, ""), "{{v0}}"), Err(VarError::TooLarge));
        // Few references, but a very long result.
        let big = "x".repeat(1024 * 1024);
        assert_eq!(
            expanded(&levels(2, &big), "{{v0}}"),
            Err(VarError::TooLarge)
        );
    }
}
