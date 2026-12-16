// mutants: -C --lib -C --test -C read -C --test -C trap -- -E 'test(/^intercept::read::tests::/) | binary(read) | binary(trap)'

//! What a value letter means (task #719): the operand it takes and the field it
//! writes. [`super::parse`] owns the word loop and decides *whether* a letter
//! takes an operand; this file decides what each one does with it, so the loop
//! stays one shape and the grammars stay named.
//!
//! The last of a repeating letter wins, exactly as `-d`/`-t`/`-u` always did.

use crate::error::cmd::CmdError;
use crate::error::read::ReadError;
use crate::parse::numarg::{LEGAL_NUMBER, decimal, seconds_ms};
use builtins::error::Suggestion;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use super::{Prompt, ReadFlags, SourceFd};

const N_SUGGESTION: &str =
    "-n value must be a non-negative integer (surrounding spaces and a sign are allowed)";
const T_SUGGESTION: &str = "-t value must be a non-negative number of seconds, whole or \
                           fractional like 0.5 (a leading + is allowed)";

/// One value letter's meaning. `-i` seeds a readline fdshell does not have, and
/// `-N` is `-n`'s count under bash's own grammar — its `ignore_delim` is a
/// pinned divergence (README).
pub(crate) fn apply_value<'a>(
    letter: u8,
    bytes: &'a [u8],
    word: Option<usize>,
    flags: &mut ReadFlags<'a>,
) -> Result<(), Report<CmdError>> {
    match letter {
        b'u' => flags.source = source(bytes)?,
        b'n' => flags.max_bytes = Some(count(bytes, 'n', N_SUGGESTION)?),
        b'N' => flags.max_bytes = Some(count(bytes, 'N', N_SUGGESTION)?),
        b'p' => flags.prompt = Some(prompt(bytes, word)),
        b'd' => flags.delim = Some(bytes),
        b't' => flags.timeout = Some(seconds(bytes)?),
        b'a' => flags.array = Some(owned(bytes)?),
        _ => {}
    }

    Ok(())
}

/// The `-p` operand's shape: a **word index** for a spaced operand, which the
/// call site expands with its own mask, spans and quoted bit, and the raw bytes
/// for a glued one, which the pipeline already folded into the word.
fn prompt(bytes: &[u8], word: Option<usize>) -> Prompt<'_> {
    match word {
        Some(index) => Prompt::Word(index),
        None => Prompt::Glued(bytes),
    }
}

/// The `-u` operand: `%name` is an fd variable, anything else a raw fd word —
/// its grammar resolves at read time, so an unparseable one is not rejected here.
fn source(bytes: &[u8]) -> Result<SourceFd, Report<CmdError>> {
    match bytes.strip_prefix(b"%") {
        Some(name) => Ok(SourceFd::FdVar(owned(name)?)),
        None => Ok(SourceFd::RawFd(owned(bytes)?)),
    }
}

/// `-n`/`-N`'s count through bash's `legal_number` grammar, the one task #600
/// pinned; each letter names the suggestion bash's own message carries.
fn count(bytes: &[u8], flag: char, suggestion: &'static str) -> Result<usize, Report<CmdError>> {
    decimal(bytes, &LEGAL_NUMBER)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| reject(flag, suggestion))
}

fn seconds(bytes: &[u8]) -> Result<u64, Report<CmdError>> {
    seconds_ms(bytes).ok_or_else(|| reject('t', T_SUGGESTION))
}

fn owned(bytes: &[u8]) -> Result<ShortCStr, Report<CmdError>> {
    ShortCStr::from_vec(bytes.to_vec()).change_context(CmdError::Read)
}

/// The flag's rejection report; the value grammars live in `crate::numarg`
/// and each flag names the one bash uses for it.
fn reject(flag: char, suggestion: &'static str) -> Report<CmdError> {
    Report::new(ReadError::InvalidArgument(flag))
        .attach_opaque(Suggestion(suggestion))
        .change_context(CmdError::Read)
}
