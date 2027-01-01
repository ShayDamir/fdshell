/// Errors reported by the `fdsend` helper binary.
#[derive(Debug, displaydoc::Display)]
pub enum FdsendError {
    /// failed to initialize stdio or read the command line
    Init,
    /// missing tag: usage is `fdsend TAG FD [FD...]`
    MissingTag,
    /// missing file descriptor: give at least one fd number after the tag
    MissingFd,
    /// invalid file descriptor: expected a decimal number for an open descriptor
    InvalidFd,
    /// ready takes no file descriptors: fdsend ready sends the tag only
    ReadyTakesNoFds,
    /// FDSHELL_SOCKET is not set: run fdsend from within fdshell
    MissingSocket,
    /// FDSHELL_SOCKET is not a valid socket descriptor
    InvalidSocket,
    /// failed to duplicate a file descriptor for sending
    FdFailed,
    /// failed to send a file descriptor to the shell
    SendFailed,
}

impl core::error::Error for FdsendError {}

#[cfg(test)]
mod tests;
