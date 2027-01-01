#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod args;
mod error;

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::LocalFd;

use crate::args::parse_args;
use crate::error::FdsendError;

fn main() -> ! {
    match run() {
        Ok(()) => sys::exit(0),
        Err(report) => {
            let s = sys::format!("{report:?}\n").unwrap_or_else(|_| sys::ShortCStr::new());
            let _ = sys::ERR.write_str(&s);
            sys::exit(1);
        }
    }
}

fn run() -> Result<(), Report<FdsendError>> {
    sys::stdio::init().change_context(FdsendError::Init)?;
    let cmdline = sys::cmdline::read_cmdline().change_context(FdsendError::Init)?;
    let argv: Vec<sys::ShortCStr> = cmdline.iter().skip(1).cloned().collect();
    let (tag, fds) = parse_args(&argv)?;
    let sock = socket()?;
    if fds.is_empty() {
        // Reachable only via `fdsend ready`: the tag-only frame.
        sock.send_ready().change_context(FdsendError::SendFailed)?;
    } else {
        for raw in fds {
            send_one(&sock, &tag, raw)?;
        }
    }
    Ok(())
}

fn socket() -> Result<LocalFd, Report<FdsendError>> {
    let Some(value) = sys::env::getenv(c"FDSHELL_SOCKET") else {
        return Err(FdsendError::MissingSocket.into());
    };
    let imported =
        sys::ImportedFd::from_shortcstr(&value).change_context(FdsendError::InvalidSocket)?;
    let sock = imported
        .try_into_local()
        .change_context(FdsendError::InvalidSocket)?;
    sys::shellfd::set_capture_active(true);
    Ok(sock)
}

fn send_one(sock: &LocalFd, tag: &sys::ShortCStr, raw: i32) -> Result<(), Report<FdsendError>> {
    let imported = sys::ImportedFd::from_number(raw).change_context(FdsendError::InvalidFd)?;
    let dup = imported
        .try_dup_above(3)
        .change_context(FdsendError::FdFailed)?;
    sock.send_fd(&dup, tag.export())
        .change_context(FdsendError::SendFailed)
}
