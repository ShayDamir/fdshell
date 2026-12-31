// mutants: --include-test fdshell --include-test trap --include-test pipeline --include-test loops --include-test time --include-test group --include-test procsub

//! The dispatch half of [`super::run_one`]: which arm of an already-parsed
//! statement runs it, and how its result becomes the caller's control flow.

use error_stack::Report;
use sys::ScriptText;
use sys::fork_cell::ForkCell;

use crate::error::cmd::CmdError;
use crate::loop_control::LoopControl;
use crate::parse::ParsedLine;
use crate::state::ShellState;

use super::{
    async_job, boundary, case_exec, cmd, for_run, group_exec, if_exec, negated, pipeline,
    select_run, subshell,
};

/// Dispatch an already-parsed statement. Split out of [`run_one`] so the
/// `time` hook can run its inner statement through the identical path.
/// `background` is the plain-`&` flag: the statement becomes an async job (see
/// [`async_job`], whose child runs the statement and lets its signal die with
/// the child — task #362). The wrap sits **above** the match — one owner of the
/// rule — so **every** form, present and future, inherits the flag and no arm
/// can forget it (task #705). The `Group`'s closer flag (task #188) joins it in
/// [`super::run_one`], and the child re-enters here with `background = false`,
/// so the group's redirect scope opens **in the child** (LESSONS: "A field-based
/// background guard recurses in the fork child").
pub(crate) fn run_parsed(
    parsed: &ParsedLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
    background: bool,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    // The async child's `/dev/null` stdin (task #919), decided on this parse;
    // a no-op unless an async child marked it pending.
    crate::job_control::async_stdin::apply_pending_async_stdin(cell, parsed);
    let result = run_parsed_inner(parsed, text, cell, background);
    // The command boundary: reap, non-blockingly, any process-substitution
    // body forked in the shell itself that has already exited. This runs
    // for every arm — parent-side handlers already reap through
    // `Scope::restore`, but assignments, prefix expansions and launches
    // have no scope, and a forked child's copy of the pidfd list is gated
    // out by `reap_procsub_bodies`. Reaping a body whose pipe an outer
    // command still reads is harmless: an exited body has already closed
    // its end. The result (including traps, which run inside the inner
    // call) propagates untouched.
    if let Ok(mut state) = cell.borrow_mut() {
        state.reap_procsub_bodies();
    }
    result
}

fn run_parsed_inner(
    parsed: &ParsedLine,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
    background: bool,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    if background {
        return async_job::spawn(parsed, text, cell);
    }
    match parsed {
        ParsedLine::Cmd(cmdline) => {
            boundary::run_at_boundary(cmd::run_cmd(cmdline, text, cell), cell)
        }
        ParsedLine::Pipeline(pipeline) => {
            boundary::run_at_boundary(pipeline::run_pipeline(pipeline, text, cell), cell)
        }
        ParsedLine::For(forblock) => {
            if let Some(control) = for_run::run_for(forblock, text, cell)? {
                return Ok(Some(control));
            }
            Ok(None)
        }
        // The arithmetic `for`'s control flows out exactly as the word form's.
        ParsedLine::ArithFor(block) => for_run::arith::run(block, cell),
        ParsedLine::Select(block) => {
            if let Some(control) = select_run::run_select(block, text, cell)? {
                return Ok(Some(control));
            }
            Ok(None)
        }
        ParsedLine::While(whileblock) => {
            if let Some(control) = crate::loop_::run_loop(whileblock, true, cell)? {
                return Ok(Some(control));
            }
            Ok(None)
        }
        ParsedLine::Until(untilblock) => {
            if let Some(control) = crate::loop_::run_loop(untilblock, false, cell)? {
                return Ok(Some(control));
            }
            Ok(None)
        }
        ParsedLine::Case(caseblock) => case_exec::run_case(caseblock, cell),
        ParsedLine::If(ifblock) => if_exec::run_if(ifblock, cell),
        ParsedLine::Group(group) => group_exec::run_group(group, cell),
        ParsedLine::Subshell(sub) => subshell::run_subshell(sub, cell),
        ParsedLine::Wait(waitblock) => crate::wait::run_wait(waitblock, cell),
        ParsedLine::Time(block) => crate::time_exec::run_time(block, cell),
        ParsedLine::Negated {
            inner,
            inner_text,
            negated,
        } => negated::run_negated(*negated, inner, inner_text, cell),
        _ => crate::run_dispatch::run_simple(parsed, text, cell),
    }
}
