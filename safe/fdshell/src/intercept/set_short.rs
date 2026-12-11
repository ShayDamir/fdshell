// mutants: -C --lib -C --test -C set_opts -- -E 'test(/^intercept::set_short::/) | binary(set_opts)'

//! The byte semantics of a `set` flag word: which bytes are the option table's
//! short flags and which is bash's `-o` mechanism. The word walk that decides
//! *where* a flag word sits is [`super::set_scan`]; this module only answers
//! "what does one byte mean".

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// bash's `-o` byte. It is **not** an option-table flag: bash reads the word
/// behind it as the option name, inside a cluster as well as alone
/// (`set -eo pipefail`).
const NAME: u8 = b'o';

/// One item of a `set` flag word, with the word's sign folded in.
#[derive(Debug, PartialEq)]
pub(super) enum WordItem {
    /// A table short-flag byte: the option bit it names.
    Bit { bit: u32, enable: bool },
    /// The `-o` byte: the word behind it names the option.
    Name { enable: bool },
}

/// Split a `set` flag word into its items, in word order and duplicates
/// included (`set -eu` = errexit + nounset, `set +ef` = clear errexit +
/// noglob); applying a byte twice is harmless.
///
/// `None` is a word that carries no flag: empty, signless (`set a b`) or a lone
/// sign (`set +`) — [`super::set_scan`] answers those itself. An unknown byte
/// is an error naming the **whole** word (`set: unknown option '-z'`), and no
/// byte of a bad word has been applied: bash validates the whole word first,
/// so `set -ez` leaves `-e` off.
pub(super) fn word_items(word: &ShortCStr) -> Result<Option<Vec<WordItem>>, Report<CmdError>> {
    let enable = match word.first_byte() {
        Some(b'-') => true,
        Some(b'+') => false,
        _ => return Ok(None),
    };
    // A lone sign has no flag byte, so it is not a flag word. The `filter`
    // keeps that arm reachable (LESSONS: a `get` guard is a filter, not a
    // length check).
    let Some(body) = word.get(1..).filter(|body| !body.is_empty()) else {
        return Ok(None);
    };
    let mut items = Vec::new();
    for &flag in body.as_bytes().change_context(CmdError::Never)? {
        items.push(item_of(flag, enable, word)?);
    }
    Ok(Some(items))
}

/// One byte of a flag word: bash's `-o`, or the table's flag for it.
fn item_of(flag: u8, enable: bool, word: &ShortCStr) -> Result<WordItem, Report<CmdError>> {
    if flag == NAME {
        return Ok(WordItem::Name { enable });
    }
    Ok(WordItem::Bit {
        bit: flag_bit(flag, word)?,
        enable,
    })
}

/// The option bit of one flag byte. The accepted bytes **are** the option
/// table's short flags — `C H e f i m u v x` ([`crate::options::flag_lookup`]) —
/// so a flag `set` accepts is a flag `$-` prints; `F` and `--stdout…` are
/// fdshell's own words, claimed only as the first word by [`super::set_scan`].
fn flag_bit(flag: u8, word: &ShortCStr) -> Result<u32, Report<CmdError>> {
    crate::options::flag_lookup(flag)
        .ok_or_else(|| Report::new(CmdError::ShellOptionUnknown("set", word.clone())))
}

/// Apply one short-flag bit and report status 0 (the trace line belongs to the
/// caller, which decides whether the `set` command is traced at all).
pub(super) fn apply_bit(
    bit: u32,
    enable: bool,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.options = crate::options::set(state.options, bit, enable);
    state.set_last_exit(0);
    Ok(())
}

#[cfg(test)]
mod tests;
