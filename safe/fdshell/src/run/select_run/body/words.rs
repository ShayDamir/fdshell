// mutants: --include-test fdshell --include-test loops

use alloc::vec::Vec;

use crate::error::cmd::CmdError;
use crate::parse::select_block::SelectBlock;
use crate::run::failing;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::ImportedStr;
use sys::ScriptText;
use sys::fork_cell::ForkCell;

/// Pick the word source once, before the loop: the positionals, or the
/// expanded `in` words.
pub(super) fn pick_words(
    block: &SelectBlock,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ImportedStr>, Report<CmdError>> {
    {
        let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
        state.set_last_exit(0);
    }
    // The word source is picked **once**: no `in` takes positionals.
    let words = if block.words_default_to_positional {
        super::super::super::for_run::positional_words(cell)?
    } else {
        failing::gate(
            crate::expand::expand_for_words(
                &block.words,
                &block.words_mask,
                &block.words_span,
                &block.words_quoted,
                text,
                cell,
            )
            .change_context(CmdError::Resolve),
            cell,
        )?
    };
    Ok(words)
}
