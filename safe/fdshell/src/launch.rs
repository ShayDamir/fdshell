// mutants: --include-test fdshell --include-test pipeline --include-test sockets --include-test hash

use core::fmt::Write;
use error_stack::{Report, ResultExt};

use crate::child::{self, Command};
use crate::parse::CommandLine;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

pub struct LaunchOutcome {
    pub pidfd: sys::LocalFd,
    pub capture_fd: Option<sys::LocalFd>,
    pub report_fd: Option<sys::LocalFd>,
    pub child_pid: sys::Pid,
}

pub fn launch(
    cell: &ForkCell<ShellState>,
    cmdline: &CommandLine,
    env: &crate::run_env::EnvAssigns,
) -> Result<LaunchOutcome, Report<crate::error::launch::LaunchError>> {
    let cmd = Command::from(cmdline);

    let opened = crate::redirect::open_redirect_files(&cmdline.redirects, cell)
        .change_context(crate::error::launch::LaunchError::Redirect)?;
    let resolved = crate::redirect::resolve_redirects(&cmdline.redirects, &opened, &[], cell)
        .change_context(crate::error::launch::LaunchError::Redirect)?;

    prehash::prehash(&cmd, cell);

    // Every launch gets a dedicated report socket for `$_` and the `:=`
    // reports (task #842) and a capture socket, for the fd hand-off. The
    // fatal-expansion tag (task #798) travels on the report socket. The
    // report socket is created first
    // and never exported, so its child end is fd 5 — the last-argument
    // report channel `cat <(echo hi) 5>z` has always clobbered (README,
    // "Process substitution") — and no exec'd program can reach the
    // parent's report channel.
    let (rep, rep_child) = sys::net::socketpair_with_passcred()
        .change_context(crate::error::launch::LaunchError::CaptureSocket)?;
    let (cap, ch) = sys::net::socketpair_with_passcred()
        .change_context(crate::error::launch::LaunchError::CaptureSocket)?;
    let (report_fd, report_child) = (Some(rep), Some(rep_child));
    let (capture_fd, child_fd) = (Some(cap), Some(ch));
    // The group decision crosses the fork as a value: the child takes the group for
    // itself before it execs, the parent's call below is the backstop (task #781).
    let controlled = crate::job_control::job_controlled(cell);
    let (child_pid, pidfd_opt) = cell
        .fork_pidfd()
        .change_context(crate::error::launch::LaunchError::Fork)?;

    match pidfd_opt {
        None => {
            // gamma-equivalent: stmt.delete_call on `crate::job_control::take_the_job_group(controlled, None);` -> ``; invariant: the child half of task #781; the parent half below still sets the group, so the observable outcome is unchanged; re-derive when: the reason's invariant stops holding
            // #[gamma::skip(stmt.delete_call, reason = "the child half of task #781; the parent half below still sets the group, so the observable outcome is unchanged", tag = "equivalent")]
            crate::job_control::take_the_job_group(controlled, None);
            match child::child_main(
                child_fd,
                report_child,
                cell,
                cmdline,
                &resolved,
                env.clone(),
                None,
            ) {
                Ok(code) => sys::exit(code),
                Err(report) => {
                    let _ = writeln!(crate::io::Stderr, "{report:?}");
                    sys::exit(report.current_context().exit_code());
                }
            }
        }
        Some(pidfd) => {
            // gamma-equivalent: stmt.delete_call on `crate::job_control::give_the_group(cell, &child_pid, &child_pid);` -> ``; invariant: the parent half of task #781; the child half above still sets the group, so the observable outcome is unchanged; re-derive when: the reason's invariant stops holding
            // #[gamma::skip(stmt.delete_call, reason = "the parent half of task #781; the child half above still sets the group, so the observable outcome is unchanged", tag = "equivalent")]
            crate::job_control::give_the_group(cell, &child_pid, &child_pid);
            Ok(LaunchOutcome {
                pidfd,
                capture_fd,
                report_fd,
                child_pid,
            })
        }
    }
}

mod prehash;

#[cfg(test)]
mod tests;
