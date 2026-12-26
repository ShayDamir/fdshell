// mutants: -C --lib -C --test -C strict -- -E 'test(/^glob::/) | binary(strict)'

//! Direct resolution of literal components and descent into subdirectories.
//!
//! Every open this module performs carries the walk's `resolve` policy: a
//! strict (base-rooted) walk passes `RESOLVE_NO_SYMLINKS` down, so a literal
//! component that is a symlink drops its branch like the patterned siblings
//! do instead of following the link across the base (task #737, README
//! "Strict mode": *every* openat2 through the strict base carries the flag).

use alloc::vec::Vec;
use sys::fcntl::{AT_SYMLINK_NOFOLLOW, O_DIRECTORY};
use sys::openat2::{OpenHow, openat2};
use sys::{LocalFd, ShortCStr};

use super::list;
use super::split::Parts;

/// A component with no pattern bytes: resolve it directly, no listing.
/// `resolve` is the walk's policy (0 for a CWD-rooted walk); the last
/// component's statx existence probe stays flag-free — it never traverses.
/// The resolver needs the whole set — `dirfd`, `idx`, `parts`, `last`,
/// `prefix`, `resolve`, `out`, `stack` — so one more argument here is cheaper
/// than a struct only this call site would fill (task #737).
#[allow(clippy::too_many_arguments)]
pub(super) fn literal_component(
    dirfd: &LocalFd,
    idx: usize,
    parts: &Parts,
    last: bool,
    prefix: &ShortCStr,
    resolve: u64,
    out: &mut Vec<Vec<u8>>,
    stack: &mut Vec<(LocalFd, usize, ShortCStr)>,
) {
    let Some(comp) = parts.comps.get(idx) else {
        return;
    };
    let mut dir = OpenHow::new(O_DIRECTORY as u64, 0);
    dir.resolve = resolve;
    let Ok(name) = ShortCStr::from_vec(comp.pat.clone()) else {
        return;
    };
    if last && !parts.dir_only {
        // The name came from the word, not a listing: it must exist. A
        // broken symlink exists (bash matches it), so stat the link itself.
        let exported = name.export();
        if sys::statx::statx(dirfd.at(), exported.as_ref(), AT_SYMLINK_NOFOLLOW).is_ok() {
            list::push_result(out, prefix, &comp.pat, false);
        }
        return;
    }
    let Ok(fd) = openat2(dirfd.at(), name.export(), &dir) else {
        return;
    };
    if last {
        list::push_result(out, prefix, &comp.pat, true);
    } else {
        descend(stack, idx, prefix, &name, fd);
    }
}

/// Push the next component for the freshly opened `fd`, under `name`.
pub(super) fn descend(
    stack: &mut Vec<(LocalFd, usize, ShortCStr)>,
    idx: usize,
    prefix: &ShortCStr,
    name: &ShortCStr,
    fd: LocalFd,
) {
    if let Some(child) = list::join(prefix, name) {
        stack.push((fd, idx + 1, child));
    }
}
