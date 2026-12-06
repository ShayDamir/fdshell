// mutants: -C --lib -C --test -C command -- -E 'test(/^child::command_cmd::/) | binary(command)'

//! `command [-v/-V] NAME…` — the POSIX name-lookup answer (XCU `command`,
//! task #692). A single `-v`/`-V` word directly after `command` (judged on
//! the word as written — the parse layer's rule) sends the names behind it
//! through the shared lookup chain with the name-lookup arm set: function,
//! keyword, the dispatch table, `PATH` — no alias arm, no fd-variable arm.
//! `-v` prints the name per class (the resolved path for `PATH` names) and
//! is silent on not-found; `-V` prints `type`'s lines, with the function
//! answered by the single line and no body (the accepted divergence — no
//! body printer exists). One line per name; the status is 0 if at least one
//! name was found, 1 if none, 0 with no operand. The option-less shape is
//! reached by `builtin command NAME…`: the name goes through the builtins
//! table as the prefix mechanism has always done. The rest of the option
//! mechanism (`-p`, clusters, `--`, the usage error) is task #701's.

use crate::child::type_cmd::lookup::{self, Answer, Arm};
use crate::state::ShellState;
use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use super::Ctx;

/// The arms this surface answers; the alias and fd-variable arms are the
/// full chain's alone (measured: bash answers neither for `command -v`).
const COMMAND_ARMS: &[Arm] = &[Arm::Function, Arm::Keyword, Arm::Dispatch, Arm::Path];

pub(super) fn handle_command(ctx: &Ctx) -> Result<i32, Report<BuiltinError>> {
    let Some(first) = ctx.refs.first() else {
        return Ok(0);
    };
    let verbose = first.to_bytes() == b"-V";
    if first.to_bytes() == b"-v" || verbose {
        return report(ctx.refs.get(1..).unwrap_or(&[]), verbose, ctx.state);
    }
    // No option word: `builtin command NAME…` — dispatch the name through
    // the builtins table; anything else keeps the not-a-builtin report path.
    let name =
        ShortCStr::from_vec(first.to_bytes().to_vec()).change_context(BuiltinError::Never)?;
    super::dispatch::dispatch_builtin(
        name,
        ctx.refs.get(1..).unwrap_or(&[]),
        ctx.args.get(1..).unwrap_or(&[]),
        ctx.state,
    )
}

fn report(names: &[&CStr], verbose: bool, state: &ShellState) -> Result<i32, Report<BuiltinError>> {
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
            super::type_cmd::emit(&[name.to_bytes(), b" is ", pb])
        }
        Answer::Path(path) => {
            let pb = path.as_bytes().change_context(BuiltinError::Never)?;
            super::type_cmd::emit(&[pb])
        }
        _ => super::type_cmd::emit(&[name.to_bytes()]),
    }
}

/// The `-V` not-found line, the house family `type`'s report belongs to.
fn not_found(name: &CStr) -> Result<(), Report<BuiltinError>> {
    let _ = sys::ERR.write_all(b"command: ");
    let _ = sys::ERR.write_all(name.to_bytes());
    let _ = sys::ERR.write_all(b": not found\n");
    Ok(())
}

fn emit_line(name: &CStr, suffix: &[u8]) -> Result<(), Report<BuiltinError>> {
    super::type_cmd::emit(&[name.to_bytes(), suffix])
}

#[cfg(test)]
mod tests;
