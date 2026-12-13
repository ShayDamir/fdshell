#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::*;
use crate::parse::token::tokenize_statement;
use crate::parse::umask_mode::UmaskMode;
use crate::redirect::RedirectSource;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// `detect` on a whole statement.
fn parse_line(line: &[u8]) -> Option<ParsedLine> {
    let tokens = tokenize_statement(line).unwrap();
    detect(&tokens, line).unwrap()
}

fn detect_of(line: &[u8]) -> (Option<UmaskMode>, bool, bool) {
    match parse_line(line) {
        Some(ParsedLine::Umask {
            mode,
            dash_p,
            dash_s,
            ..
        }) => (mode, dash_p, dash_s),
        _ => panic!("expected Umask for {line:?}"),
    }
}

/// `(fd, extra fd, target)` of each def the detector carries — the shape
/// `redirect_first/tests.rs` uses for a `CommandLine`.
fn defs_of(line: &[u8]) -> Vec<(i32, Option<i32>, String)> {
    match parse_line(line) {
        Some(ParsedLine::Umask { redirects, .. }) => redirects
            .iter()
            .map(|r| (r.export_to, r.extra_to, target_shape(&r.source)))
            .collect(),
        _ => panic!("expected Umask for {line:?}"),
    }
}

/// The target of one def: the path text, `dupN`, `close`, `heredoc`, the
/// here-string word.
fn target_shape(source: &RedirectSource) -> String {
    match source {
        RedirectSource::Path { path, .. }
        | RedirectSource::Var(path)
        | RedirectSource::HereString { word: path, .. } => {
            String::from_utf8(path.as_bytes().unwrap_or(&[]).to_vec()).unwrap()
        }
        RedirectSource::Dup(from) => format!("dup{from}"),
        RedirectSource::DupWord { word, .. } => {
            String::from_utf8(word.as_bytes().unwrap_or(&[]).to_vec()).unwrap()
        }
        RedirectSource::Close => String::from("close"),
        RedirectSource::HereDoc { .. } => String::from("heredoc"),
    }
}

fn fails_with(line: &[u8], pred: impl Fn(&ParseError) -> bool) -> bool {
    let tokens = tokenize_statement(line).unwrap();
    match detect(&tokens, line) {
        Err(err) => pred(err.current_context()),
        Ok(_) => panic!("{line:?} parsed"),
    }
}

/// POSIX #2.4: the operator words the owners answer for are this statement's
/// redirections; the option scan and the single operand read only the **data
/// words** left behind. One row per arm (the `&>` family's shape is the owners'
/// own, pinned in their files); `(fd, extra fd, target)` of each def, and the
/// controls that stay word data: the **quoted** operator word (the owners' mask
/// gate) and the `<<` arm, which this walk deliberately does not consult —
/// `parse::stmt` computes the here-doc specs after the detectors run, so
/// `umask 022 <<EOF` stays the parse error it has always been (bash is silent at
/// rc 0, and the divergence is README's).
#[test]
fn a_redirect_word_leaves_the_operand_scan() {
    for (line, mode, dash_p, dash_s, defs) in [
        (
            &b"umask 022 > a"[..],
            Some(UmaskMode::Octal(0o022)),
            false,
            false,
            vec![(1, None, String::from("a"))],
        ),
        (
            b"umask 022 >> a",
            Some(UmaskMode::Octal(0o022)),
            false,
            false,
            vec![(1, None, String::from("a"))],
        ),
        (
            b"umask 022 <> a",
            Some(UmaskMode::Octal(0o022)),
            false,
            false,
            vec![(0, None, String::from("a"))],
        ),
        (
            b"umask 022 >| a",
            Some(UmaskMode::Octal(0o022)),
            false,
            false,
            vec![(1, None, String::from("a"))],
        ),
        (
            b"umask 022 2> a",
            Some(UmaskMode::Octal(0o022)),
            false,
            false,
            vec![(2, None, String::from("a"))],
        ),
        (
            b"umask 022 >&1",
            Some(UmaskMode::Octal(0o022)),
            false,
            false,
            vec![(1, None, String::from("dup1"))],
        ),
        (
            b"umask 022 &> a",
            Some(UmaskMode::Octal(0o022)),
            false,
            false,
            vec![(1, Some(2), String::from("a"))],
        ),
        (
            b"umask 022 <<< x",
            Some(UmaskMode::Octal(0o022)),
            false,
            false,
            vec![(0, None, String::from("x"))],
        ),
        (
            b"umask > a",
            None,
            false,
            false,
            vec![(1, None, String::from("a"))],
        ),
        (
            b"umask -p > a",
            None,
            true,
            false,
            vec![(1, None, String::from("a"))],
        ),
    ] {
        assert_eq!(detect_of(line), (mode, dash_p, dash_s), "line {line:?}");
        assert_eq!(defs_of(line), defs, "line {line:?}");
    }
}

/// The `-p` option (task #472), now beside its `-S` twin: both are accepted before the
/// operand, may repeat and cluster (XBD Utility Syntax Guidelines), and they only
/// choose the **form** of the no-operand report — which the run prints.
#[test]
fn the_options_come_before_the_operand() {
    for (line, mode, dash_p, dash_s) in [
        (b"umask" as &[u8], None, false, false),
        (b"umask -p", None, true, false),
        (b"umask -p -p", None, true, false),
        (b"umask -S", None, false, true),
        (b"umask -S -S", None, false, true),
        (b"umask -p -S", None, true, true),
        (b"umask -S -p", None, true, true),
        (b"umask -pS", None, true, true),
        (b"umask -Sp", None, true, true),
        (b"umask -p 022", Some(UmaskMode::Octal(0o022)), true, false),
        (b"umask -S 022", Some(UmaskMode::Octal(0o022)), false, true),
        (b"umask 022", Some(UmaskMode::Octal(0o022)), false, false),
        (b"umask 0o077", Some(UmaskMode::Octal(0o077)), false, false),
    ] {
        assert_eq!(detect_of(line), (mode, dash_p, dash_s), "line {line:?}");
    }
}

/// A symbolic operand is a mode, not an option, and it reaches the run as the AST the
/// run evaluates (`symbolic/tests.rs` follows the AST to bash's masks).
#[test]
fn a_symbolic_operand_is_the_mode_operand() {
    for line in [
        &b"umask u=rwx"[..],
        b"umask a=rwx",
        b"umask g-w",
        b"umask u=rwx,g=,o=",
        b"umask -S u=rwx",
        b"umask -p u=rwx",
    ] {
        assert!(
            matches!(detect_of(line), (Some(UmaskMode::Symbolic(_)), _, _)),
            "line {line:?}"
        );
    }
    // A bare `-` is an operand, not an option: bash's no-op clause whose operator is
    // the `-` itself. `--` ends the options and takes no operand of its own.
    assert!(matches!(
        detect_of(b"umask -"),
        (Some(UmaskMode::Symbolic(_)), false, false)
    ));
    assert_eq!(detect_of(b"umask --"), (None, false, false));
    assert!(matches!(
        detect_of(b"umask -- -x"),
        (Some(UmaskMode::Symbolic(_)), false, false)
    ));
}

/// Decision D3 of task #472, kept: a second operand is reported where bash ignores it
/// silently — including a flag **after** the operand, which is that second operand.
#[test]
fn a_second_operand_is_reported() {
    for line in [
        &b"umask 022 extra"[..],
        b"umask 022 -p",
        b"umask -p 022 extra",
        b"umask u=rwx extra",
        b"umask u=rwx -S",
    ] {
        assert!(
            fails_with(line, |e| matches!(
                e,
                ParseError::UmaskTakesAtMostOneArgument
            )),
            "line: {line:?}"
        );
    }
}

/// A flag letter that is not `p` or `S` is the option error, naming the word (bash
/// names the letter and answers its usage error at rc 2 — fdshell's parse errors are
/// rc 1). A lone `--` is not a flag, and a `--` that ends the options leaves the next
/// word as the operand, so `-x` there is the symbolic clause `-x`.
#[test]
fn an_unknown_flag_is_reported_on_its_word() {
    for (line, flag) in [
        (b"umask -x" as &[u8], &b"-x"[..]),
        (b"umask -Sq", &b"-Sq"[..]),
        (b"umask -P", &b"-P"[..]),
    ] {
        assert!(
            fails_with(line, |e| matches!(e,
                ParseError::InvalidUmaskOption { flag: f } if f.eq_bytes(flag))),
            "line {line:?}"
        );
    }
}
