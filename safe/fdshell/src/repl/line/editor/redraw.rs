// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The byte emitter's three entry points: the first draw, the incremental update,
//! and the full repaint when a fact the line was laid out against changed — the
//! prompt's display width or the screen width. It never makes a syscall and never
//! writes: it answers the bytes the caller flushes. The primitives
//! they compose are in [`push`], the state as displayed — and the geometry of both
//! the buffer and that state — in [`shown`].
//!
//! One algorithm for every edit — move to the first changed column, reprint the tail
//! from there, erase what the tail left, move to the cursor — because insert-char and
//! delete-char are the pair a dumb terminal may lack (see
//! [`crate::repl::line::editor`]). It reproduces bash's bytes exactly wherever bash is
//! not using its own terminal's insert-char or its own cost optimizer, and the golden
//! rows say so row by row. A key that changed nothing emits no bytes, and a key that
//! only moved the cursor emits only the movement.

use alloc::vec::Vec;

pub(crate) mod push;
pub(crate) mod shown;

use crate::repl::line::editor::buffer::Buffer;
use push::{ROW_START, erase, movement};
use shown::Shown;

/// The first draw: the prompt's bytes verbatim (SGR, CSI and `\[…]\` regions and
/// all — only the *width* excludes them), then the buffer's, then the cursor: an
/// empty buffer costs no movement.
pub(crate) fn first_draw(
    shown: &mut Shown,
    prompt: &[u8],
    prompt_width: usize,
    buffer: &Buffer,
    screen_width: usize,
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(prompt);
    out.extend_from_slice(&buffer.bytes_from(0));
    out.extend(movement(
        shown::position(buffer.units(), 0, prompt_width, screen_width),
        shown::position(buffer.units(), buffer.cursor(), prompt_width, screen_width),
    ));
    shown::remember(shown, prompt_width, screen_width, buffer);
    out
}

/// One redraw: the full repaint when the prompt's display width or the screen width
/// changed — either one moves the layout the line was drawn into (task #646) — and the
/// incremental update otherwise.
pub(crate) fn step(
    shown: &mut Shown,
    prompt: &[u8],
    prompt_width: usize,
    buffer: &Buffer,
    screen_width: usize,
) -> Vec<u8> {
    if prompt_width != shown.prompt_width() || screen_width != shown.screen_width() {
        return repaint(shown, prompt, prompt_width, buffer, screen_width);
    }
    let first = buffer.first_changed(shown.units());
    let mut out = Vec::new();
    let mut at = shown::position_shown(shown, screen_width);
    if first < buffer.len() || first < shown.units().len() {
        out.extend(movement(
            at,
            shown::position(buffer.units(), first, prompt_width, screen_width),
        ));
        out.extend_from_slice(&buffer.bytes_from(first));
        at = shown::position(buffer.units(), buffer.len(), prompt_width, screen_width);
        at = erase(shown, buffer, prompt_width, screen_width, &mut out, at);
    }
    out.extend(movement(
        at,
        shown::position(buffer.units(), buffer.cursor(), prompt_width, screen_width),
    ));
    shown::remember(shown, prompt_width, screen_width, buffer);
    out
}

/// The repaint: `\r`, the prompt's bytes, the whole buffer, then the cursor. The
/// completion's list arm composes it behind the block it printed; [`step`] reaches it
/// whenever a layout fact moved.
pub(crate) fn repaint(
    shown: &mut Shown,
    prompt: &[u8],
    prompt_width: usize,
    buffer: &Buffer,
    screen_width: usize,
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(ROW_START);
    out.extend_from_slice(prompt);
    out.extend_from_slice(&buffer.bytes_from(0));
    out.extend(movement(
        shown::position(buffer.units(), buffer.len(), prompt_width, screen_width),
        shown::position(buffer.units(), buffer.cursor(), prompt_width, screen_width),
    ));
    shown::remember(shown, prompt_width, screen_width, buffer);
    out
}
