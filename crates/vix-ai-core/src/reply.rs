//! A model's reply, cleaned before it is used. Models add inline reasoning and
//! code fences even when told not to; neither belongs in the person's file.

/// `reply` without a `<think>…</think>` block it starts with, and without the
/// blank lines after it. An unclosed block is left as it is.
///
/// ```
/// use vix_ai_core::reply::without_think;
/// assert_eq!(without_think("<think>hm</think>\n\n  x"), "  x");
/// assert_eq!(without_think("a <think>b</think>"), "a <think>b</think>");
/// ```
#[must_use]
pub fn without_think(reply: &str) -> &str {
    let Some((_, mut rest)) = reply
        .trim_start()
        .strip_prefix("<think>")
        .and_then(|inside| inside.split_once("</think>"))
    else {
        return reply;
    };
    let on_the_same_line = rest
        .split('\n')
        .next()
        .is_some_and(|l| !l.trim().is_empty());
    if on_the_same_line {
        return rest.trim_start();
    }
    while let Some((line, next)) = rest.split_once('\n') {
        if !line.trim().is_empty() {
            break;
        }
        rest = next;
    }
    if rest.trim().is_empty() { "" } else { rest }
}

/// The inside of `reply` when all of it is one fenced code block, or `None`.
/// A reply holding a second fence of the same kind is left alone.
fn unfenced(reply: &str) -> Option<&str> {
    let reply = reply.trim();
    let marker = reply.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let open = reply.chars().take_while(|&c| c == marker).count();
    if open < 3 {
        return None;
    }
    let (_info, rest) = reply.split_once('\n')?;
    let (body, last) = rest.rsplit_once('\n').unwrap_or(("", rest));
    let closes = |line: &str| {
        let line = line.trim();
        line.chars().count() >= open && line.chars().all(|c| c == marker)
    };
    (closes(last) && !body.lines().any(closes)).then_some(body)
}

/// `reply` as it is written over `replaced` (empty for an insertion): without
/// a leading think block, and out of a fence around all of it. Either is kept
/// when `replaced` began with one itself.
///
/// ```
/// use vix_ai_core::reply::for_file;
/// assert_eq!(for_file("```rust\nlet x = 1;\n```", "let x=1;"), "let x = 1;");
/// assert_eq!(for_file("```\nb\n```", "```\na\n```"), "```\nb\n```");
/// ```
#[must_use]
pub fn for_file<'a>(reply: &'a str, replaced: &str) -> &'a str {
    let old = replaced.trim_start();
    let reply = if old.starts_with("<think>") {
        reply
    } else {
        without_think(reply)
    };
    if old.starts_with("```") || old.starts_with("~~~") {
        return reply;
    }
    unfenced(reply).unwrap_or(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn think_blocks_go_only_from_the_start() {
        assert_eq!(without_think("\n<think>\na\nb\n</think>\nx\n"), "x\n");
        assert_eq!(without_think("<think>a</think> x"), "x");
        assert_eq!(without_think("<think>a</think>"), "");
        assert_eq!(without_think("<think>a</think>\n \n"), "");
        assert_eq!(without_think("<think>never closed"), "<think>never closed");
        assert_eq!(without_think("x"), "x");
    }

    #[test]
    fn only_a_fence_around_the_whole_reply_is_removed() {
        assert_eq!(for_file("```\n    a\n\n```\n", ""), "    a\n");
        assert_eq!(for_file("~~~~md\n```\na\n```\n~~~~", ""), "```\na\n```");
        assert_eq!(for_file("```\n```", ""), "");
        for kept in [
            "```\na\n```\ntext\n```\nb\n```",
            "text\n```\na\n```",
            "```\na",
            "```a```",
            "`a`",
            "````\na\n```",
        ] {
            assert_eq!(for_file(kept, ""), kept);
        }
        assert_eq!(for_file("<think>a</think>\n```\nb\n```", "old"), "b");
        assert_eq!(
            for_file("<think>a</think>b", "<think>old</think>"),
            "<think>a</think>b"
        );
    }
}
