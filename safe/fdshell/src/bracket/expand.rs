// mutants: -C --lib -- -E 'test(/^bracket::/) | test(/^tests::bracket::/)'

//! Operand expansion for the `[[ … ]]` body: no field splitting and no pathname
//! expansion on either side (bash's `[[ ]]` — `v="a b"; [[ $v == a* ]]` holds,
//! and `[[ f == * ]]` does not glob), but the two sides are **not** the same
//! surface:
//!
//! - an operand is a word: `substitute_arg` with `Join::Text`, which stores the
//!   expanded text whole and hands back its mask;
//! - the pattern side of `==`/`!=`/`=` is the `case` pattern word
//!   ([`crate::substitute::pattern::word`], task #280): PATTERN expansion, the
//!   empty-`IFS` boundary cut, take-first, no glob — so a quoted pattern byte
//!   stays literal through its mask bit.

use alloc::vec::Vec;
use error_stack::{Report, bail};
use hashbrown::HashMap;
use sys::ExportedCStr;
use sys::ExportedFd;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::bracket::lex::Item;
use crate::bracket::lex::Item::Word;
use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::state::ShellState;
use crate::substitute::pattern::word as pattern_word;
use crate::substitute::substitute_arg;

/// An operand as the `test` primaries read it: the expanded bytes (an
/// `ExportedCStr` is what a registry mechanism takes) and the word **as
/// written**, which is the `%var` signal `stat` reads.
pub(crate) struct Operand {
    pub(crate) value: ExportedCStr,
    pub(crate) origin: ShortCStr,
}

/// Expand one operand word.
pub(crate) fn operand(
    item: &Item,
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    cell: &ForkCell<ShellState>,
) -> Result<Operand, Report<ResolveError>> {
    let Word(token) = item else {
        bail!(ResolveError::Never);
    };
    let (text, _) = substitute_arg(&token.word, &token.mask, &token.spans, cache, cell)?;
    Ok(Operand {
        value: text.export(),
        origin: token.word.clone(),
    })
}

/// Expand one pattern word: the `case` surface, mask and all.
pub(crate) fn pattern(
    item: &Item,
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    cell: &ForkCell<ShellState>,
) -> Result<(ShortCStr, Vec<MaskBit>), Report<ResolveError>> {
    let Word(token) = item else {
        bail!(ResolveError::Never);
    };
    pattern_word(&token.word, &token.mask, &token.spans, cache, cell)
}
