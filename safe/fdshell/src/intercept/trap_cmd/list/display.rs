// mutants: --include-test fdshell --include-test trap

//! `trap -p` / `trap -P` for the named specs, in the order given: a spec
//! with no entry prints nothing, a bad spec is reported and the display
//! continues (bash 5.3.20 measured). `-p` re-uses the list form's line;
//! `-P` prints the bare action. The status is 1 if any spec was bad.

use alloc::vec::Vec;
use core::fmt::Write as _;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use crate::error::cmd::CmdError;
use crate::state::{ShellState, TrapDisposition};

pub(super) fn print_for(
    state: &ShellState,
    specs: &[ShortCStr],
    plain: bool,
) -> Result<i32, Report<CmdError>> {
    let mut out = Vec::new();
    let mut bad = false;
    for spec in specs {
        match super::super::cond::display_spec(spec) {
            Ok(cond) => push_spec(state, cond, plain, &mut out)?,
            Err(report) => {
                let _ = writeln!(crate::io::Stderr, "{report:?}");
                bad = true;
            }
        }
    }
    super::write_out(&out)?;
    Ok(i32::from(bad))
}

fn push_spec(
    state: &ShellState,
    cond: i32,
    plain: bool,
    out: &mut Vec<u8>,
) -> Result<(), Report<CmdError>> {
    let disposition = state.trap_at(cond);
    match &disposition {
        TrapDisposition::Default => Ok(()),
        TrapDisposition::Action(body) if plain => {
            out.extend_from_slice(body.as_bytes().change_context(CmdError::Never)?);
            out.push(b'\n');
            Ok(())
        }
        TrapDisposition::Ignore if plain => {
            out.push(b'\n');
            Ok(())
        }
        _ => super::push_line(cond, &disposition, out),
    }
}
