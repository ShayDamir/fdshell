//! `set --stdout-capture-limit <bytes>` and `set --max-jobs <n>`: the
//! `$(…)` stdout capture cap (default [`crate::cmd_subst::MAX_CAPTURED`],
//! 64 MiB) and the live background-job cap (default
//! [`crate::state::jobs::MAX_JOBS`]). The job limit answers a bare word with
//! its current value; the capture limit needs a value word.

// mutants: --include-test cmd_subst

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

const CAPTURE_FLAG: &str = "--stdout-capture-limit";
const JOBS_FLAG: &str = "--max-jobs";

/// `set --stdout-capture-limit <bytes>`: set the cap to the given decimal byte
/// count. A missing or non-numeric value is an error; `0` caps any non-empty
/// output. The word walk hands the value word over ([`super::set_scan`]).
pub(super) fn run_set_capture_limit(
    raw: &ShortCStr,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let limit = parse_decimal(raw, CAPTURE_FLAG, CmdError::CaptureLimitBad)?;
    let Ok(mut state) = cell.borrow_mut() else {
        bail!(CmdError::Never);
    };
    state.set_capture_limit(limit);
    state.set_last_exit(0);
    Ok(())
}

/// `set --max-jobs <n>`: set the live background-job cap to the given decimal
/// count. A bare word (empty `raw`) prints the current cap instead; `0`
/// forbids every background launch. A bad value leaves the cap unchanged.
pub(super) fn run_set_job_limit(
    raw: &ShortCStr,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    if raw.is_empty() {
        return print_max_jobs(cell);
    }
    let limit = parse_decimal(raw, JOBS_FLAG, CmdError::JobLimitBad)?;
    let Ok(mut state) = cell.borrow_mut() else {
        bail!(CmdError::Never);
    };
    state.set_max_jobs(limit);
    state.set_last_exit(0);
    Ok(())
}

/// The bare `set --max-jobs`: the current cap on its own line, rc 0.
fn print_max_jobs(cell: &ForkCell<ShellState>) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let line = sys::format!("{}\n", state.max_jobs).unwrap_or_default();
    sys::OUT
        .write_all(line.as_bytes().change_context(CmdError::Resolve)?)
        .change_context(CmdError::ListingWriteFailed("set"))?;
    state.set_last_exit(0);
    Ok(())
}

/// A decimal count for `flag`, or the `bad` error naming the word as typed:
/// empty, non-digit and overflowing words all take the same error.
fn parse_decimal(
    raw: &ShortCStr,
    flag: &'static str,
    bad: fn(&'static str, &'static str, ShortCStr) -> CmdError,
) -> Result<usize, Report<CmdError>> {
    let Ok(bytes) = raw.as_bytes() else {
        bail!(CmdError::Resolve);
    };
    if bytes.is_empty() {
        bail!(bad("set", flag, raw.clone()));
    }
    let mut limit = 0usize;
    for &b in bytes {
        if !b.is_ascii_digit() {
            bail!(bad("set", flag, raw.clone()));
        }
        limit = limit
            .checked_mul(10)
            .and_then(|v| v.checked_add((b - b'0') as usize))
            .ok_or(bad("set", flag, raw.clone()))?;
    }
    Ok(limit)
}

#[cfg(test)]
mod tests;
