// mutants: --include-test fdshell --include-test readme_example --include-test help --include-test block_bodies --include-test cd_expand

use builtins::error::BuiltinError;
use error_stack::{Report, ResultExt};

use super::Ctx;

pub(super) fn handle_true(_: &mut Ctx) -> Result<i32, Report<BuiltinError>> {
    Ok(0)
}

pub(super) fn handle_false(_: &mut Ctx) -> Result<i32, Report<BuiltinError>> {
    Ok(1)
}

mod help;

pub(super) fn handle_pwd(ctx: &mut Ctx) -> Result<i32, Report<BuiltinError>> {
    if crate::help_scan::refs(ctx.refs, b"LP", b"", b"") {
        crate::help_scan::print(help::HELP);
        return Ok(2);
    }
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
