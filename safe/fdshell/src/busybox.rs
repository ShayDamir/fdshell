//! Busybox-style dispatch: when the binary is invoked under a builtin's name,
//! act as that builtin instead of starting a shell.

// mutants: --include-test fdshell --include-test busybox

use crate::child;
use crate::state::ShellState;
use alloc::vec::Vec;
use core::ffi::CStr;
use sys::{ExportedCStr, LocalFd, ShortCStr};

/// Return the basename of `argv0` if it names a shell builtin, else `None`.
/// Deliberately a free function, not a `ShortCStr` method: the name set is the
/// fdshell dispatch table (the generic string type, STYLE §6.3, has no
/// business knowing it) and the only caller is `main.rs` (task #874's audit).
pub fn builtin_name(argv0: &ShortCStr) -> Option<ShortCStr> {
    let base = base_name(argv0)?;
    child::dispatch::is_dispatched(&base).then_some(base)
}

fn base_name(path: &ShortCStr) -> Option<ShortCStr> {
    let start = path.rfind_byte(b'/').map_or(0, |i| i + 1);
    path.get(start..)
}

/// Run `name` as a builtin in busybox mode; returns the process exit code.
pub fn run(name: ShortCStr, args: &[ShortCStr], sock: Option<LocalFd>) -> i32 {
    let mut state = ShellState::new();
    if let Some(s) = sock {
        state.set_shell_sock(s);
    }
    let sealed: Vec<ExportedCStr> = args.iter().map(|a| a.export()).collect();
    let refs: Vec<&CStr> = sealed.iter().map(|s| s.as_ref()).collect();
    match child::dispatch::run_builtin(name, &refs, args, &mut state) {
        Ok(code) => code,
        Err(e) => e.current_context().exit_code(),
    }
}
