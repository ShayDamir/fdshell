#![allow(clippy::unwrap_used)]

use alloc::vec;
use alloc::vec::Vec;

use crate::mask::MaskBit::{self, Quoted, Unquoted};

use super::super::token::{literal, tokenize};
use super::{completions, earliest_tail, tails};

fn done(pat: &[u8], name: &[u8]) -> Vec<bool> {
    completions(pat, &[], name)
}

fn tail(pat: &[u8], name: &[u8]) -> Vec<bool> {
    tails(pat, &[], name)
}

#[test]
fn literal_decodes_escapes_quotes_and_trailing_backslash() {
    assert_eq!(literal(b"a\\*", &[]).unwrap(), b"a*");
    assert_eq!(
        literal(b"a*b", &[Unquoted, Quoted, Unquoted]).unwrap(),
        b"a*b"
    );
    assert_eq!(literal(b"\\\\", &[]).unwrap(), b"\\");
    assert_eq!(literal(b"\\", &[]).unwrap(), b"\\");
    // A quoted backslash is a literal byte, never an escape.
    assert_eq!(literal(b"\\", &[Quoted]).unwrap(), b"\\");
    assert_eq!(literal(b"[abc", &[]).unwrap(), b"[abc");
    assert_eq!(literal(b"", &[]).unwrap(), b"");
    assert_eq!(literal(b"plain", &[]).unwrap(), b"plain");
}

#[test]
fn literal_is_none_for_a_real_pattern_byte() {
    assert_eq!(literal(b"a?", &[]), None);
    assert_eq!(literal(b"[ab]", &[]), None);
    assert_eq!(literal(b"*", &[]), None);
    // A quoted backslash does not protect the following unquoted `*`.
    assert_eq!(literal(b"\\*", &[Quoted, Unquoted]), None);
    // A quoted `*` is literal, so the decode is the byte itself.
    assert_eq!(literal(b"*", &[Quoted]).unwrap(), b"*");
}

#[test]
fn tokenize_steps_like_the_matcher() {
    let toks = tokenize(b"a\\*?[ab][", &[]);
    assert_eq!(
        toks,
        vec![
            super::super::token::Token::Lit(b'a'),
            super::super::token::Token::Lit(b'*'),
            super::super::token::Token::Any,
            super::super::token::Token::Class(4),
            super::super::token::Token::Lit(b'['),
        ]
    );
    // A quoted `*` is a literal token, not a star.
    assert_eq!(
        tokenize(b"*", &[Quoted]),
        vec![super::super::token::Token::Lit(b'*')]
    );
}

#[test]
fn completions_report_every_matching_prefix() {
    assert_eq!(
        done(b"a*b", b"axxb"),
        vec![false, false, false, false, true]
    );
    assert_eq!(done(b"*", b"abc"), vec![true, true, true, true]);
    assert_eq!(done(b"*", b""), vec![true]);
    assert_eq!(done(b"?", b"ab"), vec![false, true, false]);
    assert_eq!(done(b"", b"ab"), vec![true, false, false]);
    assert_eq!(
        done(b"a*b*c*", b"axbyc"),
        vec![false, false, false, false, false, true]
    );
    assert_eq!(done(b"a*b*c*", b"abc"), vec![false, false, false, true]);
    assert_eq!(done(b"[ab]*", b"ba"), vec![false, true, true]);
    assert_eq!(done(b"[!a]*", b"aa"), vec![false, false, false]);
    assert_eq!(done(b"a*b", b"a"), vec![false, false]);
    // An escaped star is literal: only the exact prefix matches.
    assert_eq!(done(b"a\\*", b"a*"), vec![false, false, true]);
    assert_eq!(done(b"a\\*", b"ax"), vec![false, false, false]);
}

#[test]
fn tails_report_every_matching_suffix() {
    assert_eq!(tail(b"c", b"abc"), vec![false, false, true, false]);
    assert_eq!(tail(b"*", b"abc"), vec![true, true, true, true]);
    // A whole-tail match: `a` matches no tail of `abc` in full.
    assert_eq!(tail(b"a", b"abc"), vec![false, false, false, false]);
    assert_eq!(tail(b"b*", b"abcb"), vec![false, true, false, true, false]);
    assert_eq!(tail(b"", b"ab"), vec![false, false, true]);
    assert_eq!(tail(b"[ab]", b"xa"), vec![false, true, false]);
}

#[test]
fn earliest_tail_takes_the_first_start_with_a_matching_tail() {
    assert_eq!(earliest_tail(b"c", &[], b"abc"), Some(2));
    assert_eq!(earliest_tail(b"b*", &[], b"abcb"), Some(1));
    assert_eq!(earliest_tail(b"a", &[], b"abc"), None);
    assert_eq!(earliest_tail(b"*", &[], b"abc"), Some(0));
    assert_eq!(earliest_tail(b"**", &[], b"abc"), Some(0));
    assert_eq!(earliest_tail(b"*", &[], b""), None);
    assert_eq!(earliest_tail(b"a", &[], b""), None);
    // A pattern matching only the empty tail has no start in `0..n` when
    // the name is empty, but start 0 on a non-empty name matches via `*`.
    assert_eq!(earliest_tail(b"", &[], b"abc"), None);
}

#[test]
fn completion_rows_agree_with_match_component() {
    // The equivalence the rewrite rests on: every `completions`/`tails`
    // entry is exactly `match_component` (dotglob, as the call sites pass
    // it) on the corresponding prefix/suffix.
    let cases: &[(&[u8], &[u8])] = &[
        (b"", b""),
        (b"", b"abc"),
        (b"a*b", b"axxb"),
        (b"a*b", b"ab"),
        (b"*", b".hidden"),
        (b"**", b"zzz"),
        (b"a*b*c*", b"axbyc"),
        (b"[ab]*", b"ba"),
        (b"[!a-z]*", b"1x"),
        (b"[^a]", b"b"),
        (b"[z-a]", b"m"),
        (b"[[:digit:]]*", b"9x"),
        (b"?", b"."),
        (b"a\\*", b"a*"),
        (b"a\\*", b"ax"),
        (b"\\", b"\\"),
        (b"[abc", b"[abc"),
        (b"[]a]", b"]"),
        (b"a?", b"ab"),
        (b"a?", b"a"),
    ];
    for &(pat, name) in cases {
        let got = done(pat, name);
        let got_tails = tail(pat, name);
        assert_eq!(got.len(), name.len() + 1);
        assert_eq!(got_tails.len(), name.len() + 1);
        for k in 0..=name.len() {
            assert_eq!(
                got[k],
                super::super::match_component(pat, &[], &name[..k], true),
                "completions {pat:?} on {name:?} at k={k}"
            );
            assert_eq!(
                got_tails[k],
                super::super::match_component(pat, &[], &name[k..], true),
                "tails {pat:?} on {name:?} at s={k}"
            );
        }
    }
}

#[test]
fn completion_rows_agree_with_match_component_under_a_mask() {
    // Quoted pattern bytes are literal in the DP as in the matcher.
    let mask = [Unquoted, Quoted];
    let got = completions(b"a*", &mask, b"a*");
    assert_eq!(got, vec![false, false, true]);
    assert_eq!(tails(b"a*", &mask, b"a*"), vec![true, false, false]);
    for (k, hit) in got.iter().enumerate() {
        assert_eq!(
            *hit,
            super::super::match_component(b"a*", &mask, &b"a*"[..k], true)
        );
    }
}

#[test]
fn a_long_name_completes_in_one_pass() {
    // Verdict-only length pin: `a*b` on a 2000-byte name completes only
    // at the end, and `*` completes everywhere.
    let mut name = vec![b'a'];
    name.extend(core::iter::repeat_n(b'x', 1998));
    name.push(b'b');
    assert_eq!(name.len(), 2000);
    let mut expected = vec![false; 2001];
    expected[2000] = true;
    assert_eq!(done(b"a*b", &name), expected);
    assert_eq!(done(b"*", &name), vec![true; 2001]);
    assert_eq!(earliest_tail(b"b", &[], &name), Some(1999));
}

#[test]
fn literal_mask_is_built_from_quoted_bits() {
    // `literal` reads the mask through `quoted`, so a mask shorter than
    // the pattern leaves the rest unquoted (the padding rule).
    let mask: &[MaskBit] = &[Quoted];
    assert_eq!(literal(b"*", mask).unwrap(), b"*");
    assert_eq!(literal(b"a*", mask), None);
}
