//! Real specs for the delegated builtins whose parsers take only
//! `--dirfd`/`--mode`/`--resolve`-style free or enumerated values:
//! every flag value is a separate word or `=`-form (`required`),
//! overwriting assignments are not `single_use`, and only the path
//! positional is a file.

use crate::spec::ArgKind;
use crate::spec::build::{help, spec, takes_long};
use crate::specs::Entry;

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
    b"O_TMPFILE",
];

const SEALS: &[&[u8]] = &[
    b"SHRINK",
    b"GROW",
    b"WRITE",
    b"SEAL",
    b"FUTURE_WRITE",
    b"EXEC",
];

pub(super) const DELEGATED: [Entry; 4] = [
    Entry::Spec(spec(
        b"mkdirat",
        &[
            takes_long(b"--dirfd", ArgKind::Free),
            takes_long(b"--mode", ArgKind::Free),
            takes_long(b"--resolve", ArgKind::Values(RESOLVE)),
            help(),
        ],
        ArgKind::File,
    )),
    Entry::Spec(spec(
        b"mkfifoat",
        &[
            takes_long(b"--dirfd", ArgKind::Free),
            takes_long(b"--mode", ArgKind::Free),
            takes_long(b"--resolve", ArgKind::Values(RESOLVE)),
            help(),
        ],
        ArgKind::File,
    )),
    Entry::Spec(spec(
        b"openat2",
        &[
            takes_long(b"--dirfd", ArgKind::Free),
            takes_long(b"--same-as", ArgKind::Free),
            takes_long(b"--flags", ArgKind::Values(O_FLAGS)),
            takes_long(b"--mode", ArgKind::Free),
            crate::spec::build::boolean(None, Some(b"--path")),
            takes_long(b"--resolve", ArgKind::Values(RESOLVE)),
            help(),
        ],
        ArgKind::File,
    )),
    Entry::Spec(spec(
        b"memfd",
        &[
            takes_long(b"--name", ArgKind::Free),
            takes_long(b"--size", ArgKind::Free),
            takes_long(b"--seal", ArgKind::Values(SEALS)),
            help(),
        ],
        ArgKind::Free,
    )),
];
