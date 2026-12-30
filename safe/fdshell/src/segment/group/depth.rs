// mutants: --include-test fdshell --include-test group --include-test loops --include-test cond_blocks

//! The **clause-position gate** of the byte-level brace counter (task #193).
//!
//! A `{`/`}` byte moves the depth of the block it is written in **iff it sits in
//! command position** — the rule every word-level scorer already reads
//! (LESSONS: "One clause rule, three scorers"). A brace counts when the run in
//! front of it is empty, ends with a cond operator, a pipeline stage or an
//! arith-`for` head (`super::prefix::group_at_run`), is a definer head written
//! alone in it (`super::prefix::definer_at_run`), **is** a clause keyword
//! (`then`/`else`/`do` open a body, `elif` a fresh clause — the rows of
//! `keywords/position/clause.rs`), or has a condition opener behind its last
//! cond operator (task #858: `true && if { …; }` puts `if` in command
//! position), ends with a **case clause's glued `)`**
//! (`arm_closer`, task #801: `case x in x) { …; }` starts the arm body's group —
//! the place machine's `)` row of `keywords/position.rs::after` read at byte
//! granularity, LESSONS: "A word-list rule lives at **two granularities**"), or
//! — for a `}` — ends with a **compound command's closer** (`fi`/`done`/`esac`/
//! `}`/`)`, because bash makes the separator before a closer optional. A brace
//! glued into argument position (`echo {`, `echo }`, `echo x{`) or written behind
//! a keyword-shaped argument (`echo then {`) is word data and moves nothing.
//!
//! The arm-closer row is **opener-only** (task #801): no case shape writes `}`
//! behind an arm clause's `)` — an arm ends at `;;` — and a `}` written behind a
//! `)`-ending word is the compound-closer shape `closes` already reads, the gate
//! asymmetry the citation above is about.
//!
//! One predicate for **both** byte counters — the group scanner's walk
//! (`brace/block.rs::scan_brace_block`) and the cond-list walk
//! (`cond/boundary.rs`, `cond/boundary/gate.rs`) — built from the run rules and
//! the recognition table they already share, so a rule fixed at one granularity
//! cannot diverge at the other.

use crate::bytes::continuation::continuation_free_run;
use crate::keywords::{Keyword, body_keyword, clause_keyword, condition_opener, keyword_kind};

use super::prefix::{
    definer_at_run, group_at_run, last_cond_op, strip_prefix, strip_trailing_prefix,
};

/// Does the `{` at `brace` open a block on the run that starts at `run_start`?
pub(crate) fn opens(line: &[u8], run_start: usize, brace: usize) -> bool {
    clause_tail(line, run_start, brace)
        || run_opens(line, run_start, brace)
        || arm_closer(line, run_start, brace)
}

/// Does the `}` at `brace` close a block on the run that starts at `run_start`?
/// The row [`opens`] does not carry is the **closer behind a compound command**:
/// `{ { echo a; } }` and `{ ( echo A ) }` close at the brace written behind one,
/// with no separator between them.
pub(crate) fn closes(line: &[u8], run_start: usize, brace: usize) -> bool {
    clause_tail(line, run_start, brace)
        || compound_closer(line, run_start, brace)
        || run_opens(line, run_start, brace)
}

/// The run's own clause rows: an empty run, a run behind a cond operator, a
/// pipeline stage or an arith-`for` head, or a definer head written alone in it.
fn run_opens(line: &[u8], run_start: usize, brace: usize) -> bool {
    group_at_run(line, run_start, brace).is_some() || definer_at_run(line, run_start, brace)
}

/// The run's tail **is** a clause keyword, so the brace starts a clause. The
/// whole tail is read, not its last word: `echo then {` puts `then` in argument
/// position, where bash rejects the line, so a keyword-shaped argument must not
/// count — while `while :; do { …; }` does count, because the walk restarts the
/// run at every `;`/newline and the tail there *is* the keyword.
///
/// A condition opener **behind a cond operator** counts the same way (task
/// #858): behind `&&`/`||` the word is in command position (the place machine's
/// `&&`/`||` row, `keywords/position.rs::after`), so `true && if { …; }` starts
/// the clause exactly as a bare `if { …; }` does. The rule is the post-operator
/// segment read as a whole — `x && echo if {` stays word data, as `echo then {`
/// does — and opener-only: `then`/`else`/`do`/`elif` count only as a whole tail.
/// The `time [-p]` prefix is transparent on the segment too (`x && time if {`).
fn clause_tail(line: &[u8], run_start: usize, brace: usize) -> bool {
    let (tail, _) = run_tail(line, run_start, brace);
    body_keyword(tail) || clause_keyword(tail) || post_op_opener(tail)
}

/// The run's segment after its **last** `&&` / `||` (with a trailing `time [-p]`
/// prefix stripped, the transparency [`run_tail`] applies) **is** a condition
/// opener: `true && if`, `a && b || while`, `x && time if`. Last-operator wins,
/// mirroring [`super::prefix::last_cond_op`] (a quoted `&&` inside the run can
/// fool the byte scan, as it can there — the existing accepted risk).
fn post_op_opener(tail: &[u8]) -> bool {
    last_cond_op(tail).is_some_and(|end| {
        // The segment starts behind the operator's own whitespace, so trim
        // before the prefix strip (the `group_at_run` body is trimmed first).
        condition_opener(strip_prefix(tail.get(end..).unwrap_or(b"").trim_ascii()))
    })
}

/// The run's last word is a **case clause's glued `)`** — `case x in x) { …; }`
/// — so the brace starts the arm's body command and opens its group (task #801):
/// the place machine reads the same byte as a command restart
/// (`keywords/position.rs::after`), and the byte counter now agrees (LESSONS: "A
/// word-list rule lives at **two granularities**"). Opener-only — `closes` keeps
/// its own rows, an arm ending at `;;` never writes a `}` behind the clause.
fn arm_closer(line: &[u8], run_start: usize, brace: usize) -> bool {
    let (tail, _) = run_tail(line, run_start, brace);
    let word = last_word(tail);
    word.ends_with(b")") && !definer_pair(word) && !word.starts_with(b"((")
}

/// The word's final `)` is a **definer's pair** (`f()`, `function f()`): the byte
/// in front of it is the name word's `(` and the byte in front of that `(` is a
/// word byte — the byte mirror of `parse/subshell_block/closing.rs::closes_at`,
/// read off the tail's own bytes (the tail is always a subslice of `line`). A
/// whole-definer run is already open through [`run_opens`], but a *rejected*
/// definer shape (`echo f() {`, `f'oo'() {`) keeps its reading, so the row must
/// not fire on it.
fn definer_pair(word: &[u8]) -> bool {
    let open = word.len().checked_sub(2).and_then(|p| word.get(p));
    let name = word.len().checked_sub(3).and_then(|p| word.get(p));
    open == Some(&b'(') && name.is_some_and(|b| !b.is_ascii_whitespace())
}

/// The word in front of the brace is a **compound command's closer** — the set
/// `crate::parse::semi::preceded::CLOSERS` reads at the token layer, so the byte
/// counter and the block builders cannot disagree about what may precede a
/// closer without a separator. A subshell's `)` is not a keyword word, so its
/// row reads the tail's own word ({`( echo A )`}).
fn compound_closer(line: &[u8], run_start: usize, brace: usize) -> bool {
    let (tail, end) = run_tail(line, run_start, brace);
    let word = last_word(tail);
    matches!(word, b")") || matches!(keyword_kind(word, line, end), Some(Keyword::Closes(_)))
}

/// The run's text — both ends trimmed, its trailing `time [-p]` prefix words
/// removed (the transparency [`strip_trailing_prefix`] gives on the cond side,
/// so a brace behind a prefix run is judged on the clause the prefix's statement
/// is in) — and the offset just past its last byte in `line`, the pair the
/// recognition table's quote gate reads (`crate::keywords::keyword_kind`).
///
/// bash removed every `\<newline>` pair **before tokenizing**, so the run is read
/// without them (task #765): the pair at the run's end carries its own newline, so
/// the fold drops it whole and the tail stays a slice of `line` — [`head`] keeps
/// the offset true when a pair stood at the run's front.
fn run_tail(line: &[u8], run_start: usize, brace: usize) -> (&[u8], usize) {
    let raw = line.get(run_start..brace).unwrap_or(b"");
    let (raw, head) = continuation_free_run(raw, run_start, None);
    let base = head + (raw.len() - raw.trim_ascii_start().len());
    let tail = strip_trailing_prefix(raw.trim_ascii());
    (tail, base + tail.len())
}

/// The tail's **last word**: cut at whitespace, the reading a closer row needs
/// where the tail carries a compound command's own body (`( echo A )`).
fn last_word(tail: &[u8]) -> &[u8] {
    let cut = tail.len()
        - tail
            .iter()
            .rev()
            .take_while(|b| !b.is_ascii_whitespace())
            .count();
    tail.get(cut..).unwrap_or(b"")
}

#[cfg(test)]
mod tests;
