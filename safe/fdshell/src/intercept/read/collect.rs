// mutants: -C --lib -C --test -C read -C --test -C trap -- -E 'test(/^intercept::read::tests::/) | binary(read) | binary(trap)'

use alloc::vec::Vec;
use builtins::error::Suggestion;
use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::error::read::ReadError;
use crate::ident;
use crate::state::ShellState;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// The operand list is the name list: the option words and their operands are
/// consumed by [`super::flags`]'s walk, so the boundary is said once and this is
/// the names left over (task #719). An empty list is a valid answer: bash's
/// no-name `read` fills REPLY, and `run_read` keeps the "no names" signal this
/// return provides.
pub(crate) fn collect_targets(operands: &[ShortCStr]) -> Result<Vec<ShortCStr>, Report<CmdError>> {
    let mut targets = Vec::new();
    for arg in operands {
        let bytes = arg.as_bytes().change_context(CmdError::Read)?;
        if bytes.starts_with(b"%") {
            return Err(Report::new(ReadError::FdVarUnsupported)
                .attach_opaque(Suggestion(
                    "use a bare name like 'read var' for string variables",
                ))
                .change_context(CmdError::Read));
        }
        targets.push(arg.clone());
    }

    Ok(targets)
}

/// The first target the name rule rejects, in order — bash prints one line for it
/// and **stops assigning**: `read v x-y` assigns `v` and reports, `read x-y v`
/// reports and assigns nothing (both measured). `%` targets never reach here (the
/// arm above owns them), and a `$name` target is this builtin's own rule
/// (`assign.rs`'s strip, pinned by `tests.rs::run_read_strip_prefix_dollar`) — the
/// name that would be *written* is the one judged.
///
/// Under `-a` the caller hands this the **first** name alone: bash's array branch
/// returns before the name loop, so a later name is never judged (measured).
pub(crate) fn first_rejected(targets: &[ShortCStr]) -> Option<usize> {
    targets.iter().position(|name| !is_valid_target(name))
}

/// The name rule for one collected target, over the name the write would use.
pub(crate) fn is_valid_target(name: &ShortCStr) -> bool {
    let written = name.strip_prefix(b"$").unwrap_or_else(|| name.clone());
    ident::is_valid_identifier(written.as_bytes().unwrap_or(&[]))
}

/// Print bash's line for a rejected target — `<prog>: read: `<name>': …`, `$0` as
/// given, the `line N:` field dropped — best-effort, like every builtin diagnostic
/// (the rule `intercept/getopts/diagnostic.rs` states).
pub(crate) fn report_rejected(
    targets: &[ShortCStr],
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let Some(index) = first_rejected(targets) else {
        return Ok(());
    };
    let name = targets.get(index).ok_or(Report::new(CmdError::Never))?;
    let state = cell.borrow().change_context(CmdError::Read)?;
    ident::print(&ident::diagnostic(&state.program_name.value, c"read", name));
    Ok(())
}
