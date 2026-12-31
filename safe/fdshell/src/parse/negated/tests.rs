#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::*;
use crate::error::parse::ParseError;
use alloc::vec::Vec;
use error_stack::Report;
use sys::{Origin, Position, ScriptText};

fn stext(bytes: &[u8]) -> ScriptText {
    ScriptText::new(
        sys::ShortCStr::from_vec(bytes.to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    )
}

fn parse(line: &[u8]) -> Result<ParsedLine, Report<ParseError>> {
    super::super::parse(&stext(line))
}

/// The inner statement's shape, owned so the parse result can drop.
#[derive(Debug, PartialEq, Eq)]
enum Inner {
    Cmd,
    Pipeline(usize),
    TestCommand,
    ArithCommand,
    If,
    Group,
    Subshell,
    Time,
    AssignStr,
    Unset,
    Umask,
    None,
}

/// The `Negated` a line parses to, panicking when it is anything else:
/// `(inner shape, negation flag, inner text bytes)`.
fn negated_parse(line: &[u8]) -> (Inner, bool, Vec<u8>) {
    let ParsedLine::Negated {
        inner,
        inner_text,
        negated: flag,
    } = parse(line).unwrap()
    else {
        panic!("{line:?}: expected a Negated wrapper");
    };
    let shape = match inner.as_deref() {
        None => Inner::None,
        Some(ParsedLine::Cmd(_)) => Inner::Cmd,
        Some(ParsedLine::Pipeline(pipe)) => Inner::Pipeline(pipe.stages.len()),
        Some(ParsedLine::TestCommand(_)) => Inner::TestCommand,
        Some(ParsedLine::ArithCommand(_)) => Inner::ArithCommand,
        Some(ParsedLine::If(_)) => Inner::If,
        Some(ParsedLine::Group(_)) => Inner::Group,
        Some(ParsedLine::Subshell(_)) => Inner::Subshell,
        Some(ParsedLine::Time(_)) => Inner::Time,
        Some(ParsedLine::AssignStr(_)) => Inner::AssignStr,
        Some(ParsedLine::Unset { .. }) => Inner::Unset,
        Some(ParsedLine::Umask { .. }) => Inner::Umask,
        Some(_) => panic!("{line:?}: unexpected inner shape"),
    };
    (shape, flag, inner_text.as_bytes().unwrap().to_vec())
}

#[test]
fn single_bang_wraps_a_command() {
    let (inner, flag, text) = negated_parse(b"! true");
    assert!(flag);
    assert_eq!(inner, Inner::Cmd);
    assert_eq!(text, b"true");
}

#[test]
fn bang_run_parity_is_the_negation_flag() {
    assert!(!negated_parse(b"! ! true").1);
    assert!(negated_parse(b"! ! ! false").1);
    assert!(!negated_parse(b"! ! ! ! true").1);
    // Whitespace between the bangs is not part of the inner text.
    assert_eq!(negated_parse(b"!  !  true").2, b"true");
}

#[test]
fn bang_wraps_a_pipeline_whole() {
    let (inner, flag, _) = negated_parse(b"! false | true");
    assert!(flag);
    assert_eq!(inner, Inner::Pipeline(2));
}

#[test]
fn bang_wraps_test_and_arith_commands() {
    // The pre-tokenize arms must not claim these bare (task #96).
    assert_eq!(negated_parse(b"! [[ a == a ]]").0, Inner::TestCommand);
    assert_eq!(negated_parse(b"! ((1))").0, Inner::ArithCommand);
}

#[test]
fn bang_wraps_blocks_and_prefix_statements() {
    assert_eq!(negated_parse(b"! if true; then :; fi").0, Inner::If);
    assert_eq!(negated_parse(b"! { true; }").0, Inner::Group);
    assert_eq!(negated_parse(b"! (false)").0, Inner::Subshell);
    assert_eq!(negated_parse(b"! time false").0, Inner::Time);
    assert_eq!(negated_parse(b"! time ! false").0, Inner::Time);
}

#[test]
fn bang_wraps_assignment_and_unset() {
    assert_eq!(negated_parse(b"! x=1").0, Inner::AssignStr);
    assert_eq!(negated_parse(b"! unset foo").0, Inner::Unset);
    assert_eq!(negated_parse(b"! umask").0, Inner::Umask);
}

#[test]
fn glued_and_quoted_bang_is_word_data() {
    // `!true` is a command name, `"!"` a quoted word, `\!` an escaped word,
    // `![[` a glued name: none is a negation.
    for line in [
        b"!true".as_slice(),
        b"\"!\" true",
        b"\\! true",
        b"![[ a == a ]]",
    ] {
        assert!(
            !matches!(parse(line).unwrap(), ParsedLine::Negated { .. }),
            "{line:?} is word data"
        );
    }
}

#[test]
fn bang_before_a_pipe_is_a_parse_error() {
    // The remainder `| true` has no command before the pipe.
    assert!(parse(b"! | true").is_err());
}

#[test]
fn bare_bang_has_no_inner_statement() {
    assert_eq!(negated_parse(b"!").0, Inner::None);
    assert!(negated_parse(b"!").1);
    assert_eq!(negated_parse(b"! !").0, Inner::None);
    assert!(!negated_parse(b"! !").1);
    assert_eq!(negated_parse(b"!   ").0, Inner::None);
}

#[test]
fn bang_prefix_standalone_gate() {
    assert_eq!(bang_prefix(b"! true"), Some((1, 2)));
    assert_eq!(bang_prefix(b"  !  ! false"), Some((2, 7)));
    assert_eq!(bang_prefix(b"!;"), Some((1, 1)));
    assert_eq!(bang_prefix(b"! | true"), Some((1, 2)));
    assert_eq!(bang_prefix(b"!"), Some((1, 1)));
    assert_eq!(bang_prefix(b"!true"), None);
    assert_eq!(bang_prefix(b"!! true"), None);
    assert_eq!(bang_prefix(b"echo !"), None);
    assert_eq!(bang_prefix(b""), None);
}
