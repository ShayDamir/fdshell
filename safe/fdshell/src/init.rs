// mutants: --include-test busybox --include-test readme_example
use core::fmt::Write;
use error_stack::{Report, ResultExt};
use sys::LocalFd;

use crate::error::shell::ShellInitError;

pub enum FdShellMode {
    Nested(LocalFd),
    Standalone,
}

fn detect_nested() -> Option<sys::ImportedFd> {
    let cookie_val = sys::env::getenv(c"FDSHELL_PID")?;
    let pid: u32 = cookie_val
        .parse()
        .inspect_err(|e| {
            let _ = writeln!(
                crate::io::Stderr,
                "fdshell: FDSHELL_PID has invalid value: {cookie_val} ({e:?})"
            );
        })
        .ok()?;
    if pid as i32 != sys::env::getpid().as_raw() {
        return None;
    }
    let sock_short = sys::env::getenv(c"FDSHELL_SOCKET")?;
    sys::ImportedFd::from_shortcstr(&sock_short).ok()
}

pub fn init_shellfd() -> Result<FdShellMode, Report<ShellInitError>> {
    if let Some(dupfd) = detect_nested() {
        let fd = dupfd
            .try_into_local()
            .change_context(ShellInitError::NestedFd)?;
        sys::shellfd::set_capture_active(true);
        Ok(FdShellMode::Nested(fd))
    } else {
        sys::shellfd::set_capture_active(false);
        Ok(FdShellMode::Standalone)
    }
}
