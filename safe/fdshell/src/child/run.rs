// mutants: --include-test cmd_subst --include-test redirect --include-test pipeline --include-test command --include-test test --include-test printf

use crate::child::Command;
use crate::child::setup_shellfd::setup_shellfd;
use crate::error::child_process::ChildProcessError;
use crate::parse::CommandLine;
use crate::redirect::Redirect;
use crate::state::ShellState;
use crate::substitute::substitute_args;
use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::fork_cell::ForkCell;

mod arm;

/// Run the forked child: the child's own setup, then the dispatch.
///
/// `report_sock` is the dedicated `$_`/`:=` channel (task #842): never the
/// capture socket, never exported, so an exec'd program cannot reach the
/// parent through it. A pipeline stage passes `None` — it arms nothing.
/// `stage_text` is the gate of the two arms a stage gains over the plain launch
/// (tasks #481 and #381): it is the stage's own text slice, which only the
/// *pipeline* caller has, and only that caller may run a function or an
/// intercepted builtin — a stage is a full command, so its name resolves the way
/// a plain command's does. The plain launch passes `None`: its functions and
/// intercepts belong to `run/parent.rs`, and fdshell's own forked keywords
/// (`timeout 1 f`) must keep resolving as external commands. The `None` also marks
/// the one launch whose `:=` writes the parent commits (task #153), because a
/// stage's writes belong to the stage's own copy of the state.
// gamma-equivalent: cond.always_true on `if cmd.name.is_empty() && args.is_empty() && omits_the_name(cmdline, cell)? {` -> `true`; invariant: arming a stage's recorder is invisible: the stage's flush is gated by plain_launch, and a flush on an unarmed recorder sends nothing; re-derive when: the reason's invariant stops holding
// #[gamma::skip(cond.always_true, reason = "arming a stage's recorder is invisible: the stage's flush is gated by plain_launch, and a flush on an unarmed recorder sends nothing", tag = "equivalent")]
pub fn child_main(
    child_sock: Option<sys::LocalFd>,
    report_sock: Option<sys::LocalFd>,
    cell: &ForkCell<ShellState>,
    cmdline: &CommandLine,
    redirects: &[Redirect],
    env: crate::run_env::EnvAssigns,
    stage_text: Option<&ScriptText>,
) -> Result<i32, Report<ChildProcessError>> {
    let cmd = Command::from(cmdline);
    let args = &cmdline.args;
    setup_shellfd(child_sock.as_ref(), cell)?;
    apply_redirects(redirects)?;

    // A stage whose word list is empty — the parse-built `>f` word 0 of task
    // #303, or a word that **expanded** to no field (task #426): the
    // redirections just applied **are** the command. `cat | $(false) >f` creates
    // `f` and the stage reports the last command substitution's status (bash
    // rc 1), 0 when none ran. The stage keeps its fork — a stage is a subshell —
    // and its position **before** the `$_` send, since the child's `$_` dies with
    // the fork. The state copy is the parent's, taken after every stage's word 0
    // was expanded, so the value is the **last** stage's — the only stage whose
    // status the pipeline reports (LESSONS, task #381). A **quoted** empty word 0
    // (`"" | cat`, bash 127) stays on the normal path.
    // gamma-equivalent: logical.and_remove_right on `cmd.name.is_empty() && args.is_empty()` -> `(cmd.name.is_empty())`; invariant: pipeline expansion promotes the first field to the name, so an empty name never coexists with operand words; the args check is defensive; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(logical.and_remove_right, reason = "pipeline expansion promotes the first field to the name, so an empty name never coexists with operand words; the args check is defensive", tag = "equivalent")]
    if cmd.name.is_empty() && args.is_empty() && omits_the_name(cmdline, cell)? {
        return recorded_status(cell);
    }
    // The plain launch is the one context whose `:=` writes the parent commits
    // (task #153): arm the recorder for this process, so every write the expansion
    // below makes is reported beside `$_`. A stage keeps its writes — a stage is a
    // subshell in bash too.
    let plain_launch = stage_text.is_none();
    if plain_launch {
        crate::state::report::arm(cell)?;
    }
    let resolved = match substitute_args(
        args,
        &cmdline.args_mask,
        &cmdline.args_span,
        &cmdline.args_quoted,
        cell,
    ) {
        Ok(resolved) => resolved,
        Err(report) => {
            // A nounset / `:?` leaf is fatal to the run (task #798): tag the
            // report socket so the parent aborts instead of continuing on
            // the bare exit code. The report still returns as today, so the
            // launch prints it exactly once.
            if crate::run::failing::is_fatal_resolve(&report)
                && let Some(sock) = &report_sock
            {
                let _ = crate::fatal::send(sock);
            }
            return Err(report.change_context(ChildProcessError::SubstituteFailed));
        }
    };
    if let Some(sock) = &report_sock {
        let last = crate::last_arg::last_word(&resolved, &cmd.name);
        crate::last_arg::send(sock, &last).change_context(ChildProcessError::LastArgSend)?;
        if plain_launch {
            crate::state::report::flush(cell, sock)?;
        }
    }
    // The scoped prefix applies after substitution: the command's own words
    // were split with the parent's IFS; only its execution environment sees
    // a scoped `IFS` (`IFS=: echo a:b` → `a:b`).
    crate::run_env::apply_child(&env, cell).change_context(ChildProcessError::BorrowFailed)?;
    // The command's own state write — a `printf -v` assignment (task #721) —
    // rides the same channel: re-arm for the command itself, run it, and report
    // what it recorded. A stage keeps its writes — a subshell in bash too.
    if plain_launch {
        crate::state::report::arm(cell)?;
    }
    let code = arm::run(&cmd, &resolved, cmdline, cell, stage_text)?;
    if plain_launch && let Some(sock) = &report_sock {
        crate::state::report::flush(cell, sock)?;
    }
    Ok(code)
}

/// Apply the child's opened redirects: the fd 0/1 pipe ends of a pipeline
/// stage and every file redirect. The pipeline's block-stage child re-enters
/// the interpreter with them (`pipeline/child/block.rs`), so the rule is shared
/// with the command child.
pub(crate) fn apply_redirects(redirects: &[Redirect]) -> Result<(), Report<ChildProcessError>> {
    for r in redirects {
        r.export()
            .change_context(ChildProcessError::RedirectFailed)?;
    }
    Ok(())
}

/// The gate of the empty-word-list arm, the same union as `run/cmd.rs`'s: the
/// parse-built operator word 0 (`command_quoted == false`, task #303) or a word
/// whose expansion produced **no field** ([`ShellState::word0_vanished`],
/// task #426). A quoted empty word is a word — a lookup (bash 127).
fn omits_the_name(
    cmdline: &CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<ChildProcessError>> {
    let state = cell
        .borrow()
        .change_context(ChildProcessError::BorrowFailed)?;
    Ok(state.word0_vanished || !cmdline.command_quoted)
}

/// The arm's status: the last command substitution performed for this command,
/// or 0 when none ran (POSIX #2.9.1).
fn recorded_status(cell: &ForkCell<ShellState>) -> Result<i32, Report<ChildProcessError>> {
    let state = cell
        .borrow()
        .change_context(ChildProcessError::BorrowFailed)?;
    Ok(state
        .last_substitution
        .as_ref()
        .map_or(0, |s| s.exit_code()))
}
