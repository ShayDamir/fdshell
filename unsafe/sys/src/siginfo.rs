// mutants: -C --lib -C --test -C kill -C --test -C sigaction -C --test -C siginfo -- -E 'binary(kill) | binary(sigaction) | binary(siginfo)'

#[repr(C)]
pub struct SigInfo {
    pub si_signo: i32,
    pub si_errno: i32,
    pub si_code: i32,
    _pad_align: [u8; 4],
    pub si_pid: i32,
    pub si_uid: i32,
    pub si_status: i32,
    _rest: [u8; 100],
}

#[derive(Debug, PartialEq)]
pub enum WaitStatus {
    Exited(i32),
    Signaled(i32),
    /// The `waitid` report of a **stop**: `si_code == CLD_STOPPED`, and the
    /// payload is the stopping signal (`si_status`: `SIGTSTP`, `SIGSTOP`,
    /// `SIGTTIN`, …). A stop is a report of a state change, not an exit — the
    /// process is still alive — but the shell's status convention is bash's:
    /// `128 + signal`, so a job stopped by `SIGTSTP` answers `148` (measured).
    Stopped(i32),
}

impl WaitStatus {
    pub fn exit_code(&self) -> i32 {
        match self {
            WaitStatus::Exited(c) => *c,
            WaitStatus::Signaled(s) => 128 + *s,
            WaitStatus::Stopped(s) => 128 + *s,
        }
    }
}
