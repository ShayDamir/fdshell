// mutants: -C --lib -C --test -C readme_example -- -E 'test(/^child::resolve::/) | binary(readme_example)'

use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use super::Ctx;

pub(super) fn handle_resolve(ctx: &mut Ctx) -> Result<i32, Report<builtins::error::BuiltinError>> {
    let sock = ctx
        .state
        .shell_sock
        .as_ref()
        .ok_or(builtins::error::BuiltinError::SendFdFailed)?;
    let name_cstr = ctx
        .refs
        .first()
        .ok_or(builtins::error::BuiltinError::InvalidArgument("arg"))?;
    let mut name_short = ShortCStr::new();
    name_short.push(*name_cstr);
    let fd = crate::exec::resolve_path(&name_short, ctx.state)
        .change_context(builtins::error::BuiltinError::InvalidArgument("path"))?;
    sock.send_fd(&fd, c"resolve")
        .change_context(builtins::error::BuiltinError::SendFdFailed)?;
    Ok(0)
}
