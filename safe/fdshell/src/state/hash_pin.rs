// mutants: --include-test fdshell --include-test hash

use sys::LocalFd;
use sys::ShortCStr;

/// One `hash_table` entry: the name a pin was found / pinned by, plus the
/// validated `O_PATH` fd when a real search/open produced it. Exec clones
/// the fd — the pin-time validation is the only validation; the stored
/// name is display only and is never re-resolved for exec (LESSONS: "A
/// hash pin holds the validated fd, not the name it was found by").
pub(crate) struct HashPin {
    /// The name the pin was found / pinned by — display only
    /// (`hash`, `hash -t`, `type`, `command -v`); never re-resolved.
    pub(crate) path: ShortCStr,
    /// The validated `O_PATH` fd, when the pin was produced by a real
    /// search/open. `None` for the explicit pin forms (`hash name path`,
    /// `hash -p pathname name…`), which stay unvalidated until a search
    /// validates them.
    pub(crate) fd: Option<LocalFd>,
}

impl HashPin {
    /// A pin produced by a real search/open, holding its validated fd.
    pub(crate) fn validated(path: ShortCStr, fd: LocalFd) -> Self {
        Self { path, fd: Some(fd) }
    }

    /// A pin from an explicit form: the name only, no validation.
    pub(crate) fn name_only(path: ShortCStr) -> Self {
        Self { path, fd: None }
    }
}
