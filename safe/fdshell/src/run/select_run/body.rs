// mutants: --include-test fdshell --include-test loops

//! The `select` loop's body: the word source picked once, then the
//! menu/prompt/read/bind/run cycle.

use super::{bind, choice, menu};
use crate::error::cmd::CmdError;
use crate::intercept::read::line::LineEnd;
use crate::loop_control::{AtLevel, LoopControl, at_level};
use crate::parse::select_block::SelectBlock;
use crate::run::failing;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use helpers::{run_body, set_status};
use sys::ScriptText;
use sys::fork_cell::ForkCell;

mod helpers;

/// Run the loop once its `done` redirections are open (caller owns them).
pub(super) fn run(
    block: &SelectBlock,
    text: &ScriptText,
    cell: &ForkCell<ShellState>,
) -> Result<Option<LoopControl>, Report<CmdError>> {
    {
        let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
        state.set_last_exit(0);
    }
    // The word source is picked **once**: no `in` takes positionals.
    let words = if block.words_default_to_positional {
        super::super::for_run::positional_words(cell)?
    } else {
        failing::gate(
            crate::expand::expand_for_words(
                &block.words,
                &block.words_mask,
                &block.words_span,
                &block.words_quoted,
                text,
                cell,
            )
            .change_context(CmdError::Resolve),
            cell,
        )?
    };
    if words.is_empty() {
        return Ok(None);
    }
    // The menu shows on the first iteration, and again after an empty line;
    // after a body runs it is suppressed (bash's `KSH_COMPATIBLE_SELECT`,
    // always on in 5.3.20) unless the body left `REPLY` empty.
    let mut show_menu = true;
    loop {
        if show_menu {
            menu::print_menu(&words, cell);
        }
        let _ = sys::ERR.write_all(&menu::ps3(cell));
        let (data, end) = match choice::read_choice(cell) {
            Ok(read) => read,
            Err(report) => {
                // Read error: report, status 1, plus the EOF newline (bash).
                failing::convert(report, cell)?;
                let _ = sys::OUT.write_all(b"\n");
                return Ok(None);
            }
        };
        // `REPLY` binds before the variable, and a readonly refusal aborts
        // the whole loop with no body (bash's `read_builtin` failure path).
        if !bind::bind_reply(&data, text, cell)? {
            let _ = sys::OUT.write_all(b"\n");
            set_status(cell, 1)?;
            return Ok(None);
        }
        match end {
            // `Timeout` is the `read -t` shape; no timeout is set here, so
            // it cannot occur — it rides the EOF answer if it ever does.
            LineEnd::Eof | LineEnd::Timeout => {
                // EOF: `REPLY` is bound from what was read, the variable is
                // left untouched, a bare `\n` goes to stdout (through the
                // `done` redirections), and the loop ends at status 1.
                let _ = sys::OUT.write_all(b"\n");
                set_status(cell, 1)?;
                return Ok(None);
            }
            LineEnd::Delim if data.is_empty() => {
                // Empty line: `REPLY` cleared, no body, menu redisplays.
                show_menu = true;
                continue;
            }
            LineEnd::Delim => {}
        }
        let selection = choice::selection(&data, &words);
        if !bind::bind_var(block, &selection, text, cell)? {
            set_status(cell, 1)?;
            return Ok(None);
        }
        let control = run_body(block, cell)?;
        // Menu suppressed next unless the body left `REPLY` set and empty.
        show_menu = menu::reply_is_empty(cell);
        // End-of-iteration boundary: pending traps (the `for` merge rule).
        let control = crate::trap_exec::run_pending(cell)?.or(control);
        if let Some(control) = control {
            match at_level(control) {
                AtLevel::Stop => break,
                AtLevel::Next => {}
                AtLevel::Outer(rest) => return Ok(Some(rest)),
            }
        }
    }
    Ok(None)
}
