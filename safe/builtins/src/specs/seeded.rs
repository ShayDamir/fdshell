//! The non-delegated builtin specs: directory builtins with a
//! single-use `--dir`, boolean-flag commands, and the flag-less
//! commands whose empty flag list is itself the spec.

use crate::spec::ArgKind;
use crate::spec::build::{boolean, dir, help, long_help, spec};
use crate::specs::Entry;

pub(super) const SEEDED: [Entry; 10] = [
    Entry::Spec(spec(b"ls", &[dir(), help()], ArgKind::File)),
    Entry::Spec(spec(b"readlink", &[dir(), help()], ArgKind::File)),
    Entry::Spec(spec(
        b"statx",
        &[dir(), boolean(None, Some(b"--nofollow")), help()],
        ArgKind::File,
    )),
    Entry::Spec(spec(
        b"flock",
        &[
            boolean(None, Some(b"--shared")),
            boolean(None, Some(b"--unlock")),
            boolean(None, Some(b"--wait")),
            boolean(None, Some(b"--nowait")),
            help(),
        ],
        ArgKind::Free,
    )),
    Entry::Spec(spec(
        b"command",
        &[
            boolean(Some(b'p'), None),
            boolean(Some(b'v'), None),
            boolean(Some(b'V'), None),
            long_help(),
        ],
        ArgKind::Free,
    )),
    Entry::Spec(spec(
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
    )),
    Entry::Spec(spec(b"echo", &[], ArgKind::Free)),
    Entry::Spec(spec(b"pwd", &[], ArgKind::Free)),
    Entry::Spec(spec(b"true", &[], ArgKind::Free)),
    Entry::Spec(spec(b"false", &[], ArgKind::Free)),
];
