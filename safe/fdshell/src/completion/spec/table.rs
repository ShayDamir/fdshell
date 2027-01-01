//! The seed spec table: data only. Every `single_use` is a parser
//! `ensure!(…is_none())`, every enumerated list is the parser's own
//! accepted names, and every `no_file` is `false` — no seeded parser
//! has a no-file flag surface; `-x`/`-F` are pinned on synthetic
//! specs. Command identity is the first token's exact bytes, so a
//! path-qualified or unseeded name misses and takes the file
//! fallback.

mod specs;

use super::kind::{ArgKind, Flag, Spec};

const RESOLVE: &[&[u8]] = &[
    b"RESOLVE_NO_SYMLINKS",
    b"RESOLVE_NO_MAGICLINKS",
    b"RESOLVE_NO_XDEV",
    b"RESOLVE_BENEATH",
    b"RESOLVE_IN_ROOT",
    b"RESOLVE_CACHED",
];

const O_FLAGS: &[&[u8]] = &[
    b"O_RDONLY",
    b"O_WRONLY",
    b"O_RDWR",
    b"O_CREAT",
    b"O_EXCL",
    b"O_NOCTTY",
    b"O_TRUNC",
    b"O_APPEND",
    b"O_NONBLOCK",
    b"O_DSYNC",
    b"O_DIRECTORY",
    b"O_NOFOLLOW",
    b"O_PATH",
    b"O_CLOEXEC",
    b"O_SYNC",
];

const SEALS: &[&[u8]] = &[
    b"SHRINK",
    b"GROW",
    b"WRITE",
    b"SEAL",
    b"FUTURE_WRITE",
    b"EXEC",
];

pub(super) const fn boolean(short: Option<u8>, long: Option<&'static [u8]>) -> Flag<'static> {
    Flag::boolean(short, long)
}

pub(super) const fn help() -> Flag<'static> {
    Flag::boolean(Some(b'h'), Some(b"--help"))
}

pub(super) const fn long_help() -> Flag<'static> {
    Flag::boolean(None, Some(b"--help"))
}

pub(super) const fn dir() -> Flag<'static> {
    Flag::takes(None, Some(b"--dir"), ArgKind::Free, true, true)
}

pub(super) const fn takes_long(long: &'static [u8], kind: ArgKind<'static>) -> Flag<'static> {
    Flag::takes(None, Some(long), kind, true, false)
}

pub(super) const fn spec(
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

pub(crate) fn lookup(name: &[u8]) -> Option<&'static Spec<'static>> {
    specs::SPECS.iter().find(|entry| entry.name == name)
}

#[cfg(test)]
mod tests;
