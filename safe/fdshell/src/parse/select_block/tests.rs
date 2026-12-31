#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
//! Parse pins of the `select` block (task #870): the head's name and `in`
//! rules, the word list, and the `do`/`done` tail — measured against bash
//! 5.3.20.

use super::*;
use crate::parse::ParsedLine;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use sys::{Origin, Position, ScriptText};

fn stext(bytes: &[u8]) -> ScriptText {
    ScriptText::new(
        sys::ShortCStr::from_vec(bytes.to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    )
}

/// Parse a whole statement, expecting the `select` form.
fn select_block(line: &[u8]) -> SelectBlock {
    match crate::parse::parse(&stext(line)).unwrap() {
        ParsedLine::Select(block) => block,
        _ => panic!("not a select statement: {line:?}"),
    }
}

/// The statement's parse-error message.
fn parse_err(line: &[u8]) -> String {
    crate::parse::parse(&stext(line))
        .err()
        .unwrap()
        .current_context()
        .to_string()
}

#[test]
fn the_head_and_word_list_parse() {
    let b = select_block(b"select x in a b c; do echo $x; done");
    assert_eq!(b.var, c"x".into());
    assert_eq!(b.words, vec![c"a".into(), c"b".into(), c"c".into()]);
    assert_eq!(b.body.data, c"echo $x".into());
    assert!(!b.words_default_to_positional);
}

#[test]
fn a_clause_without_in_has_no_words_and_the_default_flag() {
    for (line, name) in [
        (b"select i; do echo x; done".as_slice(), b"i".as_slice()),
        (b"select i\ndo echo x; done".as_slice(), b"i".as_slice()),
        (b"select in; do echo x; done".as_slice(), b"in".as_slice()),
        (b"select fi; do echo x; done".as_slice(), b"fi".as_slice()),
        (b"select do; do echo x; done".as_slice(), b"do".as_slice()),
        (b"select i do echo x; done".as_slice(), b"i".as_slice()),
    ] {
        let b = select_block(line);
        assert!(b.words_default_to_positional, "{line:?}");
        assert!(b.words.is_empty(), "{line:?}");
        assert!(b.var.eq_bytes(name), "{line:?}");
        assert_eq!(b.body.data, c"echo x".into(), "{line:?}");
    }
}

#[test]
fn the_in_form_still_distinguishes_an_empty_list() {
    let b = select_block(b"select i in; do echo a; done");
    assert!(!b.words_default_to_positional);
    assert!(b.words.is_empty());
    assert_eq!(b.var, c"i".into());
    assert_eq!(b.body.data, c"echo a".into());
}

#[test]
fn a_word_where_the_optional_in_belongs_stays_the_heads_error() {
    for line in [
        b"select i \"in\"; do echo x; done".as_slice(),
        b"select i \"in\" a; do echo x; done".as_slice(),
        b"select i \";\"; do echo x; done".as_slice(),
        b"select i \"do\" do echo x; done".as_slice(),
        b"select i 1 2 do echo x; done".as_slice(),
    ] {
        assert_eq!(parse_err(line), "expected 'in'", "{line:?}: bash rc 2");
    }
}

#[test]
fn a_closer_shaped_name_is_the_name() {
    let b = select_block(b"select done in a; do echo x; done");
    assert!(b.var.eq_bytes(b"done"));
    assert_eq!(b.words, vec![c"a".into()]);
    assert!(!b.words_default_to_positional);
    let b = select_block(b"select done; do echo x; done");
    assert!(b.var.eq_bytes(b"done"));
    assert!(b.words_default_to_positional);
}

#[test]
fn the_name_slot_judges_the_word_as_written() {
    for (line, name) in [
        (b"select xy in a; do :; done".as_slice(), b"xy".as_slice()),
        (b"select x_1 in a; do :; done".as_slice(), b"x_1".as_slice()),
        (b"select _x in a; do :; done".as_slice(), b"_x".as_slice()),
        (b"select if in a; do :; done".as_slice(), b"if".as_slice()),
        (b"select & in a; do :; done".as_slice(), b"&".as_slice()),
    ] {
        assert!(
            select_block(line).var.eq_bytes(name),
            "{line:?} names {name:?}"
        );
    }
    for (line, word) in [
        (b"select \"xy\" in a; do :; done".as_slice(), "\"xy\""),
        (b"select 'xy' in a; do :; done".as_slice(), "'xy'"),
        (b"select x\\y in a; do :; done".as_slice(), "x\\y"),
        (b"select x-y in a; do :; done".as_slice(), "x-y"),
        (b"select 1abc in a; do :; done".as_slice(), "1abc"),
        (b"select \"\" in a; do :; done".as_slice(), "\"\""),
    ] {
        assert_eq!(
            parse_err(line),
            format!(
                "'{word}' is not a valid identifier (a select-variable name is letters, \
                 digits and underscore, not starting with a digit)"
            ),
            "{line:?}"
        );
    }
}

/// A `%fd` name is a `for`-only spelling: `select`'s name slot rejects it
/// like any other non-identifier, because the `%` namespace owns no select
/// variable (the shared `name_slot` check's `allow_fd_array` flag).
#[test]
fn a_percent_fd_name_is_rejected() {
    assert_eq!(
        parse_err(b"select %x in a; do :; done"),
        "'%x' is not a valid identifier (a select-variable name is letters, \
         digits and underscore, not starting with a digit)"
    );
}

#[test]
fn a_semicolon_slot_parses_like_for() {
    // The house leniency `for; do` already has (the `;` token is a slot
    // word, never the missing-name error): the clause parses with var `;`.
    let b = select_block(b"select; do echo x; done");
    assert_eq!(b.var, c";".into());
    assert!(b.words_default_to_positional);
}

#[test]
fn an_operator_word_in_the_word_list_is_a_parse_error() {
    for line in [
        b"select x in 1 & ; do echo x; done".as_slice(),
        b"select x in 1 && ; do echo x; done".as_slice(),
        b"select x in 1 | ; do echo x; done".as_slice(),
        b"select x in 1 ; 2; do echo x; done".as_slice(),
        b"select x in (a); do echo x; done".as_slice(),
    ] {
        assert_eq!(parse_err(line), "expected 'do'", "{line:?}: bash rc 2");
    }
}

#[test]
fn a_quoted_operator_word_in_the_word_list_stays_a_word() {
    let b = select_block(b"select x in \"&\" ; do echo x; done");
    assert_eq!(b.words, vec![c"&".into()]);
    let b = select_block(b"select x in \\& ; do echo x; done");
    assert_eq!(b.words, vec![c"\\&".into()]);
}

#[test]
fn the_terminator_run_before_the_do_belongs_to_the_word_list() {
    for line in [
        b"select x in 1 2 ;\ndo echo a; done".as_slice(),
        b"select x in 1 2;\ndo echo a; done".as_slice(),
        b"select x in 1 2\n\ndo echo a; done".as_slice(),
    ] {
        let b = select_block(line);
        assert_eq!(b.words, vec![c"1".into(), c"2".into()], "{line:?}");
        assert_eq!(b.body.data, c"echo a".into(), "{line:?}");
    }
}

#[test]
fn the_tail_rules_are_the_for_forms() {
    assert_eq!(parse_err(b"select x in a; do echo a;"), "expected 'done'");
    assert_eq!(
        parse_err(b"select x in a; do done"),
        "expected ';' before 'done'"
    );
    assert_eq!(parse_err(b"select x in a; do; done"), "'do' body is empty");
    assert_eq!(parse_err(b"select x in a; echo a; done"), "expected 'do'");
}

#[test]
fn a_done_word_in_the_word_list_is_a_word() {
    let b = select_block(b"select x in done; do echo x; done");
    assert_eq!(b.words, vec![c"done".into()]);
}

#[test]
fn the_redirect_after_done_is_the_blocks() {
    let b = select_block(b"select x in a; do echo x; done > f");
    assert_eq!(b.redirects.len(), 1);
}

#[test]
fn a_quoted_select_is_a_command_word() {
    assert!(matches!(
        crate::parse::parse(&stext(b"'select' x in a; do :; done")).unwrap(),
        ParsedLine::Cmd(_)
    ));
}
