// mutants: -C --lib -C --test -C time -- -E 'test(/^time_exec::/) | binary(time)'

//! bash's `print_formatted_time` port: the `%`-specifier parse loop that
//! builds a custom `TIMEFORMAT` report. The specifier set is exactly bash's:
//! `%%`, `%[p][l]R/U/S`, `%E` as real, `%P` CPU percent — bash has no `%p`
//! (processor) and no `%L` (max RSS), measured, so neither does fdshell.

use alloc::vec::Vec;

use sys::ShortCStr;

use super::timespec;

/// Render `fmt` at the three timings. `Err(bad)` is the offending format byte
/// of an invalid character — the caller warns and drops the report (bash:
/// `internal_error` + `return`, no layout, no newline). A successful outcome
/// always ends with a newline (bash: `fprintf(fp, "%s\n")`).
pub(super) fn render(fmt: &ShortCStr, real: u64, user: u64, sys_us: u64) -> Result<Vec<u8>, u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(c) = fmt.get_byte(i) {
        if c != b'%' {
            out.push(c);
            i += 1;
            continue;
        }
        let next = fmt.get_byte(i + 1);
        if next.is_none() || next == Some(b'%') {
            // `%%` is a literal `%`; a lone `%` at the very end is copied
            // literally — bash's `*s != '%' || s[1] == '\0'`.
            out.push(b'%');
            i += usize::from(next == Some(b'%')) + 1;
            continue;
        }
        if next == Some(b'P') {
            timespec::percent(user, sys_us, real, &mut out);
            i += 2;
            continue;
        }
        i = value(fmt, i, real, user, sys_us, &mut out)?;
    }
    out.push(b'\n');
    Ok(out)
}

/// `[p][l]R/U/S`: the optional one-digit precision (clamped at 6, default 3),
/// the optional `l` minutes form, and the unit. The invalid character names
/// the byte after any digits and `l`; past the end that byte is NUL, as bash
/// reads `*s` (0). Returns the index behind the whole specifier.
fn value(
    fmt: &ShortCStr,
    i: usize,
    real: u64,
    user: u64,
    sys_us: u64,
    out: &mut Vec<u8>,
) -> Result<usize, u8> {
    let mut j = i + 1;
    let mut prec = 3;
    let digit = fmt.get_byte(j).filter(u8::is_ascii_digit);
    if let Some(d) = digit {
        prec = (d - b'0').min(6);
        j += 1;
    }
    let mut lng = false;
    if fmt.get_byte(j) == Some(b'l') {
        lng = true;
        j += 1;
    }
    let us = match fmt.get_byte(j) {
        Some(b'R') | Some(b'E') => real,
        Some(b'U') => user,
        Some(b'S') => sys_us,
        bad => return Err(bad.unwrap_or(0)),
    };
    timespec::value(us, prec, lng, out);
    Ok(j + 1)
}

#[cfg(test)]
mod tests;
