// mutants: -C --lib -- -E 'test(/^history::expand::modifiers::/)'

//! The quoting steps, measured against bash 5.3.20 on this host (2026-12-05).
//!
//! `:q` quotes the whole text as one word, `:x` splits it on whitespace and quotes each part,
//! joining them with a space — the two answers differ (`!3:2:q` → `'quoted two'` inside
//! readline quoting versus `!3:2:x` → two quoted parts), so the pair is never merged. The
//! quoting is the readline shape: the whole word between `'…'`, every `'` inside written
//! `'\\''`.

use alloc::vec::Vec;

/// The quoting bytes: a word between `'…'`, every `'` inside written `'\\''`.
const QUOTE: u8 = b'\'';
const ESCAPED: &[u8] = b"'\\''";

/// `:q` — the whole text as one readline-quoted word.
pub(super) fn quote_all(text: &mut Vec<u8>) {
    let mut out = quote(text);
    core::mem::swap(text, &mut out);
}

/// `:x` — each whitespace part of the text quoted, joined by the single space bash used.
pub(super) fn quote_parts(text: &mut Vec<u8>) {
    let parts = whitespace_parts(text);
    let mut out: Vec<u8> = Vec::new();
    for (n, part) in parts.iter().enumerate() {
        if n > 0 {
            out.push(b' ');
        }
        out.extend_from_slice(&quote(part));
    }
    *text = out;
}

/// The whitespace-separated parts of the text, none of them empty.
fn whitespace_parts(text: &[u8]) -> Vec<&[u8]> {
    let mut parts: Vec<&[u8]> = Vec::new();
    let mut start: Option<usize> = None;
    for (n, byte) in text.iter().enumerate() {
        if byte.is_ascii_whitespace() {
            if let Some(from) = start.take()
                && let Some(part) = text.get(from..n)
            {
                parts.push(part);
            }
        } else if start.is_none() {
            start = Some(n);
        }
    }
    if let Some(from) = start
        && let Some(part) = text.get(from..)
    {
        parts.push(part);
    }
    parts
}

/// One word in readline's quoting: between `'…'`, every `'` written `'\\''`.
fn quote(word: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    out.push(QUOTE);
    for byte in word {
        if *byte == QUOTE {
            out.extend_from_slice(ESCAPED);
        } else {
            out.push(*byte);
        }
    }
    out.push(QUOTE);
    out
}
