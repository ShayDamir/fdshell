// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The EOF rule (task #643, the plan's §4.4): a read answering **nothing** is the EOF the
//! feed sees, because `ICANON` off means the kernel no longer *generates* one from
//! Ctrl+`D` — that byte is now an ordinary key, and the map binds it for the **empty**
//! line alone (the decision the plan asked for, and the harnesses that "close stdin"
//! deliver that byte, not an EOF, once the session owns the terminal).
//!
//! `finish()` decides what it can; what it cannot goes back to the shared buffer (task
//! #630's rule two), and the restore comes **before** the answer, so `read_line`'s
//! `ignoreeof` hint runs in the mode the shell found — the existing pty rows describe a
//! hint printed in cooked mode, and the exit that reaches it must not print it in raw.
//! Both roads reach the same `exit`.

use error_stack::Report;

use crate::app::AppError;
use crate::repl::line::session::Run;
use crate::repl::line::session::deliver;
use crate::repl::line::session::deliver::Ended;

/// The exit both EOF roads take: the restore, then the bytes still undecided back to the
/// shared buffer, and only then the answer.
pub(crate) fn exit(run: &mut Run<'_>) -> Result<Ended, Report<AppError>> {
    run.restore()?;
    let rest = run.decoder.take_pending();
    (run.seams.put_back)(&rest)?;
    Ok(Ended::Eof)
}

/// End of input — the read answered nothing. `finish()` decides what it can, and its
/// answer goes through the same `deliver` as the feed's, so a key decided here is handled
/// exactly as one decided there; what stays undecided is handed back by `exit`.
pub(crate) fn at_end_of_input(run: &mut Run<'_>) -> Result<Ended, Report<AppError>> {
    run.decoder.finish(&mut run.keys);
    match deliver::deliver(run)? {
        // The only exit today: `finish()` answers lone-`ESC` and byte-rule keys and none
        // has a terminal action on the map, so `deliver` answers `Keep` here too — the
        // arm below wakes when a key's owner binds one (proof in `poll::decide`).
        Ended::Keep => exit(run),
        ended => Ok(ended),
    }
}
