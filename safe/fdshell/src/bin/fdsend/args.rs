use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail, ensure};
use sys::ShortCStr;

use crate::error::FdsendError;

/// Parse `fdsend TAG FD [FD...]`: the first word is the tag, taken
/// verbatim; each remaining word is a decimal fd number, in argv order.
pub fn parse_args(argv: &[ShortCStr]) -> Result<(ShortCStr, Vec<i32>), Report<FdsendError>> {
    let Some(tag) = argv.first().cloned() else {
        bail!(FdsendError::MissingTag);
    };
    if argv.len() < 2 {
        bail!(FdsendError::MissingFd);
    }
    let mut fds = Vec::with_capacity(argv.len() - 1);
    for word in argv.get(1..).unwrap_or_default() {
        let raw: i32 = word.parse().change_context(FdsendError::InvalidFd)?;
        ensure!(raw >= 0, FdsendError::InvalidFd);
        fds.push(raw);
    }
    Ok((tag, fds))
}

#[cfg(test)]
mod tests;
