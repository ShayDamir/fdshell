#![allow(clippy::unwrap_used)]

use alloc::string::{String, ToString};
use alloc::{vec, vec::Vec};
use core::ffi::CStr;
use core::ops::Range;

use sys::ShortCStr;

use super::{lookup, named as resolve};
use crate::history::expand::scan::{Found, Kind};

/// The seed of the measurement runs (bash 5.3.9 on this host, 2026-11-30), oldest entry first:
/// `FOUNDSTART x` is event 1, `echo other` event 2, `echo FOUNDSTART again` event 3 — the third
/// added so the two search arms have two candidates and the order they answer in is pinned.
fn list() -> Vec<ShortCStr> {
    vec![
        word(c"FOUNDSTART x"),
        word(c"echo other"),
        word(c"echo FOUNDSTART again"),
    ]
}

/// Every arm that asks the list for an entry, each measured with the seed above. The two search
/// arms answer the **newest** match, and the substring arm matches a string that is not a prefix
/// (`!?START` finds the entry that starts with `echo`, the prefix arm finds the entry that only
/// contains it — the two arms cannot be swapped).
#[test]
fn the_arms_that_ask_for_an_entry() {
    assert_eq!(
        answer(b"echo !!", 5..7, Kind::Previous),
        b"echo FOUNDSTART again"
    );
    assert_eq!(
        answer(b"echo !?START?", 5..13, Kind::Contains(b"START")),
        b"echo FOUNDSTART again"
    );
    assert_eq!(
        answer(b"echo !?other", 5..12, Kind::Contains(b"other")),
        b"echo other"
    );
    assert_eq!(
        answer(b"echo !echo", 5..10, Kind::StartsWith(b"echo")),
        b"echo FOUNDSTART again"
    );
    assert_eq!(
        answer(b"echo !FOUNDSTART", 5..16, Kind::StartsWith(b"FOUNDSTART")),
        b"FOUNDSTART x"
    );
    assert!(lookup(&found(b"echo !!", 5..7, Kind::Previous), &list()).is_some());
}

/// The numbered arms, all measured: `!1` is the oldest entry (the list's order, the startup read's
/// entries included, event numbers from 1), `!2` the one after it, `!-1` the newest — the same
/// entry `!!` answers — and `!-2` the entry before that. `!0` answers nothing, and so does a number
/// the list does not have.
#[test]
fn the_numbered_arms() {
    assert_eq!(
        answer(b"echo !1", 5..7, Kind::Number(b"1")),
        b"FOUNDSTART x"
    );
    assert_eq!(answer(b"echo !2", 5..7, Kind::Number(b"2")), b"echo other");
    assert_eq!(
        answer(b"echo !-1", 5..8, Kind::Number(b"-1")),
        b"echo FOUNDSTART again"
    );
    assert_eq!(
        answer(b"echo !-2", 5..8, Kind::Number(b"-2")),
        b"echo other"
    );
    assert_eq!(
        message(b"echo !0", 5..7, Kind::Number(b"0")),
        "!0: event not found"
    );
    assert_eq!(
        message(b"echo !9", 5..7, Kind::Number(b"9")),
        "!9: event not found"
    );
}

/// A designator that finds nothing fails, and the message names the designator exactly as it was
/// typed — measured: bash answered `bash: !q: event not found` for the line
/// `echo "!q" y!FOUNDSTART`, whose first designator is the three bytes `!q` (the quotes are around
/// it, not part of it). A failed designator is the whole line's answer: nothing runs.
#[test]
fn the_failure_names_the_designator_as_typed() {
    assert_eq!(
        message(b"echo !zzq", 5..9, Kind::StartsWith(b"zzq")),
        "!zzq: event not found"
    );
    assert_eq!(
        message(b"echo !zzq", 5..9, Kind::Contains(b"zzq")),
        "!zzq: event not found"
    );
    assert_eq!(
        message(b"echo \"!q\" y!FOUNDSTART", 6..8, Kind::StartsWith(b"q")),
        "!q: event not found"
    );
    assert_eq!(
        answer(
            b"echo \"!q\" y!FOUNDSTART",
            11..22,
            Kind::StartsWith(b"FOUNDSTART")
        ),
        b"FOUNDSTART x"
    );
}

/// The line a designator answers, as bytes: the entry's own text — which is what bash prints and
/// what it stores (measured in the history file).
fn answer(line: &[u8], span: Range<usize>, kind: Kind<'_>) -> Vec<u8> {
    resolve(&found(line, span, kind), line, &list()).unwrap()
}

/// The message a designator that finds nothing answers, rendered as the error layer renders it;
/// `line` is the line the designator was typed in, because the message quotes it.
fn message(line: &[u8], span: Range<usize>, kind: Kind<'_>) -> String {
    resolve(&found(line, span, kind), line, &list())
        .unwrap_err()
        .current_context()
        .to_string()
}

/// A designator `span` bytes wide in `line`, as the scanner would hand it over — no tail, so the
/// event part ends where the span does and the word item and modifier chain are empty.
fn found<'a>(line: &'a [u8], span: Range<usize>, kind: Kind<'a>) -> Found<'a> {
    assert!(line.get(span.clone()).is_some(), "{span:?} not in {line:?}");
    Found {
        event_end: span.end,
        item: None,
        mods: Vec::new(),
        span,
        kind,
    }
}

fn word(literal: &'static CStr) -> ShortCStr {
    ShortCStr::from(literal)
}
