//! Real specs for the remaining delegated builtins. Where a
//! `--flags` value is enumerated, the list holds the parser's own
//! accepted names (hex escapes stay unlisted). All flag values are
//! a separate word or `=`-form (`required`) and accumulating `|=`
//! assignments are not `single_use`.

use crate::spec::ArgKind;
use crate::spec::build::{boolean, help, spec, takes_long};
use crate::specs::Entry;

const RENAME: &[&[u8]] = &[b"RENAME_NOREPLACE", b"RENAME_EXCHANGE", b"RENAME_WHITEOUT"];

const PIPE: &[&[u8]] = &[b"O_NONBLOCK", b"O_DIRECT"];

pub(super) const FLAGGED: [Entry; 9] = [
    Entry::Spec(spec(
        b"renameat2",
        &[
            takes_long(b"--olddirfd", ArgKind::Free),
            takes_long(b"--newdirfd", ArgKind::Free),
            takes_long(b"--flags", ArgKind::Values(RENAME)),
            help(),
        ],
        ArgKind::File,
    )),
    Entry::Spec(spec(
        b"unlinkat",
        &[
            takes_long(b"--dirfd", ArgKind::Free),
            takes_long(b"--flags", ArgKind::Values(&[b"AT_REMOVEDIR"])),
            help(),
        ],
        ArgKind::File,
    )),
    Entry::Spec(spec(
        b"utimensat",
        &[
            takes_long(b"--dirfd", ArgKind::Free),
            takes_long(b"--atime", ArgKind::Free),
            takes_long(b"--mtime", ArgKind::Free),
            takes_long(b"--flags", ArgKind::Values(&[b"AT_SYMLINK_NOFOLLOW"])),
            help(),
        ],
        ArgKind::File,
    )),
    Entry::Spec(spec(
        b"pipe",
        &[takes_long(b"--flags", ArgKind::Values(PIPE)), help()],
        ArgKind::Free,
    )),
    Entry::Spec(spec(
        b"timerfd",
        &[
            boolean(None, Some(b"--periodic")),
            takes_long(b"--flags", ArgKind::Values(&[b"TFD_NONBLOCK"])),
            help(),
        ],
        ArgKind::Free,
    )),
    Entry::Spec(spec(
        b"eventfd",
        &[
            takes_long(
                b"--flags",
                ArgKind::Values(&[b"EFD_NONBLOCK", b"EFD_SEMAPHORE"]),
            ),
            help(),
        ],
        ArgKind::Free,
    )),
    Entry::Spec(spec(
        b"splice",
        &[
            takes_long(
                b"--flags",
                ArgKind::Values(&[b"SPLICE_F_MOVE", b"SPLICE_F_NONBLOCK", b"SPLICE_F_MORE"]),
            ),
            help(),
        ],
        ArgKind::Free,
    )),
    Entry::Spec(spec(
        b"fchmod",
        &[
            takes_long(b"--fd", ArgKind::Free),
            takes_long(b"--mode", ArgKind::Free),
            help(),
        ],
        ArgKind::Free,
    )),
    Entry::Spec(spec(
        b"symlinkat",
        &[takes_long(b"--dirfd", ArgKind::Free), help()],
        ArgKind::File,
    )),
];
