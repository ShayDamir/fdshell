//! Conversion dispatch: resolve the fields, parse the argument, and route to
//! the matching formatter. Numeric failures are reported to the `Sink` (the
//! value falls back to 0 or the clamped bound) rather than aborting.

// mutants: -C --lib -C --test -C printf -- -E 'test(/^child::printf::/) | binary(printf)'

mod field;
mod num;

use alloc::vec::Vec;
use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::Report;

use super::Sink;
use super::conv_str::{byte_conv, char_conv, quote_conv, string_conv};
use super::fmt_float;
use super::fmt_g;
use super::fmt_hexfloat;
use super::fmt_int;
use super::spec::{Fmt, Spec};

/// Apply one fully-parsed specifier, consuming its `*` fields and its argument.
/// Returns `true` when at least one argument was consumed; `stopped` reports a
/// `%b` whose argument ended with `\c`.
pub(super) fn apply_spec(
    spec: &Spec,
    rest: &mut &[&CStr],
    sink: &mut Sink,
    stopped: &mut bool,
) -> Result<bool, Report<BuiltinError>> {
    let before = rest.len();
    let (width, width_left) = field::resolve_field(spec.width, rest, sink, false);
    let (precision, _) = field::resolve_field(spec.precision, rest, sink, true);
    let fmt = Fmt {
        conv: spec.conv,
        left: spec.left || width_left,
        plus: spec.plus,
        space: spec.space,
        alt: spec.alt,
        zero: spec.zero,
        width,
        precision,
    };
    match spec.conv {
        b'd' | b'i' => fmt_int::render_signed(num::next_int(rest, sink), &fmt, &mut sink.out),
        b'u' | b'o' | b'x' | b'X' => {
            fmt_int::render_unsigned(num::next_uint(rest, sink), &fmt, &mut sink.out)
        }
        b'f' | b'F' | b'e' | b'E' => {
            fmt_float::render(num::next_float(rest, sink), &fmt, &mut sink.out)
        }
        b'g' | b'G' => fmt_g::render(num::next_float(rest, sink), &fmt, &mut sink.out),
        b'a' | b'A' => fmt_hexfloat::render(num::next_float(rest, sink), &fmt, &mut sink.out),
        b's' => string_conv(rest, &fmt, &mut sink.out),
        b'c' => char_conv(rest, &fmt, &mut sink.out),
        b'b' => byte_conv(rest, &fmt, &mut sink.out, &mut sink.err, stopped),
        b'q' => quote_conv(rest, &fmt, &mut sink.out),
        // `spec::is_conv` guarantees a known conversion character.
        _ => {}
    }
    Ok(before != rest.len())
}

/// The next argument, borrowed from the caller's slice, consumed from
/// `rest`; `None` when the arguments are exhausted.
pub(super) fn next_arg<'a>(rest: &mut &[&'a CStr]) -> Option<&'a CStr> {
    let a = *rest.first()?;
    *rest = rest.get(1..).unwrap_or(&[]);
    Some(a)
}

/// The next argument's bytes (owned), consumed from `rest`; `None` when the
/// arguments are exhausted.
pub(super) fn next_arg_bytes(rest: &mut &[&CStr]) -> Option<Vec<u8>> {
    let a = rest.first().copied()?;
    *rest = rest.get(1..).unwrap_or(&[]);
    Some(a.to_bytes().to_vec())
}
