// mutants: --include-test fdshell --include-test strict

use alloc::{
    collections::{BTreeMap, VecDeque},
    vec::Vec,
};
use core::cell::{Cell, RefCell};
use hashbrown::HashMap;

use sys::{ImportedStr, LocalFd, ShortCStr};

use crate::envfilter::EnvFilter;
use crate::repl::line::keymap::Keymap;
use crate::wait::pending::PendingArm;
use execution::Execution;
use frames::VarFrame;
use jobs::Jobs;
use read_pending::ReadKey;

pub use fds::{FdArrayEntry, FdVar};
pub(crate) use hash_pin::HashPin;
pub(crate) use traps::{EXIT, TrapDisposition};

pub struct ShellState {
    pub(crate) fds: HashMap<ShortCStr, FdVar>,
    pub(crate) arrays: HashMap<ShortCStr, Vec<FdArrayEntry>>,
    /// Shell string arrays: `name=(w1 w2 …)`'s elements, sparse and sorted by
    /// index (bash's `a=(); a[5]=x` answers `${a[@]}` = `x`, `${#a[@]}` = `1`).
    /// Unprefixed names, so the `strings` namespace; the `%` fd arrays are the
    /// store above (task #422).
    pub(crate) str_arrays: HashMap<ShortCStr, BTreeMap<i64, ImportedStr>>,
    /// The background jobs: named (pidvar) + nameless (plain `&`) — see [`Jobs`].
    pub(crate) jobs: Jobs,
    pub(crate) strings: HashMap<ShortCStr, ImportedStr>,
    /// The export attribute and, when it has one, the exported value: a bare
    /// `export NAME` on an unset name stores `None` — bash's **exported, unset**
    /// (`export -p` → `declare -x NAME`, no `=`), which no child environment row
    /// carries (task #768). Invariant: an attribute-only name is **never** in
    /// `environ` — [`ShellState::mark_exported`] checks `environ` (and `strings`)
    /// before storing `None`, and `environ` only shrinks — so
    /// [`crate::exec::environ::get_environ`]'s dedup set needs no second tier.
    pub(crate) exports: HashMap<ShortCStr, Option<ImportedStr>>,
    /// `$1..$N` only; 0-based storage (`get(k)` is `$(k + 1)`).
    pub(crate) positional: VecDeque<ImportedStr>,
    /// `$0`: the program name, never a slot of `positional` (bash's argv[0]).
    pub(crate) program_name: ImportedStr,
    /// One frame per active function call: the `local` shadows to restore on return.
    pub(crate) frames: Vec<VarFrame>,
    /// One fd scope per open block (or iteration): the first-touch dup'd
    /// `%name` bindings to restore at the block's end (task #46).
    pub(crate) fd_scopes: Vec<fd_scopes::FdScope>,
    /// The execution/status counters, owned by [`execution`]: the status
    /// doors, the word-0 / substitution markers, the process identities,
    /// the reaped CPU times and the execution depths and gates.
    pub(crate) execution: Execution,
    pub(crate) env_filter: EnvFilter,
    pub(crate) shell_sock: Option<LocalFd>,
    /// The strict resolution base **pin**: `shopt -s strict --dirfd %X` stores
    /// a frozen clone of `%X`'s directory fd here, so relative redirect
    /// targets and PATH-relative programs resolve against a directory `cd`
    /// cannot move ([`ShellState::strict_base_fd`]). `None` = the default: the
    /// base is the pinned `%CWD` fd, which follows `cd`. A strict-enable
    /// without `--dirfd` resets the field to `None` (the reset rule).
    pub(crate) strict_dirfd: Option<LocalFd>,
    pub(crate) environ: Vec<(ShortCStr, ShortCStr)>,
    pub(crate) ifs: ShortCStr,
    /// The 1-based index of the next argument `getopts` processes (task #589). The
    /// string store owns the visible `OPTIND` name — it is seeded at startup, so
    /// `set` lists `OPTIND=1` and `$OPTIND` answers `1` — this field owns the
    /// counter; [`ShellState::set_var`] and [`ShellState::unset_var`] keep the two
    /// in step the way they keep `ifs` in step with `IFS`.
    pub(crate) optind: u64,
    /// The `getopts` intra-word cursor: option characters consumed within the
    /// word the counter names; **0 = word start** (task #590). The counter cannot
    /// carry it — a cluster reports one option per call and stays on the word's
    /// index — so it lives in the state copy a forked `$(…)` inherits, and only
    /// an `OPTIND` assignment or `unset OPTIND` resets it (the setter arms of
    /// task #589); no save/restore frame carries it (bash does not).
    pub(crate) optchar: usize,
    /// The history list [`crate::history`] owns and story #21 reads: one entry per
    /// submitted input, verbatim, in submission order (its module doc states the
    /// contract). `history_read` counts the entries the startup read put here — the
    /// point the `histappend` path appends from — and `history_at_startup` is whether a
    /// `HISTFILE` was known then, which is the only file the default write touches
    /// (measured, task #644).
    pub(crate) history: VecDeque<ShortCStr>,
    pub(crate) history_read: usize,
    pub(crate) history_at_startup: bool,
    pub(crate) options: u32,
    /// The pipes a parent-side process substitution left in the shell:
    /// [`procsub`] keeps each one open until the command that used its path
    /// finishes, and the boundary that restores the redirect scope closes them.
    pub(crate) procsub: procsub::ProcSubst,
    /// The REPL's interactive flag: true when its stdin is a terminal (bash's
    /// "interactive shell"). Seeds the default `ignoreeof` and gates the EOF
    /// policy; false in `-c` and script-file modes. `tty` is the terminal, cached here too.
    pub(crate) interactive: bool,
    pub(crate) tty: Option<sys::ImportedFd>,
    /// The last `TIOCGWINSZ` answer — bash's `lastrows`/`lastcols` pair, i.e. the
    /// change-detector for `COLUMNS`/`LINES` (task #646). It owns only "what the
    /// syscall last answered"; the *variables* live in the stores above (`strings`
    /// and `exports`), so a user assignment reaches them the way bash's does. The
    /// width math and the redraw read this field, never a syscall — `winsize` owns
    /// the seed and the invalidation.
    pub(crate) winsize: sys::Winsize,
    /// `$RANDOM`'s generator state — bash's range, one draw per reference
    /// (task #651). [`crate::random`] owns the rules; this field owns the seed.
    /// It is a `Cell` because the reference path runs under a shared borrow of
    /// the state, the way `param_name_value` already does.
    pub(crate) random_seed: Cell<u64>,
    /// Whether `RANDOM` is still bash's registered dynamic name: present at
    /// startup, removed by `unset RANDOM`, **not** restored by re-assigning
    /// (measured, task #651). The gate in `substitute/resolve/param_name.rs`
    /// claims the name through this flag, so the flag is data, not a latch.
    pub(crate) random_registered: Cell<bool>,
    /// `$RANDOM`'s **last draw**, recorded by every reference (task #659): the
    /// store-reading readers (`set`'s listing, `export NAME`) show that value, and
    /// bash's `set` never draws here (measured). Empty = never drawn. `RefCell`,
    /// because the draw runs under a shared borrow of the state.
    pub(crate) random_value: RefCell<ShortCStr>,
    pub(crate) capture_limit: usize,
    /// The live background-job cap (`set --max-jobs`, default
    /// [`jobs::MAX_JOBS`]): launches are refused pre-fork once
    /// [`jobs::Jobs::total`] reaches it.
    pub(crate) max_jobs: usize,
    pub(crate) hash_table: HashMap<ShortCStr, HashPin>,
    pub(crate) aliases: HashMap<ShortCStr, ShortCStr>,
    pub(crate) functions: HashMap<ShortCStr, functions::StoredFunction>,
    /// The `wait` arms dispatched in earlier rounds whose children have not
    /// been reaped yet (task #49): the next round polls their pidfds, and a
    /// raw with a live arm is kept out of the poll set meanwhile. A forked
    /// arm child inherits a copy, but only the shell that owns `shell_pid`
    /// finalizes them.
    pub(crate) pending_arms: Vec<PendingArm>,
    /// The trap table: condition number → disposition (task #583). The key is a
    /// signal number, or [`traps::EXIT`] — a table entry, and the only one never
    /// `sigaction`ed. An **absent** entry means [`TrapDisposition::Default`],
    /// empty actions are stored as [`TrapDisposition::Ignore`], and the map's
    /// ascending order is the list form's print order (`EXIT` first).
    pub(crate) traps: BTreeMap<i32, TrapDisposition>,
    /// The signals **ignored on entry** to this process: bit `sig - 1` for
    /// `1..=64`, the same shape as `sys`'s pending mask. POSIX XCU 2.15's entry
    /// rule — in a non-interactive shell a signal inherited as ignored "cannot be
    /// trapped or reset, although no error need be reported" — is what makes
    /// `trap` refuse those conditions (task #584). The set is not empty here the
    /// way it is in bash: Rust's own runtime ignores `SIGPIPE`.
    pub(crate) ignored_on_entry: u64,
    /// The `read` line path's putback buffers, one per source (task #609): the
    /// tail of a `read(2)` chunk the line did not consume, kept for the next
    /// `read` on the same source. Each entry is validated against the descriptor
    /// it is about to be used with — see [`read_pending`].
    pub(crate) read_pending: HashMap<ReadKey, read_pending::Entry>,
    /// The `:=` writes the plain-launch child reports back to the parent (task
    /// #153): the recorder is armed only for that child's own top-level expansion,
    /// and `None` everywhere else — a parent-side write commits straight to the
    /// store, and every nested context keeps its transient write.
    /// [`crate::state::report`] owns the channel and its rules.
    pub(crate) report: Option<Vec<(ShortCStr, ShortCStr)>>,
    /// The names carrying the **readonly** attribute (`-r`), global and never
    /// frame-scoped: [`readonly`] owns the accessors and the violation lines.
    pub(crate) readonly: HashMap<ShortCStr, ()>,
    /// The editing mode (#775): session state, read into each prompt's editor and
    /// written back on every transition, so it persists across prompts (bash's
    /// `set -o vi` rule). The per-prompt editor resets by construction, so this
    /// field — not the editor — is its home. Seeded `Insert` (`Keymap::default()`).
    pub(crate) keymap: Keymap,
}

mod arrays;
mod companion;
mod ctor;
mod cwd;
mod execution;
pub(crate) mod fd_scopes;
pub(crate) mod fds;
pub(crate) mod frames;
pub(crate) mod functions;
mod hash_pin;
pub(crate) mod jobs;
mod options;
pub(crate) mod procsub;
pub(crate) mod read_pending;
pub(crate) mod readonly;
pub(crate) mod render;
pub(crate) mod report;
mod setters;
pub(crate) mod shell_arrays;
mod traps;

#[cfg(test)]
mod tests;
