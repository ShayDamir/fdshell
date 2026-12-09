//! `run_tail`'s offset contract — the pair the recognition table reads.

use super::run_tail;

/// The offset `run_tail` hands back is the byte **just past** the tail in
/// `line`: that is where `keywords/quoted.rs::span_start` locates the word a
/// closer row scores, so the pair must agree with the line's own bytes.
///
/// End-to-end output cannot observe the offset — its only consumer is
/// [`keyword_kind`](crate::keywords::keyword_kind)'s quote gate, and a word whose
/// first bytes are its keyword is unquoted by construction (the byte in front of
/// such a word is the run's own separator, which [`quoted_word`]
/// stops at) — so the pin holds the offset itself, the rule of
/// `CATCHING_MUTANTS.md` 2 ("probe the mutated state, not only the outcome").
#[test]
fn the_tail_offset_is_the_byte_just_past_the_tail() {
    // A clause keyword written behind whitespace in the run: the tail is `fi`
    // at 7..9, so the offset is 9 and `line[9]` is the byte behind it.
    let line = b"x &&   fi}";
    let (tail, end) = run_tail(line, 4, 9);
    assert_eq!(tail, b"fi");
    assert_eq!(line.get(end), Some(&b'}'));
    // An empty run: the tail is empty and its offset is the run's own trimmed
    // start, so `line[7]` is the first byte of the whitespace the run carried.
    let (tail, end) = run_tail(b"x &&   ", 4, 8);
    assert_eq!(tail, b"");
    assert_eq!(line.get(end), Some(&b' '));
}
