// mutants: -C --lib -- -E 'test(/^state::jobs::/)'

//! The operand layer `fg`/`bg` use (task #18), on top of the job-ID grammar next door:
//! every word [`parse`] answers, plus fdshell's own two handles — `&name` (the named
//! table's identity, the `waitpid` precedent) and a bare pid (the slot of a nameless job,
//! the `wait $!` precedent) — and the default job a command means when it got no operand.
//! bash's operands are job IDs only, so it insists on the `%` for both handles and warns
//! about a bare pid (measured); fdshell answers the job. A word that is none of the forms
//! stays the caller's rejection rule, so this answers nothing for it.

use super::{Kind, Spec, parse};
use sys::ShortCStr;

/// Parse one operand word of `fg`/`bg`: every job ID [`parse`] answers, plus the two
/// handles this layer owns. The no-operand case is [`default_job`].
pub(crate) fn parse_operand(word: &ShortCStr) -> Option<Spec> {
    if let Some(spec) = parse(word) {
        return Some(spec);
    }
    let kind = match word.strip_prefix(b"&").filter(|name| !name.is_empty()) {
        Some(name) => Kind::Name(name.clone()),
        None => Kind::Pid(pid(word)?),
    };
    Some(Spec {
        word: word.clone(),
        kind,
    })
}

/// The job `fg`/`bg` act on when they get no operand: bash's current job — the most
/// recent launch it put in the background or stopped — and the word its no-match error
/// prints is `current` (measured: `fg: current: no such job`).
pub(crate) fn default_job() -> Spec {
    Spec {
        word: ShortCStr::from(c"current"),
        kind: Kind::Current,
    }
}

/// A word that is a pid through the same checked read as [`super::number`] (STYLE §4.9),
/// so a word past the range is not a pid either and stays the caller's rejection rule.
fn pid(word: &ShortCStr) -> Option<sys::Pid> {
    let raw: i32 = core::str::from_utf8(word.as_bytes().ok()?)
        .ok()?
        .parse()
        .ok()?;
    Some(sys::Pid::from_raw(raw))
}
