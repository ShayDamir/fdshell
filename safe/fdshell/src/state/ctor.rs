//! The shell state's **construction**: the field-by-field seed of
//! [`ShellState::new`] (task #439). The struct and its default `IFS` stay with
//! [`super`]; this file is the single place that spells out what a fresh shell
//! starts with — the `IFS` entry of the string store, the `environ` snapshot
//! with its `IFS` value rewritten, a `HashMap` of nothing, the program name
//! `fdshell`, the default option words, the command-substitution capture limit.
//! `ShellState::new` and `Default` both land here, so the seed is one list and
//! has one owner; its three computed seeds are [`seeds`]'s.

// mutants: -C --lib -- -E 'test(/^state::/)'

pub(in crate::state) mod seeds;

use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec::Vec;
use core::cell::RefCell;
use hashbrown::HashMap;

use sys::ImportedStr;
use sys::ShortCStr;
use sys::siginfo::WaitStatus;

use super::{ShellState, jobs::Jobs, procsub::ProcSubst};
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
        jobs: Jobs::new(),
        strings: seeds::seeded_strings(),
        exports: HashMap::new(),
        positional: VecDeque::new(),
        program_name: ImportedStr::shell(ShortCStr::from(c"fdshell")),
        frames: Vec::new(),
        last_status: WaitStatus::Exited(0),
        pipe_status_prefix: Vec::new(),
        word0_vanished: false,
        last_substitution: None,
        shell_pid: sys::env::getpid(),
        last_bg_pid: None,
        child_utime: 0,
        child_stime: 0,
        env_filter: EnvFilter::new(),
        shell_sock: None,
        strict_dirfd: None,
        environ: seeds::seeded_environ(sys::env::environ_snapshot()),
        nesting: 0,
        loop_depth: 0,
        errexit_gated: false,
        eval_depth: 0,
        ifs: ShellState::default_ifs(),
        optind: crate::intercept::getopts::DEFAULT_OPTIND,
        optchar: 0,
        command_number: 0,
        history: Vec::new(),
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
        hash_table: HashMap::new(),
        aliases: HashMap::new(),
        functions: HashMap::new(),
        traps: BTreeMap::new(),
        ignored_on_entry: seeds::seeded_ignored_on_entry(),
        read_pending: HashMap::new(),
        report: None,
        procsub: ProcSubst::default(),
    }
}
