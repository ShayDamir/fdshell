#![allow(clippy::unwrap_used)]

//! Helper-level pins for the transform family (task #718): each row feeds the
//! helper the text the program hands it and asserts the helper's **own** answer
//! (the bash value is in the row comment; the program-level rows live in
//! `tests/transform.rs`).

use alloc::vec;

use sys::ImportedStr;
use sys::ShortCStr;

use crate::state::ShellState;

use super::attrs;
use super::escape;
use super::quote;

fn s(lit: &'static core::ffi::CStr) -> ShortCStr {
    ShortCStr::from(lit)
}

fn eq(a: impl AsRef<[u8]>, b: impl AsRef<[u8]>) {
    assert_eq!(a.as_ref(), b.as_ref());
}

/// `abc` → `'abc'`; a space keeps the `'…'` form; an embedded `'` becomes
/// `'\''` (bash 5.3.20: `'a'\''b'`).
#[test]
fn the_quote_form_is_measured() {
    eq(quote::quote(b"abc"), b"'abc'");
    eq(quote::quote(b"a b"), b"'a b'");
    eq(quote::quote(b"a'b"), b"'a'\\''b'");
    eq(quote::quote(b"a\"b"), b"'a\"b'");
    eq(quote::quote(b""), b"''");
}

/// The `$'…'` form for control bytes: the named set and 3-digit octal, `\\`
/// and `\'` doubled (bash 5.3.20: `$'\a'`, `$'\001'`, `$'\177'`, `$'\E'`).
#[test]
fn the_control_form_is_measured() {
    eq(quote::quote(&[0x07]), b"$'\\a'");
    eq(quote::quote(&[0x08]), b"$'\\b'");
    eq(quote::quote(&[0x09]), b"$'\\t'");
    eq(quote::quote(&[0x0a]), b"$'\\n'");
    eq(quote::quote(&[0x0b]), b"$'\\v'");
    eq(quote::quote(&[0x0c]), b"$'\\f'");
    eq(quote::quote(&[0x0d]), b"$'\\r'");
    eq(quote::quote(&[0x01]), b"$'\\001'");
    eq(quote::quote(&[0x7f]), b"$'\\177'");
    eq(quote::quote(&[0x1b]), b"$'\\E'");
    eq(quote::quote(b"a\\b"), b"'a\\b'");
    eq(quote::quote(b"a\x01b'c"), b"$'a\\001b\\'c'");
    eq(quote::quote(b"a\x01\\b"), b"$'a\\001\\\\b'");
    // A printable space in the needs form stays literal (bash 5.3.20).
    eq(quote::quote(b"a\x01 "), b"$'a\\001 '");
}

/// A valid printable UTF-8 sequence stays literal; an invalid high byte goes to
/// octal one byte at a time (bash 5.3.20: `'aBé'`, `$'\351'`, `$'é\001'`).
#[test]
fn the_utf8_rule_is_measured() {
    eq(quote::quote(b"aB\xC3\xA9"), b"'aB\xC3\xA9'");
    eq(quote::quote(&[0xe9]), b"$'\\351'");
    eq(quote::quote(b"\xC3\xA9\x01"), b"$'\xC3\xA9\\001'");
    eq(quote::quote(&[0xc3, 0x28]), b"$'\\303('");
}

/// The non-printable codepoints go to octal, one byte at a time (bash 5.3.20,
/// measured): the C1 control, the surrogate, the two line separators and the
/// noncharacters. Each lead-byte class that holds a printable codepoint stays
/// literal (`'…'`), including the unassigned gap — fdshell keeps the gap
/// literal where bash escapes it, the pinned divergence.
#[test]
fn the_printable_rule_is_measured() {
    let lit = |bytes: &[u8]| {
        let mut out = vec![b'\''];
        out.extend_from_slice(bytes);
        out.push(b'\'');
        out
    };
    eq(quote::quote(&[0xc2, 0x80]), b"$'\\302\\200'");
    eq(quote::quote(&[0xed, 0xa0, 0x80]), b"$'\\355\\240\\200'");
    eq(quote::quote(&[0xe2, 0x80, 0xa8]), b"$'\\342\\200\\250'");
    eq(quote::quote(&[0xe2, 0x80, 0xa9]), b"$'\\342\\200\\251'");
    eq(quote::quote(&[0xef, 0xb7, 0x90]), b"$'\\357\\267\\220'");
    eq(quote::quote(&[0xef, 0xbf, 0xbe]), b"$'\\357\\277\\276'");
    eq(quote::quote(&[0xe0, 0xa0, 0x80]), lit(&[0xe0, 0xa0, 0x80]));
    eq(quote::quote(&[0xe1, 0x80, 0x80]), lit(&[0xe1, 0x80, 0x80]));
    eq(quote::quote(&[0xed, 0x9f, 0x80]), lit(&[0xed, 0x9f, 0x80]));
    eq(quote::quote(&[0xee, 0x80, 0x80]), lit(&[0xee, 0x80, 0x80]));
    eq(
        quote::quote(&[0xf0, 0x9f, 0x98, 0x80]),
        lit(&[0xf0, 0x9f, 0x98, 0x80]),
    );
    eq(
        quote::quote(&[0xf1, 0x80, 0x80, 0x80]),
        lit(&[0xf1, 0x80, 0x80, 0x80]),
    );
    eq(
        quote::quote(&[0xf4, 0x82, 0x80, 0x80]),
        lit(&[0xf4, 0x82, 0x80, 0x80]),
    );
}

/// The escape expansion: the named set, hex, octal, `\c`, unknown kept, NUL
/// truncating the rest (bash 5.3.20, measured rows).
#[test]
fn the_escape_expansion_is_measured() {
    eq(escape::expand(b"a\\tb"), b"a\tb");
    eq(escape::expand(b"\\a"), [0x07]);
    eq(escape::expand(b"\\b"), [0x08]);
    eq(escape::expand(b"\\e"), [0x1b]);
    eq(escape::expand(b"\\E"), [0x1b]);
    eq(escape::expand(b"\\f"), [0x0c]);
    eq(escape::expand(b"\\n"), [0x0a]);
    eq(escape::expand(b"\\r"), [0x0d]);
    eq(escape::expand(b"\\v"), [0x0b]);
    eq(escape::expand(b"\\x41"), b"A");
    eq(escape::expand(b"\\101"), b"A");
    eq(escape::expand(b"\\0777"), b"?7");
    eq(escape::expand(b"\\q"), b"\\q");
    eq(escape::expand(b"\\c"), b"\\c");
    eq(escape::expand(b"\\cA"), [0x01]);
    eq(escape::expand(b"\\c?"), [0x7f]);
    eq(escape::expand(b"\\cAb"), [0x01, b'b']);
    eq(escape::expand(b"\\c@"), b"");
    eq(escape::expand(b"\\0"), b"");
    eq(escape::expand(b"\\x00"), b"");
    eq(escape::expand(b"ab\\0cd"), b"ab");
    eq(escape::expand(b"a\\"), b"a\\");
    eq(escape::expand(b"\\u0041"), b"A");
    eq(escape::expand(b"\\U0001F600"), "\u{1F600}".as_bytes());
    eq(escape::expand(b"\\\\"), b"\\");
    eq(escape::expand(b"\\097"), b"");
    eq(escape::expand(b"\\x414"), [0x41, b'4']);
    eq(escape::expand(b"\\xab"), [0xab]);
    eq(escape::expand(b"\\xZZ"), b"\\xZZ");
    eq(escape::expand(b"\\uZZ"), b"\\uZZ");
    eq(escape::expand(b"\\u0080"), [0xc2, 0x80]);
    eq(escape::expand(b"\\u0800"), [0xe0, 0xa0, 0x80]);
    eq(escape::expand(b"\\U00010000"), [0xf0, 0x90, 0x80, 0x80]);
    eq(
        escape::expand(b"\\U00200000"),
        [0xf8, 0x88, 0x80, 0x80, 0x80],
    );
    eq(
        escape::expand(b"\\U04000000"),
        [0xfc, 0x84, 0x80, 0x80, 0x80, 0x80],
    );
    eq(
        escape::expand(b"\\U7FFFFFFF"),
        [0xfd, 0xbf, 0xbf, 0xbf, 0xbf, 0xbf],
    );
    eq(escape::expand(b"\\u0000"), b"");
    eq(escape::expand(b"\\UFFFFFFFF"), b"");
}

/// A NUL answer truncates what follows it, a plain answer does not — the
/// stop bit's both sides through the walk, not just the runner's tuple.
#[test]
fn a_nul_answer_truncates_the_rest_of_the_walk() {
    eq(escape::expand(b"\\x00cd"), b"");
    eq(escape::expand(b"\\u0000cd"), b"");
    eq(escape::expand(b"\\u0041cd"), b"Acd");
    eq(escape::expand(b"\\x4"), b"\x04");
    eq(escape::expand(b"\\u4"), b"\x04");
    eq(escape::expand(b"\\8"), b"\\8");
    eq(escape::expand(b"\\U80000000"), b"");
    eq(escape::expand(b"\\U000000041"), [0x04, b'1']);
}

/// The attribute rows: flags join alphabetically, the assignment form carries
/// the quoted value, an array's value is its element 0 and an empty array has
/// no value part (bash 5.3.20, measured rows).
#[test]
fn the_attribute_rows_are_measured() {
    let mut state = ShellState::new();
    state.strings.insert(s(c"x"), ImportedStr::shell(s(c"abc")));
    state.strings.insert(s(c"v"), ImportedStr::shell(s(c"x")));
    state.strings.insert(s(c"a"), ImportedStr::shell(s(c"p")));
    state.strings.insert(s(c"e"), ImportedStr::shell(s(c"1")));
    state
        .exports
        .insert(s(c"e"), Some(ImportedStr::shell(s(c"1"))));
    state.environ.push((s(c"PATH"), s(c"/bin")));
    state.set_str_element(&s(c"b"), 1, ImportedStr::shell(s(c"q")));
    let row = |name: &ShortCStr, assign: bool| {
        let mut out = ShortCStr::new();
        attrs::push(&state, name, assign, &mut out).unwrap();
        out
    };
    assert_eq!(row(&s(c"x"), false), s(c""));
    assert_eq!(row(&s(c"x"), true), s(c"x='abc'"));
    assert_eq!(row(&s(c"e"), false), s(c"x"));
    assert_eq!(row(&s(c"e"), true), s(c"declare -x e='1'"));
    assert_eq!(row(&s(c"PATH"), false), s(c"x"));
    assert_eq!(row(&s(c"v"), false), s(c""));
    assert_eq!(row(&s(c"b"), false), s(c"a"));
    assert_eq!(row(&s(c"b"), true), s(c"declare -a b"));
    assert_eq!(row(&s(c"nope"), false), s(c""));
}

/// Under `set -u` an unbound name bails naming the name (bash 5.3.20:
/// `nope: unbound variable`, rc 1); an out-of-range positional target is no
/// target, and an unresolvable `!name` bails the indirect report. The empty
/// indirect name is no target either — empty, the colon family's rule.
#[test]
fn the_nounset_row_bails_naming_the_name() {
    let mut state = ShellState::new();
    state.options |= crate::options::NOUNSET;
    let mut out = ShortCStr::new();
    let err = attrs::push(&state, &s(c"nope"), false, &mut out).unwrap_err();
    assert!(matches!(
        err.current_context(),
        crate::error::resolve::ResolveError::UnboundVariable { .. }
    ));
    assert_eq!(out, s(c""));
    let mut out = ShortCStr::new();
    let err = attrs::push(&state, &s(c"!nope"), false, &mut out).unwrap_err();
    assert!(matches!(
        err.current_context(),
        crate::error::resolve::ResolveError::InvalidIndirect { .. }
    ));
    let mut out = ShortCStr::new();
    attrs::push(&state, &s(c"!"), false, &mut out).unwrap();
    assert_eq!(out, s(c""));
}
