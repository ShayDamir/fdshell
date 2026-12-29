use sys::ShortCStr;
use sys::stat::{FileStat, S_IFDIR, S_IFREG};

use super::accept;
use crate::intercept::fc_cmd::edit::Temp;

/// A fabricated stat for the predicate: `dev`/`ino`/`uid` are the arms under test, the
/// rest is filler. `S_IFREG | 0o600` is the create file's shape; the owner arm is the
/// write-and-rename shape.
fn stat(dev: u64, ino: u64, uid: u32, mode: u32) -> FileStat {
    FileStat {
        ino,
        mode,
        uid,
        gid: uid,
        dev,
        rdev: 0,
        size: 0,
        atime: 0,
        atime_nsec: 0,
        mtime: 0,
        mtime_nsec: 0,
    }
}

fn temp(dev: u64, ino: u64) -> Temp {
    Temp {
        name: ShortCStr::from(c"/tmp/fdshell-fc-00000000"),
        dev,
        ino,
    }
}

/// The create identity wins outright: a same-inode file passes whatever its mode or owner
/// says, because it is the file the shell made.
#[test]
fn the_create_identity_is_accepted() {
    let st = stat(7, 42, 9999, S_IFDIR | 0o755);
    assert!(accept(&st, &temp(7, 42)));
}

/// A different inode owned by the effective uid passes as a regular file — the
/// write-and-rename editor's shape.
#[test]
fn an_own_regular_replacement_is_accepted() {
    let st = stat(7, 43, sys::unistd::geteuid(), S_IFREG | 0o600);
    assert!(accept(&st, &temp(7, 42)));
}

/// A different inode owned by someone else is refused even as a regular file: the
/// cross-user swap in a non-sticky directory, the attack the uid arm exists for.
#[test]
fn a_foreign_owned_regular_file_is_refused() {
    let st = stat(7, 43, sys::unistd::geteuid() + 1, S_IFREG | 0o644);
    assert!(!accept(&st, &temp(7, 42)));
}

/// A directory owned by the user is refused: regular only, whatever the owner.
#[test]
fn an_own_directory_is_refused() {
    let st = stat(7, 43, sys::unistd::geteuid(), S_IFDIR | 0o755);
    assert!(!accept(&st, &temp(7, 42)));
}
