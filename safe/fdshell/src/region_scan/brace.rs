// mutants: -C --lib -- -E 'test(/^region_scan::/)'

use alloc::vec::Vec;

use crate::bytes::{QUOTE, SQUOTE, escape_applies};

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
    let (body, consumed, closed) = scan_core(line, start, &mut Vec::new());
    (body, consumed, closed)
}

/// [`scan_brace`] plus the **stripped-body** offsets of the quote pairs that
/// contributed no byte (`""`, `''`), under the same "contributed nothing"
/// rule as the tokenizer's `State::close_span` (task #321): the outer
/// tokenizer never sees a pair nested in the body, so the span is produced
/// here instead (task #571).
pub(crate) fn scan_brace_spans(line: &[u8], start: usize) -> (Vec<u8>, usize, bool, Vec<usize>) {
    let mut spans = Vec::new();
    let (body, consumed, closed) = scan_core(line, start, &mut spans);
    (body, consumed, closed, spans)
}

/// The walk both forms share; `spans` collects the empty pairs' body offsets
/// (`scan_brace` passes a throwaway `Vec`, which allocates nothing until a
/// push never comes).
fn scan_core(line: &[u8], start: usize, spans: &mut Vec<usize>) -> (Vec<u8>, usize, bool) {
    let mut body = Vec::new();
    let mut depth: u32 = 0;
    let mut in_quotes = false;
    let mut in_single = false;
    let mut ansi = false;
    let mut dollar = false;
    let mut open_quote: Option<(usize, usize)> = None;
    let mut i = start.saturating_add(2); // just past `${`
    while let Some(&c) = line.get(i) {
        i += 1;
        let opened = dollar;
        // The span bit is implied here, exactly as in `scan_backtick` (a `$`
        // inside a span is never followed by a span-*opening* `'`), so only the
        // double-quote state is stated (CATCHING_MUTANTS rule 3); the pin is
        // `tests::only_the_dollar_trigger_makes_a_span_escape_aware`.
        dollar = c == b'$' && !in_quotes;
        if escape_applies(in_single, ansi, c) {
            let Some(&escaped) = line.get(i) else { break };
            i += 1;
            body.push(b'\\');
            body.push(escaped);
            continue;
        }
        if c == QUOTE && !in_single {
            in_quotes = !in_quotes;
            if in_quotes {
                open_quote = Some((i - 1 - start, body.len()));
            } else {
                empty_pair(spans, open_quote, body.len());
                open_quote = None;
            }
            continue;
        }
        if c == SQUOTE && !in_quotes {
            in_single = !in_single;
            ansi = if in_single { opened } else { false };
            if in_single {
                open_quote = Some((i - 1 - start, body.len()));
            } else {
                empty_pair(spans, open_quote, body.len());
                open_quote = None;
            }
            continue;
        }
        if in_quotes || in_single {
            body.push(c);
            continue;
        }
        if c == b'{' || c == b'(' {
            depth = depth.saturating_add(1);
            body.push(c);
            continue;
        }
        if c == b'}' && depth == 0 {
            return (body, i - start, true);
        }
        if c == b'}' || c == b')' {
            depth = depth.saturating_sub(1);
        }
        body.push(c);
    }
    match open_quote {
        Some((at, len)) => {
            body.truncate(len);
            (body, at, false)
        }
        None => (body, line.len().saturating_sub(start), false),
    }
}

/// Index just past the `}` that closes the `${ … }` region at `start` (the
/// index of the `$`), or `None` when the region does not close — the caller
/// then falls back to byte-at-a-time scanning.
pub(crate) fn scan_brace_at(line: &[u8], start: usize) -> Option<usize> {
    let (_, consumed, closed) = scan_brace(line, start);
    closed.then_some(start + consumed)
}

/// A closing pair whose body had not grown since the opening quote recorded
/// no byte: its body offset goes into `spans` — the tokenizer's zero-byte
/// span rule (task #321), in the stripped-body coordinates (task #571). An
/// unterminated scan truncates at the open quote's length, and every recorded
/// offset is at or below it, so nothing needs filtering after the fact.
fn empty_pair(spans: &mut Vec<usize>, open: Option<(usize, usize)>, len: usize) {
    if open.is_some_and(|(_, at)| at == len) {
        spans.push(len);
    }
}
