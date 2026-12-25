#[cfg(coverage)]
unsafe extern "C" {
    fn __llvm_profile_write_file() -> i32;
}

/// Exit the current process immediately with the given status code.
///
/// Unlike `std::process::exit`, this does not run atexit handlers,
/// flush stdio buffers, or trigger any cleanup — it calls `_exit`
/// directly, making it safe to invoke from multithreaded test processes.
///
/// Under `#[cfg(coverage)]` the LLVM profile data is written out first
/// (the mirror of the pre-exec flush in `execveat.rs`): `_exit` skips
/// every runtime cleanup, so without this flush a top-level exit — every
/// `main`, `-c`/script mode, the `exit` builtin and REPL EOF converge
/// here — would lose its coverage data. The return value is dropped, so
/// a failed write cannot change the exit code.
pub fn exit(code: i32) -> ! {
    #[cfg(coverage)]
    // SAFETY: single-threaded process; LLVM's compiler-rt provides
    // __llvm_profile_write_file when -C instrument-coverage is used.
    unsafe {
        __llvm_profile_write_file();
    }
    // SAFETY: `_exit` is a valid libc function that never returns.
    // It takes a single i32 status code and terminates the process.
    unsafe { libc::_exit(code) }
}
