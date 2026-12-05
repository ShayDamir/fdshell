// mutants: -C --lib -- -E 'test(/^history::expand::modifiers::/)'

//! The modifier chain, applied to whatever the word designators answered, left to right,
//! measured against bash 5.3.20 on this host (2026-12-05). The cuts live in [`geometry`], the
//! quoting steps in [`quote`], the substitutions in [`substitute`]; each step works on the
//! **whole selection as one string**, not on each word: `!1:0-2:t` answered
//! `beta.gamma.txt extra` and `!1:*:h` answered `alpha` (measured), and a chain's order shows:
//! `!1:1:t:h` and `!1:1:h:t` differ, so the order is pinned.
//!
//! The quoting steps are the one exception to left-to-right: they **quote the final text**, so
//! every other step works on the unquoted selection and only one quoting shape survives —
//! the last one in the chain. Measured: `!1:1:q:t` answered `'beta.gamma.txt'` and `!1:1:h:q`
//! answered `'alpha'` (a step-by-step reading would leave `beta.gamma.txt'` and `'alpha`),
//! `!3:2:q:x` answered the split shape and `!3:2:x:q` the whole-word one.

use alloc::vec::Vec;

use error_stack::Report;

use crate::error::cmd::CmdError;
use crate::history::expand::modifiers::geometry::{cut, cut_after, cut_from};
use crate::history::expand::modifiers::quote::{quote_all, quote_parts};
use crate::history::expand::modifiers::substitute::substitute;

/// The byte each geometry step cuts on.
const SLASH: u8 = b'/';
const DOT: u8 = b'.';

/// One modifier of the chain. A substitution carries its parts and the bytes its failure
/// messages name as typed; the other steps need nothing.
#[derive(Debug, PartialEq)]
pub(crate) enum Mod<'a> {
    /// `:h` — the text before the last `/`, a no-op without one.
    Head,
    /// `:t` — the text after the last `/`, a no-op without one.
    Tail,
    /// `:r` — the text before the last `.`, a no-op without one.
    Root,
    /// `:e` — the text from the last `.` (its dot included), the whole text without one.
    Ext,
    /// `:q` — the whole text as one quoted word.
    Quote,
    /// `:x` — each whitespace part quoted, joined by a space.
    Split,
    /// `:s` / `:gs` — the substitution; `typed` is what its messages name.
    Sub {
        global: bool,
        old: &'a [u8],
        new: &'a [u8],
        typed: &'a [u8],
    },
}

/// The chain applied to `text`, in the order it was typed — except the quoting steps, which
/// quote the **final** text and so take the shape of the last one in the chain (the module
/// doc pins the measurements).
pub(crate) fn apply_all(mods: &[Mod<'_>], text: &mut Vec<u8>) -> Result<(), Report<CmdError>> {
    let mut quoting: Option<&Mod<'_>> = None;
    for modifier in mods {
        match modifier {
            Mod::Quote | Mod::Split => quoting = Some(modifier),
            Mod::Head => cut(text, SLASH),
            Mod::Tail => cut_after(text, SLASH),
            Mod::Root => cut(text, DOT),
            Mod::Ext => cut_from(text, DOT),
            Mod::Sub {
                global,
                old,
                new,
                typed,
            } => substitute(text, *global, old, new, typed)?,
        }
    }
    match quoting {
        Some(Mod::Quote) => quote_all(text),
        Some(Mod::Split) => quote_parts(text),
        Some(_) | None => {}
    }
    Ok(())
}

mod geometry;
mod quote;
mod substitute;

#[cfg(test)]
mod tests;
