#![allow(clippy::unwrap_used)]

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::ffi::CStr;

use sys::ShortCStr;

use crate::history::expand::designate::resolve;
use crate::history::expand::scan::Found;
use crate::history::expand::scan::designators;

/// The seed of every measurement here (bash 5.3.20 on this host, 2026-12-05, oldest entry first,
/// one designator per session): event 1 `echo alpha/beta.gamma.txt extra`, event 2
/// `echoT target-line`, event 3 `echo  qword  'quoted two'  last`.
fn list() -> Vec<ShortCStr> {
    vec![
        word(c"echo alpha/beta.gamma.txt extra"),
        word(c"echoT target-line"),
        word(c"echo  qword  'quoted two'  last"),
    ]
}

/// The composition, in its measured order: the event part names a text, the word designator picks
/// out of its words, the modifiers work on the pick. Each row is one designator per session, with
/// the line the shell answered in brackets — bash 5.3.20, 2026-12-05:
///
/// - `echo !1` → the event whole (`echo alpha/beta.gamma.txt extra`), `!1:1` → word 1
///   (`alpha/beta.gamma.txt`), `!1:h` → `echo alpha`, `!1:1:h` → `alpha`, `!1:1:s/a/A/` →
///   `Alpha/beta.gamma.txt`.
/// - the quoting steps: `!1:1:q` → `'alpha/beta.gamma.txt'`, `!3:2:q` → `''\''quoted two'\'''`,
///   `!3:2:x` → `''\''quoted' 'two'\'''` — the quoted text reaching `echo` as data, which is the
///   shape the pty rows in `tests/history.rs` pin end to end.
///
/// The chain's order shows here too: `!1:1:t:h` answers `beta.gamma.txt` and `!1:1:h:t` answers
/// `alpha` (both measured). The quoting steps are the exception, see [`modifiers`](crate::history::expand::modifiers).
#[test]
fn event_then_words_then_modifiers() {
    assert_eq!(answer(b"echo !1"), b"echo alpha/beta.gamma.txt extra");
    assert_eq!(answer(b"echo !1:1"), b"alpha/beta.gamma.txt");
    assert_eq!(answer(b"echo !1:h"), b"echo alpha");
    assert_eq!(answer(b"echo !1:1:h"), b"alpha");
    assert_eq!(answer(b"echo !1:1:s/a/A/"), b"Alpha/beta.gamma.txt");
    assert_eq!(answer(b"echo !1:1:t:h"), b"beta.gamma.txt");
    assert_eq!(answer(b"echo !1:1:h:t"), b"alpha");
    assert_eq!(answer(b"echo !1:1:q"), b"'alpha/beta.gamma.txt'");
    assert_eq!(answer(b"echo !3:2:q"), b"''\\''quoted two'\\'''");
    assert_eq!(answer(b"echo !3:2:x"), b"''\\''quoted' 'two'\\'''");
}

/// The order of the layers is what separates the two failure messages, both measured with the seed
/// above (bash 5.3.20, 2026-12-05): `echo !seed:b` answers the **event** failure, naming the name
/// run alone — the designator's own bytes run past it, and the message does not name them — while
/// `echo !1:9` answers the **word** failure, naming its designator as typed, colon included.
///
/// A designator that fails means nothing runs: no record in the history file, no counter move,
/// `$?` unmoved (the consequence #21 built for the event lookup, which the word failure rides —
/// the pty rows in `tests/history.rs`).
#[test]
fn the_two_failures_name_their_own_layer() {
    assert_eq!(message(b"echo !seed:b"), "!seed: event not found");
    assert_eq!(message(b"echo !seed:h"), "!seed: event not found");
    assert_eq!(message(b"echo !1:9"), ":9: bad word specifier");
    assert_eq!(message(b"echo !#:1"), ":1: bad word specifier");
}

/// The family arms and the line arm, each measured with one designator per session: `!$`, `!^` and
/// `!*` are the previous event plus the one designator their byte stands for (`last`, `qword`,
/// `qword 'quoted two' last` against the seeded event 3), and `!#` is the line being typed as far
/// as the designator has reached — the arm that names no entry, so no lookup is asked.
///
/// The prefix keeps its bytes as typed: `echo !#` answered `echo ` (so the line printed
/// `echo echo `), `echo x !#` answered `echo x ` (printed `echo x echo x`), `echo a!#` answered
/// `echo a` mid-word (printed `echo aecho a`). With a word
/// designator its words are the words of that prefix: `echo a b !#:1` answered `a`, `!#:0` and
/// `!#:$` both answered `echo`, and `echo !#:1` answered the failure (one word, and the
/// designator's own slot is not a word).
#[test]
fn the_family_and_the_line_arm() {
    assert_eq!(answer(b"echo !$"), b"last");
    assert_eq!(answer(b"echo !^"), b"qword");
    assert_eq!(answer(b"echo !*"), b"qword 'quoted two' last");
    assert_eq!(answer(b"echo !#"), b"echo ");
    assert_eq!(answer(b"echo x !#"), b"echo x ");
    assert_eq!(answer(b"echo a!#"), b"echo a");
    assert_eq!(answer(b"echo !#:0"), b"echo");
    assert_eq!(answer(b"echo !#:$"), b"echo");
    assert_eq!(answer(b"echo a b !#:1"), b"a");
}

/// The one measured place where fdshell and bash answer differently, and the README owns it: after
/// the first word designator, a number is no longer one, so a byte the modifier chain does not know
/// stops the designator and its bytes are copied verbatim — `echo !1:1:2` answers word 1 here, the
/// line walk appends the `:2` after it, and the printed line was `alpha/beta.gamma.txt:2`; bash
/// reports its own `2: unrecognized history modifier` and runs nothing (the README owns the
/// divergence). The parse is [`scan`](crate::history::expand::scan)'s row.
#[test]
fn a_byte_the_chain_does_not_know_is_copied_verbatim() {
    assert_eq!(answer(b"echo !1:1:2"), b"alpha/beta.gamma.txt");
}

/// What `line` answers through the whole composition — panics on the two rows that answer a
/// failure, which use [`message`].
fn answer(line: &[u8]) -> Vec<u8> {
    resolve(&one(line), line, &list()).unwrap()
}

/// The message the composition answers, rendered as the error layer renders it.
fn message(line: &[u8]) -> String {
    resolve(&one(line), line, &list())
        .unwrap_err()
        .current_context()
        .to_string()
}

/// The designator `line` holds, which must be exactly one — the scan's own, so the row states the
/// line as it was typed.
fn one<'a>(line: &'a [u8]) -> Found<'a> {
    let founds = designators(line);
    assert_eq!(
        founds.len(),
        1,
        "exactly one designator expected in {line:?}"
    );
    founds.into_iter().next().unwrap()
}

fn word(literal: &'static CStr) -> ShortCStr {
    ShortCStr::from(literal)
}
