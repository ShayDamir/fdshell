// mutants: -C --lib -C --test -C glob -C --test -C case -C --test -C pattern -C --test -C pattern_subst -- -E 'test(/^glob::r#match::/) | binary(glob) | binary(case) | binary(pattern) | binary(pattern_subst)'
//! Tokenising a word pattern for the completion DPs, and the literal
//! fast path's decode.
//!
//! The tokeniser steps exactly as `match_component` does, so a token list
//! means the same thing as the pattern bytes: quoted bytes and `\X` pairs
//! are literal, `*`/`?` are wildcards, and an unquoted `[` with a span is
//! a bracket class while one without is a literal `[`. Bracket semantics
//! stay in `bracket::{span,contains}` — the single source of truth.

use alloc::vec::Vec;

use crate::mask::MaskBit;

use super::bracket;
use super::has_unquoted_pattern;

/// One pattern step. `Class` carries the `[` index; its span is re-read
/// through `bracket::contains`, which owns membership.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::glob) enum Token {
    Star,
    Any,
    Lit(u8),
    Class(usize),
}

/// The decoded literal bytes of `pat`, when it carries no unquoted pattern
/// byte; `None` when a wildcard or valid bracket expression is present.
/// Decoding mirrors `match_component`: a quoted byte is itself, an unquoted
/// `\X` pair is `X`, a trailing unquoted `\` is a literal backslash, and an
/// unclosed `[` is a literal byte.
pub(crate) fn literal(pat: &[u8], mask: &[MaskBit]) -> Option<Vec<u8>> {
    if has_unquoted_pattern(pat, mask) {
        return None;
    }
    let mut out = Vec::with_capacity(pat.len());
    let mut i = 0usize;
    while let Some(&b) = pat.get(i) {
        if bracket::quoted(mask, i) || b != b'\\' {
            out.push(b);
            i += 1;
        } else {
            let (decoded, next) = escape_step(pat, i);
            out.push(decoded);
            i = next;
        }
    }
    Some(out)
}

/// The decoded byte of an unquoted `\` step at `i` and the index past it:
/// the next byte, or a literal backslash when `i` is the last byte.
fn escape_step(pat: &[u8], i: usize) -> (u8, usize) {
    match pat.get(i + 1) {
        Some(&nx) => (nx, i + 2),
        None => (b'\\', i + 1),
    }
}

/// Split `pat` into tokens, stepping as `match_component` does.
pub(in crate::glob) fn tokenize(pat: &[u8], mask: &[MaskBit]) -> Vec<Token> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(&b) = pat.get(i) {
        if bracket::quoted(mask, i) {
            out.push(Token::Lit(b));
            i += 1;
        } else {
            match b {
                b'*' => {
                    out.push(Token::Star);
                    i += 1;
                }
                b'?' => {
                    out.push(Token::Any);
                    i += 1;
                }
                b'\\' => {
                    let (decoded, next) = escape_step(pat, i);
                    out.push(Token::Lit(decoded));
                    i = next;
                }
                b'[' => match bracket::span(pat, mask, i) {
                    Some(end) => {
                        out.push(Token::Class(i));
                        i = end;
                    }
                    None => {
                        out.push(Token::Lit(b'['));
                        i += 1;
                    }
                },
                _ => {
                    out.push(Token::Lit(b));
                    i += 1;
                }
            }
        }
    }
    out
}

/// Whether a single-byte token consumes `b`. `Star` never consumes one byte
/// on its own — the DPs propagate reachability across it instead.
pub(in crate::glob) fn matches_byte(tok: Token, pat: &[u8], mask: &[MaskBit], b: u8) -> bool {
    match tok {
        Token::Lit(x) => x == b,
        Token::Any => true,
        Token::Class(at) => bracket::contains(pat, mask, at, b),
        Token::Star => false,
    }
}
