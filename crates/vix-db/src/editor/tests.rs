//! Tests of the parent module, kept in a file of their own (T995).

use super::*;
use crate::connect::Environment;

#[test]
fn destructive_statements_are_drop_and_truncate_only() {
    assert!(is_destructive_statement("drop table t"));
    assert!(is_destructive_statement("WITH x AS (SELECT 1) TRUNCATE t"));
    assert!(is_destructive_statement("/* c */ DROP INDEX i"));
    assert!(!is_destructive_statement("delete from t"));
    assert!(!is_destructive_statement("update t set dropped = 1"));
    assert!(!is_destructive_statement(
        "select 'drop' from t -- truncate"
    ));
    assert!(!is_destructive_statement("select 1 /* drop */"));
}

#[test]
fn confirmation_policy_per_environment_and_transaction() {
    for env in Environment::ALL {
        // Reads never ask.
        assert!(!needs_confirmation("select * from t", env, false));
        assert!(!needs_confirmation("select * from t", env, true));
        // DROP and TRUNCATE always ask.
        assert!(needs_confirmation("drop table t", env, true));
        assert!(needs_confirmation("truncate t", env, false));
        // Any write outside a transaction asks.
        assert!(needs_confirmation("insert into t values (1)", env, false));
    }
    // Inside a transaction only production asks for a plain write.
    let narrow = "delete from t where id = 1";
    assert!(!needs_confirmation(narrow, Environment::Local, true));
    assert!(!needs_confirmation(narrow, Environment::Staging, true));
    assert!(needs_confirmation(narrow, Environment::Production, true));
    // Without a WHERE it asks everywhere (T1170).
    assert!(needs_confirmation(
        "delete from t",
        Environment::Local,
        true
    ));
}

fn query(text: &str) -> Query {
    Query {
        lines: text.split('\n').map(str::to_string).collect(),
        ..Query::default()
    }
}

#[test]
fn set_cursor_offset_is_the_inverse_of_cursor_offset() {
    let mut q = query("select 1;\nselect  é;\n");
    for offset in 0..=q.text().chars().count() {
        q.set_cursor_offset(offset);
        assert_eq!(q.cursor_offset(), offset, "round-trips at {offset}");
    }
    q.set_cursor_offset(10_000);
    assert_eq!((q.row, q.col), (2, 0), "clamped to the end of the buffer");
}

#[test]
fn statement_offset_skips_leading_whitespace() {
    let mut q = query("select 1;\n   select 2");
    q.row = 1;
    q.col = 5;
    assert_eq!(q.statement_offset_at_cursor(), Some(13));
    let text = q.text();
    let stmt: String = text.chars().skip(13).collect();
    assert_eq!(stmt, q.statement_at_cursor().unwrap());
    assert_eq!(query("   ").statement_offset_at_cursor(), None);
}

#[test]
fn meta_commands_are_found_outside_strings_comments_and_dollar_bodies() {
    let script = "\\connect app\n\
                      select 1; -- \\not this\n\
                      /* outer /* nested */\n\
                      \\still a comment */\n\
                      create function f() returns int as $body$\n\
                      \\inside the body\n\
                      $body$ language sql;\n\
                      select $1, $$\n\
                      \\in dollar\n\
                      $$;\n\
                      \t\\copy t to 'x.csv'\n\
                      select \"a\n\
                      \\b\";\n\
                      \\c other";
    assert_eq!(
        meta_commands(script),
        vec![
            (1, "\\connect".to_string()),
            (11, "\\copy".to_string()),
            (14, "\\c".to_string()),
        ]
    );
    assert!(
        meta_commands("select 1 \\gset").is_empty(),
        "only a line's first character counts"
    );
    assert_eq!(meta_commands(""), Vec::new());
}

#[test]
fn from_text_loads_lines_and_keeps_the_invariant() {
    let q = Query::from_text("");
    assert_eq!(q.lines(), [""]);
    let q = Query::from_text("a\nb\n");
    assert_eq!(q.lines(), ["a", "b", ""]);
    assert_eq!(q.text(), "a\nb\n");
}

#[test]
fn typing_newlines_and_backspace_edit_the_buffer() {
    let mut q = Query::default();
    for c in "select 1".chars() {
        q.insert_char(c);
    }
    q.newline();
    q.insert_char('x');
    assert_eq!(q.text(), "select 1\nx");
    q.backspace();
    q.backspace(); // joins the lines
    assert_eq!(q.text(), "select 1");
    assert_eq!((q.row, q.col), (0, 8));
}

#[test]
fn statement_at_cursor_picks_the_one_under_the_cursor() {
    let mut q = query("select 1;\nselect 2;\nselect 3;");
    q.row = 1;
    q.col = 3;
    assert_eq!(q.statement_at_cursor().unwrap(), "select 2");
    // A cursor at the very end belongs to the last statement.
    q.row = 2;
    q.col = 9;
    assert_eq!(q.statement_at_cursor().unwrap(), "select 3");
}

#[test]
fn semicolons_in_strings_and_comments_do_not_split() {
    let q = query("select ';' -- tail; here");
    let spans = statement_spans(&q.text());
    assert_eq!(spans.len(), 1);
    assert_eq!(q.statement_at_cursor().unwrap(), "select ';' -- tail; here");
}

#[test]
fn replace_statement_swaps_only_the_cursor_statement() {
    let mut q = query("select 1; select 2");
    q.row = 0;
    q.col = 14; // inside "select 2"
    q.replace_statement_at_cursor("SELECT\n    2");
    assert_eq!(q.text(), "select 1;SELECT\n    2");
}

#[test]
fn replace_prefix_accepts_a_completion() {
    let mut q = query("select us");
    q.col = 9;
    q.replace_prefix(7, "users");
    assert_eq!(q.text(), "select users");
    assert_eq!(q.col, 12);
}

#[test]
fn write_detection_sees_through_ctes_but_not_strings() {
    assert!(is_write_statement("DELETE FROM t"));
    assert!(
        is_write_statement("with old as (select 1) delete from t"),
        "CTE write"
    );
    assert!(is_write_statement("CREATE TABLE t (a int)"));
    assert!(!is_write_statement("SELECT * FROM users"));
    assert!(
        !is_write_statement("select 'drop table t'"),
        "keyword inside a string"
    );
    assert!(
        !is_write_statement("select 1 -- delete later"),
        "keyword inside a comment"
    );
    assert!(
        !is_write_statement("select deleted, updated from audit"),
        "substrings"
    );
}

#[test]
fn arrows_clamp_and_wrap_line_ends() {
    let mut q = query("ab\ncd");
    q.arrow(1, 0);
    q.arrow(1, 0);
    q.arrow(1, 0); // wraps to line 2 start
    assert_eq!((q.row, q.col), (1, 0));
    q.arrow(-1, 0); // wraps back to line 1 end
    assert_eq!((q.row, q.col), (0, 2));
}

#[test]
fn backspace_and_delete_join_lines_and_stop_at_the_buffer_ends() {
    let mut q = Query::from_text("ab\ncd");
    q.backspace();
    assert_eq!(q.text(), "ab\ncd", "nothing before the first character");
    q.delete();
    assert_eq!(q.text(), "b\ncd");
    q.arrow(1, 1);
    q.home_end(true);
    q.backspace();
    assert_eq!(q.text(), "bcd", "column 0 joins with the line above");
    q.home_end(false);
    q.delete();
    assert_eq!(q.text(), "bcd", "nothing after the last character");
    let mut q = Query::from_text("ab\ncd");
    q.home_end(false);
    q.delete();
    assert_eq!(q.text(), "abcd", "end of line joins the next line");
}

#[test]
fn the_scroll_follows_the_cursor() {
    let mut q = Query::from_text(&"x\n".repeat(20));
    q.page(false, 8);
    assert_eq!(q.row, 8);
    q.ensure_visible(5);
    assert_eq!(q.scroll, 4);
    q.page(true, 100);
    q.ensure_visible(5);
    assert_eq!(q.scroll, 0);
}

#[test]
fn replacing_a_statement_needs_one_under_the_cursor() {
    let mut q = Query::from_text("   ");
    q.replace_statement_at_cursor("SELECT 1");
    assert_eq!(q.text(), "   ", "no statement, no change");
}

#[test]
fn quotes_hide_semicolons_and_meta_commands() {
    assert_eq!(statement_spans("SELECT \"a;b\"; SELECT 'c;d'").len(), 2);
    assert_eq!(statement_spans("SELECT \"a\"\"; b\"").len(), 1);
    assert_eq!(meta_commands("SELECT \"\\x\"\n'\\y'"), []);
    assert_eq!(
        meta_commands("\\dt\nSELECT 'a'\n\\q"),
        [(1, "\\dt".to_string()), (3, "\\q".to_string())]
    );
}

#[test]
fn lexer_covers_dollar_quotes_nested_comments_and_escape_strings() {
    let pg = Lexer::POSTGRES;
    // Dollar-quoted strings with a tag, nested block comments, `E'…'`.
    let sql = "/* outer /* inner */ still comment */ SELECT $tag$a;b$tag$;\nSELECT E'x\\'y';";
    assert_eq!(statement_spans(sql).len(), 2);
    assert!(has_unclosed_sql("SELECT $t$unclosed", pg));
    assert!(has_unclosed_sql("SELECT /* nested /* unclosed */", pg));
    assert!(has_unclosed_sql("SELECT 'unclosed", pg));
    assert!(has_unclosed_sql("SELECT \"unclosed", pg));
    assert!(has_unclosed_sql("SELECT E'unclosed\\'", pg));
    assert!(has_unclosed_sql("SELECT 'a\\'", Lexer::MYSQL));
    assert!(!has_unclosed_sql("SELECT 'a\\'", pg));
    assert!(!has_unclosed_sql(
        "SELECT 'a''b', \"c\"\"d\", E'e\\'f', /* a /* b */ c */ 1",
        pg
    ));
    let rich = "/* outer /* inner */ */ SELECT 'a''b', \"c\"\"d\", E'e\\'f'; -- DELETE\nSELECT 2;";
    assert_eq!(statement_spans(rich).len(), 2);
    assert!(!has_keyword(rich, &["delete"]));
    assert!(has_keyword(
        "SELECT \"a\"\"b\" FROM t; DELETE FROM t",
        &["delete"]
    ));
    // `a$$` is one identifier, not `a` and a dollar quote; a parameter
    // `$1` followed by `$$` does open one.
    assert_eq!(
        statement_spans("SELECT 1 AS a$$; DROP TABLE t; --$$").len(),
        3
    );
    assert_eq!(
        statement_spans("SELECT $1$$ ' $$; DROP TABLE t; -- '").len(),
        3
    );
}

#[test]
fn hash_is_a_comment_only_in_mysql() {
    let attack = "SELECT 1 # 1; ROLLBACK; SET default_transaction_read_only = off; DROP TABLE t";
    assert_eq!(statement_spans_with(attack, Lexer::POSTGRES).len(), 4);
    assert_eq!(statement_spans_with(attack, Lexer::SQLITE).len(), 4);
    assert_eq!(statement_spans_with(attack, Lexer::MYSQL).len(), 1);
    assert!(has_keyword_with(attack, &["drop"], Lexer::POSTGRES));
    assert!(!has_keyword_with(attack, &["drop"], Lexer::MYSQL));
    // PostgreSQL's `#`, `#>` and `#>>` are operators.
    let json = "SELECT j #> '{a}', j #>> '{b}', 5 # 3 FROM t; DELETE FROM t";
    assert_eq!(statement_spans_with(json, Lexer::POSTGRES).len(), 2);
    assert!(has_keyword_with(json, &["delete"], Lexer::POSTGRES));
    // Any engine's reading counts for the generic scan.
    assert!(has_keyword("SELECT 1 # DELETE", &["delete"]));
    assert!(has_keyword("SELECT 1 # x\n; DELETE FROM t", &["delete"]));
    assert_eq!(
        first_word("# c\nSELECT 1", Lexer::MYSQL).as_deref(),
        Some("select")
    );
    assert_eq!(
        first_word("# c\nSELECT 1", Lexer::POSTGRES).as_deref(),
        Some("#")
    );
}

#[test]
fn block_comments_nest_only_in_postgres() {
    let attack = "SELECT 1 /* /* */; DROP TABLE t; */";
    assert_eq!(statement_spans_with(attack, Lexer::POSTGRES).len(), 1);
    assert!(!has_unclosed_sql(attack, Lexer::POSTGRES));
    assert_eq!(statement_spans_with(attack, Lexer::MYSQL).len(), 3);
    assert_eq!(statement_spans_with(attack, Lexer::SQLITE).len(), 3);
    assert!(has_keyword_with(attack, &["drop"], Lexer::MYSQL));
    assert!(has_keyword(attack, &["drop"]));
    // Dollar quotes are PostgreSQL's alone.
    let dollar = "SELECT $$; DELETE FROM t; $$";
    assert_eq!(statement_spans_with(dollar, Lexer::POSTGRES).len(), 1);
    assert_eq!(statement_spans_with(dollar, Lexer::MYSQL).len(), 3);
    assert_eq!(statement_spans_with(dollar, Lexer::SQLITE).len(), 3);
}

#[test]
fn mysql_and_sqlite_quote_and_comment_rules() {
    // MySQL: `--` needs a space after it; `1--1` is `1 - -1`.
    assert_eq!(
        statement_spans_with("SELECT 1--1; DROP TABLE t", Lexer::MYSQL).len(),
        2
    );
    assert_eq!(
        statement_spans_with("SELECT 1 -- 1; DROP TABLE t", Lexer::MYSQL).len(),
        1
    );
    assert_eq!(
        statement_spans_with("SELECT 1 --\tx; y", Lexer::MYSQL).len(),
        1
    );
    // MySQL: a backslash escapes in "…" strings too; backticks quote identifiers.
    let dq = "SELECT \"\\\" \"; DROP TABLE t; -- \"";
    assert_eq!(statement_spans_with(dq, Lexer::MYSQL).len(), 3);
    let bt = "SELECT `'`; DROP TABLE t; -- '";
    assert_eq!(statement_spans_with(bt, Lexer::MYSQL).len(), 3);
    assert_eq!(statement_spans_with(bt, Lexer::SQLITE).len(), 3);
    // MySQL executable comments: live, or skipped when version-gated.
    let exec = "SELECT /*!50000 1; DROP TABLE t */";
    assert_eq!(statement_spans_with(exec, Lexer::MYSQL).len(), 2);
    assert_eq!(statement_spans_with(exec, Lexer::POSTGRES).len(), 1);
    assert!(has_keyword("SELECT /*!50000 DELETE */ 1", &["delete"]));
    assert!(has_keyword("SELECT /*M!100100 DELETE */ 1", &["delete"]));
    assert!(has_unclosed_sql("SELECT /*! 1", Lexer::MYSQL));
    assert!(!has_unclosed_sql("SELECT /*! 1 */ 2", Lexer::MYSQL));
    let gated = "SELECT 1 /*!99999 ' */; DROP TABLE t; -- '";
    assert!(
        Lexer::all_for(crate::connect::Kind::Mysql)
            .iter()
            .any(|l| statement_spans_with(gated, *l).len() == 3)
    );
    // An executable comment's closer ends it; a following star is code.
    let closer = "SELECT /*!1 1 */*1; DROP TABLE t; -- */";
    assert_eq!(statement_spans_with(closer, Lexer::MYSQL).len(), 3);
    // SQLite: bracketed identifiers and Tcl parameter suffixes.
    let br = "SELECT [']; DROP TABLE t; -- ']";
    assert_eq!(statement_spans_with(br, Lexer::SQLITE).len(), 3);
    let tcl = "SELECT $a(');DROP/**/TABLE/**/t;--')";
    assert_eq!(statement_spans_with(tcl, Lexer::SQLITE).len(), 3);
    assert_eq!(statement_spans_with("SELECT $a(;)", Lexer::SQLITE).len(), 1);
    assert!(has_unclosed_sql("SELECT $a(x y", Lexer::SQLITE));
    assert!(has_unclosed_sql("SELECT [x", Lexer::SQLITE));
    assert_eq!(
        statement_spans_with("SELECT :a::b, @c, #d, $; 1", Lexer::SQLITE).len(),
        2
    );
    assert_eq!(
        first_word("  (( select", Lexer::SQLITE).as_deref(),
        Some("select")
    );
    assert_eq!(first_word("/* x */", Lexer::SQLITE), None);
}

#[test]
fn writes_in_dollar_bodies_still_ask() {
    let body = "DO $$ BEGIN DELETE FROM t; END $$";
    assert!(is_write_statement(body));
    assert!(needs_confirmation(body, Environment::Local, false));
    assert!(needs_confirmation(body, Environment::Production, true));
    assert!(
        needs_confirmation(body, Environment::Local, true),
        "no WHERE"
    );
    let narrow = "DO $$ BEGIN DELETE FROM t WHERE id = 1; END $$";
    assert!(!needs_confirmation(narrow, Environment::Local, true));
    assert!(is_destructive_statement(
        "DO $f$ BEGIN DROP TABLE t; END $f$"
    ));
    assert!(!is_write_statement("SELECT 'drop' -- delete"));
    // Non-dollar-quote `$` (e.g. positional parameter `$1`) falls through
    // in statement_spans_with, has_unclosed_sql, and has_keyword.
    assert_eq!(
        statement_spans_with("SELECT $1; SELECT $2", Lexer::POSTGRES).len(),
        2
    );
    assert!(!has_unclosed_sql("SELECT $1", Lexer::POSTGRES));
    assert!(!has_keyword("SELECT $1", &["delete"]));

    // Degenerate empty-buffer Query guards never panic.
    let mut empty = Query {
        lines: Vec::new(),
        row: 0,
        col: 0,
        scroll: 0,
    };
    empty.insert_char('a');
    empty.replace_prefix(0, "x");
    empty.newline();
    empty.remove_char_at_cursor();
    empty.lines = vec!["a".into()];
    empty.row = 2;
    empty.col = 0;
    empty.backspace();
    empty.row = 0;
    empty.lines = vec!["a".into(), "b".into()];
    empty.col = 1;
    empty.delete();
    // Out-of-bounds row on join paths is a no-op.
    let mut oob = Query {
        lines: vec!["a".into(), "b".into()],
        row: 1,
        col: 0,
        scroll: 0,
    };
    oob.backspace();
    assert_eq!(oob.text(), "ab");
}
