// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! Rendering the decoded record into the bytes to draw: each literal run through
//! the expansion stage (`render/expand.rs`), each `Value` placeholder through
//! the provider, appended into one output buffer, and the bytes reproduce
//! bash's measured byte stream.
//!
//! With `promptvars` on, the drawn bytes are the expanded ones, so the width is
//! summed from the final bytes as they land (D-620-1's kinds rule: a
//! `NonPrinting` run contributes 0) — `prompt.rs::resolve` reads the width
//! from this pass, not from a second walk.
//!
//! The two paste rules, both measured against bash 5.3.9 on 2026-11-18:
//!
//! - a `Value` placeholder is pasted **verbatim**, the provider's answer and the
//!   decision D2 fallback alike (D-620-2): bytes a provider produced are data,
//!   never triggers — that is what reproduces bash's `\$v` row (`\$` is the
//!   decoder's escape, its byte is not a trigger) and what protects the pins
//!   whose answers contain `~` or `$`;
//! - a `Visible` / `NonPrinting` run is expanded when the policy is `On`, and
//!   pasted as it stands when it is `Off` — decoding stays, the expansion is
//!   skipped, and quote removal is part of the skipped expansion.
//!
//! A failing expansion is reported and the run's literal bytes are pasted
//! (D-620-8): nounset, an unclosed `$(`, an unclosed backtick, an arithmetic
//! error and an over-cap capture are all reachable from a prompt, and bash
//! reports on stderr, draws the prompt as the unexpanded text, and keeps
//! prompting — the REPL must not die because a prompt grew past
//! `set --stdout-capture-limit` (D-620-10). The report is printed with the
//! REPL's own wording; bash's wording differs and #623 documents it.

mod expand;

use alloc::vec::Vec;
use core::fmt::Write;

use crate::io;
use crate::repl::prompt::render::expand::expand_run;
use crate::repl::prompt::segment::{Segment, SegmentKind, escape_text};
use crate::repl::prompt::value::Values;
use crate::repl::prompt::width::unit_width;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

/// Whether the expansion stage runs — the `promptvars` shopt as data, the
/// sibling of `substitute/surface.rs`'s policies (task #371's pattern): read
/// once by `resolve`, before any borrow that must not be held across the
/// expansion, and handed here.
pub(crate) enum PromptVars {
    /// bash's default: every literal run is expanded.
    On,
    /// `shopt -u promptvars`: every literal run is pasted as it stands.
    Off,
}

/// Render the record into `out`, returning the display width: provider answers
/// and D2 fallbacks verbatim, literal runs through the expansion stage when the
/// policy says so, and every failing expansion reported to stderr with its run's
/// own bytes pasted. Width follows `width::display_width`'s rule — a
/// `NonPrinting` run contributes 0, every other run its printed width — computed
/// while each run's final bytes are in hand, so the record is never re-walked.
pub(crate) fn render_into(
    record: &[Segment],
    values: &dyn Values,
    policy: PromptVars,
    cell: &ForkCell<ShellState>,
    out: &mut Vec<u8>,
) -> usize {
    let mut width = 0;
    for segment in record {
        let start = out.len();
        match &segment.kind {
            SegmentKind::Value(esc) => {
                if !values.value(*esc, out) {
                    out.extend_from_slice(escape_text(*esc));
                }
            }
            SegmentKind::Visible | SegmentKind::NonPrinting => match policy {
                PromptVars::Off => out.extend_from_slice(&segment.bytes),
                PromptVars::On => match expand_run(&segment.bytes, cell) {
                    Ok(bytes) => out.extend_from_slice(&bytes),
                    Err(report) => {
                        let _ = writeln!(io::Stderr, "{report:?}");
                        out.extend_from_slice(&segment.bytes);
                    }
                },
            },
        }
        if !matches!(segment.kind, SegmentKind::NonPrinting) {
            width += unit_width(out.get(start..).unwrap_or(&[]));
        }
    }
    width
}

#[cfg(test)]
mod tests;
