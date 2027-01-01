//! The seeded `Spec` entries, built from the builders in `super`.

use super::super::kind::{ArgKind, Spec};
use super::{O_FLAGS, RESOLVE, SEALS, boolean, dir, help, long_help, spec, takes_long};

pub(super) const SPECS: &[Spec<'static>] = &[
    spec(b"ls", &[dir(), help()], ArgKind::File),
    spec(b"readlink", &[dir(), help()], ArgKind::File),
    spec(
        b"statx",
        &[dir(), boolean(None, Some(b"--nofollow")), help()],
        ArgKind::File,
    ),
    spec(
        b"mkdirat",
        &[
            takes_long(b"--dirfd", ArgKind::Free),
            takes_long(b"--mode", ArgKind::Free),
            takes_long(b"--resolve", ArgKind::Values(RESOLVE)),
            help(),
        ],
        ArgKind::File,
    ),
    spec(
        b"openat2",
        &[
            takes_long(b"--dirfd", ArgKind::Free),
            takes_long(b"--same-as", ArgKind::Free),
            takes_long(b"--flags", ArgKind::Values(O_FLAGS)),
            takes_long(b"--mode", ArgKind::Free),
            boolean(None, Some(b"--path")),
            takes_long(b"--resolve", ArgKind::Values(RESOLVE)),
            help(),
        ],
        ArgKind::File,
    ),
    spec(
        b"memfd",
        &[
            takes_long(b"--name", ArgKind::Free),
            takes_long(b"--size", ArgKind::Free),
            takes_long(b"--seal", ArgKind::Values(SEALS)),
            help(),
        ],
        ArgKind::Free,
    ),
    spec(
        b"flock",
        &[
            boolean(None, Some(b"--shared")),
            boolean(None, Some(b"--unlock")),
            boolean(None, Some(b"--wait")),
            boolean(None, Some(b"--nowait")),
            help(),
        ],
        ArgKind::Free,
    ),
    spec(
        b"command",
        &[
            boolean(Some(b'p'), None),
            boolean(Some(b'v'), None),
            boolean(Some(b'V'), None),
            long_help(),
        ],
        ArgKind::Free,
    ),
    spec(
        b"type",
        &[
            boolean(Some(b'a'), None),
            boolean(Some(b'f'), None),
            boolean(Some(b'p'), None),
            boolean(Some(b'P'), None),
            boolean(Some(b't'), None),
            long_help(),
        ],
        ArgKind::Free,
    ),
    spec(b"echo", &[], ArgKind::Free),
    spec(b"pwd", &[], ArgKind::Free),
    spec(b"true", &[], ArgKind::Free),
    spec(b"false", &[], ArgKind::Free),
];
