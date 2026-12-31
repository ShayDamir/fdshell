// mutants: --include-test fdshell --include-test hash

//! The `-l` name/path quoting (bash's `printable_filename`, measured byte
//! for byte): a non-printable byte forces `$'…'`, a shell metacharacter
//! forces `'…'` (each `'` rewritten `'\''`), otherwise the bytes pass
//! through. Text is every byte ≥ 0x20 but DEL, so non-ASCII UTF-8 passes
//! through verbatim (measured: bash prints `aéb` as-is) — and so does an
//! *invalid* UTF-8 byte, which bash octal-escapes (README's divergence
//! list).

use crate::error::cmd::CmdError;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

/// Quote `text` for a `hash -l` line (the listing rows and the `-l` form;
/// `-t`'s lines are never quoted — measured).
pub(super) fn quote(text: &ShortCStr) -> Result<ShortCStr, Report<CmdError>> {
    let bytes = text.as_bytes().change_context(CmdError::Never)?;
    let mut out = ShortCStr::new();
    if bytes.iter().any(|&b| !printable(b)) {
        ansi(bytes, &mut out)?;
    } else if metas(bytes) {
        single(bytes, &mut out)?;
    } else {
        out.push_checked(bytes).change_context(CmdError::Never)?;
    }
    Ok(out)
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
fn single(bytes: &[u8], out: &mut ShortCStr) -> Result<(), Report<CmdError>> {
    out.push_byte(b'\'').change_context(CmdError::Never)?;
    for &b in bytes {
        let esc: &[u8] = if b == b'\'' { b"'\\''" } else { &[b] };
        out.push_checked(esc).change_context(CmdError::Never)?;
    }
    out.push_byte(b'\'').change_context(CmdError::Never)
}

/// `$'…'`: the named escapes, `\\` and `\'`, three-digit octal for the rest;
/// printable ASCII passes through (measured: tab → `\t`, LF → `\n`,
/// DEL → `\177`, SOH → `\001`, ESC → `\E`).
fn ansi(bytes: &[u8], out: &mut ShortCStr) -> Result<(), Report<CmdError>> {
    out.push_checked(b"$'").change_context(CmdError::Never)?;
    for &b in bytes {
        match b {
            b'\\' => out.push_checked(b"\\\\"),
            b'\'' => out.push_checked(b"\\'"),
            b'\t' => out.push_checked(b"\\t"),
            b'\n' => out.push_checked(b"\\n"),
            b'\r' => out.push_checked(b"\\r"),
            0x07 => out.push_checked(b"\\a"),
            0x08 => out.push_checked(b"\\b"),
            0x0b => out.push_checked(b"\\v"),
            0x0c => out.push_checked(b"\\f"),
            0x1b => out.push_checked(b"\\E"),
            _ if printable(b) => out.push_byte(b),
            _ => octal(b, out),
        }
        .change_context(CmdError::Never)?;
    }
    out.push_byte(b'\'').change_context(CmdError::Never)
}

fn octal(b: u8, out: &mut ShortCStr) -> Result<(), sys::ShortCStrError> {
    out.push_byte(b'\\')?;
    out.push_byte(b'0' + ((b >> 6) & 0b111))?;
    out.push_byte(b'0' + ((b >> 3) & 0b111))?;
    out.push_byte(b'0' + (b & 0b111))
}
