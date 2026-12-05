// mutants: -C --lib -- -E 'test(/^history::expand::scan::/)'

//! The tail the scan grows a designator over: one word-designator slot, then the modifier
//! chain, left to right — every rule measured against bash 5.3.20 on this host, 2026-12-05,
//! with a seeded list, one designator per session.
//!
//! The slot grammar is in [`slot`] (the `:`-forms `:n`, `:$`, `:^`, `:*`, the ranges `n-m` and
//! `n-$`, and the range dash on its own), the chain grammar in [`chain`] (`:h`, `:t`, `:r`,
//! `:e`, `:q`, `:x` and the substitutions `:s`/`:gs` with any single-byte delimiter), and the
//! bounds the two grammars share in [`bound`]. A byte the chain does not know stops the
//! designator and its bytes are copied verbatim: after the first slot, a number is no longer a
//! word designator (`!1:1:2` — bash reported its own `unrecognized history modifier`; fdshell
//! answers word 1 with the `:2` kept, the divergence README owns). A dash that closes nothing
//! is still consumed, and answers its left side alone (`!1:1-` answered word 1).

use super::Found;

use crate::history::expand::scan::tail::slot::slot;

/// Grow `found`'s span over the tail grammar starting at its event part, recording the parsed
/// word designator and the modifier chain in the order they were typed.
pub(super) fn extend<'a>(line: &'a [u8], found: &mut Found<'a>) {
    let mut at = found.event_end;
    if found.item.is_none()
        && let Some(next) = slot(line, at, found)
    {
        at = next;
    }
    while let Some(next) = chain::chain_step(line, at, found) {
        at = next;
    }
    found.span.end = at;
}

pub(crate) mod bound;
mod chain;
mod slot;

#[cfg(test)]
mod tests;
