// mutants: -C --lib -C --test -C history -- -E 'test(/^intercept::fc_cmd::/) | test(/^intercept::history_cmd::/) | binary(history)'

//! The `fc` command's grammar, measured against bash 5.3.20 on this host: `fc [-e ename]
//! [-lnr] [first] [last]`, where `-l` lists, `-n` drops the numbering, `-r` reverses the
//! order and `-e` names the editor; the operands beyond two are ignored (measured:
//! `fc -l 1 2 3` listed 1 and 2). `-lnr` is one word of clustered flags.
//!
//! The subset README owns: `fc -s [pat=rep] [command]` and the `old=new` form both answer
//! `no command found` (bash's own answer when a specification finds nothing), a string
//! specification is `no command found` too — only numbers are read — and `--help` prints
//! bash's long help here as the invalid-option row.

use error_stack::{Report, ResultExt, bail};

use alloc::vec::Vec;

use crate::error::cmd::fc::FcError;
use crate::parse::numarg::{LEGAL_NUMBER, decimal};
use sys::ShortCStr;

/// The command's parsed form: the editor and the listing flags it asks for, and the two
/// operand specifications.
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(crate) struct Fc {
    /// `-e NAME`: the editor to run, ahead of `FCEDIT`/`EDITOR`/`vi`.
    pub editor: Option<ShortCStr>,
    /// `-l`: list instead of editing.
    pub listing: bool,
    /// `-n`: list without the number column.
    pub numbering: bool,
    /// `-r`: walk the range from the newest end.
    pub reverse: bool,
    /// The first operand as typed.
    pub first: Option<ShortCStr>,
    /// The last operand as typed.
    pub last: Option<ShortCStr>,
}

/// The words as a configuration; the two failures are bash's rc-2 rows.
pub(crate) fn parse(words: &[ShortCStr]) -> Result<Fc, Report<FcError>> {
    let mut cfg = Fc {
        editor: None,
        listing: false,
        numbering: true,
        reverse: false,
        first: None,
        last: None,
    };
    let mut operands: Vec<ShortCStr> = Vec::new();
    let mut at = 0;
    while let Some(word) = words.get(at) {
        if is_flag(word) {
            at += flags(word, words, at, &mut cfg)?;
        } else {
            operands.push(word.clone());
            at += 1;
        }
    }
    cfg.first = operands.first().cloned();
    cfg.last = operands.get(1).cloned();
    Ok(cfg)
}

/// A word that opens with `-`, is not a bare `-`, and is not a number: `fc -1` is a
/// specification, not a flag (measured, both signs).
fn is_flag(word: &ShortCStr) -> bool {
    word.starts_with(b"-") && word.len() > 1 && number(word).is_err()
}

/// One flag word's letters, each its own flag; `-e` takes the next word. Returns how many
/// words the word consumed.
fn flags(
    word: &ShortCStr,
    words: &[ShortCStr],
    at: usize,
    cfg: &mut Fc,
) -> Result<usize, Report<FcError>> {
    let bytes = word.as_bytes().change_context(FcError::Never)?;
    for flag in bytes.get(1..).unwrap_or(&[]) {
        match flag {
            b'l' => cfg.listing = true,
            b'n' => cfg.numbering = false,
            b'r' => cfg.reverse = true,
            b'e' => {
                let name = words
                    .get(at + 1)
                    .ok_or(Report::new(FcError::OptionNeedsArg))?;
                cfg.editor = Some(name.clone());
                return Ok(2);
            }
            b's' => bail!(FcError::NoCommand),
            _ => bail!(FcError::InvalidOption {
                flag: char::from_u32(u32::from(*flag)).unwrap_or('?'),
            }),
        }
    }
    Ok(1)
}

/// The operand as bash's `legal_number` number; anything else is `no command found`,
/// which is bash's own answer for a specification that finds nothing.
pub(crate) fn number(word: &ShortCStr) -> Result<i64, Report<FcError>> {
    let bytes = word.as_bytes().change_context(FcError::Never)?;
    decimal(bytes, &LEGAL_NUMBER)
        .and_then(|value| i64::try_from(value).ok())
        .ok_or(Report::new(FcError::NoCommand))
}
