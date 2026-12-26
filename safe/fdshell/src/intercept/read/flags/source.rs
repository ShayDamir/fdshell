// mutants: --include-test fdshell --include-test read --include-test trap

use sys::{Origin, ShortCStr};

/// The source `read` reads from: stdin, a raw fd, or an fd variable. The default
/// is stdin — `read` with no `-u`.
#[derive(Debug, Default)]
pub(crate) enum SourceFd {
    #[default]
    Stdin,
    RawFd(ShortCStr),
    FdVar(ShortCStr),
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
