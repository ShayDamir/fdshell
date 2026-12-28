// mutants: --include-test fdshell --include-test pipeline --include-test sockets --include-test hash

use core::fmt::Write;
use error_stack::{Report, ResultExt};

use crate::child::{self, Command};
use crate::parse::{BuiltinPrefix, CommandLine};
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

pub struct LaunchOutcome {
    pub pidfd: sys::LocalFd,
    pub capture_fd: Option<sys::LocalFd>,
    pub report_fd: Option<sys::LocalFd>,
    pub child_pid: sys::Pid,
}

// #[gamma::skip(try.propagate_to_unwrap, reason = "redirect opening, socketpair creation and fork cannot fail in a test; no failure is injectable", tag = "unreachable")]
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

    prehash(&cmd, cell);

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

/// Best-effort: resolve an external command name (hash table, then PATH) and
/// store the result, so real runs populate the table like bash. A failure
/// here is not an error — the child re-resolves and reports it.
fn prehash(cmd: &Command, cell: &ForkCell<ShellState>) {
    if cmd.prefix == BuiltinPrefix::Builtin || cmd.name.contains(b'/') {
        return;
    }
    let path = {
        let Ok(state) = cell.borrow() else {
            return;
        };
        if child::dispatch::builtin_first(&cmd.name, &state) {
            return;
        }
        crate::exec::resolve_path_str(&cmd.name, &state).ok()
    };
    let Some(path) = path else {
        return;
    };
    let Ok(mut state) = cell.borrow_mut() else {
        return;
    };
    // #[gamma::skip(cond.always_true, reason = "re-inserting the same path the guard already matched is observably identical", tag = "equivalent")]
    if state.hash_table.get(&cmd.name) != Some(&path) {
        state.hash_table.insert(cmd.name.clone(), path);
    }
}

#[cfg(test)]
mod tests;
