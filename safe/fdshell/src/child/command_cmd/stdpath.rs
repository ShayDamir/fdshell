// mutants: -C --lib -C --test -C command -- -E 'test(/^child::command_cmd::/) | binary(command)'

//! The `-p` arm of `command` (task #704): bash's `CMD_STDPATH` — the builtins
//! table first, then the operand's file searched in the **system default path**
//! (`confstr(_CS_PATH)`) and exec'd. bash bypasses its hash table under this
//! mode, so the search neither consults nor fills one.

use crate::error::child_process::ChildProcessError;
use builtins::error::BuiltinError;
use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;

use super::Ctx;
use super::render;

/// The name goes to the builtins table as the option-less shape does; a name no
/// table holds falls through to the default-path search, whose miss is bash's
/// runtime line at its status 127. A builtin's own error propagates unchanged.
pub(super) fn run(ctx: &mut Ctx, from: usize) -> Result<i32, Report<BuiltinError>> {
    let Some(first) = ctx.refs.get(from) else {
        return Ok(0);
    };
    let name =
        ShortCStr::from_vec(first.to_bytes().to_vec()).change_context(BuiltinError::Never)?;
    match crate::child::dispatch::dispatch_builtin(
        name.clone(),
        ctx.refs.get(from + 1..).unwrap_or(&[]),
        ctx.args.get(from + 1..).unwrap_or(&[]),
        ctx.state,
    ) {
        Ok(code) => Ok(code),
        Err(report) if matches!(report.current_context(), BuiltinError::Unknown) => {
            exec(ctx, from, &name)
        }
        Err(report) => Err(report),
    }
}

/// The search and the exec: the resolved file replaces this process exactly as
/// the external arm does, and the miss answers the report above.
fn exec(ctx: &mut Ctx, from: usize, name: &ShortCStr) -> Result<i32, Report<BuiltinError>> {
    let state = &*ctx.state;
    match crate::exec::resolve_std_path(name, state.strict(), state.strict_base_fd()) {
        Ok(fd) => {
            let argv = ctx.refs.get(from..).unwrap_or(&[]);
            crate::exec::exec_fd(
                &fd,
                argv,
                &state.environ,
                &state.exports,
                &state.env_filter,
                state.shell_sock.as_ref(),
                state.cwd_fd(),
            )
            .change_context(BuiltinError::Io)?;
            Ok(0)
        }
        Err(report) => match report.current_context() {
            ChildProcessError::NotFound(_) => {
                render::run_not_found(name)?;
                Ok(127)
            }
            ChildProcessError::StrictPath(_) | ChildProcessError::StrictSymlink(_) => {
                bail!(BuiltinError::StrictAbsolutePath)
            }
            // bash answers its exec failure 126; the shell's own exec arm
            // answers 1 here, and this arm keeps that shape (README's row).
            _ => Err(report.change_context(BuiltinError::Io)),
        },
    }
}
