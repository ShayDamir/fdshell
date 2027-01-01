use alloc::vec::Vec;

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
pub(super) fn close_quote(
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
