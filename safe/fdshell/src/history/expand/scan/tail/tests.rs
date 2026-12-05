#![allow(clippy::unwrap_used)]

use alloc::format;
use alloc::{vec, vec::Vec};
use core::ops::Range;

use crate::history::expand::modifiers::Mod;
use crate::history::expand::scan::tail::bound::{digits, len_of, value};
use crate::history::expand::scan::{Found, Kind, designators};
use crate::history::expand::words::{Item, Pick, Sel};

/// The word-designator slot, each row a designator the scan grows over its tail: the `:`-forms
/// `:n`/`:$`/`:^`/`:*` and the ranges `n-m`/`n-$`, every one measured against bash 5.3.20 on this
/// host (2026-12-05, seeded list `echo alpha/beta.gamma.txt extra` as event 1) — `!1:1` answered
/// `alpha/beta.gamma.txt`, `!1:$` and `!1:2` both `extra`, `!1:^` word 1, `!1:*` `alpha/… extra`,
/// `!1:0-2` and `!1:0-$` all three words, `!1:1-2` the two after the command word.
///
/// `:9`, `:2-1` and `:1-9` parse fine here and answer their failure when the pick runs (the
/// messages are [`words`](crate::history::expand::words)'s pins); a dash that closes nothing is consumed and answers its left
/// side alone (`echo !1:1-` answered word 1), and so is a dash that opens the slot
/// (`echo !echoT-b` printed `echo echoTb` — word 0, and the `b` copied verbatim), while a written
/// right bound makes it a range (`echo !echoT-$` answered both words).
#[test]
fn the_word_designator_slot() {
    assert_eq!(
        one(b"echo !1:1"),
        found(
            5..9,
            7,
            Kind::Number(b"1"),
            item(b":1", Sel::One(Pick::Index(1))),
            vec![]
        )
    );
    assert_eq!(
        one(b"echo !1:$"),
        found(
            5..9,
            7,
            Kind::Number(b"1"),
            item(b":$", Sel::One(Pick::Last)),
            vec![]
        )
    );
    assert_eq!(
        one(b"echo !1:^"),
        found(
            5..9,
            7,
            Kind::Number(b"1"),
            item(b":^", Sel::One(Pick::Index(1))),
            vec![]
        )
    );
    assert_eq!(
        one(b"echo !1:*"),
        found(
            5..9,
            7,
            Kind::Number(b"1"),
            item(b":*", Sel::Range(Pick::Index(1), None)),
            vec![]
        )
    );
    assert_eq!(
        one(b"echo !1:0-2"),
        found(
            5..11,
            7,
            Kind::Number(b"1"),
            item(b":0-2", Sel::Range(Pick::Index(0), Some(Pick::Index(2)))),
            vec![]
        )
    );
    assert_eq!(
        one(b"echo !1:1-$"),
        found(
            5..11,
            7,
            Kind::Number(b"1"),
            item(b":1-$", Sel::Range(Pick::Index(1), Some(Pick::Last))),
            vec![]
        )
    );
    assert_eq!(
        one(b"echo !1:9"),
        found(
            5..9,
            7,
            Kind::Number(b"1"),
            item(b":9", Sel::One(Pick::Index(9))),
            vec![]
        )
    );
    assert_eq!(
        one(b"echo !1:2-1"),
        found(
            5..11,
            7,
            Kind::Number(b"1"),
            item(b":2-1", Sel::Range(Pick::Index(2), Some(Pick::Index(1)))),
            vec![]
        )
    );
    assert_eq!(
        one(b"echo !1:1-"),
        found(
            5..10,
            7,
            Kind::Number(b"1"),
            item(b":1-", Sel::One(Pick::Index(1))),
            vec![]
        )
    );
    assert_eq!(
        one(b"echo !echoT-b"),
        found(
            5..12,
            11,
            Kind::StartsWith(b"echoT"),
            item(b"-", Sel::One(Pick::Index(0))),
            vec![]
        )
    );
    assert_eq!(
        one(b"echo !echoT-$"),
        found(
            5..13,
            11,
            Kind::StartsWith(b"echoT"),
            item(b"-$", Sel::Range(Pick::Index(0), Some(Pick::Last))),
            vec![]
        )
    );
}

/// The modifier chain, read left to right, span extended over every step it takes
/// (`echo !1:1:h` printed `echo alpha`, `…:t` printed `echo beta.gamma.txt`, `…:r` printed
/// `echo alpha/beta.gamma`, `…:e` printed `echo .txt` — the extension keeps its dot, measured
/// 2026-12-05). `:q` and `:x` are the quoting steps; the substitution takes any single byte as its
/// delimiter (`!1:s#a#A#` worked), its last delimiter may be left off — and then the new part runs
/// to the end of the line, so mid-line `echo !1:1:s/a/A rest` answered `A restlpha/…` with the
/// ` A rest` riding inside the new part.
///
/// A byte the chain does not know stops the designator: `!1:1:2` is the divergence row (bash
/// answers its own `unrecognized history modifier`; fdshell answers word 1 with the `:2` kept), so
/// the span ends before it. Two steps both parse, and which one is last matters at apply time —
/// the quoting rule is [`modifiers`](crate::history::expand::modifiers)'s pin.
#[test]
fn the_modifier_chain() {
    for (letter, mod_) in [
        ('h', Mod::Head),
        ('t', Mod::Tail),
        ('r', Mod::Root),
        ('e', Mod::Ext),
        ('q', Mod::Quote),
        ('x', Mod::Split),
    ] {
        assert_eq!(
            one(&format!("echo !1:1:{letter}").into_bytes()),
            found(
                5..11,
                7,
                Kind::Number(b"1"),
                item(b":1", Sel::One(Pick::Index(1))),
                vec![mod_]
            )
        );
    }
    assert_eq!(
        one(b"echo !1:1:s/a/A/"),
        found(
            5..16,
            7,
            Kind::Number(b"1"),
            item(b":1", Sel::One(Pick::Index(1))),
            vec![sub(false, b"a", b"A", b"/a/A/")],
        )
    );
    assert_eq!(
        one(b"echo !1:gs/a/A/"),
        found(
            5..15,
            7,
            Kind::Number(b"1"),
            None,
            vec![sub(true, b"a", b"A", b"/a/A/")]
        )
    );
    assert_eq!(
        one(b"echo !1:s#a#A#"),
        found(
            5..14,
            7,
            Kind::Number(b"1"),
            None,
            vec![sub(false, b"a", b"A", b"#a#A#")]
        )
    );
    assert_eq!(
        one(b"echo !1:1:s/a/A"),
        found(
            5..15,
            7,
            Kind::Number(b"1"),
            item(b":1", Sel::One(Pick::Index(1))),
            vec![sub(false, b"a", b"A", b"/a/A")],
        )
    );
    assert_eq!(
        one(b"echo !1:1:s/a/A rest"),
        found(
            5..20,
            7,
            Kind::Number(b"1"),
            item(b":1", Sel::One(Pick::Index(1))),
            vec![sub(false, b"a", b"A rest", b"/a/A rest")],
        )
    );
    assert_eq!(
        one(b"echo !1:1:2"),
        found(
            5..9,
            7,
            Kind::Number(b"1"),
            item(b":1", Sel::One(Pick::Index(1))),
            vec![]
        )
    );
    assert_eq!(
        one(b"echo !1:1:q:t"),
        found(
            5..13,
            7,
            Kind::Number(b"1"),
            item(b":1", Sel::One(Pick::Index(1))),
            vec![Mod::Quote, Mod::Tail],
        )
    );
    assert_eq!(
        one(b"echo !1:1:t:q"),
        found(
            5..13,
            7,
            Kind::Number(b"1"),
            item(b":1", Sel::One(Pick::Index(1))),
            vec![Mod::Tail, Mod::Quote],
        )
    );
}

/// The family arms — the shorthand of the word-designator grammar, each measured with one
/// designator per session against the seeded event `echo  qword  'quoted two'  last`
/// (bash 5.3.20, 2026-12-05): `!$` answered `last`, `!^` answered `qword`, `!*` answered
/// `qword 'quoted two' last`. They name the previous event and carry their one designator as the
/// item, whose bytes are the arm's own byte.
///
/// `!#` is the arm that names no entry: the line being typed, as far as the designator has
/// reached — `echo !#` printed `echo echo `, `echo a!#` printed `aecho a`, and with a slot of its
/// own `echo a b !#:1` answered `a` while `echo !#:1` answered the failure (the prefix holds one
/// word and the designator's own slot is not a word). The prefix's own bytes are the caller's line
/// (see [`designate`](crate::history::expand::designate)), so the arm carries no text.
#[test]
fn the_family_arms() {
    assert_eq!(
        one(b"echo !$"),
        found(
            5..7,
            7,
            Kind::Previous,
            item(b"$", Sel::One(Pick::Last)),
            vec![]
        )
    );
    assert_eq!(
        one(b"echo !^"),
        found(
            5..7,
            7,
            Kind::Previous,
            item(b"^", Sel::One(Pick::Index(1))),
            vec![]
        )
    );
    assert_eq!(
        one(b"echo !*"),
        found(
            5..7,
            7,
            Kind::Previous,
            item(b"*", Sel::Range(Pick::Index(1), None)),
            vec![]
        )
    );
    assert_eq!(
        one(b"echo !#"),
        found(5..7, 7, Kind::CurrentLine, None, vec![])
    );
    assert_eq!(
        one(b"echo a b !#:1"),
        found(
            9..13,
            11,
            Kind::CurrentLine,
            item(b":1", Sel::One(Pick::Index(1))),
            vec![]
        )
    );
    assert_eq!(
        one(b"echo !#:$"),
        found(
            5..9,
            7,
            Kind::CurrentLine,
            item(b":$", Sel::One(Pick::Last)),
            vec![]
        )
    );
    assert_eq!(
        one(b"echo !*:s/a/A/"),
        found(
            5..14,
            7,
            Kind::Previous,
            item(b"*", Sel::Range(Pick::Index(1), None)),
            vec![sub(false, b"a", b"A", b"/a/A/")],
        )
    );
}

/// The designator of `line`, which must be exactly one.
fn one(line: &[u8]) -> Found<'_> {
    let founds = designators(line);
    assert_eq!(
        founds.len(),
        1,
        "exactly one designator expected in {line:?}"
    );
    founds.into_iter().next().unwrap()
}

/// The expected designator: the arm's span and event part, plus the tail the scan grew over it.
fn found<'a>(
    span: Range<usize>,
    event_end: usize,
    kind: Kind<'a>,
    item: Option<Item<'a>>,
    mods: Vec<Mod<'a>>,
) -> Found<'a> {
    Found {
        span,
        event_end,
        kind,
        item,
        mods,
    }
}

/// The word designator the tail parsed: its bytes as typed, and the pick they spell.
fn item(text: &[u8], sel: Sel) -> Option<Item<'_>> {
    Some(Item { text, sel })
}

/// One substitution of the chain, with the bytes its failure messages name.
fn sub<'a>(global: bool, old: &'a [u8], new: &'a [u8], typed: &'a [u8]) -> Mod<'a> {
    Mod::Sub {
        global,
        old,
        new,
        typed,
    }
}

/// The bounds are read through the parser's own number rule, pinned at the helper's granularity
/// because the grammar only ever reaches a digit run with a digit in front of it: a run is the run
/// (`!1:1-12` spells a range to word 12, measured 2026-12-05 — the designator's span is what the
/// first row pins, the pick it makes is [`words`](crate::history::expand::words)'s rows), a byte that
/// is not a digit is no run, and `$` is a bound of one byte.
#[test]
fn the_bounds_are_read_through_the_number_rule() {
    assert_eq!(digits(b"echo !1:1-12", 10), Some(b"12".as_slice()));
    assert_eq!(digits(b"echo !1:1-x", 10), None);
    assert_eq!(len_of(b"echo !1:1-12", 10), Some(2));
    assert_eq!(len_of(b"echo !1:1-$", 10), Some(1));
    assert_eq!(len_of(b"echo !1:1-x", 10), None);
    assert_eq!(value(b"12"), Some(12));
    assert_eq!(value(b"x"), None);
    assert_eq!(
        one(b"echo !1:1-12"),
        found(
            5..12,
            7,
            Kind::Number(b"1"),
            item(b":1-12", Sel::Range(Pick::Index(1), Some(Pick::Index(12)))),
            vec![]
        )
    );
}

/// A letter the chain does not know stops the designator, and its bytes are copied verbatim by the
/// walk — `echo !1:gx/a/x/` ends the designator at the `g` and keeps the rest. Measured
/// (bash 5.3.20, 2026-12-05): bash answers `''echo'' 'alpha/beta.gamma.txt' 'extra'/a/x/` — it reads
/// a lone `g` as a modifier of its own and applies the `x` that follows — while fdshell copies from
/// the byte it does not know, the divergence README owns (the same rule as the `!1:1:2` row there).
#[test]
fn a_letter_the_chain_does_not_know_stops_it() {
    assert_eq!(
        one(b"echo !1:gx/a/x/"),
        found(5..7, 7, Kind::Number(b"1"), None, vec![])
    );
    assert_eq!(
        one(b"echo !1:g"),
        found(5..7, 7, Kind::Number(b"1"), None, vec![])
    );
}
