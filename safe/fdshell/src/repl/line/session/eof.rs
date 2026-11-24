// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The EOF rule (task #643, the plan's §4.4): a read answering **nothing** is the only
//! EOF the session sees, because `ICANON` off means the kernel no longer *generates* one
//! — Ctrl+`D` is an ordinary byte the map leaves unbound until #645, and the harnesses
//! that "close stdin" deliver that byte, not an EOF, once the session owns the terminal.
//!
//! `finish()` decides what it can; what it cannot goes back to the shared buffer (task
//! #630's rule two), and the restore comes **before** the answer, so `read_line`'s
//! `ignoreeof` hint runs in the mode the shell found — the existing pty rows describe a
//! hint printed in cooked mode, and the exit that reaches it must not print it in raw.

use error_stack::Report;

use crate::app::AppError;
use crate::repl::line::session::Run;
use crate::repl::line::session::deliver;

/// End of input: the answer is `false` (`read_line` runs its own `ignoreeof` rule), and
/// every byte still undecided is handed back before the mode is written.
pub(crate) fn eof(run: &mut Run<'_>) -> Result<bool, Report<AppError>> {
    run.decoder.finish(&mut run.keys);
    if deliver::deliver(run)? {
        return Ok(true);
    }
    run.restore()?;
    let rest = run.decoder.take_pending();
    (run.seams.put_back)(&rest)?;
    Ok(false)
}
