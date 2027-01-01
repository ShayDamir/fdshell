use alloc::vec::Vec;
use core::ops::{Deref, DerefMut};
use sys::siginfo::WaitStatus;

use super::ShellState;

/// The execution/status counters of [`ShellState`]: the last status and its
/// pipeline prefix, the word-0 / substitution markers, the process and job
/// identities, the reaped CPU times and the execution depths and gates.
/// [`ShellState`] reaches them through `Deref`/`DerefMut`, so existing
/// `state.<field>` access is unchanged.
pub struct Execution {
    pub(crate) last_status: WaitStatus,
    /// The statuses of every stage of the last pipeline **except the last one**,
    /// which is [`ShellState::last_status`] — bash's `PIPESTATUS` without its last
    /// element, so no status is stored twice (task #652).
    /// [`shell_arrays::pipestatus`] owns the array's rules and renders it; every
    /// status write goes through [`ShellState::record_status`] or
    /// [`ShellState::record_pipeline_statuses`], because bash regenerates the whole
    /// array after every command — a single command is a one-element pipeline.
    pub(crate) pipe_status_prefix: Vec<WaitStatus>,
    /// The raw last-stage status of the pipeline [`ShellState::last_status`]
    /// was negated from by a `!` prefix (task #96), so `PIPESTATUS` — which
    /// renders `pipe_status_prefix` plus this, not the inverted
    /// `last_status` — keeps bash's raw array. `None` when the last status
    /// write was not a negation; both status doors clear it.
    pub(crate) pipe_status_last: Option<WaitStatus>,
    /// True when word 0's expansion produced **no field**, so the command name is
    /// omitted (POSIX #2.9.1) and the run side must not look anything up. Set by
    /// `command_word::with_fields`' zero-field arm — a *quoted* word that expands
    /// to nothing yields one empty field and stays a lookup (bash 127) — and reset
    /// at the top of `command_word::expand`, i.e. per command, per pipeline stage.
    pub(crate) word0_vanished: bool,
    /// The status of the last command substitution performed **for the command
    /// being built** (`None` = none ran): the omitted-name command's status is
    /// this, or 0 (POSIX #2.9.1). Recorded at the `cmd_subst` reap site — the one
    /// path both `$( … )` and `` ` … ` `` go through — which from task #533 also
    /// records the same status as [`ShellState::last_status`] the moment the
    /// substitution completes (bash's rule, and what `$?` renders). Reset with
    /// [`ShellState::word0_vanished`] at the top of `command_word::expand` per
    /// command word, and at the top of `run_dispatch::run_simple` per assignment
    /// statement — the two dispatcher entries that own a statement's expansion.
    pub(crate) last_substitution: Option<WaitStatus>,
    pub(crate) shell_pid: sys::Pid,
    pub(crate) last_bg_pid: Option<sys::Pid>,
    /// Reaped-children CPU times (microseconds), accumulated at each reap for
    /// `times` (Linux's `getrusage` carries no children fields).
    pub(crate) child_utime: u64,
    pub(crate) child_stime: u64,
    pub(crate) nesting: u32,
    /// Number of `for`/`while`/`until` loops enclosing the command being executed
    /// (`break n` / `continue n` counts against it; `if`, `case` and groups are transparent).
    pub(crate) loop_depth: u32,
    /// True while the command being executed runs inside a part of a `&&`/`||`
    /// list that bash exempts from errexit (every part except the command
    /// following the final operator), or inside an `if`/`elif`/`while`/`until`
    /// condition (task #491) — the execution context set by
    /// [`crate::cond::errexit::gated`]; `should_exit` consults it.
    pub(crate) errexit_gated: bool,
    /// True when `last_status` was just inverted by a `!` prefix (task #96)
    /// and no new status has been recorded since: bash does not exit under
    /// `set -e` for a command whose status `!` inverts, and the check that
    /// decides runs *after* the negated statement returns, so the marker
    /// must outlive it. Both status doors clear it.
    pub(crate) status_negated: bool,
    /// Some(single_part) in a forked async child whose `/dev/null` stdin
    /// (task #919) has not been applied yet: the child marks it, and the
    /// first `run_parsed` takes it and applies the rule on the statement it
    /// actually parsed. `None` once applied (or never marked).
    pub(crate) async_stdin_pending: Option<bool>,
    pub(crate) eval_depth: u32,
    /// The REPL's command counter: the number the command **about to be typed**
    /// gets, which is what `\!` and `\#` draw (task #617; bash 5.3.9 measured:
    /// an empty history gives `1` at the first prompt). bash counts the same
    /// thing twice — `\!` through the history list, `\#` through the session's
    /// command number — and fdshell has no history list yet (story #21), so both
    /// escapes are this one counter. Blank lines are counted by neither, so it
    /// moves once per non-blank input the REPL executes. The name stays neutral
    /// for the half the history list will own.
    pub(crate) command_number: u64,
}

impl Deref for ShellState {
    type Target = Execution;

    fn deref(&self) -> &Execution {
        &self.execution
    }
}

impl DerefMut for ShellState {
    fn deref_mut(&mut self) -> &mut Execution {
        &mut self.execution
    }
}
