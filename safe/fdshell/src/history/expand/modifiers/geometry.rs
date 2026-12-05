// mutants: -C --lib -- -E 'test(/^history::expand::modifiers::/)'

//! The geometry steps: a cut on the **last** occurrence of one byte, measured against bash
//! 5.3.20 on this host (2026-12-05). `:h`/`:r` keep what precedes it, `:t` keeps what follows,
//! and `:e` keeps the byte itself — `!1:1:e` answered `.txt`, dot and all, where `!1:1:t`
//! answered `beta.gamma.txt` with no slash. A text with nothing to cut answers whole, which is
//! what every measured no-slash `:h` and no-dot `:r` row did (`!1:2:h`, `!1:2:t`, `!1:2:r`,
//! `!1:2:e` each answered plain `extra`).

use alloc::vec::Vec;

/// Keep what precedes the last `at`; with no `at` in the text the step is a no-op, which is
/// what the measured cut-with-nothing rows answered.
pub(super) fn cut(text: &mut Vec<u8>, at: u8) {
    let Some(last) = last_at(text, at) else {
        return;
    };
    *text = text.get(..last).unwrap_or(b"").to_vec();
}

/// Keep what follows the last `at`, the byte itself excluded (`:t`).
pub(super) fn cut_after(text: &mut Vec<u8>, at: u8) {
    let Some(from) = last_at(text, at).and_then(|last| last.checked_add(1)) else {
        return;
    };
    *text = text.get(from..).unwrap_or(b"").to_vec();
}

/// Keep the last `at` and everything after it — the extension keeps its dot (`:e`).
pub(super) fn cut_from(text: &mut Vec<u8>, at: u8) {
    let Some(last) = last_at(text, at) else {
        return;
    };
    *text = text.get(last..).unwrap_or(b"").to_vec();
}

/// The byte of the last `at` in the text; `None` is the no-cut case.
fn last_at(text: &[u8], at: u8) -> Option<usize> {
    text.iter().rposition(|b| *b == at)
}

#[cfg(test)]
mod tests;
