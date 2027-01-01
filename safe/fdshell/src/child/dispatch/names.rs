//! Every name a user can type as a command word, derived — never copied —
//! from the dispatch tables that answer it, so the list cannot drift.
//!
//! The chain is the full set `help` lists: `DISPATCH` first, then the
//! `fdpass` pair, the intercepted shell commands, and the parse-level
//! names. The `quit` / `.` aliases are excluded, as `help` excludes them.
//! De-duplication preserves first occurrence (an intercepted name such
//! as `export_fd` also appears in the fdpass pair).

use alloc::vec::Vec;

use crate::intercept::commands::INTERCEPTED_COMMANDS;

use super::DISPATCH;

/// The fd-pass builtins `child::fdpass::dispatch` answers.
const FDPASS: &[&[u8]] = &[b"import_fd", b"export_fd"];

/// Commands the parser handles directly, with no dispatch table.
const PARSE_LEVEL: &[&[u8]] = &[b"umask", b"unset"];

/// All builtin command names, in table order, de-duplicated.
pub(crate) fn builtin_names() -> Vec<&'static [u8]> {
    let mut names: Vec<&'static [u8]> = Vec::new();
    push_all(&mut names, DISPATCH.iter().map(|(name, _)| *name));
    push_all(&mut names, FDPASS.iter().copied());
    push_all(&mut names, INTERCEPTED_COMMANDS.iter().copied());
    push_all(&mut names, PARSE_LEVEL.iter().copied());
    names
}

fn push_all<'a>(names: &mut Vec<&'a [u8]>, more: impl Iterator<Item = &'a [u8]>) {
    for name in more {
        if !names.contains(&name) {
            names.push(name);
        }
    }
}

#[cfg(test)]
mod tests;
