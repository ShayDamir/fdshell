// mutants: -C --lib -C --test -C readme_example -C --test -C help -C --test -C block_bodies -C --test -C cd_expand -- -E 'test(/^child::/) | binary(readme_example) | binary(help) | binary(block_bodies) | binary(cd_expand)'

use builtins::error::BuiltinError;
use error_stack::{Report, ResultExt};

use super::Ctx;

pub(super) fn handle_true(_: &mut Ctx) -> Result<i32, Report<BuiltinError>> {
    Ok(0)
}

pub(super) fn handle_false(_: &mut Ctx) -> Result<i32, Report<BuiltinError>> {
    Ok(1)
}

pub(super) fn handle_pwd(_: &mut Ctx) -> Result<i32, Report<BuiltinError>> {
    let mut buf = [0u8; 4096];
    let cwd = sys::env::getcwd_into_or_owned(&mut buf).change_context(BuiltinError::Syscall)?;
    sys::OUT
        .write_all(cwd.as_bytes())
        .change_context(BuiltinError::Io)?;
    sys::OUT.write_all(b"\n").change_context(BuiltinError::Io)?;
    Ok(0)
}

pub(super) fn handle_help(_: &mut Ctx) -> Result<i32, Report<BuiltinError>> {
    crate::child::help::print_help()
}

pub(super) fn handle_echo(ctx: &mut Ctx) -> Result<i32, Report<BuiltinError>> {
    for (i, arg) in ctx.refs.iter().enumerate() {
        if i > 0 {
            sys::OUT.write_all(b" ").change_context(BuiltinError::Io)?;
        }
        sys::OUT
            .write_all(arg.to_bytes())
            .change_context(BuiltinError::Io)?;
    }
    sys::OUT.write_all(b"\n").change_context(BuiltinError::Io)?;
    Ok(0)
}
