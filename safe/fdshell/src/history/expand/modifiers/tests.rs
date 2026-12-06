#![allow(clippy::unwrap_used)]

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::history::expand::modifiers::Mod;
use crate::history::expand::modifiers::apply_all;

/// The quoting steps quote the **final** text, so every other step works on the unquoted selection
/// and only one quoting shape survives — the last one in the chain. Measured against bash 5.3.20 on
/// this host (2026-12-05, one designator per session, seeded event 1
/// `echo alpha/beta.gamma.txt extra` and event 3 `echo  qword  'quoted two'  last`):
///
/// - `!1:1:q:t` printed `echo 'beta.gamma.txt'` and `!1:1:h:q` printed `echo 'alpha'`. A chain that
///   quoted step by step would answer `beta.gamma.txt'` and `'alpha` — unbalanced — so the row that
///   pins the rule is the pair with a cut after the quote.
/// - `!3:2:q:x` printed `echo ''\''quoted' 'two'\'''` (the split shape) and `!3:2:x:q` printed
///   `echo ''\''quoted two'\'''` (the whole-word shape): which quoting step comes **last** is what
///   decides, and the two orders differ.
///
/// Where a quoting step sits among the cuts makes no difference, so those rows answer the same; a
/// selection with one part does too, which is why `:q` and `:x` on a single word are one row. The
/// quoting bytes are readline's own (each `'` inside written `'\\''`).
#[test]
fn quoting_quotes_the_final_text() {
    let word = b"alpha/beta.gamma.txt";
    let quoted = b"'quoted two'";
    assert_eq!(apply(&[Mod::Quote, Mod::Tail], word), b"'beta.gamma.txt'");
    assert_eq!(apply(&[Mod::Tail, Mod::Quote], word), b"'beta.gamma.txt'");
    assert_eq!(apply(&[Mod::Head, Mod::Quote], word), b"'alpha'");
    assert_eq!(apply(&[Mod::Quote, Mod::Head], word), b"'alpha'");
    assert_eq!(
        apply(&[Mod::Quote, Mod::Split], quoted),
        b"''\\''quoted' 'two'\\'''"
    );
    assert_eq!(
        apply(&[Mod::Split, Mod::Quote], quoted),
        b"''\\''quoted two'\\'''"
    );
    assert_eq!(apply(&[Mod::Quote], quoted), b"''\\''quoted two'\\'''");
    assert_eq!(apply(&[Mod::Split], quoted), b"''\\''quoted' 'two'\\'''");
    assert_eq!(apply(&[Mod::Quote], word), apply(&[Mod::Split], word));
}

/// The substitution steps, each row the designator bash measured (bash 5.3.20, 2026-12-05, one
/// designator per session, seeded event 1): `:s` replaces the **first** occurrence
/// (`!1:1:s/a/A/` printed `echo Alpha/beta.gamma.txt`), `:gs` every one (`!1:gs/a/A/` printed
/// `echo echo AlphA/betA.gAmmA.txt extrA`), and the delimiter is any single byte
/// (`!1:s#a#A#` printed `echo echo Alpha/beta.gamma.txt extra`). The last delimiter may be left
/// off — `!1:1:s/a/A` answers the same as the closed form — and then the new part runs to the end
/// of the line, so mid-line `!1:1:s/a/A rest` printed `echo A restlpha/beta.gamma.txt` with the
/// ` A rest` riding inside the new part.
///
/// The two failure messages are separate rows: an empty old asks for a substitution this session
/// never made (`!1:s//x/` → `:s//x/: no previous substitution`), a non-empty one that matches
/// nothing is the failure #21 pinned (`!1:s/zzz/yyy/` → `:s/zzz/yyy/: substitution failed`). Both
/// name the substitution as typed, and both mean nothing runs.
///
/// A new part that **re-introduces the old one** is the global loop's test (measured 2026-12-06,
/// bash 5.3.20, same seed, one designator per session): `!1:1:s/a/Aa/` printed
/// `Aalpha/beta.gamma.txt`, `!1:1:gs/a/Aa/` printed `AalphAa/betAa.gAammAa.txt`,
/// `!1:gs/a/Aa/` printed `echo AalphAa/betAa.gAammAa.txt extrAa`, and the shape with the old part
/// at the *start* of the new one, `!1:1:gs/a/aA/`, printed `aAlphaA/betaA.gaAmmaA.txt`. Bash walks
/// the original text once and never re-reads bytes it has already written, so each occurrence is
/// replaced exactly once; a loop that rescans its own output never stops on these rows.
#[test]
fn the_substitution_steps() {
    let word = b"alpha/beta.gamma.txt";
    let joined = b"echo alpha/beta.gamma.txt extra";
    assert_eq!(
        apply(&[sub(false, b"a", b"A", b"/a/A/")], word),
        b"Alpha/beta.gamma.txt"
    );
    assert_eq!(
        apply(&[sub(false, b"a", b"A", b"#a#A#")], joined),
        b"echo Alpha/beta.gamma.txt extra"
    );
    assert_eq!(
        apply(&[sub(true, b"a", b"A", b"/a/A/")], joined),
        b"echo AlphA/betA.gAmmA.txt extrA"
    );
    assert_eq!(
        apply(&[sub(false, b"a", b"Aa", b"/a/Aa/")], word),
        b"Aalpha/beta.gamma.txt"
    );
    assert_eq!(
        apply(&[sub(true, b"a", b"Aa", b"/a/Aa/")], word),
        b"AalphAa/betAa.gAammAa.txt"
    );
    assert_eq!(
        apply(&[sub(true, b"a", b"Aa", b"/a/Aa/")], joined),
        b"echo AalphAa/betAa.gAammAa.txt extrAa"
    );
    assert_eq!(
        apply(&[sub(true, b"a", b"aA", b"/a/aA/")], word),
        b"aAlphaA/betaA.gaAmmaA.txt"
    );
    assert_eq!(
        apply(&[sub(false, b"a", b"A", b"/a/A")], word),
        b"Alpha/beta.gamma.txt"
    );
    assert_eq!(
        apply(&[sub(false, b"a", b"A rest", b"/a/A rest")], word),
        b"A restlpha/beta.gamma.txt"
    );
    assert_eq!(
        message(&[sub(false, b"zzz", b"yyy", b"/zzz/yyy/")], joined),
        ":s/zzz/yyy/: substitution failed"
    );
    assert_eq!(
        message(&[sub(false, b"", b"x", b"//x/")], joined),
        ":s//x/: no previous substitution"
    );
}

/// The text after the chain; the rows that answer a failure use [`message`] instead.
fn apply(mods: &[Mod<'_>], text: &[u8]) -> Vec<u8> {
    let mut text = text.to_vec();
    apply_all(mods, &mut text).unwrap();
    text
}

/// The message the chain answers, rendered as the error layer renders it.
fn message(mods: &[Mod<'_>], text: &[u8]) -> String {
    let mut text = text.to_vec();
    apply_all(mods, &mut text)
        .unwrap_err()
        .current_context()
        .to_string()
}

/// One substitution of the chain, with its parts and the bytes its messages name as typed.
fn sub<'a>(global: bool, old: &'a [u8], new: &'a [u8], typed: &'a [u8]) -> Mod<'a> {
    Mod::Sub {
        global,
        old,
        new,
        typed,
    }
}
