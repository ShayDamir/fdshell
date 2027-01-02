// mutants: --include-test fdshell --include-test times --include-test envvars

mod vars;

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use sys::ImportedStr;
use sys::LocalFd;
use sys::Origin;
use sys::Trace;
use sys::siginfo::WaitStatus;

use super::{FdVar, ShellState};

impl ShellState {
    /// Drop the first `n` of `$1..$N`. `$0` is never shifted (bash).
    pub fn shift(&mut self, n: usize) {
        for _ in 0..n.min(self.positional.len()) {
            self.positional.pop_front();
        }
    }

    /// Pin `%CWD` to the startup fd — and with it the six names the shell
    /// maintains: `crate::envvars`'s seed (`PWD` from `getcwd`, `SHLVL` from the
    /// inherited row) and `crate::shellnames`' (the two derived option names,
    /// `BASH_VERSINFO` and `BASH_VERSION`). `main.rs` calls this for every entry path before the mode
    /// split, so this is the one startup site and the seeds ride the fd it already
    /// pins; busybox mode exits with no shell state and needs no seed.
    pub fn insert_cwd(&mut self, cwd: LocalFd) {
        self.fds.insert(
            c"CWD".into(),
            FdVar {
                fd: cwd,
                trace: Trace::boundary(Origin::Shell),
            },
        );
        crate::envvars::seed(self);
        crate::shellnames::seed(self);
    }

    pub fn set_positional(&mut self, positional: VecDeque<ImportedStr>) {
        self.positional = positional;
    }

    /// Set `$0`, the program name. Only the CLI seeds write it: `set --`,
    /// function calls, `source` and `shift` never rebind it (bash).
    pub fn set_program_name(&mut self, name: ImportedStr) {
        self.program_name = name;
    }

    pub fn set_last_exit(&mut self, code: i32) {
        // User-supplied statuses (`return`) are taken modulo 256, as bash
        // does: `return 999` answers `$?` 231. Internal callers already
        // pass `0..=255`, so the wrap is the identity for them.
        self.record_status(WaitStatus::Exited(code.rem_euclid(256)));
    }

    /// The **one** door for a status write (task #652): `last_status` takes the
    /// status and the `PIPESTATUS` prefix goes empty, because bash regenerates the
    /// whole array after every command — so a single command is a one-element
    /// pipeline, which is what its `PIPESTATUS` measures (`true` → `(0)`).
    pub fn record_status(&mut self, status: WaitStatus) {
        self.pipe_status_prefix.clear();
        self.pipe_status_last = None;
        self.status_negated = false;
        self.last_status = status;
    }

    /// Invert `last_status` for a `!`-negated statement (POSIX #1.1): zero
    /// becomes one, every other status becomes zero. This writes
    /// `last_status` directly and leaves `pipe_status_prefix` untouched —
    /// `record_status` would clear it and destroy `PIPESTATUS`. The raw
    /// status moves to `pipe_status_last` first, so `PIPESTATUS` renders the
    /// un-negated array bash keeps under `!`.
    pub fn negate_last_status(&mut self) {
        let (raw, inverted) = match self.last_status {
            WaitStatus::Exited(0) => (WaitStatus::Exited(0), WaitStatus::Exited(1)),
            WaitStatus::Exited(code) => (WaitStatus::Exited(code), WaitStatus::Exited(0)),
            WaitStatus::Signaled(signal) => (WaitStatus::Signaled(signal), WaitStatus::Exited(0)),
            WaitStatus::Stopped(signal) => (WaitStatus::Stopped(signal), WaitStatus::Exited(0)),
        };
        self.pipe_status_last = Some(raw);
        self.last_status = inverted;
        self.status_negated = true;
    }

    /// The same door for a pipeline: one element per stage in stage order, the last
    /// one being the pipeline's result and living in [`ShellState::last_status`]
    /// (bash's rule, measured; [`ShellState::pipe_status_prefix`] keeps the rest).
    /// The list is moved in: the field takes everything but the last element, which
    /// `last_status` takes, so no status has two owners. An empty list records
    /// nothing — no stage ran, so there is no status to record.
    pub fn record_pipeline_statuses(&mut self, mut statuses: Vec<WaitStatus>) {
        let last = statuses.pop();
        self.pipe_status_prefix = statuses;
        self.pipe_status_last = None;
        self.status_negated = false;
        if let Some(last) = last {
            self.last_status = last;
        }
    }

    /// Fold a reaped child's CPU times (microseconds) into the shell's
    /// children totals for `times`.
    pub fn add_child_times(&mut self, times: sys::getrusage::CpuTimes) {
        self.child_utime = self.child_utime.saturating_add(times.utime);
        self.child_stime = self.child_stime.saturating_add(times.stime);
    }

    pub fn set_shell_sock(&mut self, sock: LocalFd) {
        self.shell_sock = Some(sock);
    }

    /// Set the `$(…)` stdout capture cap in bytes.
    pub fn set_capture_limit(&mut self, bytes: usize) {
        self.capture_limit = bytes;
    }

    /// Set the live background-job cap (`set --max-jobs`); `0` forbids every
    /// background launch.
    pub fn set_max_jobs(&mut self, jobs: usize) {
        self.max_jobs = jobs;
    }

    /// Enter an `eval`/`source` frame, where inner commands must not update `_`.
    pub fn begin_eval(&mut self) {
        self.eval_depth += 1;
    }

    /// Leave an `eval`/`source` frame.
    pub fn end_eval(&mut self) {
        self.eval_depth = self.eval_depth.saturating_sub(1);
    }
}
