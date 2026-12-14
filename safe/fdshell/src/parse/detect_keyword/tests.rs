#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::*;
use crate::parse::detect::detect;
use crate::parse::line::UnsetTarget;
use crate::parse::token::tokenize_statement;

/// Tokenize a whole statement and run the control-keyword detector on it.
fn control(line: &[u8]) -> Result<Option<ParsedLine>, Report<ParseError>> {
    let tokens = tokenize_statement(line).unwrap();
    detect_control(&tokens)
}

/// `parse::detect` on a whole statement: the driver of the two statement
/// detectors and the classifier they both ask (task #181).
fn detect_line(line: &[u8]) -> Result<Option<ParsedLine>, Report<ParseError>> {
    let tokens = tokenize_statement(line).unwrap();
    detect(&tokens, line)
}

/// The detector's own error, through `parse::detect` (the statement rows).
fn detect_fails_with(line: &[u8], pred: impl Fn(&ParseError) -> bool) -> bool {
    match detect_line(line) {
        Err(err) => pred(err.current_context()),
        Ok(_) => panic!("{line:?} parsed"),
    }
}

fn count_of(line: &[u8]) -> u32 {
    match control(line).unwrap() {
        Some(ParsedLine::Break(n)) | Some(ParsedLine::Continue(n)) => n,
        _ => panic!("expected break/continue"),
    }
}

fn fails_with(line: &[u8], pred: impl Fn(&ParseError) -> bool) -> bool {
    match control(line) {
        Err(err) => pred(err.current_context()),
        Ok(_) => false,
    }
}

#[test]
fn bare_break_and_continue_default_to_count_one() {
    assert!(matches!(
        control(b"break").unwrap(),
        Some(ParsedLine::Break(1))
    ));
    assert!(matches!(
        control(b"continue").unwrap(),
        Some(ParsedLine::Continue(1))
    ));
}

#[test]
fn explicit_counts_are_parsed() {
    assert!(matches!(
        control(b"break 2").unwrap(),
        Some(ParsedLine::Break(2))
    ));
    assert!(matches!(
        control(b"continue 3").unwrap(),
        Some(ParsedLine::Continue(3))
    ));
}

#[test]
fn accepts_plus_prefix_and_leading_zeros() {
    assert_eq!(count_of(b"break +2"), 2);
    assert_eq!(count_of(b"break 0100"), 100);
}

#[test]
fn non_positive_or_non_numeric_counts_are_rejected() {
    for line in [
        &b"break 0"[..],
        b"break -1",
        b"break 1.5",
        b"break abc",
        b"break 0x2",
        b"break 99999999999999999999",
        b"break $n",
        b"break \"2abc\"",
    ] {
        assert!(
            fails_with(line, |e| matches!(e, ParseError::LoopCountInvalid)),
            "line: {line:?}"
        );
    }
}

#[test]
fn more_than_one_argument_is_rejected() {
    assert!(fails_with(b"break 2 3", |e| {
        matches!(e, ParseError::BreakContinueTakesAtMostOneArgument)
    }));
    assert!(fails_with(b"continue 1 2", |e| {
        matches!(e, ParseError::BreakContinueTakesAtMostOneArgument)
    }));
}

#[test]
fn a_glued_count_is_a_command_word_not_the_builtin() {
    // `break2` is one word, so `detect_control` sees no `break` keyword.
    assert!(control(b"break2").unwrap().is_none());
}

#[test]
fn count_stays_a_separate_token_in_a_loop_body() {
    let inner = tokenize_statement(b"break 2").unwrap();
    assert!(matches!(
        detect_control(&inner).unwrap(),
        Some(ParsedLine::Break(2))
    ));
    assert_eq!(inner.len(), 2, "break 2 must tokenize as 2 tokens");
}

/// The quote bytes of a control keyword are **not** gated here (task #335): the
/// detector matches the word's **text**, so every quoted spelling yields the
/// same `ParsedLine` as the unquoted row. `parse::word_quoted::keyword_word` is
/// deliberately not called at these sites — fdshell has no `break`/`continue`/
/// `return` builtin, so gating them would trade bash's builtin run for
/// `break: not found` (POSIX_COMPATIBILITY.md, "Quoted keywords are command
/// words, quoted control keywords are not"). The gated twin, where a `time`/`wait`
/// builtin *does* exist, is `keywords/tests.rs`'s
/// `keyword_delta_wait_block_vs_builtin`.
#[test]
fn the_quote_bytes_of_a_control_keyword_are_transparent() {
    assert_eq!(count_of(b"'break' 2"), 2);
    assert_eq!(count_of(b"b\"reak\" 2"), 2);
    assert_eq!(count_of(b"''break 2"), 2);
    assert_eq!(count_of(b"'continue' 2"), 2);
    let quoted_return = tokenize_statement(b"'return' 3").unwrap();
    assert!(matches!(
        detect_return(&quoted_return).unwrap(),
        Some(ParsedLine::Return(Some(3)))
    ));
    // The text is the keyword, and the count is a separate word as ever: a
    // spelling whose text is not the name reaches no keyword at all.
    assert!(control(b"br\"ek\" 2").unwrap().is_none());
    assert_eq!(count_of(b"break 2"), 2);
}

/// The quoting gate belongs to the redirect owners, not to the statement layer
/// (task #181): a **quoted** operator word stays word data for both statements —
/// `unset`'s operand list keeps it and no def is collected, `umask` reports its
/// second operand — and the pidvar spelling `&>&job` stays data too, because that
/// arm's answer carries no redirect list (bash's own answer for the spelling is a
/// syntax error, rc 2). The per-arm rows live in the two submodule test files.
#[test]
fn the_owners_mask_gate_answers_for_both_statements() {
    let Some(ParsedLine::Unset {
        targets, redirects, ..
    }) = detect_line(b"unset '>a' x").unwrap()
    else {
        panic!("expected Unset")
    };
    let [UnsetTarget::Var(operator_word), UnsetTarget::Var(name)] = targets.as_slice() else {
        panic!("both words stay operands")
    };
    assert_eq!(*operator_word, c">a".into());
    assert_eq!(*name, c"x".into());
    assert!(redirects.is_empty());

    assert!(detect_fails_with(b"umask 022 '>a'", |e| matches!(
        e,
        ParseError::UmaskTakesAtMostOneArgument
    )));

    let Some(ParsedLine::Unset {
        targets, redirects, ..
    }) = detect_line(b"unset x &>&job").unwrap()
    else {
        panic!("expected Unset")
    };
    let [UnsetTarget::Var(name), UnsetTarget::Var(pidvar_word)] = targets.as_slice() else {
        panic!("both words stay operands")
    };
    assert_eq!(*name, c"x".into());
    assert_eq!(*pidvar_word, c"&>&job".into());
    assert!(redirects.is_empty());
}
