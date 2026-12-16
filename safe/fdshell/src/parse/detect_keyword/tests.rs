#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::*;
use crate::mask::MaskBit::Unquoted;
use crate::parse::detect::detect;
use crate::parse::line::UnsetTarget;
use crate::parse::token::tokenize_statement;
use crate::redirect::RedirectDef;
use crate::redirect::RedirectDirection;
use crate::redirect::RedirectSource;
use alloc::vec;

/// Tokenize a whole statement and run the control-keyword detector on it.
fn control(line: &[u8]) -> Result<Option<ParsedLine>, Report<ParseError>> {
    let tokens = tokenize_statement(line).unwrap();
    detect_control(&tokens, line)
}

/// `parse::detect` on a whole statement: the driver of the statement
/// detectors and the classifier they all ask (task #181).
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

/// A `Path` redirect def with the unquoted mask — the twin of
/// `parse/tests.rs::path_def`, the shape the parser produces for an unquoted
/// path word.
fn path_def(export_to: i32, path: &str) -> RedirectDef {
    RedirectDef {
        export_to,
        extra_to: None,
        direction: RedirectDirection::Write,
        source: RedirectSource::path(
            ShortCStr::from_vec(path.as_bytes().to_vec()).unwrap(),
            vec![Unquoted; path.len()],
        ),
    }
}

fn count_of(line: &[u8]) -> u32 {
    match control(line).unwrap() {
        Some(ParsedLine::Break { count, .. }) | Some(ParsedLine::Continue { count, .. }) => count,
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
    for line in [&b"break"[..], b"continue"] {
        assert_eq!(count_of(line), 1);
        let parsed = control(line).unwrap();
        assert!(parsed.is_some_and(|line| no_redirect(&line)));
    }
}

/// The statement carries no redirection: its redirect list is empty.
fn no_redirect(parsed: &ParsedLine) -> bool {
    match parsed {
        ParsedLine::Break { redirects, .. }
        | ParsedLine::Continue { redirects, .. }
        | ParsedLine::Return { redirects, .. } => redirects.is_empty(),
        _ => false,
    }
}

#[test]
fn explicit_counts_are_parsed() {
    assert_eq!(count_of(b"break 2"), 2);
    assert_eq!(count_of(b"continue 3"), 3);
    assert!(no_redirect(&control(b"break 2").unwrap().unwrap()));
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
    let parsed = detect_control(&inner, b"break 2").unwrap();
    assert!(parsed.is_some_and(|line| no_redirect(&line) && count_of_line(&line) == 2));
    assert_eq!(inner.len(), 2, "break 2 must tokenize as 2 tokens");
}

fn count_of_line(parsed: &ParsedLine) -> u32 {
    match parsed {
        ParsedLine::Break { count, .. } | ParsedLine::Continue { count, .. } => *count,
        _ => 0,
    }
}

fn status_of(parsed: &ParsedLine) -> Option<i32> {
    match parsed {
        ParsedLine::Return { code, .. } => *code,
        _ => None,
    }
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
    let parsed = detect_return(&quoted_return, b"'return' 3").unwrap();
    assert!(parsed.is_some_and(|line| no_redirect(&line) && status_of(&line) == Some(3)));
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

/// POSIX #2.4 (task #708): the three control statements are simple commands, so
/// a redirect word is a redirection and not one of their arguments — the count
/// and the status are read from the **data words** only. Each row carries both
/// its operand and its redirect, in the order written.
#[test]
fn a_control_statement_carries_its_operand_and_its_redirect() {
    let Some(ParsedLine::Break { count, redirects }) = control(b"break > a").unwrap() else {
        panic!("expected Break")
    };
    assert_eq!(count, 1);
    assert_eq!(redirects, vec![path_def(1, "a")]);

    let Some(ParsedLine::Break { count, redirects }) = control(b"break 1 > a").unwrap() else {
        panic!("expected Break")
    };
    assert_eq!(count, 1);
    assert_eq!(redirects, vec![path_def(1, "a")]);

    let Some(ParsedLine::Continue { count, redirects }) = control(b"continue 2 > a").unwrap()
    else {
        panic!("expected Continue")
    };
    assert_eq!(count, 2);
    assert_eq!(redirects, vec![path_def(1, "a")]);

    let Some(ParsedLine::Return { code, redirects }) = control(b"return 3 > a").unwrap() else {
        panic!("expected Return")
    };
    assert_eq!(code, Some(3));
    assert_eq!(redirects, vec![path_def(1, "a")]);
}

/// Every redirect arm the owners answer is taken at these statements, and the
/// word behind it is no longer the operand: the count falls back to its default
/// of 1 (bash measures rc 0 for all four rows).
#[test]
fn every_redirect_arm_is_taken_by_the_control_statements() {
    for line in [
        &b"break 2>&1"[..],
        b"break &> a",
        b"break <<< x",
        b"break 1 > a 2> b",
    ] {
        let want = if line == &b"break 1 > a 2> b"[..] {
            2
        } else {
            1
        };
        let Some(ParsedLine::Break { count, redirects }) = control(line).unwrap() else {
            panic!("expected Break for {line:?}")
        };
        assert_eq!(count, 1, "{line:?}: the redirect word is not the operand");
        assert_eq!(redirects.len(), want, "{line:?}");
    }
}

/// The owners' mask gate answers here too: a **quoted** operator word and the
/// pidvar spelling stay word data, so the count grammar rejects them
/// (`LoopCountInvalid`) exactly as it rejects `break abc` — a def would have
/// left the word list empty and the count at its default.
#[test]
fn the_control_statements_keep_the_owners_mask_gate() {
    for line in [&b"break '>a'"[..], b"break &>&job", b"continue '>a'"] {
        assert!(
            fails_with(line, |e| matches!(e, ParseError::LoopCountInvalid)),
            "line: {line:?}"
        );
    }
    assert!(detect_fails_with(b"return '>a'", |e| {
        matches!(e, ParseError::InvalidInt)
    }));
}
