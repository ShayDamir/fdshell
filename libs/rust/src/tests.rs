#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use super::*;

#[test]
fn send_fd_rejects_interior_nul() {
    let err = send_fd(-1, -1, b"a\0b").unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn send_fd_rejects_tag_over_max_with_e2big() {
    let tag = vec![b'a'; TAG_MAX];
    let err = send_fd(-1, -1, &tag).unwrap_err();
    assert_eq!(err.raw_os_error(), Some(libc::E2BIG));
}

#[test]
fn send_fd_accepts_tag_at_max_boundary() {
    // TAG_MAX - 1 bytes + NUL == TAG_MAX: length check passes, so the
    // failure (if any) must come from the dup of the invalid source fd.
    let tag = vec![b'a'; TAG_MAX - 1];
    let err = send_fd(-1, -1, &tag).unwrap_err();
    assert_eq!(err.raw_os_error(), Some(libc::EBADF));
}

#[test]
fn send_fd_bad_source_fd_preserves_ebadf() {
    let err = send_fd(-1, -1, b"tag").unwrap_err();
    assert_eq!(err.raw_os_error(), Some(libc::EBADF));
}

#[test]
fn send_fd_bad_socket_preserves_ebadf_after_dup() {
    // The source fd dups fine, so the failure comes from sendmsg on
    // the invalid socket and the dup is closed on the error path.
    let mut fds = [0i32; 2];
    // SAFETY: `fds` has room for the two descriptors the call writes.
    assert_eq!(unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) }, 0);
    let err = send_fd(-1, fds[0], b"tag").unwrap_err();
    assert_eq!(err.raw_os_error(), Some(libc::EBADF));
    // SAFETY: closing descriptors owned by this test.
    unsafe {
        libc::close(fds[0]);
        libc::close(fds[1]);
    }
}
