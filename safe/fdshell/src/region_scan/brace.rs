// mutants: --test-lib

use alloc::vec::Vec;

mod core;

/// `scan_brace_spans`'s answer: the body, the raw byte count, whether the
/// region closed, the empty pairs' offsets, the closed pairs' ranges, and
/// the closed `$'…'` pairs' ranges (a close-ordered subset of the pairs'
/// ranges, starting at the `'` after the `$`; task #878).
pub(crate) type BraceSpans = (
    Vec<u8>,
    usize,
    bool,
    Vec<usize>,
    Vec<(usize, usize)>,
    Vec<(usize, usize)>,
);

/// Scan a `${ … }` region in `line`; `start` is the index of the `$`. Returns
/// the body text (the `${` prefix excluded, quotes dropped), the number of raw
/// bytes consumed from `start` (the closing `}` included), and whether the
/// region closed.
///
/// An escape pair `\X` shields the next byte and is kept in the body, so an
/// escaped `}`, `)` or quote never counts. Brace and paren depths are counted
/// together, so a `}` inside a nested `${ … }` or inside a `$( … )` region is
/// data and only the `}` that closes both depths ends the region. A `"`
/// toggles the quote state and is dropped from the body: a quote is a marker,
/// not content, because the substitution pass takes the braced content
/// verbatim. A `'…'` span is one opaque literal (task #141): its `}`/`)`/`"`
/// are data, its backslash shields nothing, and its quote bytes are dropped
/// like a `"`'s. A quote left unpaired at the end of the line belongs to the
/// *enclosing* region: the scan stops before it, so the enclosing quote can
/// close and the unterminated `${ … }` stays literal text.
pub(crate) fn scan_brace(line: &[u8], start: usize) -> (Vec<u8>, usize, bool) {
    let (body, consumed, closed) = core::scan_core(
        line,
        start,
        &mut Vec::new(),
        &mut Vec::new(),
        &mut Vec::new(),
    );
    (body, consumed, closed)
}

/// [`scan_brace`] plus the **stripped-body** offsets of the quote pairs that
/// contributed no byte (`""`, `''`), under the same "contributed nothing"
/// rule as the tokenizer's `State::close_span` (task #321): the outer
/// tokenizer never sees a pair nested in the body, so the span is produced
/// here instead (task #571), and the stripped-body `(start, end)` range of
/// every *closed* inner quote pair (task #796: the enclosing tokenizer
/// pushes the body segment-wise, so an inner region keeps its boundary in
/// the word mask), plus the ranges of the closed `$'…'` pairs among them
/// (task #878, so the enclosing tokenizer decodes them instead of pushing
/// their bytes verbatim). A pair left unpaired truncates the body and
/// records no interval of either kind, exactly as it records no span.
pub(crate) fn scan_brace_spans(line: &[u8], start: usize) -> BraceSpans {
    let mut spans = Vec::new();
    let mut intervals = Vec::new();
    let mut ansi_intervals = Vec::new();
    let (body, consumed, closed) =
        core::scan_core(line, start, &mut spans, &mut intervals, &mut ansi_intervals);
    (body, consumed, closed, spans, intervals, ansi_intervals)
}

/// Index just past the `}` that closes the `${ … }` region at `start` (the
/// index of the `$`), or `None` when the region does not close — the caller
/// then falls back to byte-at-a-time scanning.
pub(crate) fn scan_brace_at(line: &[u8], start: usize) -> Option<usize> {
    let (_, consumed, closed) = scan_brace(line, start);
    closed.then_some(start + consumed)
}
