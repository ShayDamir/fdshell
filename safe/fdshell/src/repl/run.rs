// mutants: -C --lib -C --test -C repl -C --test -C trap -C --test -C history -C --test -C job_control -- -E 'binary(repl) | binary(trap) | binary(history) | binary(job_control)'

//! The interactive read-complete-execute loop: prompt, continuation buffering
//! and dispatch, one logical input at a time. The seed before the first prompt is
//! `seed`'s, the end-of-input exit is `finish`'s (the
//! `EXIT` trap, then the history write, in the measured order).

pub(crate) mod expand;
mod finish;
mod seed;

use alloc::vec::Vec;
use core::fmt::Write;
use error_stack::{Report, ResultExt};

use crate::app::AppError;
use crate::cmd_subst::MAX_CAPTURED;
use crate::repl::line::{self, LineReader};
use crate::repl::{complete, handle, prompt};
use crate::state::ShellState;
use sys::fork_cell::ForkCell;
use sys::{Origin, Position, ScriptText, ShortCStr};

/// The prompt variables' values are read per read through `repl::prompt`,
/// decoded and rendered; these are the fallbacks when `PS1`/`PS2` are
/// **unset** (measured against bash 5.3.9, 2026-11-18, uid-independent). The
/// `PS1` default is bash's raw escape string and renders byte-identically:
/// its escapes are value escapes, and the decoder's no-values provider
/// renders those literally until #617 wires real values.
const PRIMARY_PROMPT: &[u8] = b"\\s-\\v\\$ ";
const CONTINUATION_PROMPT: &[u8] = b"> ";

/// Prompt, read and execute inputs until the end of input.
pub fn run(cell: &ForkCell<ShellState>) -> Result<(), Report<AppError>> {
    seed::seed_state(cell)?;
    crate::history::load_at_startup(cell);
    let mut input = LineReader::new();
    loop {
        let Some(text) = read_input(cell, &mut input)? else {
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
        if let Err(err) = handle(&text, cell) {
            let _ = writeln!(crate::io::Stderr, "{err:?}");
        }
    }
}

/// One logical input: the primary line plus its continuation lines, trimmed.
/// `None` is end of input **with an empty buffer** — a blank line is skipped and
/// the next line is prompted for, so an empty line never ends the shell. An EOF
/// that carried an unterminated last line is that line and runs (task #807).
fn read_input(
    cell: &ForkCell<ShellState>,
    input: &mut LineReader,
) -> Result<Option<ScriptText>, Report<AppError>> {
    loop {
        // The prompt boundary's job-status messages (task #679): POSIX puts them before
        // the prompt, and the primary prompt is the only boundary this shell has.
        if let Err(err) = crate::job_control::notify::before_prompt(cell) {
            let _ = writeln!(crate::io::Stderr, "{err:?}");
        }
        let mut buf = Vec::new();
        // The prompt-boundary writes precede `PS1` expansion and the hook, so
        // `--keymap=$KEYMAP` (#673) and `--jobs=$JOBS` (#774) are readable by
        // the decorator.
        line::keymap::write(cell).and_then(|_| crate::job_count::write(cell))?;
        let prompt = prompt::primary(cell, PRIMARY_PROMPT)?;
        let read = line::read_line(
            cell,
            &mut buf,
            &prompt.bytes,
            prompt.width,
            MAX_CAPTURED,
            input,
        )?;
        // An EOF that carried an unterminated last line is **that line**, not the end
        // (task #807): bash's readline hands the EOF-terminated line to the parser and
        // it runs, so a non-empty buffer falls through to the trim-and-dispatch every
        // line takes and the *next* EOF read — an empty buffer — ends the shell.
        if !read && buf.is_empty() {
            return Ok(None);
        }
        read_continuation(cell, &mut buf, input)?;
        // The buffer keeps a trailing `\<newline>` pair's newline (task #766): the
        // trim that ate it left a bare `\`, which the fold reads as bash's
        // end-of-input shape rather than the join PS2 just asked for.
        //
        // Trimmed **in place**, then moved: `trim_pair_aware` answers
        // `buf[start..start + keep]` (`start` is the leading ASCII whitespace), so
        // `drain` + `truncate` cut the padding out of `buf` rather than paying a
        // second buffer for `from_vec`. `keep != 0`, not `> 0`, leaves no `>=`
        // equivalent mutant behind.
        let keep = crate::bytes::continuation::trim_pair_aware(&buf).len();
        if keep != 0 {
            let start = buf.len() - buf.trim_ascii_start().len();
            buf.drain(..start);
            buf.truncate(keep);
            return Ok(Some(ScriptText::new(
                ShortCStr::from_vec(buf).change_context(AppError::Read)?,
                Position::new(1, 1),
                Origin::Stdin,
            )));
        }
    }
}

/// Buffer incomplete input (open blocks, unterminated heredocs, trailing
/// operators, unbalanced quotes) until it forms a complete construct. On EOF
/// with `ignoreeof` off, stop and execute what we have (bash: incomplete
/// input at EOF runs and reports the parse error); with `ignoreeof` on, a
/// terminal keeps the shell alive and a pipe ends the input (task #291).
fn read_continuation(
    cell: &ForkCell<ShellState>,
    buf: &mut Vec<u8>,
    input: &mut LineReader,
) -> Result<(), Report<AppError>> {
    while !complete::is_complete(buf) {
        buf.push(b'\n');
        let prompt = prompt::sized::resolve(cell, &ShortCStr::from(c"PS2"), CONTINUATION_PROMPT)?;
        if !line::read_line(cell, buf, &prompt.bytes, prompt.width, MAX_CAPTURED, input)? {
            break;
        }
    }
    Ok(())
}
