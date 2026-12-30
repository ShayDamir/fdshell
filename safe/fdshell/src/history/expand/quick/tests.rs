#![allow(clippy::unwrap_used)]

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::ffi::CStr;

use sys::ShortCStr;

use super::{form, resolve};

/// The form's shape, measured: only a line whose **first** byte is `^` opens it (`echo x^a^b` is
/// an ordinary line, run as typed), `old` runs to the next `^`, `new` is everything after it, and
/// either half may be empty. A line with no second `^` is not the form.
#[test]
fn the_form_is_only_ever_the_first_byte() {
    assert_eq!(form(b"^a^b"), Some((b"a".as_slice(), b"b".as_slice())));
    assert_eq!(form(b"^a^"), Some((b"a".as_slice(), b"".as_slice())));
    assert_eq!(form(b"^^b"), Some((b"".as_slice(), b"b".as_slice())));
    assert_eq!(form(b"echo x^a^b"), None);
    assert_eq!(form(b"^a"), None);
    assert_eq!(form(b"a^b^c"), None);
}

/// The rewrite, measured with the previous event `echo x^a^b`: the line `^a^b` answered
/// `echo x^b^b` — the **previous event**, with its **first** occurrence of `old` replaced
/// (bash 5.3.9 on this host, 2026-11-30). An occurrence behind the first one stays.
#[test]
fn the_substitution_replaces_the_first_occurrence() {
    assert_eq!(
        answer(b"a", b"b", b"^a^b", &[word(c"echo x^a^b")]),
        b"echo x^b^b".to_vec()
    );
    assert_eq!(
        answer(b"a", b"b", b"^a^b", &[word(c"echo xaxax")]),
        b"echo xbxax".to_vec()
    );
}

/// The answers bash gives when the rewrite finds nothing, all measured: with an empty list, `^a^b`
/// is `bash: !!: event not found` — the form is the previous event plus a substitution, so the
/// event lookup answers first, and it names `!!`; with a previous event that does not contain
/// `old`, the answer is `bash: :s^zzz^yyy: substitution failed`, naming the line as typed; and an
/// empty `old` asks to repeat the last substitution — nothing here has made one, so the answer is
/// `bash: :s^^b: no previous substitution` (measured 2026-12-05). None of them runs anything, and
/// none is recorded.
#[test]
fn the_two_answers_when_nothing_matches() {
    assert_eq!(message(b"a", b"b", b"^a^b", &[]), "!!: event not found");
    assert_eq!(
        message(b"zzz", b"yyy", b"^zzz^yyy", &[word(c"echo other")]),
        ":s^zzz^yyy: substitution failed"
    );
    assert_eq!(
        message(b"", b"b", b"^^b", &[word(c"echo other")]),
        ":s^^b: no previous substitution"
    );
}

/// The line the form answers, as bytes.
fn answer(old: &[u8], new: &[u8], line: &[u8], list: &[ShortCStr]) -> Vec<u8> {
    let mut out = Vec::new();
    resolve(old, new, line, list, &mut out).unwrap();
    out
}

/// The message the form answers when it finds nothing, rendered as the error layer renders it.
fn message(old: &[u8], new: &[u8], line: &[u8], list: &[ShortCStr]) -> String {
    let mut sink = Vec::new();
    resolve(old, new, line, list, &mut sink)
        .unwrap_err()
        .current_context()
        .to_string()
}

fn word(literal: &'static CStr) -> ShortCStr {
    ShortCStr::from(literal)
}
