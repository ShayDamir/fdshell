#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
//! Unit pins for the splitter (task #186): a **group** stage is one unit — the
//! pipes written inside its braces are the body's own, and only a pipe behind the
//! closing brace separates stages. The stage's text is the group span, so the stage
//! keeps the braces and the forked child re-enters the interpreter on it. The word
//! rule in front of the group-closer search is the shared quoted-span gate, so a
//! quoted `"{"` opens no span, and the ONE pipe-token rule still decides every split.

use crate::parse::{ParsedLine, Stage};
use crate::parse::{parse, word_quoted::keyword_word};
use alloc::vec::Vec;
use sys::{Origin, Position, ScriptText};

fn stext(bytes: &[u8]) -> ScriptText {
    ScriptText::new(
        sys::ShortCStr::from_vec(bytes.to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    )
}

/// The stage texts of the pipeline `line`.
fn split(line: &[u8]) -> Vec<Vec<u8>> {
    let ParsedLine::Pipeline(pipe) = parse(&stext(line)).unwrap() else {
        panic!("{line:?}: expected a pipeline");
    };
    pipe.stages
        .iter()
        .map(|stage| stage.text().as_bytes().unwrap().to_vec())
        .collect()
}

/// The single-pipe splits stay what they always were: one pipe byte, two stages,
/// each carrying its own text — spaced, and glued on either side of the pipe.
#[test]
fn a_pipe_behind_a_group_closer_splits_the_stages() {
    assert_eq!(
        split(b"{ echo a; } | cat"),
        [b"{ echo a; }".to_vec(), b"cat".to_vec()]
    );
    assert_eq!(
        split(b"cat | { echo b; }"),
        [b"cat".to_vec(), b"{ echo b; }".to_vec()]
    );
    assert_eq!(
        split(b"{ echo a; }|cat"),
        [b"{ echo a; }".to_vec(), b"cat".to_vec()]
    );
    assert_eq!(
        split(b"cat|{ echo b; }"),
        [b"cat".to_vec(), b"{ echo b; }".to_vec()]
    );
}

/// A pipe **inside** a stage group is the body's own, so it never separates stages:
/// the group is one unit from its `{` to its closing brace. Both orders — a group
/// stage behind a pipe, and a group statement whose pipe is behind the closer.
#[test]
fn a_pipe_inside_a_stage_group_is_not_a_boundary() {
    assert_eq!(
        split(b"echo a | { echo b | cat; }"),
        [b"echo a".to_vec(), b"{ echo b | cat; }".to_vec()]
    );
    assert_eq!(
        split(b"{ echo a | cat; } | wc -l"),
        [b"{ echo a | cat; }".to_vec(), b"wc -l".to_vec()]
    );
    // A nested group keeps its pipes inside too, and the outer split is the pipe
    // behind the *outer* closer.
    assert_eq!(
        split(b"echo a | { { echo b | cat; }; } | cat"),
        [
            b"echo a".to_vec(),
            b"{ { echo b | cat; }; }".to_vec(),
            b"cat".to_vec()
        ]
    );
}

/// The span rule reads the group word through the shared quoted-span gate: a quoted
/// `"{"` is an argument word and opens no span, so its pipes split as usual — and a
/// quoted `"|"` stays word data on both sides of a group stage.
#[test]
fn a_quoted_brace_word_opens_no_span_and_a_quoted_pipe_stays_word_data() {
    assert_eq!(
        split(b"cat \"|\" | { echo b; }"),
        [b"cat \"|\"".to_vec(), b"{ echo b; }".to_vec()]
    );
    assert_eq!(
        split(b"{ echo a; } | cat \"|\" | cat"),
        [
            b"{ echo a; }".to_vec(),
            b"cat \"|\"".to_vec(),
            b"cat".to_vec()
        ]
    );
    assert!(keyword_word(
        &crate::parse::token::tokenize_statement(b"{ echo b; }").unwrap()[0],
        b"{ echo b; }".as_slice(),
        b"{"
    ));
    assert!(!keyword_word(
        &crate::parse::token::tokenize_statement(b"\"{\" echo b; }").unwrap()[0],
        b"\"{\" echo b; }".as_slice(),
        b"{"
    ));
}

/// A group stage keeps its own tail redirection on the stage's text, and the parse
/// gives the stage the parsed group with it — the child applies it in the fork.
#[test]
fn a_group_stage_keeps_its_own_tail_redirect() {
    assert_eq!(
        split(b"echo a | { cat; } > out | cat"),
        [
            b"echo a".to_vec(),
            b"{ cat; } > out".to_vec(),
            b"cat".to_vec()
        ]
    );
    let ParsedLine::Pipeline(pipe) = parse(&stext(b"echo a | { cat; } > out")).unwrap() else {
        panic!("a group stage is a pipeline");
    };
    assert_eq!(pipe.stages.len(), 2);
    let Stage::Block(block) = pipe.stages.get(1).unwrap() else {
        panic!("the group stage is a block stage");
    };
    assert_eq!(block.text.as_bytes().unwrap(), b"{ cat; } > out");
    let ParsedLine::Group(group) = &block.parsed else {
        panic!("the stage parses as a group");
    };
    assert_eq!(group.body.as_bytes().unwrap(), b"cat");
    assert_eq!(group.redirects.len(), 1);
}

/// The subshell stage splits the same way (task #749): the pipe behind the `)`
/// is the split, a pipe inside the parens is the stage's own, and the stage's
/// text keeps the parens — the forked child re-enters the interpreter on it.
#[test]
fn a_pipe_behind_a_subshell_closer_splits_the_stages() {
    assert_eq!(
        split(b"( echo a ) | cat"),
        [b"( echo a )".to_vec(), b"cat".to_vec()]
    );
    assert_eq!(
        split(b"cat | ( echo b )"),
        [b"cat".to_vec(), b"( echo b )".to_vec()]
    );
    assert_eq!(
        split(b"( echo a | cat ) | wc -l"),
        [b"( echo a | cat )".to_vec(), b"wc -l".to_vec()]
    );
}

/// The `(` arm of the gate (task #749), asked directly: a subshell stage is one
/// unit from its `(` to its `)` — no at the stage start, yes inside the parens,
/// no past the closer — and a quoted `"("` opener is declined by the shared
/// quoted-span gate, so even a closer behind the pipe leaves the pipe a split.
#[test]
fn the_gate_answers_no_at_the_stage_start_and_yes_inside_the_parens() {
    let line = b"( echo a | cat ) | wc -l";
    let raw = crate::parse::token::tokenize_statement(line).unwrap();
    assert!(
        !super::inside_stage_text(&raw, line, 0, 0),
        "the opener word"
    );
    assert!(
        super::inside_stage_text(&raw, line, 0, 3),
        "a pipe inside the parens is the stage's own"
    );
    assert!(
        !super::inside_stage_text(&raw, line, 0, 6),
        "the pipe behind the closer is a split"
    );
    assert!(
        !super::inside_stage_text(&raw, line, 6, 6),
        "a stage that starts on the pipe is its own first word"
    );
    let line = b"\"(\" | cat )";
    let raw = crate::parse::token::tokenize_statement(line).unwrap();
    assert!(
        !super::inside_stage_text(&raw, line, 0, 1),
        "a quoted `(` opens no span"
    );
}

/// The splitter's own gate, asked **directly**: a token at the stage's own start is
/// that stage's first word, so it is never "the stage's own text" — the walk to the
/// closing brace is not consulted there, and a pipe written at a stage's start stays
/// the splitter's `unexpected pipe`. One step inside the braces the answer flips: the
/// gate exists for exactly that case, and the caller's `pipe_token_span` guard can
/// never show it on its own.
#[test]
fn the_gate_answers_no_at_the_stage_start_and_yes_inside_the_braces() {
    let line = b"{ echo a; } | cat";
    let raw = crate::parse::token::tokenize_statement(line).unwrap();
    assert!(
        !super::inside_stage_text(&raw, line, 0, 0),
        "the opener word"
    );
    assert!(
        !super::inside_stage_text(&raw, line, 0, 5),
        "the pipe behind the closer is a split"
    );
    let line = b"{ echo a | cat; }";
    let raw = crate::parse::token::tokenize_statement(line).unwrap();
    assert!(
        super::inside_stage_text(&raw, line, 0, 3),
        "a pipe inside the braces is the body's own"
    );
    assert!(
        !super::inside_stage_text(&raw, line, 3, 3),
        "a stage that starts on the pipe is its own first word"
    );
}
