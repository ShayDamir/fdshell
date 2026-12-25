// mutants: -C --test -C execveat -- -E 'binary(execveat)'
#[cfg(coverage)]
unsafe extern "C" {
    fn __llvm_profile_write_file() -> i32;
}

/// The smallest `RLIMIT_FSIZE` worth flushing into: a profile file for this
/// workspace is a few hundred KiB, so a smaller limit cannot hold one.
#[cfg(coverage)]
const MIN_FSIZE_FOR_PROFILE: u64 = 0x800_000;

/// The file-creation mask used for the flush: a `umask 0777` test leaves the
/// process creating files with *no* permission bits, and `llvm-profdata
/// merge` chokes on a profile file it cannot read.
#[cfg(coverage)]
const PROFILE_UMASK: libc::mode_t = 0o022;

/// Write the LLVM profile data out, best-effort.
///
/// Two hazards come from running under the test suite's own limits, and both
/// are neutralized here:
/// - `RLIMIT_FSIZE` (`ulimit -f`) below [`MIN_FSIZE_FOR_PROFILE`] means the
///   write cannot fit: it delivers `SIGXFSZ`, whose default action kills the
///   process, and the partial file left behind breaks `llvm-profdata merge`,
///   so the flush is skipped (and `SIGXFSZ` is ignored as a second line of
///   defense for a limit large enough to try, restored after the write).
/// - A restrictive `umask` would create an unreadable profile file, so the
///   mask is narrowed to [`PROFILE_UMASK`] for the write and restored after.
///
/// The return value is dropped: a flush can never change the exit status.
/// The narrowed `umask` and the ignored `SIGXFSZ` are both restored before
/// this returns, so neither outlives the flush — even across `exec`.
#[cfg(coverage)]
pub(crate) fn flush_coverage() {
    let fsize = crate::rlimit::get(crate::rlimit::FSIZE);
    let soft = fsize.map(|l| l.soft).unwrap_or(crate::rlimit::UNLIMITED);
    if soft != crate::rlimit::UNLIMITED && soft < MIN_FSIZE_FOR_PROFILE {
        return;
    }
    // SAFETY: `umask` only sets this process's file-creation mask; the value
    // is read back and restored below, so no caller-visible state changes.
    let prev_umask = unsafe { libc::umask(PROFILE_UMASK) };
    // SAFETY: `signal` records a disposition only for this process; the
    // previous disposition is read back and restored below. `SIGXFSZ`
    // and `SIG_IGN` are libc constants.
    let prev_sigxfsz = unsafe { libc::signal(libc::SIGXFSZ, libc::SIG_IGN) };
    // SAFETY: single-threaded process; LLVM's compiler-rt provides
    // __llvm_profile_write_file when -C instrument-coverage is used.
    unsafe { __llvm_profile_write_file() };
    // SAFETY: `prev_sigxfsz` is this process's own disposition, read above.
    unsafe { libc::signal(libc::SIGXFSZ, prev_sigxfsz) };
    // SAFETY: `prev_umask` is this process's own mask, read above.
    unsafe { libc::umask(prev_umask) };
}

/// Exit the current process immediately with the given status code.
///
/// Unlike `std::process::exit`, this does not run atexit handlers,
/// flush stdio buffers, or trigger any cleanup — it calls `_exit`
/// directly, making it safe to invoke from multithreaded test processes.
///
/// Under `#[cfg(coverage)]` the profile data is written out first: `_exit`
/// skips every runtime cleanup, so without that flush every top-level
/// fdshell exit (`main`, `-c`/script modes, the `exit` builtin, REPL EOF)
/// would leave its coverage data behind.
pub fn exit(code: i32) -> ! {
    #[cfg(coverage)]
    flush_coverage();
    // SAFETY: `_exit` is a valid libc function that never returns.
    // It takes a single i32 status code and terminates the process.
    unsafe { libc::_exit(code) }
}
