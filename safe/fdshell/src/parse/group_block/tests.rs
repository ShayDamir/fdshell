#![allow(clippy::unwrap_used)]
use crate::parse::Stage;
use crate::redirect::RedirectSource;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;
use sys::{Origin, Position, ScriptText, ShortCStr};

fn text(b: &[u8]) -> ScriptText {
    ScriptText::new(
        ShortCStr::from_vec(b.to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    )
}

fn cstr(s: &str) -> ShortCStr {
    ShortCStr::from_vec(s.as_bytes().to_vec()).unwrap()
}

fn group(b: &[u8]) -> crate::parse::group_block::GroupBlock {
    let tokens = crate::parse::token::tokenize_statement(b).unwrap();
    crate::parse::group_block::tokens_to_group(&tokens, &text(b)).unwrap()
}

fn parse_group(b: &[u8]) -> crate::parse::ParsedLine {
    crate::parse::parse(&text(b)).unwrap()
}

/// The parse error's display text, as the user sees it.
fn group_err(b: &[u8]) -> alloc::string::String {
    match crate::parse::parse(&text(b)) {
        Ok(_) => panic!("expected a parse error for {b:?}"),
        Err(e) => e.current_context().to_string(),
    }
}

/// `(fd, claimed bytes)` of each redirect of a parsed group: the here-family bodies
/// are what the tail's arms claim, so the rows that pin them read the bytes and not
/// just the count (`parse/group_block/tail/tests.rs::targets` is the tail's twin).
fn targets(g: &crate::parse::group_block::GroupBlock) -> Vec<(i32, Vec<u8>)> {
    g.redirects
        .iter()
        .map(|r| {
            let target = match &r.source {
                RedirectSource::HereDoc { body, .. }
                | RedirectSource::HereString { word: body, .. } => {
                    body.as_bytes().unwrap_or(&[]).to_vec()
                }
                other => panic!("not a here-family source: {other:?}"),
            };
            (r.export_to, target)
        })
        .collect()
}

/// The body is the text of the `compound_list` between the braces: the bracketing
/// `;`s are trimmed (`semi::trim_body`, the block-arm rule task #305 pins for the
/// definer), the words in between stay verbatim.
#[test]
fn body_span_is_byte_exact() {
    let g = group(b"{ echo a; }");
    assert!(g.body.data.eq_bytes(b"echo a"));
    assert!(g.redirects.is_empty());
    let g = group(b"  {  x=1; echo $x ;  }  ");
    assert!(g.body.data.eq_bytes(b"x=1; echo $x"));
    // Only the bracketing `;`s go: the `;` between two body statements stays.
    let g = group(b"{ echo a; echo b; }");
    assert!(g.body.data.eq_bytes(b"echo a; echo b"));
}

/// A newline before `}` is the `;` token the tokenizer emits for it, so it is the
/// bracketing terminator the trimmed body drops.
#[test]
fn newline_before_brace_is_the_semicolon() {
    let g = group(b"{ echo a\n}");
    assert!(g.body.data.eq_bytes(b"echo a"));
}

/// The closer must be preceded by a command-list terminator; the plain `&` is
/// one, and the body keeps it (task #354: the body's own scan makes the last
/// statement a background job).
#[test]
fn amp_before_brace_is_a_list_terminator() {
    let g = group(b"{ echo hi & }");
    assert!(g.body.data.eq_bytes(b"echo hi &"));
    assert!(g.redirects.is_empty());
    let g = group(b"{ echo a & echo b & }");
    assert!(g.body.data.eq_bytes(b"echo a & echo b &"));
}

/// The builder carries the group's **background** flag (task #188): the bare `&`
/// behind the closer sets it and nothing else does. The glued `}&` is split at the
/// brace by `split_close`, so the walk is handed a one-byte `&` token and the flag
/// fires there too — bash backgrounds both spellings.
#[test]
fn the_bare_ampersand_behind_the_closer_sets_the_flag() {
    let g = group(b"{ echo a; } &");
    assert!(g.background);
    assert!(g.body.data.eq_bytes(b"echo a"));
    assert!(g.redirects.is_empty());
    assert!(!group(b"{ echo a; }").background);
    assert!(group(b"{ echo a; }&").background);
    // The flag coexists with a tail redirect, in either written order.
    let g = group(b"{ echo a; } > out &");
    assert!(g.background);
    assert_eq!(g.redirects.len(), 1);
    let g = group(b"{ echo a; } & > out");
    assert!(g.background);
    assert_eq!(g.redirects.len(), 1);
}

/// The terminator after a **compound command** is optional (the rule task #301
/// measured; the group arm adopted it for task #425, reading the shared
/// closer-predecessor set through `comment::terminates_closer`): the body is the
/// whole compound, closer included — nothing brackets it for the `;` trim to take.
#[test]
fn a_compound_closer_before_the_brace_is_accepted() {
    for (script, body) in [
        (b"{ if :; then :; fi }".as_slice(), "if :; then :; fi"),
        (b"{ { echo n; } }", "{ echo n; }"),
        (b"{ ( : ) }", "( : )"),
        // The `;` before `done` is required here: the optional terminator is the
        // closer's own rule, and a *simple* command before `do`'s `done` needs it
        // (bash rejects `do : done` rc 2) — what the new rule decides is the
        // group's `}` standing straight behind `done`.
        (b"{ for i in a; do :; done }", "for i in a; do :; done"),
        (b"{ while false; do :; done }", "while false; do :; done"),
        (b"{ case x in x) : ;; esac }", "case x in x) : ;; esac"),
    ] {
        assert!(
            group(script).body.data.eq_bytes(body.as_bytes()),
            "{script:?}"
        );
    }
    // The closer keeps the group's own redirect.
    let g = group(b"{ if :; then :; fi } > out");
    assert!(g.body.data.eq_bytes(b"if :; then :; fi"));
    assert_eq!(g.redirects.len(), 1);
}

#[test]
fn empty_group_is_an_error() {
    assert_eq!(group_err(b"{ }"), "group is empty");
    assert_eq!(group_err(b"{ ; }"), "group is empty");
    assert_eq!(group_err(b"{ ; ; }"), "group is empty");
    // Task #189 moved this row: the closer of `{ …; }` is a **keyword**, so the
    // `}` of `{  2> out }` sits in argument position and no longer closes the
    // group — the group is simply unclosed (the row below keeps the real
    // closer-predecessor gate).
    assert_eq!(
        group_err(b"{  2> out }"),
        "group is missing a closing brace"
    );
    // The emptiness test is `semi::block_body`'s, run on the **trimmed** slice —
    // the block-arm helper every block body shares (task #315 moved the group to
    // it): a body of only bracketing `;`s is empty, and a body with one statement
    // keeps that statement.
    let g = group(b"{ ; echo a; }");
    assert!(g.body.data.eq_bytes(b"echo a"));
    // Task #423 flipped this row: a pair with kept content before it is the
    // rule's pair, not a trim — the same predicate the top level answers.
    assert_eq!(
        group_err(b"{ echo a ;; }"),
        "stray ';;' — it only separates 'case' clauses"
    );
}

/// The closer of a group is a **keyword**, so it only closes where the clause
/// rule allows one (task #189, POSIX #1.2): a `}` written as an argument is
/// word data and the group is left unclosed. The closer-predecessor gate
/// ([`super`] / task #425) still answers where the `}` **is** in command
/// position.
#[test]
fn missing_semicolon_before_brace_is_an_error() {
    assert_eq!(group_err(b"{ echo a }"), "group is missing a closing brace");
    // A quoted `"fi"` is word data (`keyword_word`'s raw-span gate), so the
    // `}` behind it is an argument too: bash rejects it rc 2, fdshell keeps the
    // parse error, and the message is the unclosed group's.
    assert_eq!(
        group_err(b"{ echo a; \"fi\" }"),
        "group is missing a closing brace"
    );
    // The nested group's `}` **is** in command position, so the closer-
    // predecessor gate answers here as before: bash rejects rc 2.
    assert_eq!(group_err(b"{ { echo a; }>out }"), "expected ';' before '}'");
}

#[test]
fn missing_closing_brace_is_an_error() {
    assert_eq!(group_err(b"{ echo a;"), "group is missing a closing brace");
    assert_eq!(
        group_err(b"{ { echo a; };"),
        "group is missing a closing brace"
    );
}

/// A here-doc inside the body keeps its body lines inside the span: the text
/// between the `<<` operator and the required `;` is part of the body
/// (**extension** mode — the multi-line group's regions are interleaved with its
/// own lines, so the verbatim slice covers them and the terminator stays).
#[test]
fn body_keeps_heredoc_body_lines() {
    let g = group(b"{ cat <<EOF\nhi\nEOF\n; }");
    assert!(g.body.data.eq_bytes(b"cat <<EOF\nhi\nEOF\n;"));
    assert!(g.redirects.is_empty());
}

/// A `;`-terminated here-doc in a **single-line** body is the append mode of the
/// block-region rule (task #315, the definer's shape of task #305): the stored
/// body is the operator line's bytes **plus** the claimed region, so the text the
/// group re-runs is a contiguous heredoc. The bracketing `;` is trimmed, so the
/// bytes are `cat <<T` + the region, never `cat <<T;` + the region.
#[test]
fn appended_region_travels_with_the_stored_body() {
    let g = group(b"{ cat <<T; }\nbody\nT");
    assert!(g.body.data.eq_bytes(b"cat <<T\nbody\nT"));
    assert!(g.redirects.is_empty());
    // Two operators, in operator order.
    let g = group(b"{ cat <<T; cat <<U; }\nbT\nT\nbU\nU");
    assert!(g.body.data.eq_bytes(b"cat <<T; cat <<U\nbT\nT\nbU\nU"));
    // The text carries no body lines: the operator's region is the empty
    // end-of-file one (task #364), the tail is untouched, and the stored body is
    // the trimmed slice plus the region — a text the parse layer decides for:
    // empty body, warning, rc 0 (bash warns and runs, measured 2026-10-29).
    let g = group(b"{ cat <<T; }");
    assert!(g.body.data.eq_bytes(b"cat <<T\n"));
    assert!(g.redirects.is_empty());
}

/// The tail filter: the appended region's **terminator** word stays a token
/// (`tokenize_statement` blanks a body region's words and not a terminator's,
/// task #266), so the tail analysis must not read it as a group tail word. A
/// redirection the group's own text wrote after `}` stays, and with no appended
/// region the tail is untouched (every pinned tail message byte-ident). The pipe is
/// not one of the pinned messages any more: task #186 made the group a pipeline
/// stage, so the text parses as a pipeline and the group's body keeps its region.
/// The `&` is written **before** the append's newline, so it reaches the walk and
/// becomes the group's background flag (task #188) — the group still parses.
#[test]
fn appended_heredoc_structure_is_not_a_tail_word() {
    // The delimiter word and the newlines around the region are cut.
    let g = group(b"{ cat <<T; }\nbody\nT");
    assert!(g.redirects.is_empty());
    // A tail redirect starts before the appended newline, so it survives.
    let g = group(b"{ cat <<T; } > out\nbody\nT");
    assert_eq!(g.redirects.len(), 1);
    // The group is stage 0 and `cat` stage 1: the split sits **outside** the braces,
    // and the here-doc region still belongs to the group's own `cat <<T`.
    let parsed = parse_group(b"{ cat <<T; } | cat\nbody\nT");
    let crate::parse::ParsedLine::Pipeline(pipe) = parsed else {
        panic!("a group is a pipeline stage now");
    };
    assert!(matches!(pipe.stages.first(), Some(Stage::Block(_))));
    assert!(matches!(pipe.stages.get(1), Some(Stage::Command(_, _))));
    // The `&` written **before** the append's newline reaches the walk, so it is
    // the background flag (task #188) and the group parses: the `&` rides ahead of
    // the appended newline, and the region's structure stays cut.
    let g = group(b"{ cat <<T; } &\nbody\nT");
    assert!(g.background);
    assert!(g.body.data.eq_bytes(b"cat <<T\nbody\nT"));
    assert!(g.redirects.is_empty());
    // Two operators on one physical line, in the global per-line order: the **body**
    // slice claims the first region (its bytes travel inside the stored body, the
    // rule task #315 pins), and the tail's arm claims the second — the claim and the
    // cut stay disjoint, so the delimiter words behind the append never reach the
    // walk as tail words (task #187 flipped this row from the deleted
    // `here-doc on a group is not supported` message to the parse it now gives).
    let g = group(b"{ cat <<T; } <<EOF\nbody\nT\nEOF");
    assert!(g.body.data.eq_bytes(b"cat <<T\nbody\nT\n"));
    // The tail's operator is the line's **second** one, so it claims the second
    // region — the `EOF` line, which is its own delimiter line, so its body is
    // empty. A claim shifted by one hands the tail `body` and the body's own `cat`
    // the empty one (the same pair `parse/block_tail/heredoc/tests.rs` pins at the
    // keyword block).
    assert_eq!(targets(&g), vec![(0, vec![])]);
    // No region at all: the tail words are the group's own text.
    assert_eq!(
        group_err(b"{ echo a; } b"),
        "group: unexpected word after '}'"
    );
}

/// A head here-doc written **before** the stage group is the line's layout, not
/// the slice's claim (task #710): the tail cut keys on the line's regions, so
/// the structure behind `}` is cut and the group parses as a pipeline stage —
/// the head-only row, at bash parity (`tests/group.rs`). The tail here-doc on
/// the same line keeps its own region: the cut removes the structure behind
/// `}` and the tail's arm claims the body the tail operator wrote.
#[test]
fn a_head_heredoc_before_a_stage_group_parses() {
    let parsed = parse_group(b"echo x <<A | { cat; }\nAAA\nA\n");
    let crate::parse::ParsedLine::Pipeline(pipe) = parsed else {
        panic!("a group is a pipeline stage");
    };
    assert!(matches!(pipe.stages.first(), Some(Stage::Command(_, _))));
    let Some(Stage::Block(stage)) = pipe.stages.get(1) else {
        panic!("the group is stage 1");
    };
    let crate::parse::ParsedLine::Group(g) = &stage.parsed else {
        panic!("the stage is a group");
    };
    assert!(g.body.data.eq_bytes(b"cat"));
    assert!(g.redirects.is_empty());
    // The tail here-doc wins the group's stdin (the measured value): the group
    // stage carries the tail operator's region — the head operator's stays
    // stage 1's.
    let parsed = parse_group(b"echo x <<A | { cat; } <<T\nAAA\nA\nTTT\nT\n");
    let crate::parse::ParsedLine::Pipeline(pipe) = parsed else {
        panic!("a group is a pipeline stage");
    };
    let Some(Stage::Block(stage)) = pipe.stages.get(1) else {
        panic!("the group is stage 1");
    };
    let crate::parse::ParsedLine::Group(g) = &stage.parsed else {
        panic!("the stage is a group");
    };
    assert_eq!(targets(g), vec![(0, b"TTT\n".to_vec())]);
}

/// A nested group nets out of the brace depth, so the outer body is the whole
/// inner text and the closer is the outer `}`.
#[test]
fn nested_group_bodies() {
    let g = group(b"{ { echo n; }; }");
    assert!(g.body.data.eq_bytes(b"{ echo n; }"));
    let g = group(b"{ echo a; { echo b; }; }");
    assert!(g.body.data.eq_bytes(b"echo a; { echo b; }"));
}

/// `;` chains inside the body survive, and `&&` / `||` at the statement level
/// split before the group is parsed, so the group text carries no operator.
#[test]
fn parse_end_to_end_is_a_group() {
    let parsed = parse_group(b"{ x=1; echo $x; }");
    let crate::parse::ParsedLine::Group(g) = parsed else {
        panic!("expected Group");
    };
    assert!(g.body.data.eq_bytes(b"x=1; echo $x"));
    assert!(matches!(
        parse_group(b"{ echo a; } > out"),
        crate::parse::ParsedLine::Group(_)
    ));
}

/// A top-level literal brace word is not a group: `echo {` and `echo }` stay
/// commands, and `{}` / `{echo` are ordinary words.
#[test]
fn brace_words_are_not_groups() {
    assert!(!matches!(
        parse_group(b"echo {"),
        crate::parse::ParsedLine::Group(_)
    ));
    assert!(!matches!(
        parse_group(b"echo }"),
        crate::parse::ParsedLine::Group(_)
    ));
    assert!(!matches!(
        parse_group(b"{}; echo hi"),
        crate::parse::ParsedLine::Group(_)
    ));
    assert!(!matches!(
        parse_group(b"{echo hi; }"),
        crate::parse::ParsedLine::Group(_)
    ));
    // `{;` is split by the tokenizer into the words `{` and `;`, so only the
    // segment scanner's opener rule can keep it a command word (the scan-level
    // pins are in `segment/group/tests.rs` and `tests/group.rs`).
}
