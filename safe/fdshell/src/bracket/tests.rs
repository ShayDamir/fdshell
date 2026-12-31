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
    let (arena, root) = parse(&lex(b" a ").unwrap()).unwrap();
    assert!(matches!(arena.get(root), Some(Node::Single(0))));
    let (arena, root) = parse(&lex(b" a && b || ! c ").unwrap()).unwrap();
    assert!(matches!(arena.get(root), Some(Node::Or(..))));
    let (arena, root) = parse(&lex(b" ( a == b ) ").unwrap()).unwrap();
    assert!(matches!(arena.get(root), Some(Node::Binary { .. })));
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

// The operator-spelling gate (task #756): a pattern operator is an operator
// only as an **operator word**, so a quoted `"="`/`"=="`/`"!="`/`"=~"` is an
// operand and the expression is the malformed one (bash: syntax error). The
// registry rows keep both spellings — `-eq` is an operand word, `<`/`>` an
// operator word.

#[test]
fn a_quoted_pattern_operator_is_an_operand() {
    for body in [
        " a \"=\" a ",
        " a \"==\" b ",
        " a \"!=\" b ",
        " a \"=~\" b ",
    ] {
        assert!(usage(body.as_bytes()), "expected {body:?} to be malformed");
    }
    // The unquoted spellings are still operators.
    assert!(!usage(b" a == b "));
    assert!(!usage(b" a != b "));
    assert!(!usage(b" a = b "));
    assert!(!usage(b" a =~ b "));
}

#[test]
fn the_registry_rows_keep_both_spellings() {
    assert!(!usage(b" a -eq b "));
    assert!(!usage(b" a < b "));
    assert!(!usage(b" a > b "));
    assert!(!usage(b" ( a == b ) "));
}
