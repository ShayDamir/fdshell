// mutants: -C --lib -C --test -C hash -- -E 'test(/^intercept::hash_cmd::/) | binary(hash)'

//! The `-l` name/path quoting (bash's `printable_filename`, measured byte
//! for byte): a non-printable byte forces `$'…'`, a shell metacharacter
//! forces `'…'` (each `'` rewritten `'\''`), otherwise the bytes pass
//! through. Text is every byte ≥ 0x20 but DEL, so non-ASCII UTF-8 passes
//! through verbatim (measured: bash prints `aéb` as-is) — and so does an
//! *invalid* UTF-8 byte, which bash octal-escapes (README's divergence
//! list).

use crate::error::cmd::CmdError;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

/// Quote `text` for a `hash -l` line (the listing rows and the `-l` form;
/// `-t`'s lines are never quoted — measured).
pub(super) fn quote(text: &ShortCStr) -> Result<ShortCStr, Report<CmdError>> {
    let bytes = text.as_bytes().change_context(CmdError::Never)?;
    let mut out = Vec::with_capacity(bytes.len() + 2);
    if bytes.iter().any(|&b| !printable(b)) {
        ansi(bytes, &mut out);
    } else if metas(bytes) {
        single(bytes, &mut out);
    } else {
        out.extend_from_slice(bytes);
    }
    ShortCStr::from_vec(out).change_context(CmdError::Never)
}

/// bash's `ISPRINT` in a UTF-8 locale, widened: the printable ASCII band plus
/// every byte ≥ 0x80, which is text (so `aéb` lists verbatim, as bash does).
/// DEL is the one byte above the band that is not text — bash escapes it.
fn printable(b: u8) -> bool {
    matches!(b, 0x20..=0x7e | 0x80..)
}

/// bash's `sh_contains_shell_metas`: the quoting, metacharacter, reserved and
/// glob bytes anywhere, plus `~` at the start or after `=`/`:` and `#` at the
/// start (measured: `a~b`, `a#b` verbatim; `~a`, `#a`, `a=~b` quoted).
fn metas(bytes: &[u8]) -> bool {
    let mut prev: Option<u8> = None;
    for &b in bytes {
        if meta(b, prev) {
            return true;
        }
        prev = Some(b);
    }
    false
}

fn meta(b: u8, prev: Option<u8>) -> bool {
    match b {
        b'~' => prev.is_none() || prev.is_some_and(|p| p == b'=' || p == b':'),
        b'#' => prev.is_none(),
        b' ' | b'\'' | b'"' | b'\\' | b'|' | b'&' | b';' | b'(' | b')' | b'<' | b'>' | b'!'
        | b'{' | b'}' | b'*' | b'[' | b'?' | b']' | b'^' | b'$' | b'`' => true,
        _ => false,
    }
}

/// `'…'` with each `'` rewritten `'\''` (measured: `a'b` → `'a'\''b'`).
fn single(bytes: &[u8], out: &mut Vec<u8>) {
    out.push(b'\'');
    for &b in bytes {
        let esc: &[u8] = if b == b'\'' { b"'\\''" } else { &[b] };
        out.extend_from_slice(esc);
    }
    out.push(b'\'');
}

/// `$'…'`: the named escapes, `\\` and `\'`, three-digit octal for the rest;
/// printable ASCII passes through (measured: tab → `\t`, LF → `\n`,
/// DEL → `\177`, SOH → `\001`, ESC → `\E`).
fn ansi(bytes: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(b"$'");
    for &b in bytes {
        match b {
            b'\\' => out.extend_from_slice(b"\\\\"),
            b'\'' => out.extend_from_slice(b"\\'"),
            b'\t' => out.extend_from_slice(b"\\t"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            0x07 => out.extend_from_slice(b"\\a"),
            0x08 => out.extend_from_slice(b"\\b"),
            0x0b => out.extend_from_slice(b"\\v"),
            0x0c => out.extend_from_slice(b"\\f"),
            0x1b => out.extend_from_slice(b"\\E"),
            _ if printable(b) => out.push(b),
            _ => octal(b, out),
        }
    }
    out.push(b'\'');
}

fn octal(b: u8, out: &mut Vec<u8>) {
    out.push(b'\\');
    out.push(b'0' + ((b >> 6) & 0b111));
    out.push(b'0' + ((b >> 3) & 0b111));
    out.push(b'0' + (b & 0b111));
}
