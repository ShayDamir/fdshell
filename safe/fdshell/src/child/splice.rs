//! `splice %in %out [COUNT] [--flags FLAG]...` — zero-copy move of bytes
//! between two `%var` fds using `splice(2)`. Prints the bytes moved.

// mutants: --include-test fdshell --include-test splice

use builtins::error::BuiltinError;
use builtins::splice::{parse::splice_parse, splice_exec};
use error_stack::{Report, ResultExt};

use super::Ctx;

pub(super) fn handle_splice(ctx: &mut Ctx) -> Result<i32, Report<BuiltinError>> {
    let cfg = splice_parse(ctx.refs, ctx.args)?;
    let in_fd = ctx
        .state
        .fd_var(&cfg.in_var)
        .ok_or(BuiltinError::FdVarNotFound)?;
    let out_fd = ctx
        .state
        .fd_var(&cfg.out_var)
        .ok_or(BuiltinError::FdVarNotFound)?;
    let moved = splice_exec(&cfg, &in_fd.fd, &out_fd.fd)?;
    let line = sys::format!("{moved}\n").change_context(BuiltinError::Io)?;
    sys::OUT.write_str(&line).change_context(BuiltinError::Io)?;
    Ok(0)
}

#[cfg(test)]
mod tests;
