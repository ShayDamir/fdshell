// mutants: --test-lib

use alloc::vec::Vec;

use crate::bytes::{QUOTE, SQUOTE, escape_applies};

/// The walk both forms share; `spans` collects the empty pairs' body offsets,
/// `intervals` the closed pairs' ranges and `ansi_intervals` the closed
/// `$'…'` pairs' ranges, a close-ordered subset of `intervals` starting at
/// the `'` after the `$` (task #878). `scan_brace` passes throwaway `Vec`s,
/// which allocate nothing until a push comes.
pub(super) fn scan_core(
    line: &[u8],
    start: usize,
    spans: &mut Vec<usize>,
    intervals: &mut Vec<(usize, usize)>,
    ansi_intervals: &mut Vec<(usize, usize)>,
) -> (Vec<u8>, usize, bool) {
    let mut body = Vec::new();
    let mut depth: u32 = 0;
    let mut in_quotes = false;
    let mut in_single = false;
    let mut ansi = false;
    let mut dollar = false;
    // (raw offset, body length, is-ANSI-C) of the open quote, if any.
    let mut open_quote: Option<(usize, usize, bool)> = None;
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
                open_quote = Some((i - 1 - start, body.len(), false));
            } else {
                close_quote(spans, intervals, ansi_intervals, open_quote, body.len());
                open_quote = None;
            }
            continue;
        }
        if c == SQUOTE && !in_quotes {
            in_single = !in_single;
            ansi = if in_single { opened } else { false };
            if in_single {
                open_quote = Some((i - 1 - start, body.len(), opened));
            } else {
                close_quote(spans, intervals, ansi_intervals, open_quote, body.len());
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
        Some((at, len, _)) => {
            body.truncate(len);
            (body, at, false)
        }
        None => (body, line.len().saturating_sub(start), false),
    }
}

/// A quote pair just closed at body length `len`: its `(open, len)` range
/// goes into `intervals` — the inner region's stripped-body coordinates
/// (task #796), recorded for every closed pair, empty ones included, so the
/// enclosing tokenizer can mark the resume after it. A pair whose body had
/// not grown since the opening quote additionally records its body offset
/// into `spans` — the tokenizer's zero-byte span rule (task #321), in the
/// stripped-body coordinates (task #571). A `$'…'` pair additionally records
/// its range into `ansi_intervals` (task #878), so the enclosing tokenizer
/// can decode it instead of pushing its bytes verbatim. An unterminated scan
/// truncates at the open quote's length, and every recorded offset is at or
/// below it, so nothing needs filtering after the fact.
fn close_quote(
    spans: &mut Vec<usize>,
    intervals: &mut Vec<(usize, usize)>,
    ansi_intervals: &mut Vec<(usize, usize)>,
    open: Option<(usize, usize, bool)>,
    len: usize,
) {
    let Some((_, at, ansi)) = open else { return };
    if at == len {
        spans.push(len);
    }
    intervals.push((at, len));
    if ansi {
        ansi_intervals.push((at, len));
    }
}
