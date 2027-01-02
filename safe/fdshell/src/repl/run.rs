// mutants: --include-test fdshell --include-test repl --include-test trap --include-test history --include-test job_control

//! The interactive read-complete-execute loop: prompt, continuation buffering
//! and dispatch, one logical input at a time. The seed before the first prompt is
//! `seed`'s, then the startup configuration runs (`config::load_at_startup`)
//! and the history load follows it, so a configuration naming `HISTFILE` is
//! honoured by the startup read; the end-of-input exit is `finish`'s (the
//! `EXIT` trap, then the history write, in the measured order).

pub(crate) mod expand;
mod finish;
mod input;
mod seed;

use core::fmt::Write;
use error_stack::{Report, ResultExt};

use alloc::rc::Rc;

use crate::app::AppError;
use crate::completion::companion::CompanionHandle;
use crate::repl::line::LineReader;
use crate::repl::{handle, prompt};
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

/// Prompt, read and execute inputs until the end of input.
pub fn run(cell: &ForkCell<ShellState>) -> Result<(), Report<AppError>> {
    seed::seed_state(cell)?;
    crate::config::load_at_startup(cell);
    crate::history::load_at_startup(cell);
    let mut input = LineReader::new();
    let companion = Rc::new(CompanionHandle::new());
    let result = loop_inputs(cell, &mut input, companion.clone());
    // Every exit — end of input, error, or `?` above — closes the shell
    // end of the companion socketpair and reaps it (task #946).
    companion.shutdown();
    result
}

fn loop_inputs(
    cell: &ForkCell<ShellState>,
    input: &mut LineReader,
    companion: Rc<CompanionHandle>,
) -> Result<(), Report<AppError>> {
    loop {
        let Some(text) = input::read_input(cell, input, companion.clone())? else {
            // End of input ends the shell: the EXIT trap runs first, at most
            // once per shell, and its report is written here (the `Ok(())`
            // contract, the plan's decision for task #585).
            finish::finish(cell);
            return Ok(());
        };
        // History expansion (task #21): the step answers the line to run — the expanded one when a
        // designator found its entry, the input when nothing expanded — and prints a line it changed
        // before `PS0` shows. A designator that found nothing is the message printed below and
        // nothing else: nothing runs, the record and the counter do not move, and `$?` keeps its old
        // value (measured).
        let text = match expand::step(cell, text) {
            Ok(text) => text,
            Err(err) => {
                let _ = writeln!(crate::io::Stderr, "{err:?}");
                continue;
            }
        };
        // `PS0`'s display (task #622) goes here, **before** the counter moves:
        // bash's own comment in `reader_loop` puts it before the increment, and the
        // measured `\#` numbers agree — it shows the number of the command it
        // accompanies, and the provider answers `command_number + 1`.
        prompt::ps0::display(cell);
        // The prompt for this input has already been drawn, and it showed
        // `command_number + 1` (bash's rule, measured): the input about to run is
        // the command the counter counts. Blank inputs never get here — bash
        // counts them in neither `\!` nor `\#`.
        crate::history::record(cell, &text);
        cell.borrow_mut()
            .change_context(AppError::Borrow)?
            .command_number += 1;
        if let Err(err) = handle(&text, cell)
            && !crate::run::failing::is_fatal_expansion(&err)
        {
            let _ = writeln!(crate::io::Stderr, "{err:?}");
        }
    }
}
