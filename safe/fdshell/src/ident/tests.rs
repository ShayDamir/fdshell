#![allow(clippy::unwrap_used)]
use super::*;
use crate::state::ShellState;
use alloc::format;
use alloc::vec::Vec;
use std::path::PathBuf;
use sys::fork_cell::ForkCell;
use sys::{Origin, Position, ScriptText};

fn s(b: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(b.to_vec()).unwrap()
}

fn bytes(string: &ShortCStr) -> Vec<u8> {
    string.as_bytes().unwrap().to_vec()
}

/// The accepted spellings of the plain rule, each measured on bash 5.3.20:
/// `for xy in a; do :; done` runs, and so does a reserved word in the name slot
/// (`if`, `in`, `done`) — it is an identifier like any other.
#[test]
fn the_plain_rule_accepts_the_identifier_set() {
    for name in [b"xy".as_slice(), b"x_1", b"_x", b"x", b"if", b"in", b"done"] {
        assert!(is_valid_identifier(name), "{name:?} is an identifier");
    }
}

/// Every rejected spelling is the one bash reports: the leading-digit row, the
/// byte classes, the quote bytes, the escape byte, the leading `-`, the empty
/// name and non-ASCII. The quote and escape rows are the parse-level shape — the
/// word is judged **as written**, which is also what bash prints in its message.
#[test]
fn the_plain_rule_rejects_the_measured_set() {
    for name in [
        b"1abc".as_slice(),
        b"x-y",
        b"x.y",
        b"x*y",
        b"x$y",
        b"x@",
        b"x#",
        b"x%",
        b"x-",
        b"-x",
        b"\"xy\"",
        b"'xy'",
        b"x\\y",
        b"",
        b"\xC3\xA9x",
    ] {
        assert!(!is_valid_identifier(name), "{name:?} is not an identifier");
    }
}

/// The definer set is wider than the name rule, and that is measured, not
/// inferred: `x-y()`, `1abc()`, `x*y()`, `f[g]()`, `f/g()`, `f~g()`, `.fg()`,
/// `..()` and a backtick name all define in bash 5.3.20. What bash refuses is an
/// expansion in the name — and the empty name.
#[test]
fn the_definer_rule_is_wider_than_the_name_rule() {
    for name in [
        b"x-y".as_slice(),
        b"1abc",
        b"x*y",
        b"f[g]",
        b"f/g",
        b"f~g",
        b".fg",
        b"..",
        b"f`b`",
    ] {
        assert!(is_valid_definer_name(name), "{name:?} defines a function");
    }
    for name in [b"a$b".as_slice(), b"$F", b"${F}", b""] {
        assert!(
            !is_valid_definer_name(name),
            "{name:?} is not a definer name"
        );
    }
}

/// A non-ASCII name is rejected by the plain rule **and** echoed verbatim: the
/// message is assembled from bytes, so no lossy path can put the replacement
/// character in its place (STYLE §6.7). Measured `export éx` on bash 5.3.20. The
/// definer rule is the discriminator: `éx() { :; }` defines in bash too, because
/// the definer check rejects only the expansion byte.
#[test]
fn a_non_ascii_name_is_rejected_and_echoed_verbatim() {
    let name = s(b"\xC3\xA9x");
    assert!(!is_valid_identifier(name.as_bytes().unwrap()));
    assert!(is_valid_definer_name(name.as_bytes().unwrap()));
    assert_eq!(
        bytes(&diagnostic(&s(b"sh"), c"export", &name)),
        b"sh: export: `\xC3\xA9x': not a valid identifier\n"
    );
}

/// The message keeps bash's shape minus the `line N:` field — the rule
/// `intercept/getopts/diagnostic.rs` states — with `$0` as given and the builtin
/// that reports as its label.
#[test]
fn the_message_keeps_bashs_shape_without_the_line_field() {
    let name = s(b"x-y");
    assert_eq!(
        bytes(&diagnostic(&s(b"sh"), c"export", &name)),
        b"sh: export: `x-y': not a valid identifier\n"
    );
    assert_eq!(
        bytes(&diagnostic(&s(b"sh"), c"read", &name)),
        b"sh: read: `x-y': not a valid identifier\n"
    );
    assert_eq!(
        bytes(&diagnostic(&s(b"fdshell"), c"getopts", &s(b"1abc"))),
        b"fdshell: getopts: `1abc': not a valid identifier\n"
    );
}

/// The writer's own pin: the bytes land in the file stderr is redirected to.
/// The in-process `$0` of `ShellState::new()` is `fdshell` (the seed
/// `state/ctor.rs` pins), and the row is the one `export` prints for a rejected
/// name — the same shape as the getopts pin `the_verbose_diagnostic_reaches_the_redirected_stderr`.
#[test]
fn the_print_reaches_the_redirected_stderr() {
    let dir = scratch("print");
    let path = dir.0.join("err");
    let cell = ForkCell::new(ShellState::new());
    let line = format!("export x-y 2>{}", path.display());
    let text = ScriptText::new(s(line.as_bytes()), Position::new(1, 1), Origin::Shell);
    crate::run::run_one(&text, &cell, false).unwrap();
    assert_eq!(
        std::fs::read(path).unwrap(),
        b"fdshell: export: `x-y': not a valid identifier\n"
    );
}

/// A scratch dir, removed on drop (the `intercept/getopts/tests.rs` shape, so a
/// concurrent suite run cannot collide).
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn scratch(tag: &str) -> Scratch {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let c = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "fdshell-ident-{}-{}-{}",
        tag,
        std::process::id(),
        c
    ));
    std::fs::create_dir_all(&dir).unwrap();
    Scratch(dir)
}
