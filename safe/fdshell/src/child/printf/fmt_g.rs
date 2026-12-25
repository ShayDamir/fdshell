// mutants: -C --lib -C --test -C printf -- -E 'test(/^child::printf::/) | binary(printf)'

//! `g`/`G` conversion rendering: `f` or `e` form chosen by the exponent.

use alloc::vec::Vec;
use core::fmt::Write as _;

use super::fmt_exp::{exp10, exponent};
use super::fmt_field::{VecWriter, pad};
use super::fmt_float::{nonfinite, sign_prefix};
use super::spec::Fmt;

/// Render a `g`/`G` conversion (the value is already parsed) into `out`.
pub(super) fn render(v: f64, fmt: &Fmt, out: &mut Vec<u8>) {
    let upper = fmt.conv == b'G';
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
    let p = match fmt.precision {
        None => 6,
        Some(0) => 1,
        Some(p) => p,
    };
    let e = exp10(v);
    let mut body = Vec::new();
    if (p as i64) > e as i64 && e >= -4 {
        let prec = ((p as i64) - 1 - e as i64) as usize;
        let _ = write!(&mut VecWriter::new(&mut body), "{:.prec$}", v.abs());
    } else {
        exponent(v, p - 1, upper, &mut body);
    }
    let prefix = sign_prefix(v, fmt);
    if fmt.alt {
        let core_len = body.len();
        pad(
            fmt.left,
            fmt.zero,
            fmt.width.unwrap_or(0),
            prefix.as_bytes(),
            core_len,
            |out| out.extend_from_slice(&body),
            out,
        );
    } else {
        let (head, tail) = strip_trailing(&body);
        let core_len = head.len() + tail.len();
        pad(
            fmt.left,
            fmt.zero,
            fmt.width.unwrap_or(0),
            prefix.as_bytes(),
            core_len,
            |out| {
                out.extend_from_slice(head);
                out.extend_from_slice(tail);
            },
            out,
        );
    }
}

/// Strip trailing zeros (and a trailing dot) from the fractional part, which
/// ends at the first `e`/`E` or at the end of the string. Returns the head
/// and exponent tail as slices of `s` (the exponent part keeps its `e`).
fn strip_trailing(s: &[u8]) -> (&[u8], &[u8]) {
    let Some(dot) = s.iter().position(|&c| c == b'.') else {
        return (s, &[]);
    };
    let end = s
        .iter()
        .position(|&c| c == b'e' || c == b'E')
        .unwrap_or(s.len());
    let mut last = None;
    for i in (dot + 1)..end {
        if s.get(i) != Some(&b'0') {
            last = Some(i);
        }
    }
    let keep = last.map(|i| i + 1).unwrap_or(dot);
    (s.get(..keep).unwrap_or(&[]), s.get(end..).unwrap_or(&[]))
}
