// mutants: --include-test fdshell --include-test envvars --include-test readme_example --include-test busybox
use error_stack::{Report, ResultExt};
use sys::ExportedCStr;

use super::Ctx;

pub(super) fn handle_exec_fd(ctx: &mut Ctx) -> Result<i32, Report<builtins::error::BuiltinError>> {
    let cfg = builtins::execfd::parse::execfd_parse(ctx.args)?;
    let varname = cfg
        .var
        .strip_prefix(b"%")
        .ok_or(builtins::error::BuiltinError::InvalidArgument("var"))?;
    let var = ctx
        .state
        .fds
        .get(&varname)
        .ok_or(builtins::error::BuiltinError::InvalidArgument("var"))?;
    let argv = ctx
        .refs
        .get(1..)
        .ok_or(builtins::error::BuiltinError::InvalidArgument("arg"))?;
    // Same exec-without-fork semantics as external commands — always Ok(code).
    match crate::exec::exec_fd(
        &var.fd,
        argv,
        &ctx.state.environ,
        &ctx.state.exports,
        &ctx.state.env_filter,
        ctx.state.shell_sock.as_ref(),
        ctx.state.cwd_fd(),
    ) {
        Ok(()) => Ok(0),
        Err(report) => Ok(report.current_context().exit_code()),
    }
}

pub(super) fn handle_exec_at(ctx: &mut Ctx) -> Result<i32, Report<builtins::error::BuiltinError>> {
    let cfg = builtins::execat::parse::execat_parse(ctx.args)?;
    let varname = cfg
        .var
        .strip_prefix(b"%")
        .ok_or(builtins::error::BuiltinError::InvalidArgument("var"))?;
    let dirfd = ctx
        .state
        .fds
        .get(&varname)
        .ok_or(builtins::error::BuiltinError::InvalidArgument("var"))?;
    // execveat rejects CLOEXEC dirfds for relative paths; use export().
    let non_cloexec = dirfd
        .fd
        .export()
        .change_context(builtins::error::BuiltinError::Syscall)?;
    let argv = ctx
        .refs
        .get(2..)
        .ok_or(builtins::error::BuiltinError::InvalidArgument("arg"))?;
    // Sealed here, after the argv slice is in hand, so the pathname is an
    // inline copy / `Arc` bump rather than a Vec of every word.
    let pathname: ExportedCStr = cfg.pathname.export();
    match crate::exec::exec_at(
        non_cloexec.at(),
        pathname.as_ref(),
        argv,
        &ctx.state.environ,
        &ctx.state.exports,
        &ctx.state.env_filter,
        ctx.state.shell_sock.as_ref(),
        ctx.state.cwd_fd(),
    ) {
        Ok(()) => Ok(0),
        Err(report) => Ok(report.current_context().exit_code()),
    }
}
