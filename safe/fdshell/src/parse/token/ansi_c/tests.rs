#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

//! Measured rows of bash's `$'…'` quoting (bash 5.3.20 on this machine), read
//! through the tokenizer: the word text is the stored encoding of the decoded
//! bytes (`\` → `\\`, `$` → `\$`, `` ` `` → `` \` ``, any other byte verbatim)
//! and the mask has one bit per stored byte (task #156).

use alloc::{format, vec, vec::Vec};

use super::super::tokenize;
use super::decode::ESCAPES;
use crate::bytes::fold::fold_mask;
use crate::mask::MaskBit;
use crate::mask::tests::runs;
use crate::parse::Token;
use sys::ShortCStr;

/// The word text plus mask of every token of `line`.
fn words(line: &[u8]) -> Vec<(ShortCStr, Vec<MaskBit>)> {
    tokenize(line)
        .unwrap_or_else(|_| panic!("{line:?}"))
        .into_iter()
        .map(|Token { word: t, mask, .. }| (t, mask))
        .collect()
}

/// The bytes of the single argument token of `line`, as its reader folds them.
fn decoded(line: &str) -> Vec<u8> {
    let w = words(line.as_bytes());
    assert_eq!(w.len(), 2, "{line}: one argument word");
    assert_eq!(
        w[1].0.as_bytes().unwrap().len(),
        w[1].1.len(),
        "{line}: mask parity"
    );
    fold_mask(w[1].0.as_bytes().unwrap(), &w[1].1).0
}

#[test]
fn the_escape_table_decodes_one_byte_per_pair() {
    for (name, value) in ESCAPES {
        let line = format!("echo $'\\{}'", *name as char);
        assert_eq!(decoded(&line), vec![*value], "{line}");
    }
}

#[test]
fn digit_runs_follow_bash() {
    for (line, want) in [
        ("echo $'\\1'", vec![1]),
        ("echo $'\\10'", vec![8]),
        ("echo $'\\041'", vec![b'!']),
        ("echo $'\\101'", vec![b'A']),
        ("echo $'\\1000'", vec![b'@', b'0']),
        ("echo $'\\x41'", vec![b'A']),
        ("echo $'\\x100'", vec![0x10, b'0']),
        ("echo $'\\xzz'", vec![b'\\', b'x', b'z', b'z']),
        ("echo $'\\x41\\q'", vec![b'A', b'\\', b'q']),
    ] {
        assert_eq!(decoded(line), want, "{line}");
    }
}

#[test]
fn unicode_runs_encode_as_utf8() {
    for (line, want) in [
        ("echo $'\\u0041'", vec![b'A']),
        ("echo $'\\U00000041'", vec![b'A']),
        ("echo $'\\uD800'", vec![0xED, 0xA0, 0x80]),
        ("echo $'\\U0001F600'", vec![0xF0, 0x9F, 0x98, 0x80]),
    ] {
        assert_eq!(decoded(line), want, "{line}");
    }
}

// The width boundaries of that encoding, each on its own side (bash 5.3.20,
// measured): the last codepoint of one width and the first of the next. The
// widths are the `utf8_len` thresholds, so each row must sit on a threshold —
// one byte, two bytes (`\u0080`), three (`\u0800`), four (`\U0010000`).
#[test]
fn utf8_widths_break_at_their_thresholds() {
    for (line, want) in [
        ("echo $'\\u007f'", vec![0x7F]),
        ("echo $'\\u0080'", vec![0xC2, 0x80]),
        ("echo $'\\u07ff'", vec![0xDF, 0xBF]),
        ("echo $'\\u0800'", vec![0xE0, 0xA0, 0x80]),
        ("echo $'\\uffff'", vec![0xEF, 0xBF, 0xBF]),
        ("echo $'\\U0010000'", vec![0xF0, 0x90, 0x80, 0x80]),
    ] {
        assert_eq!(decoded(line), want, "{line}");
    }
}

#[test]
fn pairs_bash_does_not_know_stay_literal() {
    for (line, want) in [
        ("echo $'\\q'", vec![b'\\', b'q']),
        ("echo $'\\$'", vec![b'\\', b'$']),
        ("echo $'\\`x'", vec![b'\\', b'`', b'x']),
        ("echo $'a\\q b'", vec![b'a', b'\\', b'q', b' ', b'b']),
        ("echo $'a\\r b'", vec![b'a', b'\r', b' ', b'b']),
        ("echo $'a\\nb'", vec![b'a', b'\n', b'b']),
    ] {
        assert_eq!(decoded(line), want, "{line}");
    }
}

#[test]
fn an_escaped_quote_does_not_close_the_span() {
    assert_eq!(decoded("echo $'a\\'b'"), vec![b'a', b'\'', b'b']);
    assert_eq!(decoded("echo $'\\x41\\'b'"), vec![b'A', b'\'', b'b']);
}

#[test]
fn nothing_inside_the_span_expands_or_splits() {
    for (line, want) in [
        ("echo $'a'", vec![b'a']),
        ("echo $'a;b'", vec![b'a', b';', b'b']),
        ("echo $'a|b'", vec![b'a', b'|', b'b']),
        ("echo $'a b'", vec![b'a', b' ', b'b']),
        ("echo $'a#b'", vec![b'a', b'#', b'b']),
        ("echo $'a$b'", vec![b'a', b'$', b'b']),
        ("echo $'a`b'", vec![b'a', b'`', b'b']),
    ] {
        assert_eq!(decoded(line), want, "{line}: the span is one word");
    }
}

#[test]
fn a_decoded_nul_is_fdshells_error_where_bash_drops_it() {
    // bash prints nothing at exit 0 for `$'\0'` and `$'\400'` (measured);
    // fdshell's word buffer is a C string, so the NUL is its documented
    // `ShortCStr` error (README family row, pinned here).
    for line in [
        "echo $'\\0'",
        "echo $'\\400'",
        "echo $'a\\0b'",
        "echo $'\\'",
    ] {
        assert!(tokenize(line.as_bytes()).is_err(), "{line}");
    }
}

#[test]
fn the_span_is_masked_as_one_quoted_region() {
    assert_eq!(words(b"echo $'a\\tb'")[1].1, runs(&[(true, 3)]));
    assert_eq!(words(b"echo $'a\\q'")[1].1, runs(&[(true, 4)]));
    assert_eq!(words(b"echo $x'yz'")[1].1, runs(&[(false, 2), (true, 2)]));
    assert_eq!(words(b"echo $'a'b")[1].1, runs(&[(true, 1), (false, 1)]));
    assert!(
        tokenize(b"echo $'a'").unwrap()[1].fully_quoted,
        "the `$'` pair opens the word's first region"
    );
}
