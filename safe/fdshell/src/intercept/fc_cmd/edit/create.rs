// mutants: --include-test fdshell --include-test history

//! Creating the edit file (task #848): a `mkstemp`-style random tail, so the name is not
//! guessable from a pid and a counter, at mode 0600 with `O_EXCL` as before. The exclusive
//! create retries on `EEXIST` only — a foreign errno answers at once, so the loop cannot
//! spin on one (LESSONS: "Retrying on a foreign errno converges only while the loop's last
//! answer is that errno"). The create fd's `(dev, ino)` is captured before the fd drops, so
//! the re-read can pin its content (see `validate`).

use core::fmt::Write as _;

use error_stack::{Report, ResultExt};

use crate::error::cmd::fc::FcError;
use crate::state::ShellState;
use sys::fcntl::{O_CREAT, O_EXCL, O_WRONLY};
use sys::fork_cell::ForkCell;
use sys::openat2::{OpenHow, openat2};
use sys::{AtFd, ShortCStr};

use super::Temp;

/// The mode bash gives the file it creates for an edit.
const MODE: u64 = 0o600;

/// The open flags of the edit file: created, exclusive, written. Summed with `+` because
/// the bits are disjoint (LESSONS: "`|` on disjoint bit flags produces equivalent mutants").
const FLAGS: i32 = O_WRONLY + O_CREAT + O_EXCL;

/// The random draws the create makes before giving up: a genuine collision of 32 random
/// bits is astronomically unlikely, so the bound exists to keep the loop total.
const ATTEMPTS: u32 = 16;

/// The edit file: created in `$TMPDIR` (unset answers `/tmp`), filled with `payload`,
/// closed again so the editor can open it, and named for the caller to unlink.
pub(crate) fn open(payload: &[u8], cell: &ForkCell<ShellState>) -> Result<Temp, Report<FcError>> {
    // gamma-unreachable: literal.int_increment on `0` -> `1`; invariant: a 32-bit random tail collides only by chance, so the retry loop's shape is unobservable in tests; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(literal.int_increment, reason = "a 32-bit random tail collides only by chance, so the retry loop's shape is unobservable in tests", tag = "unreachable")]
    // gamma-unreachable: range.exclusive_to_inclusive on `0..ATTEMPTS` -> `(0)..((ATTEMPTS) + 1)`; invariant: a 32-bit random tail collides only by chance, so the retry loop's shape is unobservable in tests; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(range.exclusive_to_inclusive, reason = "a 32-bit random tail collides only by chance, so the retry loop's shape is unobservable in tests", tag = "unreachable")]
    // gamma-unreachable: expr.decrement on `ATTEMPTS` -> `(ATTEMPTS) - 1`; invariant: a 32-bit random tail collides only by chance, so the retry loop's shape is unobservable in tests; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(expr.decrement, reason = "a 32-bit random tail collides only by chance, so the retry loop's shape is unobservable in tests", tag = "unreachable")]
    // gamma-unreachable: expr.increment on `ATTEMPTS` -> `(ATTEMPTS) + 1`; invariant: a 32-bit random tail collides only by chance, so the retry loop's shape is unobservable in tests; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(expr.increment, reason = "a 32-bit random tail collides only by chance, so the retry loop's shape is unobservable in tests", tag = "unreachable")]
    for _ in 0..ATTEMPTS {
        match attempt(payload, cell) {
            Attempt::Created(temp) => return Ok(temp),
            // gamma-unreachable: loop.continue_to_break on `continue` -> `break`; invariant: the retry arm fires only on a 32-bit random-tail collision; re-derive when: the reason's invariant stops holding
            // #[gamma::skip(loop.continue_to_break, reason = "the retry arm fires only on a 32-bit random-tail collision", tag = "unreachable")]
            Attempt::Collision => continue,
            Attempt::Failed(report) => return Err(report),
        }
    }
    Err(Report::new(FcError::TempCreate))
}

/// One exclusive create, distinguishing the retryable `EEXIST` from every other failure.
enum Attempt {
    Created(Temp),
    Collision,
    Failed(Report<FcError>),
}

fn attempt(payload: &[u8], cell: &ForkCell<ShellState>) -> Attempt {
    let Ok(name) = name(cell) else {
        return Attempt::Failed(Report::new(FcError::TempCreate));
    };
    let fd = match openat2(
        AtFd::cwd(),
        name.export(),
        // gamma-equivalent: expr.increment on `FLAGS as u64` -> `(FLAGS as u64) + 1`; invariant: FLAGS + 1 is O_RDWR instead of O_WRONLY, unobservable: the fd is only written; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(expr.increment, reason = "FLAGS + 1 is O_RDWR instead of O_WRONLY, unobservable: the fd is only written", tag = "equivalent")]
        &OpenHow::new(FLAGS as u64, MODE),
    ) {
        Ok(fd) => fd,
        // gamma-unreachable: match_guard.always_false on `err.errno() == sys::errno::EEXIST` -> `false`; invariant: the EEXIST arm fires only on a 32-bit random-tail collision; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(match_guard.always_false, reason = "the EEXIST arm fires only on a 32-bit random-tail collision", tag = "unreachable")]
        // gamma-unreachable: match_guard.always_true on `err.errno() == sys::errno::EEXIST` -> `true`; invariant: the EEXIST arm fires only on a 32-bit random-tail collision; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(match_guard.always_true, reason = "the EEXIST arm fires only on a 32-bit random-tail collision", tag = "unreachable")]
        // gamma-unreachable: match_guard.negate on `Err(err) if err.errno() == sys::errno::EEXIST => return Attempt::Collision,` -> ``; invariant: the EEXIST arm fires only on a 32-bit random-tail collision; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(match_guard.negate, reason = "the EEXIST arm fires only on a 32-bit random-tail collision", tag = "unreachable")]
        // gamma-unreachable: relational.eq_to_ne on `Err(err) if err.errno() == sys::errno::EEXIST => return Attempt::Collision,` -> ``; invariant: the EEXIST arm fires only on a 32-bit random-tail collision; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(relational.eq_to_ne, reason = "the EEXIST arm fires only on a 32-bit random-tail collision", tag = "unreachable")]
        Err(err) if err.errno() == sys::errno::EEXIST => return Attempt::Collision,
        Err(_) => return Attempt::Failed(Report::new(FcError::TempCreate)),
    };
    let Ok(stat) = fd.fstat() else {
        return Attempt::Failed(Report::new(FcError::TempCreate));
    };
    if let Err(report) = fd.write_all(payload).change_context(FcError::TempWrite) {
        return Attempt::Failed(report);
    }
    drop(fd);
    Attempt::Created(Temp {
        name,
        dev: stat.dev,
        ino: stat.ino,
    })
}

/// The file's path: `$TMPDIR` (unset answers `/tmp`, as bash's `MT_USETMPDIR` does) plus a
/// random 8-hex-digit tail — four `getrandom` bytes, so no pid or counter leaks into it.
fn name(cell: &ForkCell<ShellState>) -> Result<ShortCStr, Report<FcError>> {
    let dir = dir(cell);
    let tail = tail()?;
    Ok(ShortCStr::concat(&[&dir, &tail]))
}

/// `$TMPDIR`, falling back to `/tmp` when it is unset, empty, or the cell cannot be borrowed.
fn dir(cell: &ForkCell<ShellState>) -> ShortCStr {
    let Ok(state) = cell.borrow() else {
        return ShortCStr::from(c"/tmp");
    };
    state
        .var_value(&ShortCStr::from(c"TMPDIR"))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| ShortCStr::from(c"/tmp"))
}

/// The random tail: `fdshell-fc-` plus eight hex digits, one `getrandom` draw.
fn tail() -> Result<ShortCStr, Report<FcError>> {
    // gamma-equivalent: literal.int_increment on `0u8` -> `1`; invariant: the buffer is overwritten by getrandom before any byte is taken from it; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(literal.int_increment, reason = "the buffer is overwritten by getrandom before any byte is taken from it", tag = "equivalent")]
    let mut bytes = [0u8; 4];
    // gamma-equivalent: literal.int_increment on `0` -> `1`; invariant: GRND_NONBLOCK answers identically on an initialised pool, where a 4-byte draw never blocks; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(literal.int_increment, reason = "GRND_NONBLOCK answers identically on an initialised pool, where a 4-byte draw never blocks", tag = "equivalent")]
    let filled = sys::getrandom::fill(&mut bytes, 0).change_context(FcError::TempCreate)?;
    // gamma-unreachable: cond.always_false on `filled != bytes.len()` -> `false`; invariant: a 4-byte draw from an initialised pool is always complete, so the short-read arm cannot fire; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(cond.always_false, reason = "a 4-byte draw from an initialised pool is always complete, so the short-read arm cannot fire", tag = "unreachable")]
    if filled != bytes.len() {
        return Err(Report::new(FcError::TempCreate));
    }
    let mut tail = ShortCStr::from(c"/fdshell-fc-");
    for byte in bytes {
        let _ = core::write!(tail, "{byte:02x}");
    }
    Ok(tail)
}
