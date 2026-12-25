//! The string-taking conversions (`s c b q`): they consume one argument (or
//! print an empty value when the arguments are exhausted) and pad to the width.

// mutants: -C --lib -C --test -C printf -- -E 'test(/^child::printf::/) | binary(printf)'

use alloc::vec::Vec;
use core::ffi::CStr;

use super::conv::next_arg_bytes;
use super::conv_q::render as quote;
use super::escapes::emit_arg;
use super::fmt_field::pad;
use super::spec::Fmt;

/// The next argument's bytes (empty when exhausted) and whether one was taken.
fn arg_bytes(rest: &mut &[&CStr]) -> (Vec<u8>, bool) {
    match next_arg_bytes(rest) {
        Some(a) => (a, true),
        None => (Vec::new(), false),
    }
}

/// `%s`: the argument bytes, truncated to the precision, space-padded.
pub(super) fn string_conv(rest: &mut &[&CStr], fmt: &Fmt, out: &mut Vec<u8>) {
    let (mut b, _) = arg_bytes(rest);
    if let Some(p) = fmt.precision {
        b.truncate(p);
    }
    pad(
        fmt.left,
        false,
        fmt.width.unwrap_or(0),
        b"",
        b.len(),
        |out| out.extend_from_slice(&b),
        out,
    );
}

/// `%c`: the argument's first byte (NUL when empty or exhausted), padded.
pub(super) fn char_conv(rest: &mut &[&CStr], fmt: &Fmt, out: &mut Vec<u8>) {
    let (b, _) = arg_bytes(rest);
    let c = b.first().copied().unwrap_or(0);
    pad(
        fmt.left,
        false,
        fmt.width.unwrap_or(0),
        b"",
        1,
        |out| out.push(c),
        out,
    );
}

/// `%b`: the argument with backslash escapes expanded — the precision
/// truncates the *expanded* bytes, per POSIX — then padded; `stopped` reports
/// a `\c` that halted output (the padding due for the converted prefix is
/// emitted first); `err` takes the escape scanner's diagnostics.
pub(super) fn byte_conv(
    rest: &mut &[&CStr],
    fmt: &Fmt,
    out: &mut Vec<u8>,
    err: &mut Vec<u8>,
    stopped: &mut bool,
) {
    let (b, _) = arg_bytes(rest);
    let mut core = Vec::new();
    *stopped = emit_arg(&b, &mut core, err);
    if let Some(p) = fmt.precision {
        core.truncate(p);
    }
    pad(
        fmt.left,
        false,
        fmt.width.unwrap_or(0),
        b"",
        core.len(),
        |out| out.extend_from_slice(&core),
        out,
    );
}

/// `%q`: the argument shell-quoted (the precision truncates the raw bytes
/// first), then padded.
pub(super) fn quote_conv(rest: &mut &[&CStr], fmt: &Fmt, out: &mut Vec<u8>) {
    let (mut b, _) = arg_bytes(rest);
    if let Some(p) = fmt.precision {
        b.truncate(p);
    }
    let core = quote(&b);
    pad(
        fmt.left,
        false,
        fmt.width.unwrap_or(0),
        b"",
        core.len(),
        |out| out.extend_from_slice(&core),
        out,
    );
}
