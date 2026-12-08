// mutants: -C --lib -- -E 'test(/^segment::/)'

//! The **pipeline-stage** arm of the command-position rule (task #292): the
//! word that follows a `|` is in command position, so a keyword there opens a
//! block which is a whole stage — `echo a | while :; do echo b; break; done`.
//! The rule is the fourth arm of the classification the run tests express, and
//! task #186 folded it into [`super::group_at_run`] as that function's
//! `Some(false)` answer: only the run-start arm flushes, and a stage's text must
//! stay inside the run so the pipeline parser can split the stages. [`command_at_run`]
//! is the scorer the cond layer asks, so it carries the arm too.
//!
//! The `{ …; }` group joined the arm with the fold (task #186:
//! `echo a | { echo b; }` runs the group in the stage's fork, as bash does), so
//! the brace scorer `cond/boundary::opens_group` — which asks
//! [`super::group_at_run`] and [`super::definer_at_run`] — now counts the stage
//! brace, and the `}` closes *this* brace instead of reporting task #467's stray.

use crate::parse::pipeline_pipe;

use super::group_at_run;

/// The word at `word` opens a **pipeline stage** of the run that starts at
/// `start`: the run text before it ends with the tokenizer's pipe byte. The
/// byte test is [`pipeline_pipe`] — the ONE pipeline-pipe rule, the tokenizer's
/// pipe token on raw bytes — so a quoted `"|"`, an escaped `\|` and the `|`
/// absorbed into a `>`-terminated operator word (`>|`, `&>|`, `%>|`) stay word
/// data, exactly as the token layer reads them (LESSONS: the byte-level and
/// token-level rules must agree). A `|` whose twin makes the pair a cond
/// operator (`||`) is the cond-part rule's own (`segment/block/midrun.rs`).
pub(crate) fn stage_at_run(line: &[u8], start: usize, word: usize) -> bool {
    let run = line.get(start..word).unwrap_or(b"").trim_ascii_end();
    match run.len().checked_sub(1) {
        Some(k) if run.get(k) == Some(&b'|') => {
            let pipe = start + k;
            let alone = pipe
                .checked_sub(1)
                .is_none_or(|p| line.get(p) != Some(&b'|'));
            alone && pipeline_pipe(line, pipe)
        }
        _ => false,
    }
}

/// A word in **command position** on the run that starts at `start`: a run
/// start, a cond part, or a pipeline stage. This is the scorer the cond layer
/// asks (one call, one rule for all three arms); the brace scorer
/// `cond/boundary::opens_group` asks [`group_at_run`] — which carries this arm
/// since task #186 — plus [`super::definer_at_run`].
pub(crate) fn command_at_run(line: &[u8], start: usize, word: usize) -> bool {
    group_at_run(line, start, word).is_some() || stage_at_run(line, start, word)
}

#[cfg(test)]
mod tests;
