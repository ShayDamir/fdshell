// mutants: -C --lib -C --test -C printf -- -E 'test(/^child::printf::/) | binary(printf)'

//! `printf`'s option words: bash's one option, `-v var` (task #721).
//!
//! The word boundary — data, `--`, option word — is [`crate::optparse`]'s, said
//! once for every scanner; the letter loop is printf's own, because its optstring
//! carries a value letter and getopt consumes the rest of the word before judging
//! the next letter, which `optparse::scan` cannot express (`-vx` would reject `x`)
//! — the precedent is `intercept/read/flags/parse.rs`. The letters, the name and
//! the usage line are bash's, so the table and the message cannot drift.
//!
//! The two complaints — an unknown letter, a value letter with no operand left —
//! are bash's pair of lines at status 2 with the script running on (the
//! `intercept/read.rs` shape), and a missing format is bash's usage-only line at
//! the same status: outcomes here, never errors.

use alloc::vec::Vec;
use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::{Report, ResultExt};

use crate::optparse::{self, Boundary, Spec};

/// What this surface accepts: bash's optstring `v`, the name its messages carry,
/// and the usage line bash renders from that same optstring.
pub(crate) static SPEC: Spec = Spec {
    letters: b"v",
    name: b"printf",
    usage: b"printf [-v var] format [arguments]",
    help: None,
};

/// What `parse` answers. The complaints are outcomes, not errors: bash writes
/// its lines and runs on at status 2, so the caller owns the report.
#[derive(Debug)]
pub(crate) enum Parsed<'a> {
    Rejected {
        letter: u8,
    },
    MissingOperand {
        letter: u8,
    },
    Accepted {
        /// The last `-v` operand, when one was given (bash: last wins).
        var: Option<&'a [u8]>,
        operands: &'a [&'a CStr],
    },
}

/// Where one option word's walk left off.
enum Step<'a> {
    Operand(&'a [u8], usize),
    Next(usize),
    Rejected(u8),
    Missing(u8),
}

/// Read `printf`'s option words off the front of `refs`; the first non-option
/// word starts the operand list. Every word is judged on its **expanded** bytes
/// — the runtime layer's spelling, as bash expands before it parses.
pub(crate) fn parse<'a>(refs: &'a [&'a CStr]) -> Parsed<'a> {
    let mut var = None;
    let mut index = 0;
    while let Some(word) = refs.get(index) {
        match optparse::word_class(word.to_bytes()) {
            Boundary::Data => break,
            Boundary::Terminator => {
                index += 1;
                break;
            }
            Boundary::OptionWord => match walk(word.to_bytes(), refs, index) {
                Step::Operand(bytes, next) => {
                    var = Some(bytes);
                    index = next;
                }
                Step::Next(next) => index = next,
                Step::Rejected(letter) => return Parsed::Rejected { letter },
                Step::Missing(letter) => return Parsed::MissingOperand { letter },
            },
        }
    }
    Parsed::Accepted {
        var,
        operands: refs.get(index..).unwrap_or(&[]),
    }
}

/// Walk one option word. The optstring holds one letter and it takes a value,
/// so the walk judges the word's first byte behind `-`: a value letter takes the
/// rest of the word when it holds bytes and the whole next word otherwise (bash's
/// internal_getopt, measured on `-vv`, `-vx`, `-v -v`); anything else rejects the
/// letter. The answer is where the next word starts.
fn walk<'a>(word: &'a [u8], refs: &'a [&'a CStr], index: usize) -> Step<'a> {
    let Some(&letter) = word.get(1) else {
        // word_class ruled the lone `-` out; the `saturating_add` method call
        // generates no mutants for this dead arm (CATCHING_MUTANTS rule 24).
        return Step::Next(index.saturating_add(1));
    };
    if !SPEC.letters.contains(&letter) {
        return Step::Rejected(letter);
    }
    match word.get(2..).filter(|rest| !rest.is_empty()) {
        Some(glued) => Step::Operand(glued, index + 1),
        None => match refs.get(index + 1) {
            Some(next) => Step::Operand((*next).to_bytes(), index + 2),
            None => Step::Missing(letter),
        },
    }
}

/// bash's pair of lines for a letter the optstring does not hold.
pub(crate) fn rejected_message(letter: u8) -> Vec<u8> {
    optparse::rejected_message(&SPEC, letter)
}

/// The same pair for a value letter with no operand left.
pub(crate) fn missing_operand_message(letter: u8) -> Vec<u8> {
    optparse::missing_operand_message(&SPEC, letter)
}

/// bash's usage-only line for a missing format operand — the one complaint whose
/// first line is the usage line itself (measured, no complaint line above it).
pub(crate) fn usage_message() -> Vec<u8> {
    [SPEC.name, b": usage: ", SPEC.usage, b"\n"].concat()
}

/// bash's pair of lines for a getopt complaint, at its status 2; the script
/// runs on (the house rule for runtime reports).
pub(crate) fn report(message: &[u8]) -> Result<i32, Report<BuiltinError>> {
    sys::ERR
        .write_all(message)
        .change_context(BuiltinError::Io)?;
    Ok(2)
}

/// bash's usage-only line for a missing format operand, at status 2.
pub(crate) fn usage() -> Result<i32, Report<BuiltinError>> {
    report(&usage_message())
}
