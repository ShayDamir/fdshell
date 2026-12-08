#![allow(clippy::unwrap_used)]
use super::*;
use crate::scan::Quotes;

/// The byte length of the tail a definition claims behind its closing brace,
/// measured on the text that follows the brace (so the leading space is part of
/// every row, exactly as the segment scan hands it over).
fn claim(tail: &[u8]) -> usize {
    claimed_tail_len(tail, Quotes::new())
}

/// Every arm the parse layer's collectors take must be claimed, or the definer's
/// span would end early and the collectors would never see the word (LESSONS
/// "Byte-level definer words must be the tokenizer's tokens"). One row per arm:
/// the path family bare and attached, append, clobber, dup, the io-number form,
/// the here-doc, the here-string, and the `&>` family's redirect arms.
#[test]
fn every_collected_arm_is_claimed() {
    // The path family, bare (the operand is the next word) and attached.
    assert_eq!(claim(b" > a"), 4);
    assert_eq!(claim(b" >a"), 3);
    assert_eq!(claim(b" >> a"), 5);
    assert_eq!(claim(b" >>a"), 4);
    assert_eq!(claim(b" >|a"), 4);
    assert_eq!(claim(b" < a"), 4);
    // The dup arms read their target inside the word.
    assert_eq!(claim(b" >&1"), 4);
    assert_eq!(claim(b" <&3"), 4);
    // The io-number form: the digits begin the operator's word.
    assert_eq!(claim(b" 2>&1"), 5);
    assert_eq!(claim(b" 3>f"), 4);
    assert_eq!(claim(b" 2> f"), 5);
    // The here-doc and here-string arms.
    assert_eq!(claim(b" <<E"), 4);
    assert_eq!(claim(b" <<-E"), 5);
    assert_eq!(claim(b" <<<x"), 5);
    // The `&>` family's redirect arms.
    assert_eq!(claim(b" &>f"), 4);
    assert_eq!(claim(b" &>>f"), 5);
    assert_eq!(claim(b" &>> f"), 6);
}

/// A quoted operator word is word data (task #247's rule for the definer words),
/// so the byte rule declines it and the definition ends at its brace — the
/// pinned control next to the collector's own quoted-operator gate.
#[test]
fn a_quoted_operator_word_is_declined() {
    assert_eq!(claim(b" \">\" /dev/null"), 0);
    assert_eq!(claim(b" '>'a"), 0);
    // The same word as an operand is claimed: the operator is the redirect word,
    // the quoted word is its target (`> "$v"` is one redirection).
    assert_eq!(claim(b" > \"$v\""), 7);
    assert_eq!(claim(b" > 'a'"), 6);
}

/// The first word that is not a redirect word ends the claim, so the plain-word
/// tail stays the documented define-and-call idiom and a glued word stays the
/// resume-gap pin (`segment/tests.rs`).
#[test]
fn the_claim_stops_at_the_first_plain_word() {
    assert_eq!(claim(b" echo hi"), 0);
    assert_eq!(claim(b"echo hi"), 0);
    assert_eq!(claim(b" echo"), 0);
    // Stopped mid-list: only the redirection in front of the plain word goes.
    assert_eq!(claim(b" > a echo hi"), 4);
    assert_eq!(claim(b" >a f"), 3);
    // A pipeline, a background `&` and a comment are never the definer's tail.
    assert_eq!(claim(b" | cat"), 0);
    assert_eq!(claim(b" & sleep 0.3"), 0);
    assert_eq!(claim(b" # comment"), 0);
    assert_eq!(claim(b""), 0);
    // The `&>` family's pidvar arms: the block tail refuses them at a closer, so
    // the byte rule declines them and no collector is asked to judge the word.
    assert_eq!(claim(b" &>&job"), 0);
    assert_eq!(claim(b" &>|&job"), 0);
}

/// Two redirections in one definition: both are claimed, in source order, since
/// the list is the definition's and last-wins per target fd is the run rule.
#[test]
fn a_whole_redirect_list_is_claimed() {
    assert_eq!(claim(b" > a > b"), 8);
    assert_eq!(claim(b" > a 2>&1"), 9);
    assert_eq!(claim(b" >a <&0"), 7);
}

/// The walk's state must settle every word whole: a word-split byte inside a
/// double quote, a single quote, a backtick region or a `$( … )` region is word
/// content, so a bare operator's operand is the whole word and the claim reaches
/// the end of the tail. Each row drives one flag of [`super::bare`], so the
/// flags are individually pinned (a walk that read the byte as syntax would stop
/// at the space and claim 2).
#[test]
fn a_split_byte_inside_a_region_stays_word_content() {
    assert_eq!(claim(b" > \"a b\""), 8);
    assert_eq!(claim(b" > 'a b'"), 8);
    assert_eq!(claim(b" > `a b`"), 8);
    assert_eq!(claim(b" > $(a b)"), 9);
    // An escape pair is one unit too (the walk consumes it whole).
    // The escape pair is one unit too (the walk consumes it whole): the operand
    // `a\ b` runs to the end of the tail.
    assert_eq!(claim(b" > a\\ b"), 7);
}

/// The comment rule at the walk's own terms: a `#` at a word start ends the claim
/// before the word is read, so a comment never becomes a bare operator's operand
/// — the claim is the operator's own bytes.
#[test]
fn a_comment_ends_the_claim_before_it_is_read() {
    assert_eq!(claim(b" > #x"), 2);
    assert_eq!(claim(b" > a #x"), 4);
    // A `#` inside a word is content, not a comment start.
    assert_eq!(claim(b" > a#b"), 6);
}

/// The walk standing at the end of the text after a claimed word is the answer:
/// a bare operator with no operand claims only its own bytes, and a claimed
/// operand runs to the end of the tail (trailing gap included).
#[test]
fn the_walk_stops_at_the_end_of_the_text() {
    assert_eq!(claim(b" > "), 2);
    assert_eq!(claim(b" > a "), 4);
    assert_eq!(claim(b" > a"), 4);
    assert_eq!(claim(b" >"), 2);
    assert_eq!(claim(b" > a >"), 6);
}
