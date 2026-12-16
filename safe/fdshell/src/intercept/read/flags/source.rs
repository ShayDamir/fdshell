// mutants: -C --lib -C --test -C read -C --test -C trap -- -E 'test(/^intercept::read::tests::/) | binary(read) | binary(trap)'

use sys::{Origin, ShortCStr};

#[derive(Debug)]
pub(crate) enum SourceFd {
    Stdin,
    RawFd(ShortCStr),
    FdVar(ShortCStr),
}

/// The default source: `read` with no `-u` reads stdin.
impl Default for SourceFd {
    fn default() -> Self {
        SourceFd::Stdin
    }
}

impl SourceFd {
    /// The origin tag for values read from this source.
    pub(crate) fn origin(&self) -> Origin {
        match self {
            SourceFd::FdVar(var) => Origin::Read(var.clone()),
            SourceFd::RawFd(num) => Origin::Read(num.clone()),
            SourceFd::Stdin => Origin::Stdin,
        }
    }
}
