// mutants: --include-test cmd_subst --include-test redirect --include-test pipeline --include-test command --include-test test --include-test printf

use crate::child::Command;
use crate::child::setup_shellfd::setup_shellfd;
use crate::error::child_process::ChildProcessError;
use crate::parse::CommandLine;
use crate::redirect::Redirect;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::ScriptText;
use sys::fork_cell::ForkCell;

mod arm;
mod empty;
mod resolve;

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
// gamma-equivalent: cond.always_true on `if cmd.name.is_empty() && args.is_empty() && omits_the_name(cmdline, cell)? {` -> `true`; invariant: arming a stage's recorder is invisible: the stage's flush is gated by plain_launch, and a flush on an unarmed recorder sends nothing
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
    if empty::is_empty_word_list(&cmd, args, cmdline, cell)? {
        return empty::recorded_status(cell);
    }
    // The plain launch is the one context whose `:=` writes the parent commits
    // (task #153): arm the recorder for this process, so every write the expansion
    // below makes is reported beside `$_`. A stage keeps its writes — a stage is a
    // subshell in bash too.
    let plain_launch = stage_text.is_none();
    if plain_launch {
        crate::state::report::arm(cell)?;
    }
    let resolved = resolve::resolve(cmdline, &cmd.name, report_sock.as_ref(), plain_launch, cell)?;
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
