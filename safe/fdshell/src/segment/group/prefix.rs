// mutants: --test-lib

//! The run tests a `{` is judged by, with the `time [-p]` prefix made
//! transparent: a prefix is a statement prefix, never a word of its own, so a
//! group written behind one is the same group.

use crate::bytes::continuation::{continuation_free, continuation_free_run};
use crate::keywords::{definer_len, is_run_head, statement_prefix_len};

use super::stage::stage_at_run;

/// What the `{` at `brace` is, seen from the run that starts at `start` (the
/// byte after the last separator): `Some(true)` starts a new statement (the run
/// before it is empty), so the group is a block; `Some(false)` starts a cond
/// part mid-run (the run ends with `&&` / `||`) **or a pipeline stage** (the run
/// ends with the tokenizer's pipe byte, task #186), so the group's text is opaque
/// data inside the statement; `None` is command word data — a brace in an
/// argument position (`echo {`, `echo x{`) or glued to a word, as in bash.
///
/// Only the `Some(true)` arm flushes, and that is what makes the **stage** arm
/// foldable here ([`super::stage_at_run`] is its byte rule): a stage's text must
/// stay inside the run so the pipeline parser can split the stages, so the arm
/// answers opaque-mid-run and the caller skips the group whole.
///
/// A `time [-p]` prefix is transparent: `time { …; }` is a group statement and
/// `x && time { …; }` a group cond part, exactly like the unprefixed forms. So is
/// an arithmetic-`for` head written right in front of the brace (task #394): the
/// head is the whole run, and [`span_start`] pulls it into the span; behind a cond
/// operator it is the cond part's group, as [`trails_cond_head`] reads.
///
/// bash removed every `\<newline>` pair **before tokenizing**, so the run is read
/// without them (task #765): a run whose pair is all it holds is an **empty** run
/// (`{ echo a; \<NL>}` closes), and `true && \<NL>` is the cond part it always was.
pub(crate) fn group_at_run(line: &[u8], start: usize, brace: usize) -> Option<bool> {
    let raw = continuation_free(line.get(start..brace).unwrap_or(b""), None);
    let body = strip_prefix(raw.trim_ascii());
    if body.is_empty() || is_run_head(body) {
        Some(true)
    } else if ends_cond_op(body)
        || trails_cond_op(body)
        || trails_cond_head(body)
        || stage_at_run(line, start, brace)
    {
        Some(false)
    } else {
        None
    }
}

/// The span start of a group statement: the `{` at `brace`, or a statement
/// prefix (`time [-p]` and/or `!`) or an arithmetic-`for` head written alone
/// in the run before it (`time { …; }`, `! { …; }`,
/// `for ((i=0;i<2;i++)) { …; }`) — all must sit inside the span so the parse
/// hook that owns them sees one statement.
pub(super) fn span_start(line: &[u8], run_start: usize, brace: usize) -> usize {
    let raw = line.get(run_start..brace).unwrap_or(b"");
    let trimmed = raw.trim_ascii();
    if is_the_whole_run_a_prefix(trimmed) {
        return run_start + (raw.len() - raw.trim_ascii_start().len());
    }
    brace
}

/// The run that is nothing but a statement prefix: a whole statement-prefix
/// run (a prefix is a statement prefix, never a word of its own), or a whole
/// arithmetic-`for` head (task #394).
fn is_the_whole_run_a_prefix(trimmed: &[u8]) -> bool {
    statement_prefix_len(trimmed).is_some_and(|len| len == trimmed.len()) || is_run_head(trimmed)
}

/// The run's text with its statement-prefix run (`time [-p]` and/or `!`)
/// removed. [`super::depth`] reads the same transparency on the post-operator
/// segment (task #858), so a prefix written behind a cond operator is
/// stripped there too.
pub(super) fn strip_prefix(raw: &[u8]) -> &[u8] {
    statement_prefix_len(raw)
        .and_then(|p| raw.get(p..))
        .unwrap_or(raw)
        .trim_ascii()
}

/// The run ends with a cond operator: the group is a cond part.
fn ends_cond_op(body: &[u8]) -> bool {
    body.ends_with(b"&&") || body.ends_with(b"||")
}

/// `x && time`, `x || time -p`, `x && time time -p`: the prefix run trails a
/// cond operator, so the group behind it starts a cond part. The run is stripped
/// with the same rule [`strip_prefix`] uses on the statement side — a prefix is
/// transparent in every scorer of the run's first word, so a repeated prefix
/// cannot split the group (`x && time time -p { …; }`).
fn trails_cond_op(body: &[u8]) -> bool {
    ends_cond_op(strip_trailing_prefix(body))
}

/// `x && for ((i=0;i<2;i++)) { …; }`: the run's tail after its last `&&` / `||` is an
/// arithmetic-`for` head — the head is a statement prefix like the `time [-p]` prefix
/// [`trails_cond_op`] strips, so the group behind it starts the cond part (task #394).
fn trails_cond_head(body: &[u8]) -> bool {
    last_cond_op(body).is_some_and(|end| is_run_head(strip_prefix(body.get(end..).unwrap_or(b""))))
}

/// The `{` at `brace` opens a function definition's body: the run before it is
/// exactly the definer words (`f() {`, `function f {`, `function f() {`) with
/// only `(` `)` whitespace as filler (`function f ( ) {`, `f() ( ) {`), and it
/// is the whole run. `f ( ) {` (POSIX split parens) answers `false`: the
/// definer rule rejects it, and the cond layer must not hide its operators.
///
/// The definer is the `time [-p]` transparency's twin — its prefix sits in the
/// span, keeping the definition one statement — but it is deliberately *not*
/// folded into [`group_at_run`]: `Some(true)` there would flush the definer as
/// a statement before the brace and the definition would never be claimed.
/// The segment layer asks "may I flush what precedes the brace" (no), the cond
/// layer asks "is this brace's text opaque" (yes), so only
/// `cond/boundary::opens_group` consumes this rule (task #235).
pub(crate) fn definer_at_run(line: &[u8], start: usize, brace: usize) -> bool {
    let raw = line.get(start..brace).unwrap_or(b"");
    // bash removed every `\<newline>` pair before tokenizing, so the definer run
    // is read without them and the base stays the folded text's own first byte
    // (task #765).
    let (raw, head) = continuation_free_run(raw, start, None);
    let body = raw.trim_ascii();
    // The definer gate walks `line` from the run text's first byte, so the
    // trimmed body is measured from its own start (`span_start`'s pattern).
    let base = head + (raw.len() - raw.trim_ascii_start().len());
    opens_definer(body, line, base) || trails_definer(body, line, base)
}

/// The run text is the definer words plus `(`/`)`/whitespace filler and
/// nothing else. An empty run is not a definer (`definer_len(b"")` is `None`),
/// so a plain `{ …; }` keeps [`group_at_run`]'s answer. A *word* filler
/// (`f() echo { a && b; }`) never joins a definer run: bash rejects it with a
/// syntax error and fdshell keeps that error visible.
fn opens_definer(text: &[u8], line: &[u8], start: usize) -> bool {
    definer_len(text, line, start)
        .is_some_and(|len| text.get(len..).unwrap_or(b"").iter().all(filler))
}

/// Filler bytes allowed behind the definer words, permissive exactly as far
/// as the parse layer goes (`f() ( ) { … }` is accepted there, LESSONS "Byte-
/// level definer words must be the tokenizer's tokens").
fn filler(b: &u8) -> bool {
    matches!(b, b'(' | b')') || b.is_ascii_whitespace()
}

/// `true && f()`, `false || function f`: the run's tail after its last `&&` /
/// `||` is a definer run — the mid-run twin of [`trails_cond_op`]'s
/// `x && time { …; }`. The definer's quote gate (task #247) rides on
/// [`definer_len`], so a quoted definer word is word data here too.
fn trails_definer(text: &[u8], line: &[u8], start: usize) -> bool {
    last_cond_op(text)
        .is_some_and(|end| opens_definer(text.get(end..).unwrap_or(b""), line, start + end))
}

/// The byte just past the run's last `&&` / `||`, `None` when it has none.
/// [`super::depth`] reads the same last-operator split on the clause side
/// (task #858), so the post-operator segment is one rule, not two scans.
pub(super) fn last_cond_op(text: &[u8]) -> Option<usize> {
    (0..text.len())
        .rfind(|&p| matches!(text.get(p..p + 2), Some(b"&&") | Some(b"||")))
        .map(|p| p + 2)
}

/// `body` without its trailing statement-prefix words — `time` / `-p` and
/// standalone `!` (the whitespace between them goes with the words).
/// [`super::depth`] reads the same transparency on the clause side, so a
/// brace written behind a prefix run is judged on the clause the prefix's
/// own statement is in.
pub(super) fn strip_trailing_prefix(body: &[u8]) -> &[u8] {
    let mut rest = body.trim_ascii_end();
    while let Some(shorter) = rest
        .strip_suffix(b"-p")
        .or_else(|| rest.strip_suffix(b"time"))
        .or_else(|| trailing_bang(rest))
    {
        rest = shorter.trim_ascii_end();
    }
    rest
}

/// A trailing standalone `!` (`x && !`): the `!` itself, when the byte
/// before it is whitespace (or there is none) — a glued `echo!` is word
/// data, not a prefix.
fn trailing_bang(rest: &[u8]) -> Option<&[u8]> {
    rest.strip_suffix(b"!")
        .filter(|before| before.last().is_none_or(|b| b.is_ascii_whitespace()))
}

#[cfg(test)]
mod tests;
