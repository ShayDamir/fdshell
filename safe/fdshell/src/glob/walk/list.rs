// mutants: --include-test fdshell --include-test strict

//! Listing an open directory and building result strings.

use alloc::vec::Vec;
use sys::{LocalFd, ShortCStr};

use crate::glob::r#match as m;
use crate::mask::MaskBit;

/// Call `on_match` once per entry of `dirfd` that passes the `.`/`..` skip
/// and `match_component`, borrowing the name from the current 4 KiB
/// `getdents64` batch — no copy is made for entries that do not match.
/// The loop ends silently on an unlistable directory (`Err`) or when the
/// batches are exhausted (`Ok(None)`).
pub(super) fn each_matching(
    dirfd: &LocalFd,
    pat: &[u8],
    mask: &[MaskBit],
    dotglob: bool,
    mut on_match: impl FnMut(&[u8]),
) {
    while let Ok(Some(batch)) = dirfd.dir_batch() {
        for entry in batch.iter() {
            if entry.name == b"." || entry.name == b".." {
                continue;
            }
            if m::match_component(pat, mask, entry.name, dotglob) {
                on_match(entry.name);
            }
        }
    }
}

/// `prefix` + name + `/`, as one path; `None` on a NUL byte or overflow.
pub(super) fn join(prefix: &ShortCStr, name: &ShortCStr) -> Option<ShortCStr> {
    let mut out = prefix.clone();
    out.push(name.clone());
    out.push_byte(b'/').ok()?;
    Some(out)
}

/// One matched entry: `prefix` + name, plus a trailing `/` when the pattern
/// demanded a directory. Silent drop when a push fails — a NUL byte in
/// `name` (unreachable from a listing, which cannot yield one).
pub(super) fn push_result(out: &mut Vec<ShortCStr>, prefix: &ShortCStr, name: &[u8], slash: bool) {
    let mut r = prefix.clone();
    if r.push_checked(name).is_err() || (slash && r.push_byte(b'/').is_err()) {
        return;
    }
    out.push(r);
}
