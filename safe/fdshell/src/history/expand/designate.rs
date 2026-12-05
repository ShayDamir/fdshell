// mutants: -C --lib -- -E 'test(/^history::expand::designate::/)'

//! The composition the line walk calls: the event part names a text, the word designators pick
//! out of its words, the modifiers then work on the pick — in that order, measured against bash
//! 5.3.20 on this host (2026-12-05).
//!
//! The order is what separates the two failure messages: `!seed:b` answers the **event** failure
//! naming the name run (`bash: !seed: event not found`) although its modifier is one bash does
//! not know, and `!1:9` answers the **word** failure naming the designator as typed
//! (`bash: :9: bad word specifier`). Both mean "nothing runs": no record in either list, no
//! counter move, `$?` unmoved — the consequence #21 built for the event lookup, which the new
//! failure rides (the plan's §2.2, §2.6, §2.7 rows).
//!
//! `!#` is the one event part that names no entry: it names **this input line**, as far as the
//! designator has reached — the source bytes up to its `!`, whitespace kept as typed (measured:
//! `echo !#` → `echo ` so the line printed `echo echo `; `echo  !#` kept both spaces; a designator
//! mid-word `echo a!#` answered `echo a`). With a word designator its words are the words of that
//! text, so `echo a b !#:1` answered `a` and `echo !#:1` — one word, and the designator's own slot
//! is not a word — answered the failure. `!$`, `!^`, `!*` are the previous event plus that one
//! designator, and they are the shorthand of the grammar, not separate lookups.

use alloc::vec::Vec;

use error_stack::Report;
use sys::ShortCStr;

use crate::error::cmd::CmdError;
use crate::history::expand::{modifiers, words};

use super::event;
use super::scan::Found;

/// The text the designator answers: its event part, the word designators over that text, then
/// the modifiers over the pick.
pub(crate) fn resolve(
    found: &Found<'_>,
    line: &[u8],
    list: &[ShortCStr],
) -> Result<Vec<u8>, Report<CmdError>> {
    let named = event::named(found, line, list)?;
    let mut answer = match &found.item {
        Some(item) => item.apply(&words::split(&named))?,
        None => named,
    };
    modifiers::apply_all(&found.mods, &mut answer)?;
    Ok(answer)
}

#[cfg(test)]
mod tests;
