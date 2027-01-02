// mutants: --test-lib

//! The field-by-field seed itself (task #439, split from [`super`] for the line
//! budget of task #732): what a fresh shell starts with, every field spelled out
//! once. The three computed seeds are [`super::seeds`]'s.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec::Vec;
use core::cell::RefCell;
use hashbrown::HashMap;

use sys::ImportedStr;
use sys::ShortCStr;
use sys::siginfo::WaitStatus;

use super::super::{ShellState, execution::Execution, jobs::Jobs, procsub::ProcSubst};
use super::seeds;
use crate::envfilter::EnvFilter;

/// The seed of a fresh shell: every field of [`ShellState`] spelled out once.
///
/// The four values that are not literals are read from the process, not from
/// this file: `shell_pid` (`getpid`), `environ` (the environment snapshot,
/// rewritten by [`seeds::seeded_environ`]), [`seeds::seeded_ignored_on_entry`] (a
/// `sigaction` query per signal) and `random_seed`
/// ([`crate::random::startup_seed`]'s entropy draw, pid as the documented
/// fallback — the seed of bash's startup registration, which starts **on**). The three `IFS` seeds — `ifs`,
/// [`seeds::seeded_strings`] and the rewrite — are all [`ShellState::default_ifs`], the
/// same value `unset IFS` restores. The two `OPTIND` seeds — the store row and the
/// field — are both [`crate::intercept::getopts::DEFAULT_OPTIND`], the value
/// `unset OPTIND` restores (task #589).
pub(crate) fn build() -> ShellState {
    ShellState {
        fds: HashMap::new(),
        arrays: HashMap::new(),
        str_arrays: HashMap::new(),
        readonly: HashMap::new(),
        jobs: Jobs::new(),
        strings: seeds::seeded_strings(),
        exports: HashMap::new(),
        positional: VecDeque::new(),
        program_name: ImportedStr::shell(ShortCStr::from(c"fdshell")),
        frames: Vec::new(),
        fd_scopes: Vec::new(),
        execution: Execution {
            last_status: WaitStatus::Exited(0),
            pipe_status_prefix: Vec::new(),
            pipe_status_last: None,
            word0_vanished: false,
            last_substitution: None,
            shell_pid: sys::env::getpid(),
            last_bg_pid: None,
            child_utime: 0,
            child_stime: 0,
            nesting: 0,
            loop_depth: 0,
            errexit_gated: false,
            status_negated: false,
            async_stdin_pending: None,
            eval_depth: 0,
            command_number: 0,
        },
        env_filter: EnvFilter::new(),
        shell_sock: None,
        strict_dirfd: None,
        environ: seeds::seeded_environ(sys::env::environ_snapshot()),
        ifs: ShellState::default_ifs(),
        optind: crate::intercept::getopts::DEFAULT_OPTIND,
        optchar: 0,
        history: VecDeque::new(),
        history_read: 0,
        history_at_startup: false,
        options: crate::options::DEFAULTS,
        interactive: false,
        tty: None,
        winsize: sys::Winsize::default(),
        random_seed: crate::random::startup_seed().into(),
        random_registered: true.into(),
        random_value: RefCell::new(ShortCStr::new()),
        capture_limit: crate::cmd_subst::MAX_CAPTURED,
        max_jobs: crate::state::jobs::MAX_JOBS,
        hash_table: HashMap::new(),
        aliases: HashMap::new(),
        functions: HashMap::new(),
        pending_arms: Vec::new(),
        traps: BTreeMap::new(),
        ignored_on_entry: seeds::seeded_ignored_on_entry(),
        read_pending: HashMap::new(),
        report: None,
        procsub: ProcSubst::default(),
        keymap: crate::repl::line::keymap::Keymap::default(),
    }
}
