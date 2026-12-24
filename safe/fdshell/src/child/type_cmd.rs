// mutants: -C --lib -C --test -C type_cmd -- -E 'test(/^child::type_cmd::/) | binary(type_cmd)'

//! `type NAME...` — how the shell resolves each name (bash compat).
//!
//! Order mirrors resolution: alias, function, keyword, builtin, fd variable,
//! then PATH. A name found nowhere reports `type: NAME: not found` and the
//! exit status is 1. The chain itself is the shared one (`lookup.rs`); this
//! file owns the arm set, the letters and the status rule, and the wording sits
//! in [`render`].
//!
//! The option words in front are read by the shared grammar ([`optparse`], task
//! #694) on the **expanded** words — this surface's spelling layer, so
//! `n=-t; type $n echo` answers the option here. The letters are bash's `afptP`
//! and their meanings are [`mode`]'s (task #704): `-t` answers with bash's one
//! word per class and says nothing for a miss, `-a` answers every arm of the set
//! instead of the first match, `-f` skips the function arm, `-p` answers the
//! path arm only, and `-P` forces the `PATH` lookup. The status rule is one rule
//! for every shape: 0 when every name was found, 1 when any was not; a rejected
//! letter is bash's pair of lines at status 2 and the script continues.

mod help;
pub(crate) mod lookup;
mod mode;
mod render;

use crate::optparse::{self, Outcome, Spec};
use crate::state::ShellState;
use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::{Report, ResultExt, bail};

use alloc::vec::Vec;
use core::slice;

use super::Ctx;
use mode::Mode;

/// What this surface accepts: bash's optstring `afptP`, the name its message
/// carries, and the usage line bash renders from that optstring — so the table and
/// the message cannot drift.
static SPEC: Spec = Spec {
    letters: b"afptP",
    name: b"type",
    usage: b"type [-afptP] name [name ...]",
    help: Some(help::HELP),
};

pub(super) fn handle_type(ctx: &mut Ctx) -> Result<i32, Report<BuiltinError>> {
    match optparse::scan(&expanded(ctx.refs), &SPEC) {
        Outcome::Rejected { letter } => render::reject(&SPEC, letter),
        Outcome::Help => render::help(&SPEC),
        Outcome::Accepted {
            letters,
            operands_from,
        } => {
            let names = ctx.refs.get(operands_from..).unwrap_or(&[]);
            answer_names(names, &letters, ctx.state)
        }
    }
}

/// The list this surface reads: the **expanded** words, the runtime layer's
/// spelling — which is why the same word text is an option here and a name for
/// `command`, the layer that judges the word as written.
fn expanded<'a>(refs: &'a [&'a CStr]) -> Vec<&'a [u8]> {
    refs.iter().map(|word| word.to_bytes()).collect()
}

/// The letters are [`mode`]'s flag transitions, and the status is one rule for
/// every shape: 0 when every name was found, 1 when any was not. No name at all
/// and no letters is the house usage error (bash answers silence at rc 0).
fn answer_names(
    names: &[&CStr],
    letters: &[u8],
    state: &ShellState,
) -> Result<i32, Report<BuiltinError>> {
    let mode = mode::mode_of(letters);
    if names.is_empty() && letters.is_empty() {
        bail!(BuiltinError::MissingArgument("name"));
    }
    let mut found = true;
    for name in names {
        found = answer_one(name, &mode, state)? && found;
    }
    Ok((!found) as i32)
}

/// One name over the arm set the letters select — the same chain, once per arm,
/// which is what `-a` measures. A miss is silent for the word and path-only
/// shapes and reported in the house family otherwise (bash measures both).
fn answer_one(name: &CStr, mode: &Mode, state: &ShellState) -> Result<bool, Report<BuiltinError>> {
    let mut found = false;
    for arm in mode.arm_set() {
        let Some(answer) = lookup::what_runs(name, state, slice::from_ref(arm))? else {
            continue;
        };
        found = true;
        render::line(name, &answer, mode)?;
        if !mode.every {
            break;
        }
    }
    if !found && !mode.silent() {
        render::not_found(name)?;
    }
    Ok(found)
}

pub(super) fn emit(parts: &[&[u8]]) -> Result<(), Report<BuiltinError>> {
    for p in parts {
        sys::OUT.write_all(p).change_context(BuiltinError::Io)?;
    }
    sys::OUT.write_all(b"\n").change_context(BuiltinError::Io)?;
    Ok(())
}

#[cfg(test)]
mod tests;
