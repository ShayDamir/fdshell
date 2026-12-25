#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::build;
use crate::parse::Stage;
use crate::parse::line::ParsedLine;
use sys::{Origin, Position, ScriptText};

fn text(bytes: &[u8]) -> ScriptText {
    ScriptText::new(
        sys::ShortCStr::from_vec(bytes.to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    )
}

fn build_line(line: &[u8], parsed: ParsedLine, tail_start: usize) -> ParsedLine {
    let t = text(line);
    build(&t, line, parsed, tail_start).unwrap()
}

#[test]
fn bracket_first_stage_keeps_its_text_and_body() {
    let parsed = build_line(b"[[ a ]] | cat", ParsedLine::TestCommand(text(b" a ")), 7);
    let ParsedLine::Pipeline(pipe) = parsed else {
        panic!("expected Pipeline");
    };
    assert_eq!(pipe.stages.len(), 2);
    let Stage::Block(first) = &pipe.stages[0] else {
        panic!("expected Block first stage");
    };
    assert_eq!(first.text.as_bytes().unwrap(), b"[[ a ]]");
    let Stage::Command(cmd, _) = &pipe.stages[1] else {
        panic!("expected Command second stage");
    };
    assert_eq!(cmd.command, c"cat".into());
}

#[test]
fn arith_first_stage_keeps_its_text_and_body() {
    let parsed = build_line(
        b"((1 + 2)) | cat",
        ParsedLine::ArithCommand(text(b"1 + 2")),
        9,
    );
    let ParsedLine::Pipeline(pipe) = parsed else {
        panic!("expected Pipeline");
    };
    assert_eq!(pipe.stages.len(), 2);
    let Stage::Block(first) = &pipe.stages[0] else {
        panic!("expected Block first stage");
    };
    assert_eq!(first.text.as_bytes().unwrap(), b"((1 + 2))");
}

#[test]
fn pipe_immediately_after_the_closer() {
    let parsed = build_line(b"[[ a ]]|cat", ParsedLine::TestCommand(text(b" a ")), 7);
    let ParsedLine::Pipeline(pipe) = parsed else {
        panic!("expected Pipeline");
    };
    assert_eq!(pipe.stages.len(), 2);
}

#[test]
fn multi_stage_tail_parses() {
    let parsed = build_line(
        b"[[ a ]] | cat | wc -l",
        ParsedLine::TestCommand(text(b" a ")),
        7,
    );
    let ParsedLine::Pipeline(pipe) = parsed else {
        panic!("expected Pipeline");
    };
    assert_eq!(pipe.stages.len(), 3);
}
