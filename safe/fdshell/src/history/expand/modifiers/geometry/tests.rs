#![allow(clippy::unwrap_used)]

use alloc::format;
use alloc::vec::Vec;

use crate::history::expand::modifiers::Mod;
use crate::history::expand::modifiers::apply_all;

/// The three cuts, each on the selection the word designators answered — bash 5.3.20 on this host,
/// 2026-12-05, one designator per session, against the seeded event 1
/// `echo alpha/beta.gamma.txt extra`: `!1:1:h` printed `echo alpha`, `!1:1:t` printed
/// `echo beta.gamma.txt`, `!1:1:r` printed `echo alpha/beta.gamma`, and `!1:1:e` printed
/// `echo .txt` — the extension keeps its dot, the tail does not keep its slash, so the three
/// directions are separate rows.
///
/// A text with nothing to cut answers whole: `!1:2:h`, `!1:2:t`, `!1:2:r`, `!1:2:e` each answered
/// plain `extra`. The rows pass through the chain, which is what bash's own shape is, and they run
/// on the **whole selection as one string**: `!1:0-2:t` answered `beta.gamma.txt extra` — a slash
/// in one word cut the words that came after it too — and `!1:*:h` answered `alpha`.
#[test]
fn the_three_cuts() {
    let word = b"alpha/beta.gamma.txt";
    assert_eq!(apply(&[Mod::Head], word), b"alpha");
    assert_eq!(apply(&[Mod::Tail], word), b"beta.gamma.txt");
    assert_eq!(apply(&[Mod::Root], word), b"alpha/beta.gamma");
    assert_eq!(apply(&[Mod::Ext], word), b".txt");
    assert_eq!(apply(&[], word), word);
    for mod_ in [Mod::Head, Mod::Tail, Mod::Root, Mod::Ext] {
        let label = format!("{mod_:?} has nothing to cut");
        assert_eq!(apply(&[mod_], b"extra"), b"extra", "{label}");
    }
    assert_eq!(
        apply(&[Mod::Tail], b"echo alpha/beta.gamma.txt extra"),
        b"beta.gamma.txt extra"
    );
    assert_eq!(apply(&[Mod::Head], b"alpha/beta.gamma.txt extra"), b"alpha");
}

/// The chain's order shows through the cuts, measured as `!1:1:t:h` against `!1:1:h:t`
/// (bash 5.3.20, 2026-12-05): the first answered `beta.gamma.txt`, the second `alpha`. Both rows
/// are here so the two orders cannot be merged.
#[test]
fn the_chain_order_shows_through_the_cuts() {
    let word = b"alpha/beta.gamma.txt";
    assert_eq!(apply(&[Mod::Tail, Mod::Head], word), b"beta.gamma.txt");
    assert_eq!(apply(&[Mod::Head, Mod::Tail], word), b"alpha");
}

/// The text after the chain, which is what the plan's rows measured.
fn apply(mods: &[Mod<'_>], text: &[u8]) -> Vec<u8> {
    let mut text = text.to_vec();
    apply_all(mods, &mut text).unwrap();
    text
}
