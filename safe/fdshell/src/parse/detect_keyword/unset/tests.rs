#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

//! The detector's own rows (task #290) plus the redirect-word rows of task #181:
//! a word the owners classify is the statement's redirection, so it leaves the
//! operand list.

use super::*;
use crate::parse::array_ref::Subscript;
use crate::parse::token::tokenize_statement;
use crate::redirect::RedirectSource;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// `detect` on a whole statement.
fn parse_line(line: &[u8]) -> ParsedLine {
    let tokens = tokenize_statement(line).unwrap();
    detect(&tokens, line).unwrap()
}

/// `detect`'s operand list of a whole statement.
fn targets(line: &[u8]) -> Vec<UnsetTarget> {
    match parse_line(line) {
        ParsedLine::Unset { targets, .. } => targets,
        _ => panic!("expected ParsedLine::Unset for {line:?}"),
    }
}

/// `detect`'s option scan of a whole statement (task #510).
fn options(line: &[u8]) -> Outcome {
    match parse_line(line) {
        ParsedLine::Unset { options, .. } => options,
        _ => panic!("expected ParsedLine::Unset for {line:?}"),
    }
}

/// The accepted scan of a whole statement, as `(letters, operands_from)`.
fn scan(line: &[u8]) -> (Vec<u8>, usize) {
    match options(line) {
        Outcome::Accepted {
            letters,
            operands_from,
        } => (letters, operands_from),
        Outcome::Rejected { letter } => panic!("line {line:?} rejected at -{letter:?}"),
        Outcome::Help => panic!("line {line:?} answered help"),
    }
}

/// `(fd, extra fd, target)` of each def the detector carries — the shape
/// `redirect_first/tests.rs` uses for a `CommandLine`.
fn defs(line: &[u8]) -> Vec<(i32, Option<i32>, String)> {
    match parse_line(line) {
        ParsedLine::Unset { redirects, .. } => redirects
            .iter()
            .map(|r| (r.export_to, r.extra_to, target(&r.source)))
            .collect(),
        _ => panic!("expected ParsedLine::Unset for {line:?}"),
    }
}

/// The target of one def: the path text, `dupN`, `close`, `heredoc`, the
/// here-string word.
fn target(source: &RedirectSource) -> String {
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

/// Each target as `(kind, name)`: `b'v'` a shell variable, `b'f'` an fd
/// variable, `b'a'` an fd array entry spelled `arr%src`, `b'e'` a shell string
/// array entry (task #532) spelled `name[idx]`.
fn shape(list: &[UnsetTarget]) -> Vec<(u8, ShortCStr)> {
    let sep = ShortCStr::from(c"%");
    list.iter()
        .map(|t| match t {
            UnsetTarget::Var(name) => (b'v', name.clone()),
            UnsetTarget::Fd(name) => (b'f', name.clone()),
            UnsetTarget::FdArrayEntry { var, source } => {
                (b'a', ShortCStr::concat(&[var, &sep, source]))
            }
            UnsetTarget::ArrayEntry { name, subscript } => {
                (b'e', subscript_shaped(name, *subscript))
            }
        })
        .collect()
}

/// The array entry as written back, so a pin compares the spelling.
fn subscript_shaped(name: &ShortCStr, subscript: Subscript) -> ShortCStr {
    let (sign, digits) = match subscript {
        Subscript::Pos(n) => ("", n),
        Subscript::Neg(n) => ("-", n),
    };
    ShortCStr::from_vec(format!("{name}[{sign}{digits}]").into_bytes()).unwrap()
}

#[test]
fn a_plain_word_is_a_shell_variable() {
    assert_eq!(shape(&targets(b"unset v")), vec![(b'v', c"v".into())]);
}

#[test]
fn several_operands_keep_their_order() {
    assert_eq!(
        shape(&targets(b"unset a b c")),
        vec![
            (b'v', c"a".into()),
            (b'v', c"b".into()),
            (b'v', c"c".into())
        ]
    );
}

#[test]
fn a_percent_word_is_an_fd_variable() {
    assert_eq!(
        shape(&targets(b"unset %client")),
        vec![(b'f', c"client".into())]
    );
}

#[test]
fn an_array_entry_is_its_own_target() {
    assert_eq!(
        shape(&targets(b"unset %arr[%conn]")),
        vec![(b'a', c"arr%conn".into())]
    );
}

#[test]
fn a_malformed_array_tail_stays_a_plain_fd_name() {
    assert_eq!(
        shape(&targets(b"unset %arr[conn]")),
        vec![(b'f', c"arr[conn]".into())]
    );
}

#[test]
fn mixed_spellings_are_targets_in_the_order_written() {
    assert_eq!(
        shape(&targets(b"unset v %f w")),
        vec![
            (b'v', c"v".into()),
            (b'f', c"f".into()),
            (b'v', c"w".into())
        ]
    );
}

#[test]
fn no_operand_is_an_empty_list() {
    assert!(targets(b"unset").is_empty());
}

#[test]
fn a_quoted_word_is_one_name_quotes_and_all() {
    assert_eq!(
        shape(&targets(b"unset \"v w\"")),
        vec![(b'v', c"v w".into())]
    );
    assert_eq!(shape(&targets(b"unset \"v\"")), vec![(b'v', c"v".into())]);
}

#[test]
fn every_word_bash_accepts_is_a_target_not_an_error() {
    // bash 5.3.9: `unset 1`, `unset -`, `unset 1abc`, `unset a-b`, `unset '$#'`,
    // `unset '*'`, `unset ""` → rc 0, silent, no effect. `unset -x` and `unset -v`
    // left this list in task #510 — both are option words now, pinned by
    // `the_option_words_are_scanned_before_the_targets` and
    // `a_rejected_letter_leaves_the_operand_list_empty`.
    for (line, name) in [
        (&b"unset 1"[..], c"1"),
        (b"unset -", c"-"),
        (b"unset 1abc", c"1abc"),
        (b"unset a-b", c"a-b"),
        (b"unset $#", c"$#"),
        (b"unset *", c"*"),
    ] {
        assert_eq!(
            shape(&targets(line)),
            vec![(b'v', name.into())],
            "line: {line:?}"
        );
    }
    assert_eq!(shape(&targets(b"unset \"\"")), vec![(b'v', c"".into())]);
}

#[test]
fn a_glued_word_is_not_the_keyword() {
    // `unsetx v` is one word, so `detect::detect` never reaches this detector;
    // reaching it with any token list means every word from 1 on is a target.
    assert_eq!(
        shape(&targets(b"unset unsetx v")),
        vec![(b'v', c"unsetx".into()), (b'v', c"v".into())]
    );
}

/// The quote bytes of the keyword word are **transparent** (task #335): the
/// detector reads the words after it as the tokenizer wrote them — quotes
/// removed — so a quoted `unset` yields exactly the unquoted row's operand
/// list. The site is deliberately ungated on POSIX §2.9.1: an `unset` *builtin*
/// would receive the **expanded** words, and `unset %f` would arrive as the
/// fd's number, closing nothing (POSIX_COMPATIBILITY.md, "Quoted keywords are
/// command words, quoted control keywords are not").
#[test]
fn the_quote_bytes_of_the_keyword_are_transparent() {
    assert_eq!(shape(&targets(b"'unset' %f")), vec![(b'f', c"f".into())]);
    assert_eq!(shape(&targets(b"'unset' zz")), vec![(b'v', c"zz".into())]);
    assert_eq!(
        shape(&targets(b"u\"nset\" v %f")),
        vec![(b'v', c"v".into()), (b'f', c"f".into())]
    );
    assert!(targets(b"'unset'").is_empty());
    // The text rule again: `un"set"` is the keyword word, and an operand quoted
    // as a whole is one name, quotes and all.
    assert_eq!(shape(&targets(b"un\"set\" v")), vec![(b'v', c"v".into())]);
    assert_eq!(
        shape(&targets(b"'unset' \"v w\"")),
        vec![(b'v', c"v w".into())]
    );
}

/// POSIX #2.4: the statement is a simple command, so every operator word the
/// collectors' owners answer for is a **redirection** and leaves the operand
/// list — one row per arm, in `collect_tail`'s order. The two controls stay word
/// data: a **quoted** operator word (the owners' mask gate answers it), and the
/// pidvar spelling `&>&job`, whose answer carries no redirect list (bash rejects
/// that spelling outright, rc 2, so nothing observable is lost). The def's shape
/// is the owners' own, pinned in their files; only its presence is pinned here.
#[test]
fn a_redirect_word_leaves_the_operand_list() {
    for (line, names, defs_of_line) in [
        (
            &b"unset x > a"[..],
            vec![(b'v', c"x".into())],
            vec![(1, None, String::from("a"))],
        ),
        (
            b"unset x >> a",
            vec![(b'v', c"x".into())],
            vec![(1, None, String::from("a"))],
        ),
        (
            b"unset x < a",
            vec![(b'v', c"x".into())],
            vec![(0, None, String::from("a"))],
        ),
        (
            b"unset x <> a",
            vec![(b'v', c"x".into())],
            vec![(0, None, String::from("a"))],
        ),
        (
            b"unset x >| a",
            vec![(b'v', c"x".into())],
            vec![(1, None, String::from("a"))],
        ),
        (
            b"unset x 2> a",
            vec![(b'v', c"x".into())],
            vec![(2, None, String::from("a"))],
        ),
        (
            b"unset x >&1",
            vec![(b'v', c"x".into())],
            vec![(1, None, String::from("dup1"))],
        ),
        (
            b"unset x &> a",
            vec![(b'v', c"x".into())],
            vec![(1, Some(2), String::from("a"))],
        ),
        (
            b"unset x &>> a",
            vec![(b'v', c"x".into())],
            vec![(1, Some(2), String::from("a"))],
        ),
        (
            b"unset x <<< y",
            vec![(b'v', c"x".into())],
            vec![(0, None, String::from("y"))],
        ),
        (
            b"unset '>a' x",
            vec![(b'v', c">a".into()), (b'v', c"x".into())],
            Vec::new(),
        ),
        (
            b"unset x &>&job",
            vec![(b'v', c"x".into()), (b'v', c"&>&job".into())],
            Vec::new(),
        ),
    ] {
        assert_eq!(shape(&targets(line)), names, "line {line:?}");
        assert_eq!(defs(line), defs_of_line, "line {line:?}");
    }
}

/// The option scan runs **before** target classification (task #510): the words
/// the shared grammar reads as options are not operands, `--` is consumed, a lone
/// `-` is data, and the scan stops at the first operand — so `unset a -f` keeps
/// `-f` as a name. bash 5.3.20 measures every row.
#[test]
fn the_option_words_are_scanned_before_the_targets() {
    for (line, letters, from) in [
        (&b"unset -f x"[..], vec![b'f'], 1usize),
        (b"unset -fv x", vec![b'f', b'v'], 1),
        (b"unset -f -v x", vec![b'f', b'v'], 2),
        (b"unset -n", vec![b'n'], 1),
        (b"unset -- x", Vec::new(), 1),
        (b"unset -- -f x", Vec::new(), 1),
        (b"unset -", Vec::new(), 0),
        (b"unset a -f", Vec::new(), 0),
        (b"unset", Vec::new(), 0),
        (b"unset x", Vec::new(), 0),
    ] {
        assert_eq!(scan(line), (letters, from), "line {line:?}");
    }
    // The quoted spellings are options too: the tokenizer has already removed the
    // quotes, and bash's `internal_getopt` runs after quote removal as well.
    assert_eq!(scan(b"unset \"-f\" x"), (vec![b'f'], 1));
    assert_eq!(scan(b"unset '-f' x"), (vec![b'f'], 1));
    assert_eq!(scan(b"unset \"-v\" f"), (vec![b'v'], 1));
}

/// A rejected letter leaves the operand list **empty** (task #510): bash unsets
/// nothing when it refuses the option word, and the message names the **letter**,
/// not the cluster (`unset -fx` is `-x`).
#[test]
fn a_rejected_letter_leaves_the_operand_list_empty() {
    for (line, letter) in [
        (&b"unset -x"[..], b'x'),
        (b"unset -fx", b'x'),
        (b"unset -xf", b'x'),
        (b"unset -x y", b'x'),
        (b"unset \"-x\"", b'x'),
        (b"unset -v -x", b'x'),
    ] {
        assert_eq!(options(line), Outcome::Rejected { letter }, "line {line:?}");
        assert!(targets(line).is_empty(), "line {line:?}");
    }
}

/// `name[idx]` / `name[-idx]` is an **array entry** target (task #532); every
/// other word keeps the plain-name arm, and a tail that is not a subscript stays
/// a name that unsets nothing (bash validates no operand).
#[test]
fn a_subscript_tail_is_an_array_entry() {
    assert_eq!(shape(&targets(b"unset a[1]")), vec![(b'e', c"a[1]".into())]);
    assert_eq!(
        shape(&targets(b"unset \"a[-2]\"")),
        vec![(b'e', c"a[-2]".into())]
    );
    // A plain name and a malformed tail keep the `Var` arm.
    assert!(matches!(targets(b"unset a")[..], [UnsetTarget::Var(_)]));
    assert!(matches!(targets(b"unset a[x]")[..], [UnsetTarget::Var(_)]));
    // The `%` namespace is untouched: its own arms, letters and all.
    assert!(matches!(targets(b"unset %a[1]")[..], [UnsetTarget::Fd(_)]));
}
