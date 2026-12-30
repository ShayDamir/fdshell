//! `&&` / `||` boundary scanning for cond lists, skipping heredoc bodies so
//! a multi-line heredoc part stays one part and `&&` / `||` in its body do
//! not split it. Inside a keyword block the block's command text is opaque,
//! while the heredoc **body** regions it carries inline stay scanned
//! (`boundary/body.rs`). The group counter recognizes a function
//! definition's body opener as well as the plain group opener, so a body's
//! operators stay body data of the definition (task #235), and it counts a brace
//! only in **command position** (`segment/group/depth.rs`, task #193) — an
//! argument brace (`echo {`, `echo }`) is word data at every depth. The
//! subshell counter (task #316) does the same for a `( … )` body: an operator
//! inside it is body data, and the split happens after its closing paren.
//! In-block keyword scoring follows bash's clause rule through the segment
//! scanner's run rule: command position is read from the word's run, which
//! restarts at every `;`/newline, so a block keyword written as an argument
//! in a body (`echo if && echo x`) stays word data and a block opened by a
//! glued cond pair's payload closes at its own closer (task #236). A word-start
//! `#` comments out the rest of its physical line, so an operator written in
//! comment text — in particular behind a block's closing keyword, whose span
//! carries the comment — is no split point: the scan skips the comment and
//! lands on the newline that ends it (task #296). A heredoc **body region** a
//! block's text carries is scanned for an operator only where the `<<` that
//! claimed it sits in the block's *clause* text; a region claimed by a word of
//! the block's body is the body's own data ([`block::Modes`], task #304).

// mutants: --include-test fdshell --include-test cond_blocks --include-test group --include-test loops --include-test errexit

use crate::keywords::{Pairing, Place};
use crate::scan::ScanState;

mod block;
mod body;
pub(super) mod gate;
mod step;
mod terminator;

use block::Modes;

/// Scan from `i` to the next unquoted `&&` / `||` (or end of line). Heredoc
/// command lines are skipped whole along with their bodies. A `{ …; }` group
/// is opaque at this level too: the braces are counted, and an operator inside
/// the group's body is part of the body (the group's own text), so the split
/// happens after the closing brace — and a `( … )` subshell is opaque the same
/// way (task #316), its paren depth counted beside the group's. A keyword block is opaque the same way:
/// [`block::word_delta`] pairs its open blocks ([`Pairing`]), so an operator
/// written in a loop condition, an `if` condition, a body or a `case` arm
/// belongs to the block's own cond list, and a block ends at the closer of
/// **its own kind** (task #309: a `fi` of a `while` body is a word, and the
/// `&&` behind it splits). Both counters only recognize a *command-position*
/// word — a
/// keyword-shaped argument (`echo if && echo b`) is word data, as bash and the
/// segment scanner require. A block that carries heredoc bodies in its own
/// text (a block condition's bodies travel inside the span) keeps the block
/// rule, and its **body** regions are walked region by region: skipped whole
/// in a statement's text, and inside a block's text scanned for an operator
/// only where the `<<` that claimed the region sits in the block's **clause**
/// ([`body::step`], [`block::Modes`]). Returns the operator's first byte (or
/// `line.len()`) and whether it is `||`.
pub(crate) fn next_boundary(line: &[u8], mut i: usize, state: &mut ScanState) -> (usize, bool) {
    let mut run_start = i;
    let mut group_depth: i32 = 0;
    // The `( … )` subshell's paren depth (task #316): the split happens at
    // depth 0 only, so an `&&`/`||` inside a subshell body is body data, read
    // with the same command-position predicates the segment scan uses.
    let mut subshell_depth: i32 = 0;
    let mut pairing = Pairing::new();
    let mut place = Place::Command;
    // A glued `case` clause terminator (`;;`, `;&`, `;;&`) arms a
    // [`Place::Pattern`] seed for the next word (see [`terminator::Seed`]).
    let mut seed = terminator::Seed::new();
    let mut opened = 0usize;
    // Which half of an open block the scan sits in, recorded on the way: the
    // region rule of `body::step` splits only the regions whose `<<` sits in a
    // block's clause (task #304).
    let mut modes = Modes::new();
    while let Some(&b) = line.get(i) {
        if !state.in_quote && !state.in_single && state.paren_depth == 0 {
            if group_depth == 0
                && subshell_depth == 0
                && !pairing.is_open()
                && ((b == b'&' && line.get(i + 1) == Some(&b'&'))
                    || (b == b'|' && line.get(i + 1) == Some(&b'|')))
            {
                return (i, b == b'|');
            }
            // Only a word start can open a block; the closers that end one are
            // scored by the same shared helper. A stray closer on an empty
            // pairing pops nothing, so a stray `done` never hides the operators
            // of a plain command line, and the helper's command-position rule
            // keeps a keyword-shaped
            // *argument* (`echo if && echo b`) word data at top level *and*
            // inside a block (the carried `place`).
            if state.at_word_start() {
                if let Some(resume) = step::comment_at(line, i) {
                    // Land **on** the newline that ends the comment, never
                    // past it: the region arm above and the run-reset arm
                    // below are keyed on that byte, and the comment's run
                    // must reach them (task #296).
                    i = resume;
                    continue;
                }
                // The pending terminator seed is consumed **before** the
                // word is scored: the word behind a glued terminator reads
                // in [`Place::Pattern`]. A whitespace byte arms no word
                // (the scan meets the space behind a `;;` first, and the
                // seed must survive it until the pattern word); the
                // `;`/newline resets below leave it armed as well.
                if let Some(next) = seed.take(line, i) {
                    place = next;
                }
                let (delta, next) = block::word_delta(line, i, &mut pairing, run_start, place);
                // The same word, read for its clause/body position: the word's
                // own `place` (before the transition) is the gate `after` uses,
                // and the `delta` is handed in, so no keyword is scored twice
                // (task #304).
                modes.scan(line, i, place, delta);
                place = next;
                // The `&` of a glued `;&`/`;;&` is a word start (the `;;`
                // pair's second `;` arms in the reset arm below): the word
                // behind it is a pattern, not a command.
                seed.arm(line, i, pairing.top());
            }
            // Only a brace in **command position** moves the depth (task #193,
            // [`depth`]): at a cond-list part start (the run is empty, or the run
            // ends with `&&` / `||` / a pipe), as a function definition's body
            // opener, behind a clause keyword, or — for a `}` — behind a closer.
            // A brace in an argument position (`echo x{`, `echo {`, `echo }`) is
            // word data, exactly as the segment scanner's run rule requires. A
            // counted opener restarts the run, so a nested group written at the
            // body start is a run start and counts too.
            let (group_delta, subshell_delta, new_run_start) =
                step::depth_step(line, i, run_start, &mut opened, pairing.is_open());
            run_start = new_run_start;
            if group_delta > 0 {
                group_depth += 1;
            } else if group_delta < 0 {
                // A stray closer must clamp at 0, not go negative: a negative
                // depth would make the `group_depth == 0` test false for every
                // later `&&`/`||` and swallow the operator into the arguments.
                group_depth = group_depth.saturating_sub(1).max(0);
            }
            if subshell_delta > 0 {
                subshell_depth += 1;
            } else if subshell_delta < 0 {
                subshell_depth = subshell_depth.saturating_sub(1).max(0);
            }
            if b == b'\n'
                && let Some(step) = body::step(line, run_start, i, pairing.is_open(), &modes)
            {
                match step {
                    // The block's own body region carries the operator: it is
                    // the cond-list boundary.
                    body::Step::Split(at, is_or) => return (at, is_or),
                    // Every region is opaque: resume at the newline terminating
                    // the last delimiter line. Its run reset happens in the plain
                    // arm below, where the scan meets that newline again.
                    body::Step::Skip(resume) => {
                        i = resume;
                        run_start = i;
                        // The run reset starts a new word: the line after a
                        // heredoc body begins with a command word. The flag's
                        // restart needs no line here — the plain arm below
                        // meets that newline again and resets it (task #236).
                        // gamma-equivalent: stmt.delete_assign on `state.word_active = false` -> ``; invariant: the resume lands on the delimiter's newline, whose plain arm resets word_active before any word-start decision
                        // #[gamma::skip(stmt.delete_assign, reason = "the resume lands on the delimiter's newline, whose plain arm resets word_active before any word-start decision", tag = "equivalent")]
                        // gamma-equivalent: literal.bool_flip on `false` -> `true`; invariant: the resume lands on the delimiter's newline, whose plain arm resets word_active before any word-start decision
                        // #[gamma::skip(literal.bool_flip, reason = "the resume lands on the delimiter's newline, whose plain arm resets word_active before any word-start decision", tag = "equivalent")]
                        state.word_active = false;
                        // gamma-equivalent: loop.delete_continue on `continue` -> ``; invariant: falling through reaches the same plain arm, which resets i, run_start and word_active past the delimiter's newline
                        // #[gamma::skip(loop.delete_continue, reason = "falling through reaches the same plain arm, which resets i, run_start and word_active past the delimiter's newline", tag = "equivalent")]
                        continue;
                    }
                }
            }
            if b == b'\n' || b == b';' {
                // The second `;` of a glued `;;` terminator arms the
                // pending pattern seed (the `;` reset below leaves it
                // armed; only a word consumes it).
                seed.arm(line, i, pairing.top());
                i += 1;
                run_start = i;
                place = Place::Command;
                // A run reset is a word reset: a closer written at the start
                // of a physical line must be scored, or the block's trailing
                // operator is swallowed into its text.
                state.word_active = false;
                continue;
            }
        }
        i = state.advance(line, i);
    }
    (line.len(), false)
}
