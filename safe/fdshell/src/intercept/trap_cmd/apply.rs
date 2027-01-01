// mutants: --include-test fdshell --include-test trap

//! Registration: store one call's disposition per condition and install the
//! matching `sigaction`. POSIX reports a bad operand and keeps the
//! conditions before it (measured: `trap 'x' USR1 BADSIG` registers `USR1`,
//! answers 1, and `trap` still lists it).

use error_stack::{Report, ResultExt};

use crate::error::cmd::CmdError;
use crate::state::{EXIT, ShellState, TrapDisposition};

use super::{cond, parse};

pub(super) fn apply(
    request: &parse::Request,
    state: &mut ShellState,
) -> Result<i32, Report<CmdError>> {
    for field in request.conditions.iter() {
        let number = cond::condition(field)?;
        if refused_by_entry(number, state) {
            continue;
        }
        state.set_trap(number, request.disposition.clone());
        if number != EXIT {
            sys::signal::set_action(number, disposition_action(&request.disposition))
                .change_context(CmdError::TrapSigaction)?;
        }
    }
    Ok(0)
}

/// The disposition `sigaction` gets for one table entry: the table alone would be
/// a promise, so every registration (and every reset) installs it as well.
fn disposition_action(disposition: &TrapDisposition) -> sys::signal::Action {
    match disposition {
        TrapDisposition::Ignore => sys::signal::Action::Ignore,
        TrapDisposition::Action(_) => sys::signal::Action::Record,
        TrapDisposition::Default => sys::signal::Action::Default,
    }
}

/// POSIX XCU 2.15's entry rule: in a non-interactive shell, a signal ignored on
/// entry cannot be trapped or reset, and no error need be reported. fdshell's
/// inherited set is not empty the way bash's is — Rust's runtime ignores `SIGPIPE`
/// — so this refusal is reachable, and `EXIT` is not a signal.
fn refused_by_entry(cond: i32, state: &ShellState) -> bool {
    !state.interactive && cond != EXIT && state.ignored_on_entry & (1u64 << (cond - 1)) != 0
}
