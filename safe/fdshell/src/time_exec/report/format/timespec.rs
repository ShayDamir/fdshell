// mutants: -C --lib -C --test -C time -- -E 'test(/^time_exec::/) | binary(time)'

//! bash's `mkfmt` port: one timing value at a precision (the minutes form
//! when `lng`), and the `%P` CPU percent. Rounding is half-up and the rounded
//! second does **not** carry into the seconds digit — bash's quirk,
//! reproduced: 999_999 µs at prec 3 prints `0.:00` (the digit slot holds 10,
//! `'0' + 10` is `:`).

use alloc::vec::Vec;

/// One value in microseconds at `prec` decimal places, in the minutes form
/// (`MMmSS.FFs`) when `lng` (bash's `%[p][l]R/U/S`).
pub(super) fn value(us: u64, prec: u8, lng: bool, out: &mut Vec<u8>) {
    render(us / 1_000_000, us % 1_000_000, prec, lng, out);
}

/// The `%P` CPU percent — bash's `timeval_to_cpu` scale, `(user+sys) * 10000
/// / real` as an integer (`real == 0` reports 0; saturation covers the u64
/// overflow bash's `int` cannot reach in practice) — fed through the same
/// `mkfmt` path. bash's `sum_frac = (cpu % 100) * 10` is at most 990, below
/// `maxval / 2` = 5000, so the half-up round never fires and the fraction
/// always renders `00`; the dead operand is gone and the rendered shape is
/// unchanged (CATCHING_MUTANTS rule 6).
pub(super) fn percent(user: u64, sys: u64, real: u64, out: &mut Vec<u8>) {
    let cpu = user
        .saturating_add(sys)
        .saturating_mul(10_000)
        .checked_div(real)
        .unwrap_or(0);
    render(cpu / 100, 0, 2, false, out);
}

/// The `mkfmt` body: the seconds part, then the rounded fraction, then the
/// minutes suffix.
fn render(sec: u64, mut frac: u64, prec: u8, lng: bool, out: &mut Vec<u8>) {
    if lng {
        push_decimal(out, sec / 60);
        out.push(b'm');
        push_decimal(out, sec % 60);
    } else {
        push_decimal(out, sec);
    }
    if prec == 0 {
        if lng {
            out.push(b's');
        }
        return;
    }
    if prec != 6 {
        // Half-up rounding to `prec` places: bash's `precs`/`maxvals` tables
        // are powers of ten (`precs[d] == 10^(6-d)`, `maxvals[i] == 10^i`),
        // so `pow` is exact and needs no index.
        let maxval = 10u64.pow(u32::from(6 - prec));
        let mut q = frac / maxval;
        if frac % maxval >= maxval / 2 {
            q += 1;
        }
        frac = q * maxval;
    }
    out.push(b'.');
    for d in 1..=u32::from(prec) {
        let div = 10u64.pow(6 - d);
        // The rounded second does not carry: the digit slot can hold 10, and
        // `'0' + 10` is `:` — exactly what bash prints (`0.:00`).
        out.push(b'0' + (frac / div) as u8);
        frac %= div;
    }
    if lng {
        out.push(b's');
    }
}

/// The decimal digits of `v` (most significant first), pushed directly.
fn push_decimal(out: &mut Vec<u8>, mut v: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        if let Some(slot) = buf.get_mut(i) {
            *slot = b'0' + (v % 10) as u8;
        }
        v /= 10;
        if v == 0 {
            break;
        }
    }
    out.extend_from_slice(buf.get(i..).unwrap_or(&[]));
}

#[cfg(test)]
mod tests;
