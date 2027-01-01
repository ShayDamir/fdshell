// mutants: --include-test fdshell --include-test trap

//! The leading `-Plp` option words of `trap` (bash 5.3.20 measured): clusters
//! of `l`, `p` and `P` are read while the first word is a `-`-word, `--`
//! ends the scan and is consumed, and the first other word — or a lone `-`,
//! the reset action — ends it untouched. A letter outside the cluster is a
//! usage error at rc 2. The scan only reads; which form the flags spell is
//! `parse`'s.

use alloc::vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use crate::error::cmd::CmdError;

/// The flags the scan found and the words it did not consume.
pub(super) struct Options<'a> {
    pub(super) list: bool,
    pub(super) print: bool,
    pub(super) plain: bool,
    pub(super) rest: &'a [ShortCStr],
}

pub(super) fn scan(fields: &[ShortCStr]) -> Result<Options<'_>, Report<CmdError>> {
    let mut list = false;
    let mut print = false;
    let mut plain = false;
    let mut index = 0;
    while let Some(word) = fields.get(index) {
        let bytes = word.as_bytes().change_context(CmdError::Never)?;
        if bytes == b"--" {
            index += 1;
            break;
        }
        if !is_option(bytes) {
            break;
        }
        for &flag in bytes.get(1..).unwrap_or(&[]) {
            match flag {
                b'l' => list = true,
                b'p' => print = true,
                b'P' => plain = true,
                _ => return Err(bad_option(flag)),
            }
        }
        index += 1;
    }
    Ok(Options {
        list,
        print,
        plain,
        rest: fields.get(index..).unwrap_or(&[]),
    })
}

/// A `-`-word that opens a cluster: longer than the lone `-` and not `--`.
fn is_option(bytes: &[u8]) -> bool {
    bytes.len() > 1 && bytes.first() == Some(&b'-') && bytes != b"--"
}

fn bad_option(flag: u8) -> Report<CmdError> {
    Report::new(CmdError::TrapBadOption {
        option: ShortCStr::from_vec(vec![b'-', flag]).unwrap_or_default(),
    })
}
