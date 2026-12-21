// mutants: -C --lib -C --test -C subshell -- -E 'test(/^segment::/) | binary(subshell)'

//! The `( … )` **pair rule** of the byte scanners (task #750): one
//! implementation the three scorers read — `brace/paren.rs`'s closer scan and
//! the two depth counters of `cond/boundary.rs` / `cond/boundary/gate.rs`
//! (LESSONS: "One clause rule, three scorers"). The rule is stated once here so
//! the closer scan and the cond counters cannot drift apart.
//!
//! A `(` at a **word start** is the control operator (the tokenizer emits it as
//! a `(` token, `parse/token/step.rs`), so a bare `(` in command position opens
//! a level — **and only where its `)` can be paid back**: inside an open keyword
//! block a `(` is the body's own subshell, so the walk nests it and its `)`
//! repays the level (task #811, the byte-layer mirror of the token layer's
//! `open_depth == 0` conjunct, LESSONS: "One clause rule, three scorers", point
//! 12 — *count exactly the tokens the gate can pay back*). Every other bare
//! `(` — `f(`, `m=(1`, `a(1`, a `case` pattern's leading `(` — counts as
//! **nesting** of the walk too, and the `)` that owes it is word data. A `)`
//! closes only at nesting 0, outside an open keyword block and not behind the
//! `((`-shaped definer pair. The `((` arithmetic pair is never the subshell's:
//! it is the arithmetic command's word.

use crate::keywords::{filler_paren, first_word_end};
use crate::segment::group::definer_at_run;
use crate::segment::subshell::at_run;

/// What the `(` or `)` byte at the scan's cursor does to the walk's depth.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Step {
    /// A command-position `(`: the walk opens a level and restarts its run.
    Opener,
    /// A `)` that closes the walk's innermost level.
    Closer,
    /// Word data: a quoted byte, the `((` pair, a nesting `(`, or the `)` that
    /// owes one of them.
    Data,
}

/// The pair step of the byte at `i`, read over the run that starts at
/// `run_start`. `opened` is the walk's nesting count (a bare `(` a word owns),
/// `block_open` says a keyword block is open (a `case` arm's `)` is the arm's),
/// and `quoted` says the scan sits inside a quote span, where both bytes are
/// word data.
pub(crate) fn step(
    line: &[u8],
    i: usize,
    run_start: usize,
    opened: &mut usize,
    block_open: bool,
    quoted: bool,
) -> Step {
    match line.get(i) {
        // A `(` that is not the command-position opener owes its `)` to the
        // walk: `f(`, `m=(1`, `a(1`, a `case` pattern's leading `(`, and the
        // `((` arithmetic pair — whose region [`crate::scan::ScanState`]
        // consumes whole, so only the pair's **tail** `)` comes back to the walk
        // in bare territory and the head is the nesting it owes.
        //
        // The opener is counted **only outside an open keyword block** (task
        // #811, the byte-layer mirror of the token layer's `open_depth == 0`
        // conjunct): a `(` at a command run inside a `do`/`then`/`case` body is
        // the body's own subshell, and the closer row below refuses its `)` at
        // the block depth — a counted level could never be paid back, so the
        // walk ran out at `depth > 0` and named the **outer** `(` unclosed.
        // Nesting it lets the body's `)` repay the level and the outer `)`
        // close (LESSONS: "One clause rule, three scorers", point 12).
        //
        // A definer's **body** `(` joins the opener arm (task #802): the run in
        // front of it is the definer head plus filler
        // ([`definer_at_run`], the one filler rule — it reads the run text, not
        // the opener byte), so the body's own `&&`/`||`/`;` are body data and the
        // split happens after the closer, exactly as the brace arm's
        // `depth::opens` reads it. The definer's own `( )` pair and its
        // parameter-list filler stay nesting ([`filler_paren`]), and the
        // **segment** layer keeps asking [`at_run`] — folding the definer into
        // that rule would flush `f() ` as a statement and the definition would
        // never be claimed (task #235's asymmetry, repeated).
        Some(b'(') if !quoted => {
            if !block_open
                && line.get(i + 1) != Some(&b'(')
                && !filler_paren(line, i)
                && (at_run(line, run_start, i).is_some() || definer_at_run(line, run_start, i))
            {
                Step::Opener
            } else {
                *opened += 1;
                Step::Data
            }
        }
        Some(b')') if !quoted => {
            if *opened > 0 {
                *opened -= 1;
                Step::Data
            } else if block_open || definer_pair(line, i) {
                Step::Data
            } else {
                Step::Closer
            }
        }
        _ => Step::Data,
    }
}

/// The `)` at `i` is a **definer pair's**: the byte before it is the name
/// word's `(` and the byte before that `(` is a word byte, so `f()` and the
/// `((`-shaped `((1)` are the inner construct's, not the walk's. `( )`'s own
/// pair (the `(` preceded by a boundary) and `()` (no byte before the `(`) are
/// not the definer's, and both close.
pub(crate) fn definer_pair(line: &[u8], i: usize) -> bool {
    let open = i.checked_sub(1).and_then(|p| line.get(p));
    let name = i.checked_sub(2).and_then(|p| line.get(p));
    open == Some(&b'(') && name.is_some_and(|b| !b.is_ascii_whitespace())
}

/// The word that starts at `i`: its text and the byte just past it, read the
/// way the keyword scorers read a word (`keywords::first_word_end`), so the
/// pair rule and the place machine see the same unit.
pub(crate) fn word_at(line: &[u8], i: usize) -> (&[u8], usize) {
    let tail = line.get(i..).unwrap_or(b"");
    let end = first_word_end(tail, i);
    (line.get(i..end).unwrap_or(b""), end)
}
