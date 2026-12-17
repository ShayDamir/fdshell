// mutants: -C --lib -C --test -C strict -- -E 'test(/^glob::/) | binary(strict)'

//! Component walk for one pattern word (explicit work stack, no recursion).

mod descend;
mod list;
mod split;

use alloc::vec;
use alloc::vec::Vec;
use sys::fcntl::O_DIRECTORY;
use sys::openat2::{OpenHow, openat2};
use sys::{AtFd, LocalFd, ShortCStr};

use super::r#match as m;
use crate::mask::MaskBit;

/// All matching full result strings, bytewise-sorted; empty when nothing
/// matches. A directory that cannot be opened or listed drops its branch
/// silently (bash behavior: no error, no stderr). `dotglob` lets unquoted
/// pattern bytes match a name's leading `.`; `.`/`..` are never listed, for
/// any pattern (bash: even `dotglob; echo .*` lists only real dotfiles).
/// A relative pattern is rooted at `base` — the strict mode's resolution base
/// (the user's pin or the pinned `%CWD` fd) — or at the process CWD when
/// `base` is `None`.
pub(super) fn walk(
    word: &ShortCStr,
    mask: &[MaskBit],
    dotglob: bool,
    base: Option<&LocalFd>,
) -> Vec<Vec<u8>> {
    let Ok(bytes) = word.as_bytes() else {
        return Vec::new();
    };
    let parts = split::split(bytes, mask);
    let mut dir = OpenHow::new(O_DIRECTORY as u64, 0);
    if base.is_some() {
        // The base-rooted walk is the strict walk: `RESOLVE_NO_SYMLINKS`
        // rejects a symlink component (the branch drops, silent, bash-shaped)
        // instead of following it across the base (README "Strict mode").
        dir.resolve = sys::openat2::RESOLVE_NO_SYMLINKS;
    }
    let root = if parts.absolute {
        openat2(AtFd::cwd(), c"/", &dir)
    } else if let Some(fd) = base {
        openat2(AtFd::from(fd), c".", &dir)
    } else {
        openat2(AtFd::cwd(), c".", &dir)
    };
    let Ok(root) = root else {
        return Vec::new();
    };
    let prefix = ShortCStr::from(if parts.absolute { c"/" } else { c"" });
    let mut stack = vec![(root, 0usize, prefix)];
    let mut out = Vec::new();
    while let Some((dirfd, idx, prefix)) = stack.pop() {
        let Some(comp) = parts.comps.get(idx) else {
            // Only reachable for a zero-component word: the pattern is just
            // `/` and the root (a directory by construction) is the result.
            out.push(prefix.as_bytes().unwrap_or(b"").to_vec());
            continue;
        };
        let last = idx + 1 == parts.comps.len();
        if comp.literal {
            descend::literal_component(
                &dirfd,
                idx,
                &parts,
                last,
                &prefix,
                dir.resolve,
                &mut out,
                &mut stack,
            );
            continue;
        }
        for name in list::list(&dirfd) {
            // `.`/`..` are never glob results (bash: not even for `.*`).
            if name == b"." || name == b".." {
                continue;
            }
            if !m::match_component(&comp.pat, &comp.mask, &name, dotglob) {
                continue;
            }
            let Ok(entry) = ShortCStr::from_vec(name) else {
                continue;
            };
            if last {
                // A listed entry exists by construction; only the directory
                // constraint needs a check.
                if !parts.dir_only {
                    list::push_result(&mut out, &prefix, &entry, false);
                } else if openat2(dirfd.at(), entry.export(), &dir).is_ok() {
                    list::push_result(&mut out, &prefix, &entry, true);
                }
            } else if let Ok(fd) = openat2(dirfd.at(), entry.export(), &dir) {
                descend::descend(&mut stack, idx, &prefix, &entry, fd);
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests;
