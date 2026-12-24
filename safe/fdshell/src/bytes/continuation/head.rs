// mutants: -C --lib -- -E 'test(/^bytes::/)'

//! The leading reads of a run: the pairs at its front and the gap before
//! its first word (tasks #765, #816).

use super::CONTINUATION;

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

/// The length of the **leading gap** of `part`: whitespace runs and
/// `\<newline>` pairs interleaved, in any order — the bytes before a run's
/// first word (task #816). bash removed every pair before tokenizing, so
/// a pair behind whitespace inside a run is no more a word byte than one
/// at the run's head ([`pair_head`], which stops at the first whitespace
/// and so missed it). The first word starts at `part[leading_gap(part)..]`;
/// every offset a caller measures from the gap stays raw.
pub(crate) fn leading_gap(part: &[u8]) -> usize {
    let mut i = 0;
    loop {
        let head = pair_head(part.get(i..).unwrap_or(b""));
        i += head;
        let ws = part
            .get(i..)
            .unwrap_or(b"")
            .iter()
            .take_while(|b| b.is_ascii_whitespace())
            .count();
        i += ws;
        if head == 0 && ws == 0 {
            return i;
        }
    }
}

/// The leading gap of a text read at a **cursor** (task #816): pairs, with
/// a whitespace run skipped only when a pair follows it — a bare leading
/// whitespace run is the cursor's own business (the caller advances past
/// it), so ` while` has gap `0` while `  \<newline>while` and
/// `\<newline>  \<newline>while` have the whole gap. The first word starts
/// at `part[leading_pair_gap(part)..]`.
pub(crate) fn leading_pair_gap(part: &[u8]) -> usize {
    let mut i = 0;
    loop {
        let head = pair_head(part.get(i..).unwrap_or(b""));
        i += head;
        let ws = part
            .get(i..)
            .unwrap_or(b"")
            .iter()
            .take_while(|b| b.is_ascii_whitespace())
            .count();
        if ws == 0 || pair_head(part.get(i + ws..).unwrap_or(b"")) == 0 {
            return i;
        }
        i += ws;
    }
}
