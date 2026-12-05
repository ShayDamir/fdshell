#![allow(clippy::unwrap_used)]

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::{range, word};
use crate::history::expand::words::{Item, Pick, Sel, split};

/// The list the picks run on is the word split of the seeded event 1
/// `echo alpha/beta.gamma.txt extra` (three words), and every row is a designator measured against
/// bash 5.3.20 on this host (2026-12-05, one designator per session).
///
/// A single pick is exact — `!1:0` answered `echo`, `!1:1` the long word, `!1:2` and `!1:$` both
/// `extra` — and a pick with no such word is `None`, which is the caller's failure, not a short
/// answer. `$` is the LAST word (`!1:2` and `!1:$` are the same answer), `^` is word 1.
#[test]
fn a_single_pick_is_exact() {
    let words = list();
    assert_eq!(word(&words, &Pick::Index(0)), Some(b"echo".as_slice()));
    assert_eq!(
        word(&words, &Pick::Index(1)),
        Some(b"alpha/beta.gamma.txt".as_slice())
    );
    assert_eq!(word(&words, &Pick::Index(2)), Some(b"extra".as_slice()));
    assert_eq!(word(&words, &Pick::Last), Some(b"extra".as_slice()));
    assert_eq!(word(&words, &Pick::Index(9)), None);
    assert_eq!(word(&[], &Pick::Last), None);
}

/// A range is inclusive of both bounds as written — `!1:0-2` gave three words, `!1:1-2` two,
/// `!1:0-$` all of them — and a range that collapses to one word answers that word alone
/// (`echo !1:1-1` printed `echo alpha/beta.gamma.txt`, bash 5.3.20 measured on 2026-12-05).
/// `to` `None` runs to the end, which is what `*` is (`!1:*` gave the two words after the command
/// word).
///
/// A bound that runs past the list (`!1:1-9`), a reversed pair (`!1:2-1`) and an empty list — the
/// `!#` line prefix can hold no words at all — are the designator's failure, never a short answer,
/// each naming the whole designator with its colon (all four messages measured; the empty-list row
/// is the same rule one step further than the measured one-word `!#:1`).
#[test]
fn a_range_is_inclusive_of_both_bounds() {
    let words = list();
    let three = &[
        b"echo".as_slice(),
        b"alpha/beta.gamma.txt".as_slice(),
        b"extra".as_slice(),
    ];
    let last_two = &[b"alpha/beta.gamma.txt".as_slice(), b"extra".as_slice()];
    assert_eq!(the(&words, &Pick::Index(0), Some(&Pick::Index(2))), three);
    assert_eq!(
        the(&words, &Pick::Index(1), Some(&Pick::Index(2))),
        last_two
    );
    assert_eq!(the(&words, &Pick::Index(1), None), last_two);
    assert_eq!(the(&words, &Pick::Index(0), Some(&Pick::Last)), three);
    assert_eq!(
        the(&words, &Pick::Index(1), Some(&Pick::Index(1))),
        &[b"alpha/beta.gamma.txt".as_slice()],
    );
    assert_eq!(
        message(&words, &Pick::Index(2), Some(&Pick::Index(1))),
        ":2-1: bad word specifier"
    );
    assert_eq!(
        message(&words, &Pick::Index(1), Some(&Pick::Index(9))),
        ":1-9: bad word specifier"
    );
    assert_eq!(
        message(&[], &Pick::Index(1), None),
        ":1: bad word specifier"
    );
}

/// The words of the event every row is measured on.
fn list() -> Vec<&'static [u8]> {
    split(b"echo alpha/beta.gamma.txt extra")
}

/// The words a range covers; `item.text` is the designator as it was typed, which is what the
/// failure names.
fn the<'a>(words: &[&'a [u8]], from: &Pick, to: Option<&Pick>) -> Vec<&'a [u8]> {
    range(words, from, to, &item(b":x")).unwrap()
}

/// As `the`, for the rows that answer a failure.
fn message(words: &[&[u8]], from: &Pick, to: Option<&Pick>) -> String {
    let typed = typed(from, to);
    range(words, from, to, &item(&typed))
        .unwrap_err()
        .current_context()
        .to_string()
}

/// A designator's bytes as typed, from the bounds the test states — the same shape the scanner
/// records for it (`:2-1`, `:1-9`, `:1`).
fn typed(from: &Pick, to: Option<&Pick>) -> Vec<u8> {
    let mut out = b":".to_vec();
    out.extend_from_slice(&bound(from));
    if let Some(to) = to {
        out.push(b'-');
        out.extend_from_slice(&bound(to));
    }
    out
}

/// One bound as written: the number, or `$`.
fn bound(pick: &Pick) -> Vec<u8> {
    match pick {
        Pick::Index(n) => format!("{n}").into_bytes(),
        Pick::Last => b"$".to_vec(),
    }
}

/// The designator whose bytes the failure names.
fn item(text: &[u8]) -> Item<'_> {
    Item {
        text,
        sel: Sel::One(Pick::Index(0)),
    }
}
