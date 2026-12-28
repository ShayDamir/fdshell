#![allow(clippy::unwrap_used)]
use super::expand_alias;
use crate::state::ShellState;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use sys::fork_cell::ForkCell;
use sys::{Origin, Position, ScriptText, ShortCStr};

fn from(s: &str) -> ShortCStr {
    ShortCStr::from_vec(s.as_bytes().to_vec()).unwrap()
}

/// Expand `line` with the given `name=value` aliases and return the bytes.
fn run(line: &str, aliases: &[(&str, &str)]) -> Vec<u8> {
    let cell = ForkCell::new({
        let mut state = ShellState::new();
        for (k, v) in aliases {
            state.aliases.insert(from(k), from(v));
        }
        state
    });
    let text = ScriptText::new(from(line), Position::new(1, 1), Origin::Stdin);
    let out = expand_alias(&text, &cell).unwrap();
    out.as_bytes().unwrap().to_vec()
}

#[test]
fn shrinking_alias_replaces_word() {
    assert_eq!(run("ab now", &[("ab", "z")]), b"z now");
}

#[test]
fn empty_alias_removes_word() {
    assert_eq!(run("x now", &[("x", "")]), b" now");
}

#[test]
fn chained_shrinking_alias() {
    assert_eq!(run("a now", &[("a", "b"), ("b", "c")]), b"c now");
}

#[test]
fn chained_alias_grows_then_shrinks() {
    // `a` grows to `longname`, then shrinks to `x`: only the final value
    // lands, with the delta of the original word only.
    assert_eq!(
        run("a now", &[("a", "longname"), ("longname", "x")]),
        b"x now"
    );
    assert_eq!(
        run(
            "a | b",
            &[("a", "longname"), ("longname", "x"), ("b", "yy")]
        ),
        b"x | yy"
    );
}

#[test]
fn chained_alias_stops_at_a_reserved_word() {
    // `a` -> `if`: the chain stops at the reserved word and `if` stays.
    assert_eq!(run("a now", &[("a", "if")]), b"if now");
    assert_eq!(run("a now", &[("a", "bb"), ("bb", "done")]), b"done now");
}

#[test]
fn self_alias_is_capped_and_stable() {
    assert_eq!(run("a now", &[("a", "a")]), b"a now");
}

#[test]
fn chained_alias_stops_at_a_reserved_alias_target() {
    // `a` -> `if`, and `if` itself has an alias: the chain stops at the
    // reserved word, so the final value is `if`, not its alias.
    assert_eq!(run("a now", &[("a", "if"), ("if", "echo")]), b"if now");
}

#[test]
fn alias_chain_is_capped_at_sixteen_hops() {
    // a0 -> a1 -> ... -> a16 -> a17: the cap stops at a16.
    let owned: Vec<(String, String)> = (0..=16)
        .map(|n| (format!("a{n}"), format!("a{}", n + 1)))
        .collect();
    let aliases: Vec<(&str, &str)> = owned
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    assert_eq!(run("a0 now", &aliases), b"a16 now");
}

#[test]
fn shrink_shifts_later_pipeline_word() {
    assert_eq!(
        run("ls | grep x", &[("ls", "l"), ("grep", "g")]),
        b"l | g x"
    );
}

#[test]
fn alias_after_unspaced_pipe_keeps_preceding_text() {
    // The word before an unspaced `|` must survive: with a stale post-pipe
    // start span the replacement range swallowed `hi|` as well (the rewrite
    // produced `echo echo got`). The `|` byte is its own token and stays.
    assert_eq!(run("echo hi|g", &[("g", "echo got")]), b"echo hi|echo got");
}

#[test]
fn growing_alias_still_replaces_word() {
    assert_eq!(run("l now", &[("l", "ls")]), b"ls now");
}

#[test]
fn unrelated_word_unchanged() {
    assert_eq!(run("echo hi", &[("ab", "z")]), b"echo hi");
}

#[test]
fn drift_accumulates_across_three_positions() {
    assert_eq!(
        run("a | b | c", &[("a", "xx"), ("b", "yy"), ("c", "z")]),
        b"xx | yy | z"
    );
}

#[test]
fn partially_quoted_word_not_expanded() {
    assert_eq!(run("ab\"x\" now", &[("abx", "z")]), b"ab\"x\" now");
}

/// `function` is a reserved keyword word, so an alias never replaces it (as bash).
#[test]
fn function_keyword_is_reserved() {
    assert_eq!(
        run("function f now", &[("function", "echo")]),
        b"function f now"
    );
}

fn aliased_cell() -> ForkCell<ShellState> {
    ForkCell::new({
        let mut state = ShellState::new();
        state.aliases.insert(from("w"), from("v"));
        state
    })
}

#[test]
fn negative_offset_maps_to_never() {
    let mut cur = from("abc");
    let mut delta: isize = -20;
    assert!(
        super::expand_at::expand_at(&mut cur, &mut delta, from("w"), 5, 7, &aliased_cell())
            .is_err()
    );
}

#[test]
fn out_of_range_end_maps_to_never() {
    let mut cur = from("abc");
    let mut delta: isize = 0;
    assert!(
        super::expand_at::expand_at(&mut cur, &mut delta, from("w"), 1, 10, &aliased_cell())
            .is_err()
    );
}

/// A word written with a `'…'` span is quoted, so no alias is recognized in it
/// (task #141, as bash: `'ab'` after `alias ab=z` runs command `ab`).
#[test]
fn single_quoted_word_is_not_aliased() {
    assert_eq!(run("'ab' now", &[("ab", "z")]), b"'ab' now");
    // A span at the end of the word makes it partially quoted: not aliased.
    assert_eq!(run("ab'x' now", &[("abx", "z")]), b"ab'x' now");
    // The span's bytes are masked, not the letters outside it.
    assert_eq!(run("'q'ab now", &[("qab", "z")]), b"'q'ab now");
}

/// An alias body is spliced verbatim: a `'…'` span written in it keeps its
/// quote bytes here and is stripped later by word expansion.
#[test]
fn alias_body_keeps_its_span_verbatim() {
    assert_eq!(run("q now", &[("q", "echo a'b")]), b"echo a'b now");
}
