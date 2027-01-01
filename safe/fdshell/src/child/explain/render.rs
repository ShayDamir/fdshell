// mutants: --include-test fdshell --include-test fdcontract --include-test cli_args --include-test envvars

use builtins::error::BuiltinError;
use error_stack::{Report, ResultExt};
use sys::{Origin, ShortCStr};

pub(super) fn write_trace(
    display: &ShortCStr,
    v: &sys::ImportedStr,
) -> Result<(), Report<BuiltinError>> {
    let origin = origin_phrase(&v.trace.origin)?;
    let msg = match v.trace.set_at {
        Some(p) => sys::format!(
            "{display}=\"{}\" (set on line {}, column {}, from {origin})",
            v.value,
            p.line,
            p.column
        )
        .change_context(BuiltinError::Io)?,
        None => sys::format!("{display}=\"{}\" (from {origin})", v.value)
            .change_context(BuiltinError::Io)?,
    };
    sys::OUT.write_str(&msg).change_context(BuiltinError::Io)?;
    sys::OUT.write_all(b"\n").change_context(BuiltinError::Io)?;
    Ok(())
}

pub(crate) fn write_unset(display: &ShortCStr) -> Result<(), Report<BuiltinError>> {
    let msg = sys::format!("{display} is unset").change_context(BuiltinError::Io)?;
    sys::OUT.write_str(&msg).change_context(BuiltinError::Io)?;
    sys::OUT.write_all(b"\n").change_context(BuiltinError::Io)?;
    Ok(())
}

pub(crate) fn origin_phrase(origin: &Origin) -> Result<ShortCStr, Report<BuiltinError>> {
    let s = match origin {
        Origin::CliArgument(i) => sys::format!("argv[{i}]"),
        Origin::EnvVar(n) => sys::format!("environment variable {n}"),
        Origin::File(p) => sys::format!("file {p}"),
        Origin::Stdin => sys::format!("stdin"),
        Origin::CommandOutput => sys::format!("command output"),
        Origin::Read(n) => sys::format!("fd {n}"),
        Origin::Shell => sys::format!("shell default"),
        Origin::Captured(n) => sys::format!("tag {n}"),
    };
    s.change_context(BuiltinError::Io)
}
