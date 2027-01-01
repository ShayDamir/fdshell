use std::env;
use std::io;

use crate::PROTOCOL_VERSION;

/// Read the socket number from `FDSHELL_SOCKET`.
///
/// Missing, non-UTF-8, non-numeric or negative values are errors naming
/// `FDSHELL_SOCKET`.
pub fn socket_fd() -> io::Result<i32> {
    let value = match env::var("FDSHELL_SOCKET") {
        Ok(value) => value,
        Err(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "FDSHELL_SOCKET is not set or is not valid UTF-8",
            ));
        }
    };
    let parsed: i32 = match value.parse() {
        Ok(parsed) => parsed,
        Err(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "FDSHELL_SOCKET is not a valid file descriptor number",
            ));
        }
    };
    if parsed < 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "FDSHELL_SOCKET is not a valid file descriptor number",
        ));
    }
    Ok(parsed)
}

/// Read `FDSHELL_PROTOCOL`, capped at this crate's version.
///
/// Absent, non-numeric, negative or `0` values mean a pre-spec parent and
/// answer [`PROTOCOL_VERSION`].
pub fn protocol_version() -> u32 {
    let Some(value) = env::var("FDSHELL_PROTOCOL").ok() else {
        return PROTOCOL_VERSION;
    };
    let Ok(parsed) = value.parse::<u32>() else {
        return PROTOCOL_VERSION;
    };
    if parsed == 0 {
        return PROTOCOL_VERSION;
    }
    parsed.min(PROTOCOL_VERSION)
}

#[cfg(test)]
mod tests;
