// mutants: --include-test fdshell --include-test redirect --include-test heredoc --include-test env_assign --include-test set_opts --include-test repl
//! The simple-command path: expand word 0, run the parent-side handlers, then
//! launch the forked child — all of it inside the scoped `NAME=value` prefix.
//! The omitted-name arm lives in [`gate`].

mod gate;

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::run::failing;
use crate::run_env::EnvSave;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::fork_cell::ForkCell;

/// Run one simple command. `Ok(None)`: the command ran in the forked child;
/// `Ok(Some(control))`: a parent-side handler (a function call, an in-process
/// builtin) produced loop control.
pub(crate) fn run_cmd(
    cmdline: &crate::parse::CommandLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    // A scoped `NAME=value` prefix: expanded once, applied around the
    // parent-side handlers, and handed to the forked child (which applies it
    // itself after arg substitution).
    let env = match crate::run_env::expand(cmdline, text, cell) {
        Ok(env) => env,
        Err(report) if failing::is_fatal(&report) => {
            return Err(failing::land_fatal(&report, cell));
        }
        Err(report) => return Err(report),
    };
    let save = crate::run_env::apply(&env, cell)?;
    // Word 0 is expanded with the prefix applied, so the command name sees the
    // scoped values (`E=echo; $(echo $E) hi` runs `echo`), as bash expands it.
    // The prefix is restored before the launch: the child applies it itself,
    // after substituting its args (`IFS=: echo a:b` splits in the parent).
    let cmdline = match crate::command_word::expand(cmdline, cell) {
        Ok(cmdline) => cmdline,
        Err(report) if failing::is_fatal(&report) => {
            return Err(failing::land_fatal(&report, cell));
        }
        Err(report) => return Err(report),
    };
    // POSIX #2.9 and #2.9.1: an empty command word is [`gate`]'s concern.
    if gate::omits_the_name(&cmdline, cell)? {
        gate::run_name_omitted(&cmdline, save, cell)?;
        return Ok(None);
    }
    let control = with_env(save, cell, || {
        super::parent::run_parent(text, &cmdline, cell)
    })?;
    if let Some(control) = control {
        return Ok(control);
    }
    // A pidvar launch joins the named job table, so the `set --max-jobs` cap
    // gates it here, pre-fork — `pidvar::run` records only after the launch.
    // Replacing the job already under the same name evicts it, so it is not
    // table growth and stays exempt.
    if let Some(name) = &cmdline.pidvar {
        let state = cell.borrow().change_context(CmdError::Never)?;
        if state.jobs.total() >= state.max_jobs && !state.jobs.contains_named(name) {
            let limit = state.max_jobs;
            drop(state);
            // Over-cap converts like a redirect failure: report, status 1,
            // and the script carries on.
            failing::fail(&Report::new(CmdError::TooManyJobs { limit }), cell)?;
            return Ok(None);
        }
    }
    // Forked commands must expand their args against the previous `$_`,
    // so the child (not the parent) reports the new value via the capture
    // socket, consumed by `finish_cmd`.
    let outcome = match crate::launch::launch(cell, &cmdline, &env) {
        // The launch classifier decides inside the error arm (no match guard: a
        // guard the tests can only ever answer one way is a mutant site whose
        // family no pin can kill — CATCHING_MUTANTS rule 30). The classification
        // and both answers stay, pinned by `run/failing/tests.rs` and
        // `tests/redirect.rs`.
        Err(report) => {
            // A nounset / `:?` failure while expanding a redirect target is
            // fatal for a forked builtin (bash expands it in-process); an
            // external command's expansion dies with its child instead, so
            // the launch converts as before (task #798).
            if failing::is_fatal(&report) && is_forked_builtin(&cmdline) {
                return Err(failing::land_fatal(
                    &report.change_context(CmdError::Launch),
                    cell,
                ));
            }
            if failing::classifies_launch(&report) {
                failing::fail(&report, cell)?;
                return Ok(None);
            }
            Err(report.change_context(CmdError::Launch))?
        }
        Ok(outcome) => outcome,
    };
    {
        let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
        // `finish_cmd` owns the launch frame, so a failed capture reports the
        // `CaptureError` itself and not a middle frame naming the socketpair
        // (STYLE §4.7, §4.16; task #528).
        let status =
            crate::postlaunch::finish_cmd(cmdline.into_owned(), outcome, text, &mut state)?;
        state.record_status(status);
    }
    Ok(None)
}

/// Run `f` with the scoped prefix applied, restoring it on both paths (the
/// restore is best-effort on the error path, as in `run_parent`).
fn with_env<T>(
    save: Option<EnvSave>,
    cell: &ForkCell<ShellState>,
    f: impl FnOnce() -> Result<T, Report<CmdError>>,
) -> Result<T, Report<CmdError>> {
    let result = f();
    if result.is_err() {
        let _ = crate::run_env::restore(save, cell);
        return result;
    }
    crate::run_env::restore(save, cell)?;
    result
}

/// Whether this launch answers as a forked builtin (in the child's dispatch
/// table), as opposed to an external program bash expands in the child.
fn is_forked_builtin(cmdline: &crate::parse::CommandLine) -> bool {
    crate::child::dispatch::is_dispatched(&crate::child::Command::from(cmdline).name)
}
