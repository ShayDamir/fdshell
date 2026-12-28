// mutants: --include-test stdio
//! Startup normalization for the stdio descriptors.

use error_stack::Report;

/// Clear `FD_CLOEXEC` on fds 0/1/2, in that order, so the `ImportedFd`
/// invariant of the `IN`/`OUT`/`ERR` statics holds even when the process
/// was launched with `O_CLOEXEC` stdio. Fails on a closed stdio fd.
pub fn init() -> Result<(), Report<crate::ImportedFdError>> {
    crate::IN.clear_cloexec()?;
    crate::OUT.clear_cloexec()?;
    crate::ERR.clear_cloexec()?;
    Ok(())
}
