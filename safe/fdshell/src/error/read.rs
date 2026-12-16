//! read builtin errors.

/// [ReadError] read builtin errors
#[derive(displaydoc::Display, Debug)]
pub(crate) enum ReadError {
    /// invalid argument for -{0} flag
    InvalidArgument(char),
    /// variable not found
    VarNotFound,
    /// fd variable target not yet supported
    FdVarUnsupported,
}

impl core::error::Error for ReadError {}
