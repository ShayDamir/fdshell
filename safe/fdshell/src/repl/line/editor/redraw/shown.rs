// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! What the terminal shows: the state as displayed — prompt width, buffer, cursor —
//! and the `(row, column)` an index in it sits at. The emitter asks this module where
//! things are, and [`remember`] is how the next step knows what the last one left on
//! the screen. The geometry itself is [`screen`]'s, and the per-unit widths are the
//! prompt width module's own answers, so nothing here is a second opinion about a
//! column.

use alloc::vec::Vec;

use crate::repl::line::editor::buffer::{Buffer, Unit};
use crate::repl::line::editor::screen;

/// The state as displayed: what the terminal is showing, so the next step knows
/// where its cursor sits.
pub(crate) struct Shown {
    prompt_width: usize,
    units: Vec<Unit>,
    cursor: usize,
}

impl Shown {
    pub(crate) fn new(prompt_width: usize) -> Self {
        Self {
            prompt_width,
            units: Vec::new(),
            cursor: 0,
        }
    }

    /// The prompt width the line was laid out against: a change to it is the one
    /// thing that makes the next redraw a repaint.
    pub(crate) fn prompt_width(&self) -> usize {
        self.prompt_width
    }

    /// The units on the screen, and the display width they add up to.
    pub(crate) fn units(&self) -> &[Unit] {
        &self.units
    }

    pub(crate) fn display_width(&self) -> usize {
        screen::width_before(&self.units, self.units.len())
    }
}

/// What the terminal now shows.
pub(crate) fn remember(shown: &mut Shown, prompt_width: usize, buffer: &Buffer) {
    shown.prompt_width = prompt_width;
    shown.cursor = buffer.cursor();
    shown.units = buffer.units().to_vec();
}

/// Where the cursor sits once the units before `index` are on the screen — for the
/// buffer's units, or for the state as displayed.
pub(crate) fn position(
    units: &[Unit],
    index: usize,
    prompt_width: usize,
    screen_width: usize,
) -> (usize, usize) {
    screen::cursor_position(units, index, prompt_width, screen_width)
}

/// The same question for the state as displayed, whose units are the shown ones.
pub(crate) fn position_shown(shown: &Shown, screen_width: usize) -> (usize, usize) {
    position(
        shown.units(),
        shown.cursor,
        shown.prompt_width,
        screen_width,
    )
}
