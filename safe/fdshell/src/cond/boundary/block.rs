//! Keyword-block opacity in the cond-list boundary scan: an `&&` / `||`
//! written inside a keyword block's text (`if`/`for`/`while`/`until`/`case`/
//! `wait`) belongs to the block's *own* cond list — the block executors run a
//! condition through `run_cond_list`, and a body is parsed inside the block —
//! so the outer list must never split a block text in half: `while [ 1 ]`
//! reaches the parser without its `do`/`done`.
//!
//! The scan is a **pairing** of open blocks fed by the shared keyword scorer,
//! the same rule `comment/depth_delta` uses to find a block's span; the
//! `{ …; }` group already has its own opacity counter in `cond/boundary.rs`. A
//! word is scored only where a command word may sit — bash recognizes a block
//! keyword in command position only, and so does this scorer (see [`word_delta`]).
//!
//! The open blocks answer *whether* a word is inside a block, never *which
//! half* of it: the clause keywords (`then`/`do`/`else`/`elif`, a `case` arm's
//! `)`) score `0`, so the answer is `true` for a heredoc written in a block's
//! clause and for one written in its body alike. The second question is the
//! [`Modes`] stack's, fed by the same word walk and built on the clause rule of
//! `keywords/position::after` — its twin ([`clause`]).

// mutants: -C --lib -C --test -C cond_blocks -C --test -C group -C --test -C loops -C --test -C case -- -E 'test(/^cond::/) | binary(cond_blocks) | binary(group) | binary(loops) | binary(case)'

use crate::keywords::{Glue, Pairing, Place, after, first_word_end, scores};
use crate::segment::group::command_at_run;

mod clause;
mod glue;

pub(in crate::cond) use clause::{Mode, Modes};

/// The block-pairing delta of the word that starts at `i`, and what that word
/// does to the scan's command-position flag.
///
/// One clause rule — bash recognizes a reserved word in command position
/// *only* — carried by two halves: at top level the place is read from the
/// word's run by the segment scanner's own rule [`command_at_run`] (its
/// redirect, assignment and **pipeline-stage** halves included — the stage arm
/// is task #292, and its `{`-brace exclusion stays in
/// `segment/group/depth.rs`); inside a block it is the scan's [`Place`]
/// flag ([`after`]/[`scores`], task #236), because a run cannot see the clause
/// keywords (`then`/`do`/`else`/`elif`) that restart command position
/// mid-run. Both halves answer the same rule: a
/// keyword-shaped *argument* (`echo if && echo b`, `echo done`) is word
/// data at every depth and its `&&` keeps splitting (task #137), a keyword
/// in a clause position scores, and a *closer* in command position closes
/// the block — including the block a glued cond pair's payload opened
/// (`a||if :; then :; fi`): the pair word's *payload* is scored at its own
/// bytes, and its closer must close, or the `fi` swallows the rest of the
/// line (task #236's S2). The score is [`Pairing::apply`]'s (task #309): the
/// closer pops only the block of **its own kind**, so a `fi` written in a
/// `while` body scores `0` and keeps the `&&` of the text behind it splittable.
/// Braces are scored by neither: the group arm of
/// `next_boundary` counts them with the same clause rule, so an argument
/// brace (`echo {`, `echo }`) stays word data and `echo { && echo b` keeps
/// splitting — and this scan's [`Pairing`] stack therefore never holds a
/// `Closer::Brace`.
pub(super) fn word_delta(
    line: &[u8],
    i: usize,
    pairing: &mut Pairing,
    run_start: usize,
    place: Place,
) -> (i32, Place) {
    let tail = line.get(i..).unwrap_or(b"");
    let word_end = first_word_end(tail, i);
    let word = line.get(i..word_end).unwrap_or(b"");
    // The byte-level scan meets a glued cond pair twice: its first byte
    // opens the pair word (`||if`), its tail byte starts the tail word
    // (`&if`, `|if`) — the pair's glue position for the transition in
    // [`after`] and for scoring the *payload* at its own bytes (task #236's
    // S2: the glued pair consumes its keyword in the scan's advance, so the
    // keyword behind it must be scored from inside the pair word).
    let strip = glue::strip_at(line, i);
    let glue = match strip {
        0 => Glue::None,
        1 => Glue::Tail,
        _ => Glue::Head,
    };
    // Scoring uses the *word*: [`Pairing::apply`] reads the word's own kind, and
    // the byte-level scan meets the payload word of a glued pair at its own
    // start, so the pair is scored exactly once (task #236's S2).
    // At top level the place is the run's own answer — the segment scanner's
    // rule [`command_at_run`], with its redirect, pipeline-stage and cond-pair
    // halves; inside a block it is the scan's [`Place`] flag, because a run
    // cannot see the clause keywords (`then`/`do`/`else`/`elif`) that restart
    // command position mid-run. Braces are scored by neither: the group arm of
    // `next_boundary` counts them with the same clause rule, so an argument
    // brace (`echo {`, `echo }`) stays word data (task #236).
    let top_level = if command_at_run(line, run_start, i + strip) {
        Place::Command
    } else {
        Place::Data
    };
    let at = if pairing.is_open() { place } else { top_level };
    // The closer row of [`after`] is gated by the pairing's innermost block,
    // read **before** the word is applied: a closer pairs with the block it
    // closes, not with the one left behind it (task #309).
    let next = after(word, line, word_end, at, glue, pairing.top(), &[]);
    let brace = matches!(word.trim_ascii(), b"{" | b"}");
    let delta = if !brace && scores(word, line, word_end, at) {
        pairing.apply(word, line, word_end)
    } else {
        0
    };
    (delta, next)
}

#[cfg(test)]
mod tests;
