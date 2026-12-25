// mutants: -C --lib -C --test -C printf -- -E 'test(/^child::printf::/) | binary(printf)'

//! Float conversion rendering (`f F e E`); the `%e` helpers are in `fmt_exp`.

use alloc::vec::Vec;
use core::fmt::Write as _;

use super::fmt_exp::exponent;
use super::fmt_field::{CountWriter, VecWriter, pad};
use super::spec::Fmt;

/// Render a `f`/`F`/`e`/`E` conversion (the value is already parsed) into
/// `out`.
pub(super) fn render(v: f64, fmt: &Fmt, out: &mut Vec<u8>) {
    let upper = matches!(fmt.conv, b'F' | b'E');
    if let Some((sign, word)) = nonfinite(v, upper) {
        pad(
            fmt.left,
            fmt.zero,
            fmt.width.unwrap_or(0),
            sign.as_bytes(),
            word.len(),
            |out| out.extend_from_slice(word.as_bytes()),
            out,
        );
        return;
    }
    let prefix = sign_prefix(v, fmt);
    match fmt.conv {
        b'f' | b'F' => {
            let prec = fmt.precision.unwrap_or(6);
            let mut count = CountWriter::new();
            let _ = write!(&mut count, "{:.prec$}", v.abs());
            let core_len = count.len() + usize::from(fmt.alt && prec == 0);
            pad(
                fmt.left,
                fmt.zero,
                fmt.width.unwrap_or(0),
                prefix.as_bytes(),
                core_len,
                |out| {
                    let _ = write!(&mut VecWriter::new(out), "{:.prec$}", v.abs());
                    if fmt.alt && prec == 0 {
                        out.push(b'.');
                    }
                },
                out,
            );
        }
        b'e' | b'E' => {
            let prec = fmt.precision.unwrap_or(6);
            let mut scratch = Vec::new();
            exponent(v, prec, upper, &mut scratch);
            pad(
                fmt.left,
                fmt.zero,
                fmt.width.unwrap_or(0),
                prefix.as_bytes(),
                scratch.len(),
                |out| out.extend_from_slice(&scratch),
                out,
            );
        }
        // The dispatcher only calls this for these conversions.
        _ => {}
    }
}

/// The `inf`/`nan` rendering (case follows the conversion letter) as a
/// `(sign, word)` pair; a negative value carries a `-`.
pub(super) fn nonfinite(v: f64, upper: bool) -> Option<(&'static str, &'static str)> {
    if v.is_nan() {
        return Some(("", if upper { "NAN" } else { "nan" }));
    }
    if v.is_infinite() {
        let sign = if v.is_sign_negative() { "-" } else { "" };
        return Some((sign, if upper { "INF" } else { "inf" }));
    }
    None
}

/// The sign prefix for a value: `-` for negative (including `-0`), `+`/` ` for
/// the flag on a non-negative value, else empty.
pub(super) fn sign_prefix(v: f64, fmt: &Fmt) -> &'static str {
    if v.is_sign_negative() {
        "-"
    } else if fmt.plus {
        "+"
    } else if fmt.space {
        " "
    } else {
        ""
    }
}
