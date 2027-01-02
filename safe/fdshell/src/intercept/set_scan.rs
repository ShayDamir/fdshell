// mutants: --include-test fdshell --include-test set_opts

//! The parse phase of `set`: bash's `set_builtin` word walk, pure and total.
//!
//! Every word is an option word until `--` ends option parsing (the words
//! behind it are the operands, and a bare `set --` **clears** the positionals),
//! a lone `-` ends it too after clearing xtrace and verbose, a lone `+` changes
//! nothing, and the first signless word ends it and becomes the first operand.
//! What one word means is [`word`]; the byte semantics inside a word are
//! [`super::set_short`].
//!
//! The walk touches no state, so a bad word aborts **before** any flag is
//! applied — bash validates the whole word list first (`set -e -z` applies
//! nothing), and that ordering outranks the `builtin`-keyword error.

use crate::error::cmd::CmdError;
use crate::parse::CommandLine;
use alloc::vec::Vec;
use error_stack::Report;
use sys::ShortCStr;

use word::{end_of_options, is_signed, option_word};

mod word;

/// What the walk found, in word order — the driver applies them in that order.
/// A bit is a short flag, a `Named` is `-o`/`+o` with its name word, and the
/// list forms are fdshell's own spellings of `set -o`, `set -F`,
/// `set --stdout-capture-limit` and `set --max-jobs`.
#[derive(Debug, PartialEq)]
pub(super) enum Action {
    Bit { bit: u32, enable: bool },
    Named { name: ShortCStr, enable: bool },
    ListOptions,
    ListFds,
    CaptureLimit { raw: ShortCStr },
    MaxJobs { raw: ShortCStr },
}

/// The walk's answer: the actions to apply, and the operand index when the form
/// assigns the positionals (`None` when it assigns nothing).
#[derive(Debug, Default)]
pub(super) struct Scan {
    pub(super) actions: Vec<Action>,
    pub(super) assign_from: Option<usize>,
}

/// Walk the words of a `set` command line. The returned `assign_from` is the
/// index the positional assignment starts at; `None` means no operand form ran.
pub(super) fn scan(cmdline: &CommandLine) -> Result<Scan, Report<CmdError>> {
    let mut scan = Scan::default();
    let mut idx = 0usize;
    while let Some(word) = cmdline.args.get(idx) {
        // `--` ends option parsing and skips its own word; a signless word ends
        // it too and **is** the first operand (`set -e foo -x`: both operands).
        if word.eq_bytes(b"--") || !is_signed(word) {
            scan.assign_from = Some(idx + usize::from(word.eq_bytes(b"--")));
            break;
        }
        if word.eq_bytes(b"-") {
            end_of_options(&mut scan, cmdline, idx);
            break;
        }
        idx += 1 + option_word(&mut scan, cmdline, word, idx)?;
    }
    Ok(scan)
}

#[cfg(test)]
mod tests;
