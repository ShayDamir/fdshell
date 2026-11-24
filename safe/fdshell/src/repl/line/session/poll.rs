// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The poll policy (task #643, the plan's §4.3) — the answer to "is anything ready
//! *right now*?", asked only when the decoder holds bytes it has not decided: a lone
//! `ESC`, a sequence the feed cut short (task #641 documents this moment as the
//! session's, and exposes [`Decoder::finish`] for exactly it).
//!
//! Ready: source more and keep feeding — the terminal delivers a whole sequence in
//! one write on this host, so the answer is usually "yes". Not ready: `finish()`
//! decides what it can (a lone `ESC` is a key, a truncated sequence is the byte rule),
//! and what it cannot decides nothing: those bytes go back to the shared buffer, so the
//! next read's bytes are fed **after** them and an escape split across two reads
//! completes. No wall-clock timeout: a sleep instead of an event is load-flaky
//! (LESSONS: "Test tty-gated behavior from safe-crate integration tests via `script`").

use error_stack::Report;

use crate::app::AppError;
use crate::repl::line::session::Run;
use crate::repl::line::session::deliver;
use crate::repl::line::session::deliver::Ended;
use crate::repl::line::session::seams::NOTHING_READY;

pub(crate) fn decide(run: &mut Run<'_>) -> Result<Ended, Report<AppError>> {
    let undecided = run.decoder.take_pending();
    if undecided.is_empty() {
        return Ok(Ended::Keep);
    }
    let ready = !matches!((run.seams.poll)()?, NOTHING_READY);
    // Ready: the bytes stay the machine's, and the next read's come after them.
    run.decoder.push(&undecided, &mut run.keys);
    if ready {
        return Ok(Ended::Keep);
    }
    run.decoder.finish(&mut run.keys);
    let ended = deliver::deliver(run)?;
    if matches!(ended, Ended::Keep) {
        let rest = run.decoder.take_pending();
        (run.seams.put_back)(&rest)?;
    }
    Ok(ended)
}
