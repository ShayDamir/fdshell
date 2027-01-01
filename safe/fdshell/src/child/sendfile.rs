//! `sendfile %in %out [COUNT]` — zero-copy send of bytes between two
//! `%var` fds using `sendfile(2)`. Prints the bytes sent.

// mutants: --include-test fdshell --include-test sendfile

use builtins::error::BuiltinError;
use builtins::sendfile::{parse::sendfile_parse, sendfile_exec};
use error_stack::{Report, ResultExt};

use super::Ctx;

pub(super) fn handle_sendfile(ctx: &mut Ctx) -> Result<i32, Report<BuiltinError>> {
    let cfg = sendfile_parse(ctx.refs, ctx.args)?;
    let in_fd = ctx
        .state
        .fd_var(&cfg.in_var)
        .ok_or(BuiltinError::FdVarNotFound)?;
    let out_fd = ctx
        .state
        .fd_var(&cfg.out_var)
        .ok_or(BuiltinError::FdVarNotFound)?;
    let sent = sendfile_exec(&cfg, &in_fd.fd, &out_fd.fd)?;
    let line = sys::format!("{sent}\n").change_context(BuiltinError::Io)?;
    sys::OUT.write_str(&line).change_context(BuiltinError::Io)?;
    Ok(0)
}

#[cfg(test)]
mod tests;
