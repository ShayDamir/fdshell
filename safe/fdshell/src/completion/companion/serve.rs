//! The reference companion: serve the #945 protocol from the dirfd
//! handed over at launch, and nothing else. The request carries no path
//! and no fd number — `candidates_from` resolves the directory part with
//! `openat2` relative to the handed dirfd, through the shared `DirCache`,
//! so its answers match the in-shell path provider by construction.
//! EOF or a malformed frame ends the loop; the shell reaps the exit.

use alloc::vec::Vec;
use core::ffi::CStr;

use sys::{LocalFd, ShortCStr};

use super::{io, wire};
use crate::completion::cache::DirCache;
use crate::completion::path::candidates_from;

const SOCK_ENV: &CStr = c"FDSHELL_COMPANION_SOCK";
const DIRFD_ENV: &CStr = c"FDSHELL_COMPANION_DIRFD";

/// Serve until the shell end closes (EOF) or a frame is malformed,
/// answering with the process exit code: 0 served, 2 no hand-off. The
/// environment lookup is injected so the hand-off is testable without
/// mutating the process environment.
pub(crate) fn serve(get: &dyn Fn(&CStr) -> Option<ShortCStr>) -> i32 {
    let Some((sock, root)) = import_with(get) else {
        return 2;
    };
    // The pair was created `SOCK_NONBLOCK`; the frame loop is blocking.
    let _ = sock.set_blocking();
    run_loop(&sock, &root);
    0
}

fn run_loop(fd: &LocalFd, root: &LocalFd) {
    let mut cache = DirCache::default();
    while handle_one_frame(fd, root, &mut cache) {}
}

fn import_with(get: &dyn Fn(&CStr) -> Option<ShortCStr>) -> Option<(LocalFd, LocalFd)> {
    let sock = get(SOCK_ENV)?;
    let root = get(DIRFD_ENV)?;
    let sock = sys::ImportedFd::from_shortcstr(&sock)
        .ok()?
        .try_into_local()
        .ok()?;
    let root = sys::ImportedFd::from_shortcstr(&root)
        .ok()?
        .try_into_local()
        .ok()?;
    Some((sock, root))
}

/// One request frame in, one response frame out. `false` ends the loop:
/// EOF, a malformed request, an unencodable answer, or a failed write.
pub(crate) fn handle_one_frame(fd: &LocalFd, root: &LocalFd, cache: &mut DirCache) -> bool {
    let Some(payload) = io::read_frame(fd) else {
        return false;
    };
    let Some((_buffer, _cursor, word)) = wire::decode_request(&payload) else {
        return false;
    };
    let candidates = candidates_from(Some(root), cache, word);
    respond(fd, &candidates)
}

fn respond(fd: &LocalFd, candidates: &[Vec<u8>]) -> bool {
    let Some(frame) = wire::response::encode_response(candidates) else {
        return false;
    };
    fd.write_all(&frame).is_ok()
}

#[cfg(test)]
mod tests;
