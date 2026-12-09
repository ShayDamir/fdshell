// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! Resolving the escape that sits at a backslash: the mechanical, octal and hex
//! bytes, the `\[…\]` state machine, and the value placeholders.

use alloc::vec;

use super::Action;
use super::markers::Markers;
use super::mech;
use crate::repl::prompt::segment::SegmentKind;

/// readline's `RL_PROMPT_START_IGNORE` byte: a `\[` that does not open a
/// region is data, and bash emits this byte into the prompt (measured).
const MARKER_START: u8 = 0x01;

/// `RL_PROMPT_END_IGNORE`, the data byte of a `\]` that closes nothing.
const MARKER_END: u8 = 0x02;

/// Resolve the escape at `esc` (the backslash); `consumed` counts the bytes
/// it takes from the input — one for the keep-the-backslash rule, the escape
/// pair for a toggle or a single-letter escape, more for the numeric rules.
pub(super) fn dispatch(
    input: &[u8],
    esc: usize,
    kind: SegmentKind,
    markers: Markers,
) -> (Action, usize) {
    let Some(&c) = input.get(esc + 1) else {
        return (Action::Byte(b'\\'), 1);
    };
    if let Some(action) = toggle(c, kind, markers) {
        return (action, 2);
    }
    if let Some(b) = mech::mechanical(c) {
        return (Action::Byte(b), 2);
    }
    if let Some(b) = mech::octal(input, esc + 1) {
        return (Action::Byte(b), 4);
    }
    if c == b'x' {
        if let Some((b, digits)) = mech::hex(input, esc + 2) {
            return (Action::Byte(b), 2 + digits);
        }
    } else if let Some(esc_kind) = mech::value_escape(c) {
        return (Action::Placeholder(esc_kind, vec![b'\\', c]), 2);
    }
    (Action::Byte(b'\\'), 1)
}

/// The `\[…\]` state machine: a marker that toggles the region state is
/// consumed and splits the record there; one that does not toggle is data, and
/// the `markers` policy says what its byte is worth (the constants, or nothing).
fn toggle(c: u8, kind: SegmentKind, markers: Markers) -> Option<Action> {
    match (c, kind) {
        (b'[', SegmentKind::Visible) => Some(Action::Split(SegmentKind::NonPrinting)),
        (b']', SegmentKind::NonPrinting) => Some(Action::Split(SegmentKind::Visible)),
        (b'[', SegmentKind::NonPrinting) => Some(markers.action(MARKER_START)),
        (b']', SegmentKind::Visible) => Some(markers.action(MARKER_END)),
        _ => None,
    }
}
