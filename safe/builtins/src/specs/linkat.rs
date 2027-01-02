//! The `linkat` spec, in its own group: `flagged.rs` is at the line
//! budget, so a new delegated builtin gets a one-entry group here.

use crate::spec::ArgKind;
use crate::spec::build::{help, spec, takes_long};
use crate::specs::Entry;

const FLAGS: &[&[u8]] = &[b"AT_EMPTY_PATH", b"AT_SYMLINK_NOFOLLOW"];

pub(super) const LINKAT: [Entry; 1] = [Entry::Spec(spec(
    b"linkat",
    &[
        takes_long(b"--olddirfd", ArgKind::Free),
        takes_long(b"--newdirfd", ArgKind::Free),
        takes_long(b"--flags", ArgKind::Values(FLAGS)),
        help(),
    ],
    ArgKind::File,
))];
