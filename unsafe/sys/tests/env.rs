#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use sys::env::{Cwd, cs_path, getcwd, getcwd_into, getcwd_into_or_owned, getenv};
use testutil::{Scratch, scratch};

#[test]
fn getenv_returns_set_value() {
    // SAFETY: each nextest test runs in its own process, so mutating the
    // process environment here cannot race with other tests.
    unsafe { std::env::set_var("FDSHELL_TEST_VAR", "hello_env") };
    // A stub returning None (or an empty Some) would fail this exact-value check.
    let v = getenv(c"FDSHELL_TEST_VAR");
    assert_eq!(v.unwrap().as_bytes().unwrap(), b"hello_env");
    // SAFETY: same process-isolation reasoning as above.
    unsafe { std::env::remove_var("FDSHELL_TEST_VAR") };
}

#[test]
fn getenv_unset_returns_none() {
    // SAFETY: same process-isolation reasoning as above.
    unsafe { std::env::remove_var("FDSHELL_DEFINITELY_UNSET_VAR") };
    let v = getenv(c"FDSHELL_DEFINITELY_UNSET_VAR");
    assert!(v.is_none());
}

/// The system default path is a non-empty list of absolute directories: the
/// `None` and empty-string stubs of `cs_path` fail this exact shape, and the
/// string is a colon list (`/` in it) so a search can split it.
#[test]
fn cs_path_is_a_non_empty_directory_list() {
    let path = cs_path().unwrap();
    let bytes = path.as_bytes().unwrap();
    assert!(!bytes.is_empty(), "cs_path is empty");
    assert!(
        bytes.contains(&b'/'),
        "cs_path has no directory: {:?}",
        bytes
    );
}

/// At a shallow CWD the result is the exact current directory, byte for byte.
#[test]
fn getcwd_shallow_returns_cwd() {
    let expected = std::env::current_dir().unwrap();
    let actual = getcwd().unwrap();
    assert_eq!(actual, expected.to_str().unwrap().as_bytes());
}

/// `getcwd_into` writes the path into the caller's buffer and returns
/// its length, allocating nothing.
#[test]
fn getcwd_into_fills_caller_buffer() {
    let expected = std::env::current_dir().unwrap();
    let mut buf = [0u8; 4096];
    let len = getcwd_into(&mut buf).unwrap();
    assert_eq!(
        buf.get(..len).unwrap(),
        expected.to_str().unwrap().as_bytes()
    );
}

/// The borrowed-or-owned shape: a buffer that fits answers `Borrowed`,
/// a too-small buffer falls back to the heap retry and answers `Owned`
/// with the whole path.
#[test]
fn getcwd_into_or_owned_borrows_then_falls_back() {
    let expected = std::env::current_dir().unwrap();
    let mut roomy = [0u8; 4096];
    let roomy_cwd = getcwd_into_or_owned(&mut roomy).unwrap();
    assert!(
        matches!(roomy_cwd, Cwd::Borrowed(_)),
        "a 4 KiB buffer holds a shallow CWD"
    );
    assert_eq!(roomy_cwd.as_bytes(), expected.to_str().unwrap().as_bytes());
    let mut tiny = [0u8; 1];
    let tiny_cwd = getcwd_into_or_owned(&mut tiny).unwrap();
    assert!(
        matches!(tiny_cwd, Cwd::Owned(_)),
        "a 1-byte buffer cannot hold a CWD"
    );
    assert_eq!(tiny_cwd.as_bytes(), expected.to_str().unwrap().as_bytes());
}

/// A deleted CWD fails the initial 4 KiB stack attempt with ENOENT — a
/// non-too-small errno is returned as-is, no growth helps.
#[test]
fn getcwd_deleted_cwd_fails_enoent() {
    let original = std::env::current_dir().unwrap();
    let root = scratch("env");
    std::env::set_current_dir(&*root).unwrap();
    // The pin: the CWD is deleted under the process, so the guard's own
    // `remove_dir_all` later finds nothing and stays a no-op.
    std::fs::remove_dir_all(&*root).unwrap();
    let err = match getcwd() {
        Ok(_) => panic!("getcwd succeeded on a deleted CWD"),
        Err(e) => e,
    };
    assert_eq!(err.syscall(), "getcwd");
    assert_eq!(err.errno(), libc::ENOENT);
    std::env::set_current_dir(&original).unwrap();
}

/// One directory level's name: zero-padded index, `name_len` bytes wide.
fn deep_name(i: usize, name_len: usize) -> String {
    format!("{i:0name_len$}")
}

/// A scratch root with `levels` nested dirs; the CWD is left at the deepest
/// dir. An absolute mkdir/chdir argument is capped at PATH_MAX, so the tree
/// is built one relative component at a time. The root is a shared-guard dir
/// (exclusive, pid + counter) whose `Drop` removes it after this `Drop` has
/// walked the levels back out, so a panicking test still gets its tree out of
/// the temp dir.
struct DeepTree {
    root: Scratch,
    original: PathBuf,
    levels: usize,
    name_len: usize,
}

impl DeepTree {
    fn new(levels: usize, name_len: usize) -> Self {
        let original = std::env::current_dir().unwrap();
        let root = scratch("env");
        // Build the guard before descending so a mid-descent panic still
        // runs the best-effort cleanup.
        let tree = Self {
            root,
            original,
            levels,
            name_len,
        };
        std::env::set_current_dir(&*tree.root).unwrap();
        for i in 0..levels {
            let name = deep_name(i, name_len);
            std::fs::create_dir(&name).unwrap();
            std::env::set_current_dir(&name).unwrap();
        }
        tree
    }
}

impl Drop for DeepTree {
    fn drop(&mut self) {
        // Best-effort: descend to the deepest level that still exists, then
        // chdir("..") + rmdir per level — every path argument is one relative
        // component (a full deep path would exceed PATH_MAX), and every error
        // is ignored so cleanup always runs to completion.
        let _ = std::env::set_current_dir(&*self.root);
        let mut depth = 0;
        for i in 0..self.levels {
            if std::env::set_current_dir(deep_name(i, self.name_len)).is_err() {
                break;
            }
            depth = i + 1;
        }
        for i in (0..depth).rev() {
            let _ = std::env::set_current_dir("..");
            let _ = std::fs::remove_dir(deep_name(i, self.name_len));
        }
        let _ = std::env::set_current_dir(&self.original);
    }
}

/// A CWD past 4 KiB (100 levels of 50-char names, ~5.1 KB) is returned in
/// full — the pre-fix fixed 4 KiB buffer failed here.
#[test]
fn getcwd_returns_deep_path_over_4k() {
    const LEVELS: usize = 100;
    const NAME_LEN: usize = 50;
    let _tree = DeepTree::new(LEVELS, NAME_LEN);
    let expected = std::env::current_dir().unwrap();
    let path = expected.to_str().unwrap();
    assert!(path.len() > 4096, "path is only {} bytes", path.len());
    assert_eq!(getcwd().unwrap(), path.as_bytes());
}

/// A CWD ~10.2 KB (200 levels of 50-char names) does not fit the first
/// 8 KiB heap buffer, so it pins the growth loop: the loop's
/// `buffer_too_small(e)` match guard → `false` mutant stops growing after
/// the first heap attempt and would fail here.
#[test]
fn getcwd_returns_deep_path_over_8k() {
    const LEVELS: usize = 200;
    const NAME_LEN: usize = 50;
    let _tree = DeepTree::new(LEVELS, NAME_LEN);
    let expected = std::env::current_dir().unwrap();
    let path = expected.to_str().unwrap();
    assert!(path.len() > 8192, "path is only {} bytes", path.len());
    assert_eq!(getcwd().unwrap(), path.as_bytes());
}

/// A CWD ~768 KB (3000 levels of 255-char names) sits in the (512 KiB, 1 MiB)
/// band — it needs the full 1 MiB buffer. It pins the cap boundary: the `>`
/// → `>=` / `==` mutants on the cap check make the effective cap 512 KiB and
/// would fail here. The over-cap test cannot pin this, since it asserts
/// `Err`, which any earlier-terminating variant also satisfies.
#[test]
fn getcwd_returns_deep_path_under_cap() {
    const LEVELS: usize = 3000;
    const NAME_LEN: usize = 255;
    let _tree = DeepTree::new(LEVELS, NAME_LEN);
    let expected = std::env::current_dir().unwrap();
    let path = expected.to_str().unwrap();
    assert!(path.len() > 512 * 1024, "path is only {} bytes", path.len());
    assert!(path.len() < 1024 * 1024, "path is {} bytes", path.len());
    assert_eq!(getcwd().unwrap(), path.as_bytes());
}

/// A CWD past the 1 MiB retry cap (4097 levels of 255-char names, ~1.05 MB)
/// fails with `E2BIG`: **no buffer we will allocate fits**. The exact errno is
/// the load-bearing part of the pin — the loop's answer used to be "the last
/// too-small errno", which made every guard mutant converge on a byte-identical
/// `ERANGE`. `buffer_too_small` mutated to `true` swallows a foreign errno and
/// grows to the cap (`getcwd_deleted_cwd_fails_enoent` is the twin that sees
/// it); mutated to `false`, or with its first `==` → `!=`, growth stops at the
/// first attempt and the raw `ERANGE` is reported here.
#[test]
fn getcwd_over_cap_returns_error() {
    const LEVELS: usize = 4097;
    const NAME_LEN: usize = 255;
    let _tree = DeepTree::new(LEVELS, NAME_LEN);
    let err = match getcwd() {
        Ok(_) => panic!("getcwd succeeded past the 1 MiB cap"),
        Err(e) => e,
    };
    assert_eq!(err.syscall(), "getcwd");
    assert_eq!(err.errno(), libc::E2BIG);
}
