//! The companion configuration surface: `FDSHELL_COMPANION`, a single
//! executable path taken verbatim. Unset or empty disables the companion
//! (today's behaviour). The value is read from the shell's `strings`
//! store, so assignments inside the shell configure it; the store is
//! not seeded from `environ`, and `env_filter` does not gate it.

use sys::ShortCStr;

use super::ShellState;

impl ShellState {
    /// The configured companion command, or `None` when unset or empty.
    pub(crate) fn companion_command(&self) -> Option<ShortCStr> {
        let value = self
            .strings
            .get::<ShortCStr>(&c"FDSHELL_COMPANION".into())?;
        (!value.value.is_empty()).then(|| value.value.clone())
    }
}

#[cfg(test)]
mod tests;
