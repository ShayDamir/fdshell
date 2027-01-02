//! Builders for registry entries: the shared spellings every builtin
//! entry is written from, so a flag's shape is decided once here.

use super::{ArgKind, Flag, Spec};

pub const fn boolean(short: Option<u8>, long: Option<&'static [u8]>) -> Flag<'static> {
    Flag::boolean(short, long)
}

pub const fn help() -> Flag<'static> {
    Flag::boolean(Some(b'h'), Some(b"--help"))
}

pub const fn long_help() -> Flag<'static> {
    Flag::boolean(None, Some(b"--help"))
}

pub const fn dir() -> Flag<'static> {
    Flag::takes(None, Some(b"--dir"), ArgKind::Free, true, true)
}

pub const fn takes_long(long: &'static [u8], kind: ArgKind<'static>) -> Flag<'static> {
    Flag::takes(None, Some(long), kind, true, false)
}

pub const fn spec(
    name: &'static [u8],
    flags: &'static [Flag<'static>],
    positional: ArgKind<'static>,
) -> Spec<'static> {
    Spec {
        name,
        flags,
        positional,
        no_file: false,
    }
}

#[cfg(test)]
mod tests;
