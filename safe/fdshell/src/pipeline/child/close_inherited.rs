// mutants: -C --lib -C --test -C pipeline -- -E 'test(/^pipeline::/) | binary(pipeline)'

//! Close the pipeline fds a forked child inherited but does not use.
//!
//! Every child inherits the parent's whole fd table: all pipeline pipe
//! ends, all capture socketpairs, all earlier siblings' pidfds. External
//! stages shed all of them at `exec` (each carries CLOEXEC), but a builtin
//! stage never execs, so it would keep the upstream write ends open for
//! the whole builtin run — readers on those pipes never see EOF, which
//! deadlocks a pipeline whose builtin stage reads stdin. The stage's own
//! capture pair leaks its parent end the same way — the child never uses
//! that end, and a builtin stage would hold it open for the whole stage,
//! the same EOF/deadlock surface and fd exposure as the pipes. Close every
//! inherited pipe end, every sibling capture pair, the parent end of every
//! capture pair (the stage's own included), and every sibling pidfd before
//! the stage's command runs. The stage's own redirect clones are
//! unaffected: `try_clone` gave them fresh fd numbers, so they are not in
//! `pipes`/`capture_pairs` and the numeric closes below miss them.
//!
//! The closes go by number: in the child, the `LocalFd` values in `pipes`,
//! `capture_pairs` and `children` (copies of the parent's stack locals) are
//! never dropped — every path after `run_child` returns exits via
//! `sys::exit`, which skips destructors — so closing the raw numbers
//! cannot double-close. The one value `run_child` takes out of
//! `capture_pairs` is the stage's own child end; its extraction
//! `mem::forget`s the already closed parent end, so the numeric close
//! here stays the only close of that number.

use error_stack::{Report, ResultExt};
use sys::{LocalFd, Pid};

use crate::error::child_process::ChildProcessError;

fn close_fd(fd: &LocalFd) -> Result<(), Report<ChildProcessError>> {
    sys::dup::close(fd.as_raw()).change_context(ChildProcessError::InheritedFdClose)
}

pub fn close_inherited(
    pipes: &[(LocalFd, LocalFd)],
    capture_pairs: &[Option<(LocalFd, LocalFd)>],
    children: &[(Pid, LocalFd)],
    i: usize,
) -> Result<(), Report<ChildProcessError>> {
    for (read_end, write_end) in pipes {
        close_fd(read_end)?;
        close_fd(write_end)?;
    }
    for (j, pair) in capture_pairs.iter().enumerate() {
        if let Some((parent, child)) = pair {
            // The parent end is never used in the child — close it for
            // every stage. The stage's own child end stays open: `run_child`
            // extracts it for `child_main` and forgets the closed parent end.
            close_fd(parent)?;
            if j != i {
                close_fd(child)?;
            }
        }
    }
    for (_, pidfd) in children {
        close_fd(pidfd)?;
    }
    Ok(())
}
