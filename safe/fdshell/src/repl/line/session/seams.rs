// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The session's injected vocabulary (task #643): the seams it acts through, the
//! termios operations it asks for, and the poll answer it reads. Everything the
//! session decides is decided on these, which is what makes every rule of the parent
//! module pinnable in-process — the LESSONS recipe behind "move the branch from
//! syscall time into data a unit test reaches in-process" (the shape
//! `intercept/read/io.rs` set for the same reason).
//!
//! Each seam is a `&mut dyn FnMut` so exactly one owner holds each side: `tty.rs`
//! wires the syscalls, `tests.rs` scripts the answers. A seam never sleeps: the
//! poll's answer is a fact about *right now*, and a wall-clock wait instead of an
//! event is load-flaky (LESSONS: "Test tty-gated behavior from safe-crate integration tests via `script`").

use alloc::vec::Vec;
use error_stack::Report;

use sys::ShortCStr;

use crate::app::AppError;

/// The poll's answer when nothing is ready: a `poll(…, 0)` that saw no source. Read
/// as a pattern, because a comparison over a two-value domain is a mutant no row can
/// kill (the reason LESSONS: "`|` on disjoint bit flags produces equivalent mutants"
/// exists), and the domain here is `{0, ready}`.
pub(crate) const NOTHING_READY: usize = 0;

/// What the session asks its termios policy to do, in the order it asks.
pub(crate) enum TermiosOp {
    /// Snapshot the terminal's mode — the baseline every exit restores.
    Save,
    /// Apply the editor's raw mode on top of the snapshot.
    Enter,
    /// Write the snapshot back, before the line is handed on.
    Restore,
}

/// The vocabulary, one type per seam (`dyn` in a `type`, so the struct below reads as
/// the list of what the session can do — clippy calls the inline forms complex).
type Reader<'a> = dyn FnMut() -> Result<Option<Vec<u8>>, Report<AppError>> + 'a;
type PutBack<'a> = dyn FnMut(&[u8]) -> Result<(), Report<AppError>> + 'a;
type Writer<'a> = dyn FnMut(&[u8]) -> Result<(), Report<AppError>> + 'a;
type TermiosPolicy<'a> = dyn FnMut(TermiosOp) -> Result<(), Report<AppError>> + 'a;
type Poller<'a> = dyn FnMut() -> Result<usize, Report<AppError>> + 'a;

/// The session's whole world, injected.
pub(crate) struct Seams<'a> {
    /// Rule one of task #630: the shared buffer answers before any syscall; `None`
    /// is end of input, the only EOF the session sees.
    pub(crate) read: &'a mut Reader<'a>,
    /// Rule two of task #630: what a line did not take goes back to the shared buffer.
    pub(crate) put_back: &'a mut PutBack<'a>,
    /// The wire: the editor's bytes, flushed as they come.
    pub(crate) write: &'a mut Writer<'a>,
    /// The termios policy: `Save` → `Enter` → … → `Restore`, once per prompt.
    pub(crate) termios: &'a mut TermiosPolicy<'a>,
    /// The poll policy: how many sources are ready right now — never a sleep.
    pub(crate) poll: &'a mut Poller<'a>,
    /// The column count `TIOCGWINSZ` answers, raw; the zero-size answer is the
    /// editor's own rule (LESSONS: "A pty's termios baseline is host state, so pins
    /// are deltas against a snapshot" — bash wraps at 80 on a `0x0` pty).
    pub(crate) columns: u16,
    /// The history list, as data (task #644): the snapshot the session hands the editor to
    /// walk, so the editor stays the pure state machine #642 built — keys in, bytes out, no
    /// borrow and no syscall inside it. `tty.rs` fills it from `crate::history`.
    pub(crate) history: Vec<ShortCStr>,
}
