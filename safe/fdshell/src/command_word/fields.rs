//! One word-0 word expanded to its bash fields: substitution, IFS splitting,
//! pathname expansion — the same pipeline an argument word goes through.

// mutants: --include-test fdshell --include-test cmd_subst

use alloc::vec;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::bytes::fold::fold_word;
use crate::error::cmd::CmdError;
use crate::mask::MaskBit;
use crate::parse::CommandLine;
use crate::state::ShellState;
use crate::substitute::PercentArm;

use super::args::{consume, leading_args};

/// The word is its own single field: no expansion trigger, no escape pair to
/// fold, no unquoted pattern byte to glob. The fast path that keeps a plain
/// command name (`echo`, `ls`, `cd`) borrowed — no allocation at all.
pub(super) fn passes_through(word: &ShortCStr, mask: &[MaskBit]) -> bool {
    word.as_bytes().is_ok_and(|bytes| {
        !crate::substitute::surface::has_trigger(bytes, PercentArm::Fires)
            && !bytes.contains(&b'\\')
            && !crate::glob::has_unquoted_pattern(bytes, mask)
    })
}

/// Word 0 as the bash field list: the whole word goes through the argument
/// substitution pipeline (`$( … )`, `` ` … ` ``, `$(( … ))`, `$name`, `%fd`,
/// `~`), is IFS-split by its own quote mask, and every field is
/// pathname-expanded — `fields[0]` is the command name, `fields[1..]` its
/// leading arguments.
///
/// A word with no trigger keeps today's word-0 path (fold the escape pairs,
/// then glob); a word with one is handed to `substitute_one`, which folds the
/// pairs in its own `\\` arms, so the two paths agree on every spelling
/// (LESSONS: the escape pair is folded at every word surface).
pub(crate) fn fields(
    word: &ShortCStr,
    mask: &[MaskBit],
    spans: &[usize],
    quoted: bool,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    // `as_bytes` errors only on corrupt length state, unreachable for
    // API-built values.
    let bytes = word.as_bytes().unwrap_or(&[]);
    // gamma-equivalent: cond.always_false on `if !crate::substitute::surface::has_trigger(bytes, PercentArm::Fires) {` -> `false`; invariant: substitute_one folds escape pairs itself, so the trigger-free fast path answers identically; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(cond.always_false, reason = "substitute_one folds escape pairs itself, so the trigger-free fast path answers identically", tag = "equivalent")]
    if !crate::substitute::surface::has_trigger(bytes, PercentArm::Fires) {
        let (folded, folded_mask) = fold_word(word, mask).change_context(CmdError::Never)?;
        return crate::glob::expand(&folded, &folded_mask, cell).change_context(CmdError::Resolve);
    }
    crate::substitute::substitute_one(word, mask, spans, quoted, cell)
        .change_context(CmdError::Resolve)
}

/// Rebuild the command line from word 0's field list: `fields[0]` is the command
/// name — for a **quoted** word whose expansion is empty that is the empty name
/// bash reports as `: command not found` — its mask fully quoted so the child's
/// word-0 rules are no-ops on it, and `fields[1..]` become leading arguments.
/// **No field at all** is the other family: the word vanished, so bash's command
/// name is *omitted* (POSIX #2.9.1, task #426) and the run side decides;
/// [`ShellState::word0_vanished`] is the carrier.
/// The first field is the command name; when word 0 vanished entirely the
/// name is the empty `ShortCStr` and [`ShellState::word0_vanished`] carries
/// the omission to the run side (task #426). A held cell borrow answers
/// `CmdError::Never` (STYLE §4.10), the same shape as `reset_scratch`.
pub(super) fn next_command<I: Iterator<Item = ShortCStr>>(
    fields: &mut I,
    cell: &ForkCell<ShellState>,
) -> Result<ShortCStr, Report<CmdError>> {
    match fields.next() {
        Some(field) => Ok(field),
        None => {
            cell.borrow_mut()
                .change_context(CmdError::Never)?
                .word0_vanished = true;
            Ok(ShortCStr::new())
        }
    }
}

pub(super) fn with_fields(
    cmdline: &CommandLine,
    fields: Vec<ShortCStr>,
    cell: &ForkCell<ShellState>,
) -> Result<CommandLine, Report<CmdError>> {
    let (fields, consumed) = consume(cmdline, fields, cell)?;
    let mut fields = fields.into_iter();
    let command = next_command(&mut fields, cell)?;
    let (args, args_mask, args_span, args_quoted) = leading_args(fields, cmdline, consumed);
    Ok(CommandLine {
        prefix: cmdline.prefix,
        command: command.clone(),
        command_mask: vec![MaskBit::Quoted; command.len()],
        command_span: Vec::new(),
        command_quoted: true,
        env_assigns: cmdline.env_assigns.clone(),
        args,
        args_mask,
        args_span,
        args_quoted,
        captures: cmdline.captures.clone(),
        redirects: cmdline.redirects.clone(),
        pidvar: cmdline.pidvar.clone(),
        bg_force: cmdline.bg_force,
    })
}
