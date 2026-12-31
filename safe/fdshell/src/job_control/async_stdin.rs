//! The `/dev/null` stdin an async list inherits with job control off (task #919):
//! the async child marks it pending in [`super::apply_async_inheritance`], and
//! the first `run_parsed` applies it on the statement it actually parses, so a
//! bare pipeline keeps the shell's stdin and heredoc bodies are never re-parsed.

use sys::fork_cell::ForkCell;

use crate::parse::ParsedLine;
use crate::state::ShellState;

/// The first `run_parsed` in an async child: clear the pending flag and, when the mode is
/// off and the statement is not a bare pipeline, dup stdin from `/dev/null` through
/// `export_to`, so the copy survives an `exec` and every explicit redirect opens after it
/// and restores it. Later calls see the flag clear and return at once — pipeline stages
/// fork after this, so their pipe ends are never clobbered by a second dup.
pub(crate) fn apply_pending_async_stdin(cell: &ForkCell<ShellState>, parsed: &ParsedLine) {
    let _ = cell.borrow_mut().map(|mut state| {
        let Some(single_part) = state.async_stdin_pending.take() else {
            return;
        };
        let bare = single_part && !stdin_from_dev_null(parsed);
        if super::async_list_ignores(&state) && !bare {
            redirect_stdin_from_dev_null();
        }
    });
}

fn redirect_stdin_from_dev_null() {
    let _ =
        sys::openat2::open(c"/dev/null", sys::fcntl::O_RDONLY).and_then(|null| null.export_to(0));
}

/// Whether an async statement's stdin goes to `/dev/null` (task #919), for
/// the statement's own shape. A bare pipeline is bash's exception, measured
/// 2026-12-31 (bash 5.3.20): its first stage inherits the shell's stdin
/// (`readlink /proc/self/fd/0` answers `pipe:[…]`, where the single-command
/// form answers `/dev/null`), and a `!` in front of it changes nothing. The
/// caller gates this on the list being a single part: a pipeline inside a
/// cond list runs under the redirected stdin, as bash's does too.
pub(crate) fn stdin_from_dev_null(parsed: &ParsedLine) -> bool {
    !matches!(parsed, ParsedLine::Pipeline(_))
        && !matches!(
            parsed,
            ParsedLine::Negated {
                inner: Some(inner),
                ..
            } if matches!(**inner, ParsedLine::Pipeline(_))
        )
}
