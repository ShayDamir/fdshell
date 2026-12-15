// mutants: -C --lib -C --test -C history -- -E 'test(/^intercept::fc_cmd::/) | test(/^intercept::history_cmd::/) | binary(history)'

//! The `fc -l` listing's lines (task #649), measured against bash 5.3.20 on this host: the
//! entry's displayed number, a tab, a space, then its text — `-n` drops the number column.
//! The numbers are the list's own (#644's numbering); bash carries a `history_base` that
//! grows with the trimmed entries, which is the divergence README owns.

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
    for index in indices {
        let Some(entry) = list.get(*index) else {
            continue;
        };
        let bytes = entry.as_bytes().change_context(FcError::Never)?;
        let head = if cfg.numbering {
            alloc::format!("{}\t ", index + 1).into_bytes()
        } else {
            b"\t ".to_vec()
        };
        let mut line = head;
        line.extend_from_slice(bytes);
        line.push(b'\n');
        sys::OUT
            .write_all(&line)
            .change_context(FcError::WriteOut)?;
    }
    Ok(())
}
