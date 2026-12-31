// mutants: --include-test test
mod external;
pub(crate) mod help;

use crate::bytes::fold::fold_word;
use crate::child;
use crate::error::child_process::ChildProcessError;
use crate::mask::MaskBit;
use crate::state::ShellState;
use crate::substitute::substitute_args;
use alloc::vec::Vec;
use core::ffi::CStr;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

pub fn execute(
    args: &[ShortCStr],
    args_mask: &[Vec<MaskBit>],
    args_span: &[Vec<usize>],
    args_quoted: &[bool],
    redirects: &[crate::redirect::RedirectDef],
    cell: &ForkCell<ShellState>,
) -> Result<i32, Report<ChildProcessError>> {
    let opened = crate::redirect::open_redirect_files(redirects, cell)
        .change_context(ChildProcessError::ExportFailed)?;
    let resolved = crate::redirect::resolve_redirects(redirects, &opened, &[], cell)
        .change_context(ChildProcessError::ExportFailed)?;

    for r in &resolved {
        r.export().change_context(ChildProcessError::ExportFailed)?;
    }

    sys::shellfd::set_capture_active(false);

    if args.first().is_some_and(|a| a.eq_bytes(b"builtin")) {
        if args.get(1).is_some_and(|name| name.eq_bytes(b"--help")) {
            // bash's `builtin --help` answers the long documentation at
            // rc 2 before any builtin name is read.
            crate::help_scan::print(help::HELP);
            cell.borrow_mut()
                .change_context(ChildProcessError::ExecFailed)?
                .set_last_exit(2);
            return Ok(2);
        }
        let raw_name = args.get(1).ok_or(ChildProcessError::MissingArg)?;
        // The builtin name is raw word text, never substituted: fold its
        // unquoted escape pairs (POSIX #4.1) before the dispatch-table match.
        // The word text is NUL-free by construction, so the fold's error is the
        // internal-invariant variant, not a syscall failure.
        let (builtin_name, _) =
            fold_word(raw_name, args_mask.get(1).map(Vec::as_slice).unwrap_or(&[]))
                .change_context(ChildProcessError::Never)?;
        let builtin_args = args.get(2..).unwrap_or(&[]);
        let substituted = substitute_args(
            builtin_args,
            args_mask.get(2..).unwrap_or(&[]),
            args_span.get(2..).unwrap_or(&[]),
            args_quoted.get(2..).unwrap_or(&[]),
            cell,
        )
        .change_context(ChildProcessError::ExecFailed)?;
        let sealed: Vec<sys::ExportedCStr> = substituted.iter().map(|cs| cs.export()).collect();
        let refs: Vec<&CStr> = sealed.iter().map(|rc| rc.as_ref()).collect();
        // The trace takes the cell: the `PS4` prefix re-borrows it and can fork,
        // so no borrow may be held across it (LESSONS), and the line still comes
        // before the run it announces.
        crate::xtrace::trace(builtin_name.as_bytes().unwrap_or(&[]), &substituted, cell);
        let mut state = cell
            .borrow_mut()
            .change_context(ChildProcessError::ExecFailed)?;
        child::dispatch::run_builtin(builtin_name.clone(), &refs, builtin_args, &mut state)
    } else {
        external::run(args, args_mask, args_span, args_quoted, cell)
    }
}
