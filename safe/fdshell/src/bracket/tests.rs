//! Unit tests for the `[[ … ]]` body lexer and grammar. The end-to-end rows
//! (the plan's §2 table, through `run_one`) live in `src/tests/bracket.rs`;
//! these pin the two halves that need no shell state.

#![allow(clippy::unwrap_used)]

use alloc::vec;
use alloc::vec::Vec;

use super::lex::{Item, lex};
use super::parse::{Node, parse};
use crate::error::cmd::CmdError;
use sys::ShortCStr;

fn ops(body: &[u8]) -> Vec<&'static [u8]> {
    lex(body)
        .unwrap()
        .iter()
        .filter_map(|item| match item {
            Item::Op(op) => Some(*op),
            Item::Word(_) => None,
        })
        .collect()
}

fn words(body: &[u8]) -> Vec<ShortCStr> {
    lex(body)
        .unwrap()
        .iter()
        .filter_map(|item| match item {
            Item::Word(token) => Some(token.word.clone()),
            Item::Op(_) => None,
        })
        .collect()
}

fn usage(body: &[u8]) -> bool {
    parse(&lex(body).unwrap())
        .err()
        .is_some_and(|e| matches!(e.current_context(), CmdError::BracketUsage))
}

#[test]
fn operator_words_are_ops_and_primaries_are_words() {
    let want: Vec<&[u8]> = vec![b"&&", b"||", b"!", b"==", b"!=", b"=", b"=~", b"<", b">"];
    assert_eq!(ops(b" a && b || ! c == d != e = f =~ g < h > i"), want);
    assert_eq!(
        words(b" -e -eq -fdsize+3 a"),
        vec![
            c"-e".into(),
            c"-eq".into(),
            c"-fdsize+3".into(),
            c"a".into()
        ]
    );
}

#[test]
fn a_quoted_operator_spelling_is_a_word() {
    assert!(ops(b" \"==\" a ").is_empty());
    assert_eq!(words(b" \"==\" a "), vec![c"==".into(), c"a".into()]);
}

#[test]
fn a_group_is_two_paren_ops() {
    let want: Vec<&[u8]> = vec![b"(", b")"];
    assert_eq!(ops(b" ( a ) "), want);
}

#[test]
fn a_pipe_is_a_word_and_a_double_pipe_is_an_op() {
    assert!(ops(b" a | b ").is_empty());
    let want: Vec<&[u8]> = vec![b"||"];
    assert_eq!(ops(b" a || b "), want);
}

#[test]
fn a_semicolon_is_a_word_the_grammar_refuses() {
    assert_eq!(
        words(b" a ; b "),
        vec![c"a".into(), c";".into(), c"b".into()]
    );
    assert!(usage(b" a ; b "));
}

#[test]
fn the_shapes_the_grammar_builds() {
    assert!(matches!(
        parse(&lex(b" a ").unwrap()).unwrap(),
        Node::Single(0)
    ));
    assert!(matches!(
        parse(&lex(b" a && b || ! c ").unwrap()).unwrap(),
        Node::Or(..)
    ));
    assert!(matches!(
        parse(&lex(b" ( a == b ) ").unwrap()).unwrap(),
        Node::Binary { .. }
    ));
}

#[test]
fn malformed_expressions_report_usage() {
    for body in ["", " a b ", " && a ", " ( a ", " a ) ", " a -eq ", " -a a "] {
        assert!(
            usage(body.as_bytes()),
            "expected a usage error for {body:?}"
        );
    }
}
