// mutants: -C --lib -C --test -C command -- -E 'test(/^child::command_cmd::/) | binary(command)'

//! The wording of this surface's report (task #692): the arm set it answers, the
//! two render shapes, and the not-found line. The option words and what the
//! letters mean stay with [`super`]; the chain that answers the names is the
//! shared one (`crate::child::type_cmd::lookup`), which never prints.

use crate::child::type_cmd;
use crate::child::type_cmd::lookup::{self, Answer, Arm};
use crate::state::ShellState;
use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

/// The arms this surface answers; the alias and fd-variable arms are the
/// full chain's alone (measured: bash answers neither for `command -v`).
const COMMAND_ARMS: &[Arm] = &[Arm::Function, Arm::Keyword, Arm::Dispatch, Arm::Path];

pub(super) fn report(
    names: &[&CStr],
    verbose: bool,
    state: &ShellState,
) -> Result<i32, Report<BuiltinError>> {
    if names.is_empty() {
        return Ok(0);
    }
    let mut found = false;
    for name in names {
        match lookup::what_runs(name, state, COMMAND_ARMS)? {
            Some(answer) => {
                found = true;
                render(name, &answer, verbose)?;
            }
            None => {
                if verbose {
                    not_found(name)?;
                }
            }
        }
    }
    Ok((!found) as i32)
}

/// The two render shapes. The alias and fd-variable classes are the full
/// chain's arms — this surface's set never yields them, so they fall into the
/// name-itself arm together with the three lookup classes it does answer
/// (no unreachable arm to keep honest: the set is the guarantee).
fn render(name: &CStr, answer: &Answer, verbose: bool) -> Result<(), Report<BuiltinError>> {
    match answer {
        Answer::Function if verbose => emit_line(name, b" is a shell function"),
        Answer::Keyword if verbose => emit_line(name, b" is a shell keyword"),
        Answer::Builtin if verbose => emit_line(name, b" is a shell builtin"),
        Answer::Path(path) if verbose => {
            let pb = path.as_bytes().change_context(BuiltinError::Never)?;
            type_cmd::emit(&[name.to_bytes(), b" is ", pb])
        }
        Answer::Path(path) => {
            let pb = path.as_bytes().change_context(BuiltinError::Never)?;
            type_cmd::emit(&[pb])
        }
        _ => type_cmd::emit(&[name.to_bytes()]),
    }
}

/// The `-V` not-found line, the house family `type`'s report belongs to.
fn not_found(name: &CStr) -> Result<(), Report<BuiltinError>> {
    let _ = sys::ERR.write_all(b"command: ");
    let _ = sys::ERR.write_all(name.to_bytes());
    let _ = sys::ERR.write_all(b": not found\n");
    Ok(())
}

/// The `-p` run's not-found line: bash's own runtime report for a name its
/// search cannot find, with the script-runner's `line N:` field the house rule
/// drops (measured: `NAME: command not found` at rc 127).
pub(super) fn run_not_found(name: &ShortCStr) -> Result<(), Report<BuiltinError>> {
    let _ = sys::ERR.write_all(name.as_bytes().unwrap_or(&[]));
    let _ = sys::ERR.write_all(b": command not found\n");
    Ok(())
}

fn emit_line(name: &CStr, suffix: &[u8]) -> Result<(), Report<BuiltinError>> {
    type_cmd::emit(&[name.to_bytes(), suffix])
}
