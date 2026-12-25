// mutants: -C --lib -C --test -C ulimit -- -E 'test(/^intercept::ulimit_cmd::/) | binary(ulimit)'

//! `ulimit -a`: one line per resource, in bash's order.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use sys::rlimit;

use super::resources::{RESOURCES, Resource};

/// `ulimit -a`: one line per resource, in bash's order.
pub(super) fn list(hard: bool) -> Result<Vec<u8>, Report<CmdError>> {
    let mut out = Vec::new();
    for res in &RESOURCES {
        let lim = rlimit::get(res.id).change_context(CmdError::UlimitGet)?;
        let raw = if hard { lim.hard } else { lim.soft };
        let flag = res.flag as char;
        out.extend_from_slice(res.name.as_bytes());
        out.extend(core::iter::repeat_n(
            b' ',
            26usize.saturating_sub(res.name.len()),
        ));
        match res.unit {
            Some(unit) => {
                out.extend_from_slice(b" (");
                out.extend_from_slice(unit.name.as_bytes());
                out.push(b',');
                out.push(b' ');
                out.push(b'-');
                out.push(flag as u8);
                out.push(b')');
                out.push(b' ');
                value_bytes(raw, *res, &mut out);
            }
            None => {
                out.extend_from_slice(b"        (-");
                out.push(flag as u8);
                out.extend_from_slice(b") ");
                value_bytes(raw, *res, &mut out);
            }
        }
        out.push(b'\n');
    }
    Ok(out)
}

/// A limit as bash prints it, appended to `out`: `unlimited`, or the count in
/// the resource's unit.
pub(super) fn value_bytes(value: u64, res: Resource, out: &mut Vec<u8>) {
    if value == rlimit::UNLIMITED {
        out.extend_from_slice(b"unlimited");
        return;
    }
    let count = match res.unit {
        Some(unit) => value / unit.scale,
        None => value,
    };
    push_decimal(out, count);
}

/// The decimal digits of `value` (most significant first), pushed directly.
fn push_decimal(out: &mut Vec<u8>, mut value: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        if let Some(slot) = buf.get_mut(i) {
            *slot = b'0' + (value % 10) as u8;
        }
        value /= 10;
        if value == 0 {
            break;
        }
    }
    out.extend_from_slice(buf.get(i..).unwrap_or(&[]));
}
