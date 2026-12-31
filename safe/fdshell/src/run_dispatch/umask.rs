// mutants: --include-test fdshell --include-test umask

//! `umask`'s run arm (task #554): the operand is applied here, where the statement
//! actually runs, and the report is what the flags ask for.
//!
//! The octal operand is the only one that reaches the syscall unchanged; a symbolic
//! operand was parsed into a plan and is evaluated against the mask this process
//! already has (POSIX: the operand is a chmod-style mode, and chmod writes the bits
//! it names onto the complement). Without an operand the current mask is printed.
//! With one, POSIX XCU 2.95 wants no output — bash prints whenever `-S` asked for
//! the symbolic form, and fdshell follows bash (the divergence is recorded in
//! `POSIX_COMPATIBILITY.md`). A report that reaches a full or closed destination
//! fails the run at rc 1 (§4.7, the `hash` precedent); an operand-only run still
//! leaves `$?` = 0.

use crate::error::cmd::CmdError;
use crate::parse::umask_mode::UmaskMode;
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::fork_cell::ForkCell;

use crate::parse::umask_mode::symbolic::symbolic_text;

mod help;

/// bash's long documentation for `umask --help`, written best-effort to
/// stdout at rc 2 (task #875).
pub(super) fn help(cell: &ForkCell<ShellState>) -> Result<(), Report<CmdError>> {
    crate::help_scan::print(help::HELP);
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.set_last_exit(2);
    Ok(())
}

/// Apply the operand (if any) and report what the flags ask for; a failing report
/// write aborts the run (§4.7), an operand-only run leaves `$?` = 0.
pub(super) fn run(
    mode: Option<&UmaskMode>,
    dash_p: bool,
    dash_s: bool,
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    if let Some(mode) = mode {
        apply(mode);
    }
    if let Some(text) = report(mode.is_some(), dash_p, dash_s, sys::umask::get()) {
        sys::OUT
            .write_all(&text)
            .change_context(CmdError::ListingWriteFailed("umask"))?;
    }
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.set_last_exit(0);
    Ok(())
}

/// The operand write: octal as given (bash's octal-range check is not fdshell's,
/// task #472), symbolic evaluated on the complement of the mask it reads.
fn apply(mode: &UmaskMode) {
    match mode {
        UmaskMode::Octal(value) => {
            sys::umask::set(*value);
        }
        UmaskMode::Symbolic(symbolic) => {
            let next = symbolic.apply(sys::umask::get());
            sys::umask::set(next);
        }
    }
}

/// The line to print, newline included, or `None` when nothing is printed.
/// Without an operand the mask is reported in octal, or symbolically under `-S`,
/// and `-p` puts the reusable `umask …` prefix in front of either (bash 5.3.9,
/// measured: `-p -S` prints `umask -S u=rwx,g=rx,o=rx`).
fn report(applied: bool, dash_p: bool, dash_s: bool, mask: u32) -> Option<Vec<u8>> {
    if applied && !dash_s {
        return None;
    }
    let mut out = Vec::new();
    if dash_p && !applied {
        out.extend_from_slice(if dash_s { b"umask -S " } else { b"umask " });
    }
    if dash_s {
        out.extend_from_slice(&symbolic_text(mask));
    } else {
        push_octal04(&mut out, mask);
    }
    out.push(b'\n');
    Some(out)
}

/// Octal digits, zero-padded to at least four (`{mask:04o}`), most
/// significant first.
fn push_octal04(out: &mut Vec<u8>, mut mask: u32) {
    let mut buf = [0u8; 11];
    let mut i = buf.len();
    loop {
        i -= 1;
        if let Some(slot) = buf.get_mut(i) {
            *slot = b'0' + (mask % 8) as u8;
        }
        mask /= 8;
        if mask == 0 && buf.len() - i >= 4 {
            break;
        }
    }
    out.extend_from_slice(buf.get(i..).unwrap_or(&[]));
}

#[cfg(test)]
mod tests;
