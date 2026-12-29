// mutants: --include-test fdshell --include-test redirect
use sys::fcntl::{O_APPEND, O_CREAT, O_EXCL, O_RDONLY, O_RDWR, O_TRUNC, O_WRONLY};

#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub enum RedirectDirection {
    Read,
    Write,
    Append,
    Rw,
    /// `>|` — a write that bypasses `noclobber` (POSIX #2.2). Same flags as
    /// [`Self::Write`]: the bypass is the `open.rs` gate, which keys on
    /// `Write` alone, so a direction that is not `Write` opens freely.
    Clobber,
}

impl RedirectDirection {
    // The O_* flags are disjoint single bits, so summing is identical to OR.
    // `|` here produces equivalent mutants under mutation testing.
    pub fn open_flags(&self) -> i32 {
        match self {
            Self::Read => O_RDONLY,
            Self::Write | Self::Clobber => O_WRONLY + O_CREAT + O_TRUNC,
            Self::Append => O_WRONLY + O_CREAT + O_APPEND,
            Self::Rw => O_RDWR + O_CREAT,
        }
    }

    /// The `noclobber` exclusive-create flags (`O_EXCL` on a plain `>`).
    pub fn noclobber_flags() -> i32 {
        // Disjoint flags summed, as in `open_flags` (LESSONS.md).
        O_WRONLY + O_CREAT + O_EXCL
    }

    /// The direction's flags for the `noclobber` second attempt — the open
    /// that runs after the exclusive create answered `EEXIST`: `O_EXCL`,
    /// `O_TRUNC` and `O_CREAT` masked off, so nothing is truncated before
    /// the opened fd is classified and a dangling symlink answers the
    /// kernel's `ENOENT` instead of creating its target.
    pub fn noclobber_existing_flags(&self) -> i32 {
        // gamma-equivalent: arith.add_to_sub on `O_EXCL + O_TRUNC` -> `(O_EXCL) - (O_TRUNC)`; invariant: `open_flags` never sets `O_EXCL`, so the mask's `O_EXCL` bit is dead on every reachable input: `(O_EXCL + O_TRUNC) - O_CREAT` clears the same bits; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(arith.add_to_sub, reason = "`open_flags` never sets `O_EXCL`, so the mask's `O_EXCL` bit is dead on every reachable input: `(O_EXCL + O_TRUNC) - O_CREAT` clears the same bits", tag = "equivalent")]
        self.open_flags() & !(O_EXCL + O_TRUNC + O_CREAT)
    }
}

#[cfg(test)]
mod tests;
