// mutants: -C --lib -C --test -C history -- -E 'test(/^intercept::fc_cmd::/) | test(/^intercept::history_cmd::/) | binary(history)'

//! The `fc -l` listing's lines (task #649), measured against bash 5.3.20 on this host: the
//! entry's displayed number, a tab, a space, then its text — `-n` drops the number column.
//! The numbers are the list's own (#644's numbering); bash carries a `history_base` that
//! grows with the trimmed entries, which is the divergence README owns.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::error::cmd::fc::FcError;
use sys::ShortCStr;

use super::parse::Fc;

/// `fc -l`: the selection's lines, numbered the way the list numbers them.
pub(crate) fn lines(
    list: &[ShortCStr],
    indices: &[usize],
    cfg: &Fc,
) -> Result<(), Report<FcError>> {
    let mut line = Vec::new();
    for index in indices {
        let Some(entry) = list.get(*index) else {
            continue;
        };
        let bytes = entry.as_bytes().change_context(FcError::Never)?;
        line.clear();
        if cfg.numbering {
            push_decimal(&mut line, index + 1);
        }
        line.extend_from_slice(b"\t ");
        line.extend_from_slice(bytes);
        line.push(b'\n');
        sys::OUT
            .write_all(&line)
            .change_context(FcError::WriteOut)?;
    }
    Ok(())
}

/// The decimal digits of `value` (most significant first), pushed directly.
fn push_decimal(out: &mut Vec<u8>, mut value: usize) {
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
