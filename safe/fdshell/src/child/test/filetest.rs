//! File-system operators of `test`. Each operand is a path or a `%var` fd:
//! kinds, size, mode bits and the owner/group credentials, and the modified-
//! since-read test (`-e -f -d -b -c -p -S -L -s -u -g -k -O -G -N`), the terminal
//! test (`-t`), permissions (`-r -w -x`), and the binary comparisons
//! (`-nt -ot -ef -fdeq -fdne`).

// mutants: -C --lib -C --test -C test -- -E 'test(/^child::test::/) | binary(test)'

use crate::state::ShellState;
use builtins::error::BuiltinError;
use core::ffi::CStr;
use error_stack::{Report, bail};
use sys::ShortCStr;
use sys::stat::{
    FileStat, S_IFBLK, S_IFCHR, S_IFDIR, S_IFIFO, S_IFLNK, S_IFMT, S_IFREG, S_IFSOCK, S_ISGID,
    S_ISUID, S_ISVTX,
};
use sys::unistd::{getegid, geteuid};

use super::stat::{binary_op, fd_var, stat_operand};

/// The registry mechanism for the `stat`-derived rows: stat the operand, then
/// the `stat_test` table. `op` selects the test and the symlink rule at once.
pub(super) fn stat_row(
    op: &[u8],
    arg: &CStr,
    orig: Option<&ShortCStr>,
    state: &ShellState,
) -> Result<bool, Report<BuiltinError>> {
    let st = stat_operand(arg, orig, state, op != b"-L")?;
    stat_test(op, st.as_ref())
}

/// Binary file tests: `-nt -ot -ef -fdeq -fdne`. POSIX/bash existence rule: an
/// existing operand beats a missing one for the operator that prefers the
/// existing side (`-nt` wants the left, `-ot` the right); `-ef` and the
/// fdshell `-fdeq`/`-fdne` extensions need both operands.
pub(super) fn file_binary_test(
    lhs: &CStr,
    op: &[u8],
    lorig: Option<&ShortCStr>,
    rhs: &CStr,
    rorig: Option<&ShortCStr>,
    state: &ShellState,
) -> Result<i32, Report<BuiltinError>> {
    let l = stat_operand(lhs, lorig, state, true)?;
    let r = stat_operand(rhs, rorig, state, true)?;
    let ok = match (l, r) {
        (Some(a), Some(b)) => binary_op(op, &a, &b)?,
        (Some(_), None) => op == b"-nt",
        (None, Some(_)) => op == b"-ot",
        _ => false,
    };
    Ok(usize::from(!ok) as i32)
}

/// The registry mechanism wrapper for `file_binary_test`, on the uniform
/// binary signature.
pub(super) fn file_binary_row(
    lhs: &CStr,
    lorig: Option<&ShortCStr>,
    op: &[u8],
    rhs: &CStr,
    rorig: Option<&ShortCStr>,
    state: &ShellState,
) -> Result<bool, Report<BuiltinError>> {
    Ok(file_binary_test(lhs, op, lorig, rhs, rorig, state)? == 0)
}

/// `stat`-derived unary tests; a `None` operand is false.
pub(super) fn stat_test(op: &[u8], st: Option<&FileStat>) -> Result<bool, Report<BuiltinError>> {
    match st {
        None => Ok(false),
        Some(st) => match op {
            b"-e" => Ok(true),
            b"-f" => Ok(kind(st, S_IFREG)),
            b"-d" => Ok(kind(st, S_IFDIR)),
            b"-b" => Ok(kind(st, S_IFBLK)),
            b"-c" => Ok(kind(st, S_IFCHR)),
            b"-p" => Ok(kind(st, S_IFIFO)),
            b"-S" => Ok(kind(st, S_IFSOCK)),
            b"-L" => Ok(kind(st, S_IFLNK)),
            b"-s" => Ok(st.size > 0),
            b"-u" => Ok(st.mode & S_ISUID != 0),
            b"-g" => Ok(st.mode & S_ISGID != 0),
            b"-k" => Ok(st.mode & S_ISVTX != 0),
            // POSIX: `-O`/`-G` compare the file's owner against the process's
            // *effective* credentials; bash does the same.
            b"-O" => Ok(st.uid == geteuid()),
            b"-G" => Ok(st.gid == getegid()),
            // bash/POSIX: `-N` is true when the file's mtime is newer than its
            // atime (modified since last read); both halves compare, as `-nt`
            // and `-ot` do.
            b"-N" => Ok((st.mtime, st.mtime_nsec) > (st.atime, st.atime_nsec)),
            _ => bail!(BuiltinError::Never),
        },
    }
}

pub(super) fn kind(st: &FileStat, file_type: u32) -> bool {
    st.mode & S_IFMT == file_type
}

/// `-t`: an fd var is true iff it is a terminal; a plain path is never one.
/// The registry's uniform signature leaves `op` and `arg` unused.
pub(super) fn tty_test(
    _op: &[u8],
    _arg: &CStr,
    orig: Option<&ShortCStr>,
    state: &ShellState,
) -> Result<bool, Report<BuiltinError>> {
    Ok(fd_var(orig, state).is_some_and(|fd| fd.is_tty()))
}
