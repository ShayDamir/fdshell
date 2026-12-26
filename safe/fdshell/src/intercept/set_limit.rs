//! `set --stdout-capture-limit <bytes>`: configure the `$(…)` stdout capture
//! cap (default [`crate::cmd_subst::MAX_CAPTURED`], 64 MiB).

// mutants: --include-test cmd_subst

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use error_stack::{Report, bail};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

const FLAG: &str = "--stdout-capture-limit";

/// `set --stdout-capture-limit <bytes>`: set the cap to the given decimal byte
/// count. A missing or non-numeric value is an error; `0` caps any non-empty
/// output. The word walk hands the value word over ([`super::set_scan`]).
pub(super) fn run_set_capture_limit(
    raw: &ShortCStr,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let limit = parse_limit(raw)?;
    let Ok(mut state) = cell.borrow_mut() else {
        bail!(CmdError::Never);
    };
    state.set_capture_limit(limit);
    state.set_last_exit(0);
    Ok(())
}

fn parse_limit(raw: &ShortCStr) -> Result<usize, Report<CmdError>> {
    let Ok(bytes) = raw.as_bytes() else {
        bail!(CmdError::Resolve);
    };
    if bytes.is_empty() {
        bail!(CmdError::CaptureLimitBad("set", FLAG, raw.clone()));
    }
    let mut limit = 0usize;
    for &b in bytes {
        if !b.is_ascii_digit() {
            bail!(CmdError::CaptureLimitBad("set", FLAG, raw.clone()));
        }
        limit = limit
            .checked_mul(10)
            .and_then(|v| v.checked_add((b - b'0') as usize))
            .ok_or(CmdError::CaptureLimitBad("set", FLAG, raw.clone()))?;
    }
    Ok(limit)
}

#[cfg(test)]
mod tests;
