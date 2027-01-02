// mutants: --include-test fdshell --include-test set_opts

//! What one `set` word means: the sign word's flag bytes, bash's `-o` name
//! consumption, and the two end-of-options words (`-` and `--`, whose operand
//! rule the walk in [`super::scan`] owns).

use crate::error::cmd::CmdError;
use crate::intercept::set_short;
use crate::parse::CommandLine;
use error_stack::Report;
use sys::ShortCStr;

use super::{Action, Scan};

/// `set -`: end of options. bash clears xtrace and verbose here (measured on
/// 5.3.20: `set -x; set -` prints `[$-]` `[hBc]`), and the words behind it are
/// operands; with no word behind it the positionals stay.
pub(super) fn end_of_options(scan: &mut Scan, cmdline: &CommandLine, idx: usize) {
    for bit in [crate::options::XTRACE, crate::options::VERBOSITY] {
        scan.actions.push(Action::Bit { bit, enable: false });
    }
    if cmdline.args.get(idx + 1).is_some() {
        scan.assign_from = Some(idx + 1);
    }
}

/// One sign word. The answer is how many extra words it consumed: the `-o` byte
/// takes the word behind it as an option name, and nothing else does.
pub(super) fn option_word(
    scan: &mut Scan,
    cmdline: &CommandLine,
    word: &ShortCStr,
    idx: usize,
) -> Result<usize, Report<CmdError>> {
    if let Some(action) = own_form(cmdline, word, idx) {
        scan.actions.push(action);
        return Ok(0);
    }
    let Some(items) = set_short::word_items(word)? else {
        return Ok(0);
    };
    let mut taken = 0usize;
    for item in items {
        match item {
            set_short::WordItem::Bit { bit, enable } => {
                scan.actions.push(Action::Bit { bit, enable });
            }
            set_short::WordItem::Name { enable } => {
                taken += take_name(scan, cmdline, idx + 1 + taken, enable);
            }
        }
    }
    Ok(taken)
}

/// fdshell's own forms, claimed **only** as the first word: `-F` lists the fd
/// variables, `--stdout-capture-limit` takes the word behind it as the cap and
/// `--max-jobs` takes the word behind it as the job cap (absent → empty raw,
/// the query form). Anywhere else they are ordinary sign words, so their bytes
/// are unknown flags (bash rejects `-eF` and `set -e --stdout…` the same way).
fn own_form(cmdline: &CommandLine, word: &ShortCStr, idx: usize) -> Option<Action> {
    if idx != 0 {
        return None;
    }
    if word.eq_bytes(b"-F") {
        return Some(Action::ListFds);
    }
    if word.eq_bytes(b"--stdout-capture-limit") {
        return Some(Action::CaptureLimit {
            raw: cmdline.args.get(1).cloned().unwrap_or_default(),
        });
    }
    if !word.eq_bytes(b"--max-jobs") {
        return None;
    }
    Some(Action::MaxJobs {
        raw: cmdline.args.get(1).cloned().unwrap_or_default(),
    })
}

/// Consume the `-o` name word when the word behind it is one, and report how
/// many words were taken. bash prints the option list instead when the word is
/// absent, empty or sign-shaped (`set -o -e` lists and then applies `-e`), and
/// consumes nothing in that case.
fn take_name(scan: &mut Scan, cmdline: &CommandLine, idx: usize, enable: bool) -> usize {
    let Some(name) = cmdline.args.get(idx).filter(|name| is_name(name)) else {
        scan.actions.push(Action::ListOptions);
        return 0;
    };
    scan.actions.push(Action::Named {
        name: name.clone(),
        enable,
    });
    1
}

/// A word whose first byte is a sign: an option word.
pub(super) fn is_signed(word: &ShortCStr) -> bool {
    word.first_byte().is_some_and(|b| b == b'-' || b == b'+')
}

/// An option **name** word: non-empty and not sign-shaped.
fn is_name(word: &ShortCStr) -> bool {
    !word.is_empty() && !is_signed(word)
}
