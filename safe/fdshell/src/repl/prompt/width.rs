// mutants: --include-test fdshell --include-test repl

//! The display width of a rendered prompt, summed from the record epic #197
//! produces and epic #198 reads (D-620-1 in `render.rs`: **kinds preserved,
//! bytes final**) — so what reaches this module is the **rendered** record,
//! whose value runs already hold the provider answers and whose literal runs
//! already hold the expanded bytes. Two rules sum it: a `NonPrinting` run (a
//! matched `\[`…`\]` region) contributes **0**, every other run contributes the
//! printed width of its bytes; and a `Value` run counts its final bytes exactly
//! like a visible one, because those bytes are the provider's answer
//! (`tests.rs::a_value_run_counts_its_final_bytes`).
//!
//! Inside a counted run, **SGR/CSI escape sequences contribute 0** — starship
//! sends raw ANSI with no `\[`…`\]` delimiters under `STARSHIP_SHELL=fdshell`,
//! and starship issue #7435 is exactly this defect class for the non-SGR CSI
//! `\x1b[K` (measured against bash 5.3.9 on 2026-11-23: bash counts such a
//! sequence byte by byte — README records the divergence, and every row of the
//! escape section pins fdshell's own answer). The grammar is ECMA-48 exactly:
//! after the ESC, one byte of the 0x40–0x5F band (the CSI introducer `[`),
//! then bytes of the 0x20–0x3F band (parameters and intermediates — `<`, `=`,
//! `>`, `?` and the digits share it), then a final byte 0x40–0x7E ends the
//! sequence; SGR is then just the CSI whose final byte is `m`. A second ESC
//! always starts a **new** sequence (ECMA-48: ESC cancels the incomplete
//! sequence it lands in — `tests.rs::an_incomplete_csi_cut_short_by_an_esc_is_measured_first`);
//! an ESC at the end of the input contributes 0 (nothing follows it). OSC/SOS/
//! PM/APC string sequences need a terminator state and are out of v1 per the
//! epic's decision 9 (the rule for unknown sequences belongs to #641); no row
//! here claims an OSC answer.
//!
//! The two tables (in `table.rs`) are the **minimal** ones the epic's decision
//! 1 asks for (no new dependency — the crate is `no_std`): each is sorted and
//! non-adjacent,
//! and every range boundary is pinned by a test row — a range with no boundary
//! row is a mutant source, so the list stays exactly as large as the rows that
//! kill it (combining Mn/Me → 0, East Asian Wide/Fullwidth → 2, everything
//! else 1, which is also the answer for supplementary-plane codepoints the
//! table does not list). Bytes outside the tables — ASCII, Latin-1 arriving as
//! valid UTF-8 or as a raw high byte from an octal/hex decode, control bytes
//! including a decoded NUL — count as one column per byte: the byte-fallback
//! rule, which is also the C/POSIX-locale behaviour bash measures (rows 2, 18
//! and 19 measured 2026-11-23: bash agrees). A well-formed multibyte sequence
//! is decoded before the tables; a byte that is not part of one contributes its
//! own column, which is why no answer here is routed through a lossy UTF-8
//! decode (STYLE §6.7, LESSONS: "Display on ShortCStr is correct for
//! user-facing error messages; forbidden for data paths").
//!
//! Out of scope, per the epic: full UAX#29 grapheme clustering (ZWJ emoji,
//! regional indicators — the README's accepted divergence), the locale, the
//! cursor unit (decision 2: the tables answer per codepoint; #642 owns cursor
//! movement), and everything a hook prints — bytes a `PROMPT_COMMAND` printed
//! are never part of the record, so they are never counted, while a `$( … )`
//! in `PS1` counts because it lands **in** the record (the split #199
//! implements; the counts-today half is pinned by the golden row in
//! `tests/repl.rs`).

use crate::repl::prompt::segment::{Segment, SegmentKind};
use table::{COMBINING, WIDE};

mod table;

const ESC: u8 = 0x1b;

/// The width a rendered prompt occupies: NonPrinting runs contribute 0, every
/// other run contributes the printed width of its (final) bytes. The walk is
/// infallible, so this answers `usize` straight (STYLE §4.12).
pub(crate) fn display_width(record: &[Segment]) -> usize {
    record
        .iter()
        .filter(|run| run.kind != SegmentKind::NonPrinting)
        .map(|run| unit_width(&run.bytes))
        .sum()
}

/// Count one run's bytes: escape sequences first (they contribute 0), then
/// well-formed codepoints through the two tables, then one column per byte.
/// Also the editor's per-key-unit answer (task #642 calls it through
/// `pub(crate)`): one codepoint's bytes, or the one byte the byte-fallback rule
/// answered, go through the same walk, so the prompt's width and the buffer's
/// cursor geometry cannot disagree.
pub(crate) fn unit_width(bytes: &[u8]) -> usize {
    let mut width = 0;
    let mut pos = 0;
    while let Some(&byte) = bytes.get(pos) {
        if byte == ESC {
            pos += escape_len(bytes, pos);
            continue;
        }
        match codepoint(bytes, pos) {
            Some((step, w)) => {
                width += w;
                pos += step;
            }
            None => {
                width += 1;
                pos += 1;
            }
        }
    }
    width
}

/// The bytes one escape sequence consumes from its ESC (all of them
/// contributing 0). A second ESC is not consumed: it starts its own sequence,
/// so the scan for the incomplete one simply ends where the ESC sits.
fn escape_len(bytes: &[u8], start: usize) -> usize {
    let mut pos = start + 1;
    // gamma-equivalent: literal.int_decrement on `0x40` -> `63`; invariant: the only byte 0x3F is in both bands, so it is consumed by the parameter step either way, and every byte below it answers the same; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(literal.int_decrement, reason = "the only byte 0x3F is in both bands, so it is consumed by the parameter step either way, and every byte below it answers the same", tag = "equivalent")]
    let lo = 0x40;
    let introducer = bytes.get(pos).is_some_and(|&b| (lo..=0x5F).contains(&b));
    if introducer {
        pos += 1;
    }
    while bytes.get(pos).is_some_and(|&b| (0x20..=0x3F).contains(&b)) {
        pos += 1;
    }
    // gamma-equivalent: literal.int_decrement on `0x40` -> `63`; invariant: a 0x3F byte reaching the final check would already have been consumed by the parameter loop, so the 0x40 lower bound is unreachable there; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(literal.int_decrement, reason = "a 0x3F byte reaching the final check would already have been consumed by the parameter loop, so the 0x40 lower bound is unreachable there", tag = "equivalent")]
    let lo = 0x40;
    let final_byte = bytes.get(pos).is_some_and(|&b| (lo..=0x7E).contains(&b));
    if final_byte {
        pos += 1;
    }
    pos - start
}

/// The width of one codepoint starting at `pos`: its table answer for a
/// well-formed sequence, `None` when the byte is not the start of one (the
/// byte-fallback rule counts it alone then). The accumulate step sums the shifted
/// lead and the masked tail with `+`: their bit ranges are disjoint — the left
/// side's six lowest bits are zero, the right side lives in exactly those six — so
/// the sum is the composition, and a sum has mutants that move the value, which `|`
/// on disjoint bits does not (CATCHING_MUTANTS rule 8). The rows that pin the
/// multi-byte path (`a_combining_mark_written_as_octal_bytes_is_zero`,
/// `a_cjk_ideograph_is_two`, and the three exact-codepoint rows in
/// `repl/line/keys/tests.rs`) are the ones that read that value.
fn codepoint(bytes: &[u8], pos: usize) -> Option<(usize, usize)> {
    let lead = *bytes.get(pos)?;
    let len = match lead {
        0x00..=0x7F => 1,
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return None,
    };
    // The len-1 arm folded into the catch-all (rule 24): both its range (0x00–0x7F) and the
    // fold's (lead & 0x07) sit below every table range, so both answer the default one column —
    // `the_ascii_lead_has_its_own_decode_answer` pins that answer.
    let mut cp = u32::from(lead)
        & match len {
            // gamma-equivalent: literal.int_decrement on `0x1F` -> `30`; invariant: the only table range a two-byte codepoint reaches is 0x300-0x36F, and dropping the lead low bit shifts by 64 only where both sides stay inside or outside it; re-derive when: the reason's invariant stops holding
            // #[gamma::skip(literal.int_decrement, reason = "the only table range a two-byte codepoint reaches is 0x300-0x36F, and dropping the lead low bit shifts by 64 only where both sides stay inside or outside it", tag = "equivalent")]
            2 => 0x1F,
            3 => 0x0F,
            // gamma-equivalent: literal.int_decrement on `0x07` -> `6`; invariant: four-byte codepoints are at least 0x10000, above every table range, so the lead mask never moves a width answer; re-derive when: the reason's invariant stops holding
            // #[gamma::skip(literal.int_decrement, reason = "four-byte codepoints are at least 0x10000, above every table range, so the lead mask never moves a width answer", tag = "equivalent")]
            // gamma-equivalent: literal.int_increment on `0x07` -> `8`; invariant: four-byte codepoints are at least 0x10000, above every table range, so the lead mask never moves a width answer; re-derive when: the reason's invariant stops holding
            // #[gamma::skip(literal.int_increment, reason = "four-byte codepoints are at least 0x10000, above every table range, so the lead mask never moves a width answer", tag = "equivalent")]
            // gamma-equivalent: literal.int_to_one on `0x07` -> `1`; invariant: four-byte codepoints are at least 0x10000, above every table range, so the lead mask never moves a width answer; re-derive when: the reason's invariant stops holding
            // #[gamma::skip(literal.int_to_one, reason = "four-byte codepoints are at least 0x10000, above every table range, so the lead mask never moves a width answer", tag = "equivalent")]
            // gamma-equivalent: literal.int_to_zero on `0x07` -> `0`; invariant: four-byte codepoints are at least 0x10000, above every table range, so the lead mask never moves a width answer; re-derive when: the reason's invariant stops holding
            // #[gamma::skip(literal.int_to_zero, reason = "four-byte codepoints are at least 0x10000, above every table range, so the lead mask never moves a width answer", tag = "equivalent")]
            _ => 0x07,
        };
    for k in 1..len {
        let tail = *bytes.get(pos + k)?;
        if !(0x80..=0xBF).contains(&tail) {
            return None;
        }
        cp = (cp << 6) + u32::from(tail & 0x3F);
    }
    Some((len, table_width(cp)))
}

fn table_width(cp: u32) -> usize {
    if in_ranges(cp, COMBINING) {
        0
    } else if in_ranges(cp, WIDE) {
        2
    } else {
        1
    }
}

fn in_ranges(cp: u32, ranges: &[(u32, u32)]) -> bool {
    ranges.iter().any(|&(lo, hi)| (lo..=hi).contains(&cp))
}

#[cfg(test)]
mod tests;
