// mutants: -C --lib -C --test -C read -C --test -C trap -- -E 'test(/^intercept::read::tests::/) | binary(read) | binary(trap)'

//! `read`'s option words, getopt-style (task #719).
//!
//! The **word boundary** — data, `--`, option word — is [`crate::optparse`]'s,
//! said once for every scanner; what stays here is the letter layer, because
//! read's optstring carries value letters and getopt consumes the rest of the
//! word before judging the next letter, which `optparse::scan` cannot express
//! (it judges every byte behind `-` as a letter, so `-n1` would reject `1`). The
//! precedent for a surface's own letter loop is `intercept/getopts/scan.rs`.
//!
//! The two getopt complaints are **not** errors: bash writes its pair of lines
//! and runs on at status 2 (measured), so [`Parsed`] carries them as an outcome
//! the caller reports — the `run_dispatch/unset.rs::apply` shape. The value
//! grammars live in [`super::values`].

use crate::error::cmd::CmdError;
use crate::optparse::{self, Boundary, Spec};
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use super::ReadFlags;
use super::values::apply_value;

/// bash's `read` optstring as data: the letters it accepts, the name in front of
/// both of its message lines, and the usage line bash renders from that same
/// optstring, so the table and the message cannot drift. The `:` markers are not
/// letters — bash measures `read -e:` as `-:: invalid option`.
pub(crate) static SPEC: Spec = Spec {
    letters: b"EersadinpNtu",
    name: b"read",
    usage: b"read [-Eers] [-a array] [-d delim] [-i text] [-n nchars] [-N nchars] \
            [-p prompt] [-t timeout] [-u fd] [name ...]",
};

/// The optstring's `:` entries: the letters that take an operand.
static VALUE_LETTERS: &[u8] = b"adinpNtu";

/// What `parse_flags` answers. The two complaints are outcomes, not errors:
/// bash writes the pair and runs on at status 2 (measured), so the caller owns
/// the report and the status.
#[cfg_attr(test, derive(Debug))]
pub(crate) enum Parsed<'a> {
    Rejected {
        letter: u8,
    },
    MissingOperand {
        letter: u8,
    },
    Accepted {
        flags: ReadFlags<'a>,
        operands: &'a [ShortCStr],
    },
}

/// Where one option word's walk left off: the next word's index, or the getopt
/// complaint that ends the scan.
enum Step {
    Next(usize),
    Rejected(u8),
    Missing(u8),
}

/// Read `read`'s option words off the front of `args`; the first non-option word
/// starts the operand list.
pub(crate) fn parse_flags<'a>(args: &'a [ShortCStr]) -> Result<Parsed<'a>, Report<CmdError>> {
    let mut flags = ReadFlags::default();
    let mut index = 0;
    while let Some(word) = args.get(index) {
        let bytes = word.as_bytes().change_context(CmdError::Read)?;
        match optparse::word_class(bytes) {
            // `--` ends the options and is consumed: the operands start after it.
            Boundary::Terminator => {
                index += 1;
                break;
            }
            Boundary::Data => break,
            Boundary::OptionWord => match walk(word, args, index, &mut flags)? {
                Step::Next(next) => index = next,
                Step::Rejected(letter) => return Ok(Parsed::Rejected { letter }),
                Step::Missing(letter) => return Ok(Parsed::MissingOperand { letter }),
            },
        }
    }

    Ok(Parsed::Accepted {
        flags,
        operands: args.get(index..).unwrap_or_default(),
    })
}

/// Walk one option word's letters. A value letter takes the rest of the word
/// when it holds bytes and the whole next word otherwise; a bare flag consumes
/// only itself. The answer is where the next word starts.
fn walk<'a>(
    word: &'a ShortCStr,
    args: &'a [ShortCStr],
    index: usize,
    flags: &mut ReadFlags<'a>,
) -> Result<Step, Report<CmdError>> {
    let bytes = word.as_bytes().change_context(CmdError::Read)?;
    let mut cursor = 1;
    while let Some(&letter) = bytes.get(cursor) {
        cursor += 1;
        if !SPEC.letters.contains(&letter) {
            return Ok(Step::Rejected(letter));
        }
        if !VALUE_LETTERS.contains(&letter) {
            // `-r` is raw mode; bash's `E`, `e` and `s` are the readline letters
            // fdshell has no readline for, so they are accepted no-ops.
            flags.raw |= letter == b'r';
            continue;
        }
        let (value, word_index) = match bytes.get(cursor..).filter(|rest| !rest.is_empty()) {
            Some(glued) => (glued, None),
            None => match args.get(index + 1) {
                Some(next) => (
                    next.as_bytes().change_context(CmdError::Read)?,
                    Some(index + 1),
                ),
                None => return Ok(Step::Missing(letter)),
            },
        };
        apply_value(letter, value, word_index, flags)?;
        return Ok(Step::Next(word_index.map_or(index + 1, |used| used + 1)));
    }

    Ok(Step::Next(index + 1))
}
