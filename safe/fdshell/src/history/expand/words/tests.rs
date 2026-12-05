#![allow(clippy::unwrap_used)]

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::history::expand::words::{Item, Pick, Sel, split};

/// The word split, every row measured against bash 5.3.20 on this host (2026-12-05, seeded list,
/// one designator per session): words are **whitespace runs with their source bytes kept**, so a
/// quoted span, a double-quote span, an escape pair, a backtick run and a `$( … )` are each one
/// word — `!3:2` answered `'quoted two'`, `!4:1` answered `"d one"`, `!5:1` answered the escape
/// pair whole (`a\ b`), and the empty `""` span in the middle of a word keeps it one word.
///
/// The break set is the tokenizer's own, which is why a lone `;` is its own word: `!4:*` on
/// `echo aaa; echo bbb` answered `aaa ; echo bbb` (measured) — the semicolon rode between the words
/// as its own word. A multi-word pick joins with **single** spaces even where the source runs were
/// doubles (`!3:*` answered `qword 'quoted two' last`), and the quote state belongs to the walk, so
/// the split cannot disagree with the tokenizer about what is data.
#[test]
fn the_word_split() {
    assert_eq!(
        split(b"echo alpha/beta.gamma.txt extra"),
        vec![
            b"echo".as_slice(),
            b"alpha/beta.gamma.txt".as_slice(),
            b"extra".as_slice()
        ]
    );
    assert_eq!(
        split(b"echo  qword  'quoted two'  last"),
        vec![
            b"echo".as_slice(),
            b"qword".as_slice(),
            b"'quoted two'".as_slice(),
            b"last".as_slice()
        ]
    );
    assert_eq!(
        split(b"echo \"d one\" x"),
        vec![b"echo".as_slice(), b"\"d one\"".as_slice(), b"x".as_slice()]
    );
    assert_eq!(
        split(b"echo a\\ b x"),
        vec![b"echo".as_slice(), b"a\\ b".as_slice(), b"x".as_slice()]
    );
    assert_eq!(
        split(b"echo a\"\"b x"),
        vec![b"echo".as_slice(), b"a\"\"b".as_slice(), b"x".as_slice()]
    );
    assert_eq!(
        split(b"echo `echo x` y"),
        vec![b"echo".as_slice(), b"`echo x`".as_slice(), b"y".as_slice()]
    );
    assert_eq!(
        split(b"echo $(echo x) y"),
        vec![b"echo".as_slice(), b"$(echo x)".as_slice(), b"y".as_slice()]
    );
    assert_eq!(
        split(b"echo aaa; echo bbb"),
        vec![
            b"echo".as_slice(),
            b"aaa".as_slice(),
            b";".as_slice(),
            b"echo".as_slice(),
            b"bbb".as_slice()
        ]
    );
    assert_eq!(
        split(b"  lead  tail  "),
        vec![b"lead".as_slice(), b"tail".as_slice()]
    );
}

/// The picks, each measured with one designator per session against the seeded event 1
/// `echo alpha/beta.gamma.txt extra` and event 3 `echo  qword  'quoted two'  last`
/// (bash 5.3.20, 2026-12-05): word 0 is the command word, `^` is word 1 — the first argument, not
/// word 0 — `$` is the last word, `*` is words 1 to the end, and a range is inclusive of both
/// bounds as written (`!1:0-2` gave three words, `!1:1-2` two, `!1:0-$` and `!1:1-$` their pairs).
/// The last five rows are the multi-word joins, single-spaced, from a source whose runs were
/// doubles.
#[test]
fn the_picks() {
    let event = b"echo alpha/beta.gamma.txt extra";
    let quoted = b"echo  qword  'quoted two'  last";
    assert_eq!(pick(event, b":0", one(Pick::Index(0))), b"echo");
    assert_eq!(
        pick(event, b":1", one(Pick::Index(1))),
        b"alpha/beta.gamma.txt"
    );
    assert_eq!(pick(event, b":2", one(Pick::Index(2))), b"extra");
    assert_eq!(pick(event, b":$", one(Pick::Last)), b"extra");
    assert_eq!(
        pick(event, b":^", one(Pick::Index(1))),
        b"alpha/beta.gamma.txt"
    );
    assert_eq!(
        pick(event, b":*", range(Pick::Index(1), None)),
        b"alpha/beta.gamma.txt extra"
    );
    assert_eq!(
        pick(event, b":0-2", range(Pick::Index(0), Some(Pick::Index(2)))),
        b"echo alpha/beta.gamma.txt extra"
    );
    assert_eq!(
        pick(event, b":1-2", range(Pick::Index(1), Some(Pick::Index(2)))),
        b"alpha/beta.gamma.txt extra"
    );
    assert_eq!(
        pick(event, b":0-$", range(Pick::Index(0), Some(Pick::Last))),
        b"echo alpha/beta.gamma.txt extra"
    );
    assert_eq!(
        pick(event, b":1-$", range(Pick::Index(1), Some(Pick::Last))),
        b"alpha/beta.gamma.txt extra"
    );
    assert_eq!(pick(quoted, b":1", one(Pick::Index(1))), b"qword");
    assert_eq!(pick(quoted, b":2", one(Pick::Index(2))), b"'quoted two'");
    assert_eq!(pick(quoted, b":$", one(Pick::Last)), b"last");
    assert_eq!(
        pick(quoted, b":*", range(Pick::Index(1), None)),
        b"qword 'quoted two' last"
    );
}

/// A pick that lands past the end is the designator's failure, naming the designator **as typed,
/// colon included** — all four messages measured against bash 5.3.20 on this host (2026-12-05):
/// `!1:9` → `:9: bad word specifier`, a reversed range (`!1:2-1`) and one running past the end
/// (`!1:1-9`) the same way, and `!#:1` too, whose text is the line up to the `!` and holds exactly
/// one word (`echo a b !#:1` answers `a`, `echo !#:1` answers the failure).
///
/// The empty-list row is the same rule one step further: the `!#` prefix can hold no words at all
/// when the designator opens the line, and that is a failure, never an empty answer — the message
/// is the designator's own, as in the measured row.
#[test]
fn a_pick_past_the_end_names_the_designator() {
    let event = b"echo alpha/beta.gamma.txt extra";
    assert_eq!(
        fails(event, b":9", one(Pick::Index(9))),
        ":9: bad word specifier"
    );
    assert_eq!(
        fails(event, b":2-1", range(Pick::Index(2), Some(Pick::Index(1)))),
        ":2-1: bad word specifier"
    );
    assert_eq!(
        fails(event, b":1-9", range(Pick::Index(1), Some(Pick::Index(9)))),
        ":1-9: bad word specifier"
    );
    assert_eq!(
        fails(b"echo ", b":1", one(Pick::Index(1))),
        ":1: bad word specifier"
    );
    assert_eq!(
        fails(b"", b":1", one(Pick::Index(1))),
        ":1: bad word specifier"
    );
}

/// The text a designator picks out of `text`.
fn pick(text: &[u8], typed: &[u8], sel: Sel) -> Vec<u8> {
    Item { text: typed, sel }.apply(&split(text)).unwrap()
}

/// The message a designator answers when its pick fails, rendered as the error layer renders it.
fn fails(text: &[u8], typed: &[u8], sel: Sel) -> String {
    Item { text: typed, sel }
        .apply(&split(text))
        .unwrap_err()
        .current_context()
        .to_string()
}

/// A single-word pick.
fn one(pick: Pick) -> Sel {
    Sel::One(pick)
}

/// A range, `to` `None` running to the end.
fn range(from: Pick, to: Option<Pick>) -> Sel {
    Sel::Range(from, to)
}
