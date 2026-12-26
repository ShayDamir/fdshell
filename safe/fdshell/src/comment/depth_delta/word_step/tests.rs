#![allow(clippy::unwrap_used)]

use super::*;
use crate::keywords::Closer;
use crate::keywords::Place;

fn step(
    frag: &[u8],
    line: &[u8],
    word_end: usize,
    place: Place,
    pairing: &mut Pairing,
) -> (i32, Place) {
    let mut place = place;
    let delta = word_step(frag, line, word_end, &mut place, pairing);
    (delta, place)
}

#[test]
fn trailing_backslash_pair_folds_to_the_closer() {
    let mut pairing = Pairing::new();
    pairing.open(Closer::Fi);
    let (delta, _) = step(b"fi\\", b"fi\\\n", 3, Place::Command, &mut pairing);
    assert_eq!(delta, -1);
}

#[test]
fn a_lone_pair_fragment_scores_nothing_and_keeps_the_place() {
    let mut pairing = Pairing::new();
    let (delta, place) = step(b"\\", b"\\\n", 1, Place::Command, &mut pairing);
    assert_eq!(delta, 0);
    assert!(matches!(place, Place::Command));
}

#[test]
fn a_glued_cond_pair_scores_the_keyword_behind_it() {
    let mut pairing = Pairing::new();
    let (delta, _) = step(b"a&&if", b"a&&if", 5, Place::Command, &mut pairing);
    assert_eq!(delta, 1);
}

#[test]
fn a_glued_case_closer_scores_behind_the_pattern() {
    let mut pairing = Pairing::new();
    pairing.open(Closer::Esac);
    let (delta, _) = step(b"b)esac", b"b)esac", 6, Place::Command, &mut pairing);
    assert_eq!(delta, -1);
}

#[test]
fn an_opener_scores_and_a_plain_word_does_not() {
    let mut pairing = Pairing::new();
    let (delta, _) = step(b"if", b"if x", 2, Place::Command, &mut pairing);
    assert_eq!(delta, 1);
    let (delta, _) = step(b"echo", b"echo x", 4, Place::Command, &mut pairing);
    assert_eq!(delta, 0);
}
