// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! What the terminal shows: the state as displayed — prompt width, screen
//! width, and the buffer's length, total width and cursor width — and the
//! `(row, column)` the shown cursor sits at. The emitter asks this module where
//! things are, and [`remember`] is how the next step knows what the last one
//! left on the screen. The geometry itself is [`screen`]'s, and the widths are
//! the buffer's prefix widths, so nothing here is a second opinion about a
//! column. The state is scalars only: remembering it copies no units.

use crate::repl::line::editor::buffer::Buffer;
use crate::repl::line::editor::screen;

/// The state as displayed: what the terminal is showing, so the next step knows
/// where its cursor sits.
pub(crate) struct Shown {
    prompt_width: usize,
    screen_width: usize,
    len: usize,
    width: usize,
    cursor_width: usize,
}

impl Shown {
    pub(crate) fn new(prompt_width: usize, screen_width: usize) -> Self {
        Self {
            prompt_width,
            screen_width,
            len: 0,
            width: 0,
            cursor_width: 0,
        }
    }

    /// The prompt width the line was laid out against: a change to it makes the
    /// next redraw a repaint, exactly like a change of [`Self::screen_width`].
    pub(crate) fn prompt_width(&self) -> usize {
        self.prompt_width
    }

    /// The screen width the line was laid out against, remembered the same way: a
    /// resize moves the layout, so it makes the next redraw a repaint too (task
    /// #646 — the width arrives as data, the syscall is not here).
    pub(crate) fn screen_width(&self) -> usize {
        self.screen_width
    }

    /// The buffer's length as displayed: the end the next step's
    /// `first_changed` falls back to when no edit happened.
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// The display width of the state as displayed.
    pub(crate) fn display_width(&self) -> usize {
        self.width
    }
}

/// What the terminal now shows.
pub(crate) fn remember(
    shown: &mut Shown,
    prompt_width: usize,
    screen_width: usize,
    buffer: &mut Buffer,
) {
    shown.prompt_width = prompt_width;
    shown.screen_width = screen_width;
    shown.len = buffer.len();
    shown.width = buffer.display_width();
    shown.cursor_width = buffer.width_before(buffer.cursor());
    buffer.note_shown();
}

/// The `(row, column)` the shown cursor sits at.
pub(crate) fn position_shown(shown: &Shown, screen_width: usize) -> (usize, usize) {
    screen::position_from_width(shown.prompt_width, shown.cursor_width, screen_width)
}
