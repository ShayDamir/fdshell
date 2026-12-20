// mutants: -C --lib -- -E 'test(/^bytes::/)'

//! The `\<newline>` pair bash removes **before tokenizing**, read at the edges of
//! a keyword word (task #573) and folded out of the word whole (task #765). Such
//! a pair can never be word bytes, so the recognition surfaces fold it away before
//! they match a row — see LESSONS: "A `\`+newline pair is joined before
//! tokenization".

use alloc::borrow::Cow;
use alloc::vec::Vec;

use super::{ESCAPE, LINE_BREAK, QUOTE, SQUOTE};

/// The pair itself.
const CONTINUATION: &[u8] = b"\\\n";

/// The pair's `\` alone — all that is left of it when the newline that closes the
/// pair is not part of the word (see [`continuation_free`]'s `after`).
const CONTINUATION_HEAD: &[u8] = b"\\";

/// The text of one execution unit trimmed the way the pair rule asks: leading and
/// trailing whitespace off — **except** the newline that closes a trailing
/// `\<newline>` pair, which is the pair's tail rather than padding and has to
/// reach the tokenizer whole for the fold to drop it (task #766). A trim that ate
/// it would leave a bare `\`, which is bash's end-of-**input** shape (a literal
/// backslash) and is byte-identical to the join, so no site downstream of the trim
/// can tell the two apart.
///
/// The predicate reads the pair's own tail off the raw slice, and the slice it is
/// handed never ends on a break the scan did not consume as a pair's tail: the
/// walk stops at a plain break, so that break sits outside `start..i`
/// ([`crate::scan::advance`]), and the REPL accumulates a line only while it ends
/// trailing-open, which for a line ending in `\` means an odd run. So a `\` right
/// before the tail's break is the pair's head — `a\\` + newline (an escaped
/// backslash, then a plain break) is never handed over, while `a\\\<newline>` (an
/// odd run whose last pair is the continuation) is. Whitespace **behind** the pair
/// is still padding and is dropped with it.
pub(crate) fn trim_pair_aware(raw: &[u8]) -> &[u8] {
    let head = raw.trim_ascii_start();
    let tail = head.trim_ascii_end();
    let keeps = tail.ends_with(CONTINUATION_HEAD) && head.get(tail.len()) == Some(&LINE_BREAK);
    head.get(..tail.len() + usize::from(keeps)).unwrap_or(tail)
}

/// The word as bash reads it at a **keyword** boundary: every `\<newline>` pair at
/// its edges removed, because bash removed every pair before tokenizing. `after`
/// is the byte that follows the word, which the two readers of the rule each hold:
///
/// - the **scan** reader's word is a trimmed run, so a trailing pair's newline has
///   been eaten by the trim and the word ends in the pair's `\` alone — `after ==
///   Some(LINE_BREAK)` says the line break is right there, and that `\` goes too
///   (`done\` + line break is `done`, while `done\` at end of input is not: bash
///   reports a syntax error there);
/// - the **token** reader's word carries the pair verbatim, so the pair strips are
///   all it needs; a `\` at the end of the **span** it holds is the pair's head,
///   with the line break just outside ([`continuation_free_span`]).
///
/// Idempotent and invisible to a clean word: every row without a pair is untouched.
pub(crate) fn continuation_free(word: &[u8], after: Option<u8>) -> &[u8] {
    let mut word = word;
    while let Some(rest) = word.strip_prefix(CONTINUATION) {
        word = rest;
    }
    while let Some(rest) = word.strip_suffix(CONTINUATION) {
        word = rest;
    }
    if after == Some(LINE_BREAK) {
        word = word.strip_suffix(CONTINUATION_HEAD).unwrap_or(word);
    }
    word
}

/// The **token** reader's fold: a word whose text ends in `\` holds the pair's
/// head, the line break that closes the pair sitting outside the span the reader
/// was handed. Where the script has no such break — a `\` at end of input — the
/// scan, which reads the whole script, has refused the block already, so no
/// builder reaches this.
pub(crate) fn continuation_free_span(word: &[u8]) -> &[u8] {
    continuation_free(word, Some(LINE_BREAK))
}

/// The scan reader's fold of a **run**, with the offset its first byte lands on
/// in the line: the leading pairs the fold drops are counted, so a caller that
/// measures an offset into the folded text — a run's tail end, a definer body's
/// base — stays true in `line` (task #765).
pub(crate) fn continuation_free_run(run: &[u8], at: usize, after: Option<u8>) -> (&[u8], usize) {
    let mut head = at;
    let mut rest = run;
    while let Some(stripped) = rest.strip_prefix(CONTINUATION) {
        rest = stripped;
        head += CONTINUATION.len();
    }
    (continuation_free(rest, after), head)
}

/// The length of the `\<newline>` pairs at the very start of `part` — the bytes
/// bash removed before tokenizing, so a run's **first word** starts behind them
/// and every seed offset a caller measures counts them (task #765).
///
/// Whitespace is **not** skipped: the callers that hand an untrimmed tail own
/// that, and a word that opens with whitespace has no pair to skip. `ScanState`'s
/// pair arm ([`crate::scan::advance`]) already keeps the word state neutral
/// across the pair, so this is the read-side twin of that rule.
pub(crate) fn pair_head(part: &[u8]) -> usize {
    let mut head = 0;
    while part.get(head..head + CONTINUATION.len()) == Some(CONTINUATION) {
        head += CONTINUATION.len();
    }
    head
}

/// The **full** fold (task #765): every bare `\<newline>` pair in the word
/// dropped, not only the ones at its edges — bash removed them all before
/// tokenizing, so `d\<newline>one` **is** `done` and `done\<newline>>f` is
/// `done>f`.
///
/// A pair inside a `'…'` span is literal and stays (POSIX §2.2.3: a plain span
/// has no escape pair), while inside `"` and bare it drops; an escape pair `\X`
/// of any other kind is word content and stays verbatim, which is what keeps
/// bash's rc-2 guards (`done\ `, `done\\`, a `done\` at end of input) syntax
/// errors. The dangling-`\` rule carries over through `after`.
///
/// A word carrying no `\` at all is handed back **borrowed**: the fold allocates
/// only for the words it changes, so it stays invisible to clean words and is
/// idempotent on them.
pub(crate) fn continuations_folded<'a>(word: &'a [u8], after: Option<u8>) -> Cow<'a, [u8]> {
    if !word.contains(&ESCAPE) {
        return Cow::Borrowed(word);
    }
    let edges = continuation_free(word, after);
    match pairs_dropped(edges) {
        Some(folded) => Cow::Owned(folded),
        None => Cow::Borrowed(edges),
    }
}

/// `word` without its interior bare `\<newline>` pairs, `None` when it carries
/// none. The quote walk is what says a pair is bare — a `'…'` span keeps it —
/// and an escape pair `\X` of another kind is consumed together as word content.
fn pairs_dropped(word: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut dropped = false;
    let (mut single, mut double) = (false, false);
    let mut i = 0;
    while let Some(&b) = word.get(i) {
        if b == ESCAPE && !single {
            match word.get(i + 1) {
                Some(&LINE_BREAK) => {
                    dropped = true;
                    i += 2;
                    continue;
                }
                Some(&n) => {
                    out.push(ESCAPE);
                    out.push(n);
                    i += 2;
                    continue;
                }
                None => {
                    out.push(ESCAPE);
                    i += 1;
                    continue;
                }
            }
        }
        if b == SQUOTE && !double {
            single = !single;
        } else if b == QUOTE && !single {
            double = !double;
        }
        out.push(b);
        i += 1;
    }
    dropped.then_some(out)
}

#[cfg(test)]
mod tests;
