// mutants: --include-test fdshell --include-test strict

use error_stack::{Report, ResultExt, bail};
use sys::{LocalFd, ShortCStr};

use crate::error::child_process::ChildProcessError;
use crate::state::ShellState;

use super::open_checked;

/// The pinned table entry, if strict allows it. An fd pin clones its
/// validated fd — no re-resolution, no verify-open: the exec'd file is
/// provably the one validated at pin time (LESSONS: "A hash pin holds the
/// validated fd, not the name it was found by"). A name-only pin keeps
/// today's verify-open, and a pin that no longer exists returns `None` so
/// the caller falls back to the PATH search (self-heal, name-only only).
pub(super) fn pinned_path(
    bin: &ShortCStr,
    state: &ShellState,
) -> Result<Option<(ShortCStr, LocalFd)>, Report<ChildProcessError>> {
    let strict = state.strict();
    let Some(pin) = state.hash_table.get(bin) else {
        return Ok(None);
    };
    if strict && pin.path.starts_with(b"/") {
        bail!(ChildProcessError::StrictPath(pin.path.clone()));
    }
    match &pin.fd {
        Some(fd) => Ok(Some((
            pin.path.clone(),
            fd.try_clone()
                .change_context(ChildProcessError::ExportFailed)?,
        ))),
        None => Ok(open_checked(&pin.path, strict, state.strict_base_fd())
            .map(|fd| (pin.path.clone(), fd))
            .ok()),
    }
}
