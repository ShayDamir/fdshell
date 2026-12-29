//! The non-strict redirect open: the process-CWD `open()` calls, byte-for-byte
//! what they were before strict mode existed (redirect/open/strict.rs is the
//! capability route).

// mutants: --include-test fdshell --include-test strict

use super::noclobber;
use crate::error::redirect::OpenRedirectError;
use crate::redirect::{RedirectDef, RedirectDirection};
use error_stack::{Report, ResultExt};
use sys::LocalFd;
use sys::ShortCStr;

/// Open the **resolved** target name (the caller's `target::resolve` pass —
/// expand, fold, glob) from the process CWD with the direction's flags.
/// The failure names the **expanded** target, as bash does
/// (`echo hi > missing` → `missing: No such file or directory`).
pub(super) fn open(
    def: &RedirectDef,
    path: &ShortCStr,
) -> Result<LocalFd, Report<OpenRedirectError>> {
    sys::openat2::open(path.export(), def.direction.open_flags())
        .change_context(OpenRedirectError::OpenTarget { name: path.clone() })
}

/// The `noclobber` open on this route (redirect/open/noclobber.rs): an
/// exclusive create first, and on `EEXIST` a second open with the direction's
/// flags minus `O_EXCL`, `O_TRUNC` and `O_CREAT`, classified by `fstat` on
/// the opened fd. A non-`EEXIST` failure of the exclusive create names the
/// target and attaches its errno — the same shape the decision used to
/// take.
pub(super) fn open_noclobber(
    def: &RedirectDef,
    path: &ShortCStr,
) -> Result<LocalFd, Report<OpenRedirectError>> {
    let name = path.export();
    match sys::openat2::open(&name, RedirectDirection::noclobber_flags()) {
        Ok(fd) => Ok(fd),
        // gamma-equivalent: match_guard.always_true on `e.errno() == sys::errno::EEXIST` -> `true`; invariant: the second attempt re-issues the same open, so every non-EEXIST errno re-answers identically; only a mid-window deletion differs, which no deterministic test can pin; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(match_guard.always_true, reason = "the second attempt re-issues the same open, so every non-EEXIST errno re-answers identically; only a mid-window deletion differs, which no deterministic test can pin", tag = "equivalent")]
        Err(e) if e.errno() == sys::errno::EEXIST => {
            let fd = sys::openat2::open(&name, def.direction.noclobber_existing_flags())
                .change_context(OpenRedirectError::OpenTarget { name: path.clone() })?;
            noclobber::classify(fd, path.clone())
        }
        Err(e) => Err(Report::new(OpenRedirectError::OpenTarget { name: path.clone() }).attach(e)),
    }
}
