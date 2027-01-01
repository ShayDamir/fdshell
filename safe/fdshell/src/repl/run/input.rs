// mutants: --include-test fdshell --include-test repl --include-test trap --include-test history --include-test job_control

mod continuation;

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::fmt::Write;
use error_stack::{Report, ResultExt};

use crate::app::AppError;
use crate::cmd_subst::MAX_CAPTURED;
use crate::completion::companion::CompanionHandle;
use crate::repl::line::{self, LineReader};
use crate::repl::prompt;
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

/// One logical input: the primary line plus its continuation lines, trimmed.
/// `None` is end of input **with an empty buffer** — a blank line is skipped and
/// the next line is prompted for, so an empty line never ends the shell. An EOF
/// that carried an unterminated last line is that line and runs (task #807).
pub(super) fn read_input(
    cell: &ForkCell<ShellState>,
    input: &mut LineReader,
    handle: Rc<CompanionHandle>,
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
        let width = prompt.width;
        let read = line::read_line(
            cell,
            &mut buf,
            prompt.bytes,
            width,
            MAX_CAPTURED,
            input,
            handle.clone(),
        )?;
        // An EOF that carried an unterminated last line is **that line**, not the end
        // (task #807): bash's readline hands the EOF-terminated line to the parser and
        // it runs, so a non-empty buffer falls through to the trim-and-dispatch every
        // line takes and the *next* EOF read — an empty buffer — ends the shell.
        if !read && buf.is_empty() {
            return Ok(None);
        }
        continuation::read_continuation(cell, &mut buf, input, handle.clone())?;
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
