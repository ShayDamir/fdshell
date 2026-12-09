#![allow(clippy::unwrap_used)]

use alloc::borrow::ToOwned;
use alloc::ffi::CString;
use alloc::vec::Vec;
use core::ffi::CStr;

use builtins::error::BuiltinError;
use sys::fcntl::{O_DIRECTORY, O_RDONLY};
use sys::stat::{
    FileStat, S_IFBLK, S_IFCHR, S_IFDIR, S_IFIFO, S_IFLNK, S_IFREG, S_IFSOCK, S_ISGID, S_ISUID,
    S_ISVTX,
};
use sys::unistd::{getegid, geteuid};
use sys::{ImportedStr, Origin, ShortCStr, Trace};

use crate::child::Ctx;
use crate::state::{FdVar, ShellState};
use std::format;
use std::ops::Deref;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::{eval, handle_test};

/// Build substituted (`refs`) and original (`origs`) argument views for `args`
/// and call `f`; the backing strings live for the duration of the call.
fn with_refs<R, F>(args: &[&str], f: F) -> R
where
    F: FnOnce(&[&CStr], &[ShortCStr]) -> R,
{
    let cs: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap()).collect();
    let refs: Vec<&CStr> = cs.iter().map(|s| s.as_c_str()).collect();
    let origs: Vec<ShortCStr> = args
        .iter()
        .map(|a| ShortCStr::from_vec(a.as_bytes().to_vec()).unwrap())
        .collect();
    f(&refs, &origs)
}

fn run(args: &[&str], state: &ShellState) -> Result<i32, error_stack::Report<BuiltinError>> {
    with_refs(args, |refs, origs| eval(refs, origs, state))
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// A per-test scratch dir (pid + counter), removed on drop. pid + counter is
/// unique among *live* processes only, so the scratch must die with its
/// process: pids are recycled, and a dir that outlives its process is a later
/// run's inherited dir with that run's files in it (LESSONS, task #255; sweep
/// task #342). The pid-named temp files live inside this dir now, so the
/// `remove_file` teardowns are the guard's job. Removal is `.ok()`-tolerant:
/// teardown never panics, and it runs on a failing test's unwind, which is
/// exactly the test that used to leak.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

impl Deref for Scratch {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// A unique per-test scratch dir named `fdshell-test-<tag>-<pid>-<counter>`
/// (`fdshell-test-<pid>.<name>` files live inside it now), removed when the
/// test's guard drops.
fn scratch(tag: &str) -> Scratch {
    let c = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("fdshell-test-{tag}-{}-{}", std::process::id(), c));
    std::fs::create_dir_all(&dir).unwrap();
    Scratch(dir)
}

fn cstr(path: &Path) -> CString {
    CString::new(path.to_str().unwrap()).unwrap()
}

fn make_file(path: &Path, mode: u32) {
    std::fs::write(path, b"data").unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// Create (or rewrite) a file and pin its mtime to `secs` since the epoch.
fn touch(path: &Path, secs: i64) {
    touch_nsec(path, secs, 0);
}

/// As `touch`, but with a nanosecond half: `test -nt`/`-ot` compare
/// `(sec, nsec)` and so must the pins (bash does).
fn touch_nsec(path: &Path, secs: i64, nsec: u32) {
    let t = std::time::UNIX_EPOCH + std::time::Duration::new(secs as u64, nsec);
    let f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .unwrap();
    f.set_times(std::fs::FileTimes::new().set_modified(t))
        .unwrap();
}

fn ins(state: &mut ShellState, name: &'static CStr, fd: sys::LocalFd) {
    state.fds.insert(
        name.into(),
        FdVar {
            fd,
            trace: Trace::boundary(Origin::Shell),
        },
    );
}

/// A `FileStat` literal. A plain `fst()` is *owned by us*: the owner fields
/// default to the process's own effective credentials, so the `-O`/`-G` false
/// rows pass a copy with `uid + 1` / `gid + 1`. No hardcoded ids — the suite
/// must not assume it runs as any particular user or group.
fn fst(mode: u32, size: u64, mtime: i64, dev: u64, ino: u64) -> FileStat {
    FileStat {
        ino,
        mode,
        uid: geteuid(),
        gid: getegid(),
        dev,
        rdev: 0,
        size,
        atime: 0,
        atime_nsec: 0,
        mtime,
        mtime_nsec: 0,
    }
}

/// As `fst`, but with both timestamp halves pinned — the rows `-N` orders.
fn fst_times(mtime: (i64, i64), atime: (i64, i64)) -> FileStat {
    FileStat {
        atime: atime.0,
        atime_nsec: atime.1,
        mtime: mtime.0,
        mtime_nsec: mtime.1,
        ..fst(S_IFREG, 0, mtime.0, 1, 1)
    }
}

fn epoch(secs: i64, nsec: u32) -> std::time::SystemTime {
    std::time::UNIX_EPOCH + std::time::Duration::new(secs as u64, nsec)
}

/// Create (or rewrite) a file and pin **both** its atime and mtime: `-N` orders
/// the two, so a pin that sets only one leaves the answer to the mount's atime
/// mode and to whatever read the file (relatime sets atime = mtime at creation).
fn touch_both(path: &Path, atime: (i64, u32), mtime: (i64, u32)) {
    let f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .unwrap();
    f.set_times(
        std::fs::FileTimes::new()
            .set_accessed(epoch(atime.0, atime.1))
            .set_modified(epoch(mtime.0, mtime.1)),
    )
    .unwrap();
}

#[test]
fn single_string_truthiness() {
    let state = ShellState::new();
    assert_eq!(run(&["x"], &state).unwrap(), 0);
    assert_eq!(run(&[""], &state).unwrap(), 1);
    // A lone operator word is a non-empty string: true (bash rule).
    assert_eq!(run(&["-f"], &state).unwrap(), 0);
}

#[test]
fn zero_operands_is_false() {
    let state = ShellState::new();
    assert_eq!(run(&[], &state).unwrap(), 1);
}

#[test]
fn string_equality() {
    let state = ShellState::new();
    assert_eq!(run(&["a", "=", "a"], &state).unwrap(), 0);
    assert_eq!(run(&["a", "=", "b"], &state).unwrap(), 1);
    assert_eq!(run(&["a", "!=", "b"], &state).unwrap(), 0);
    assert_eq!(run(&["a", "!=", "a"], &state).unwrap(), 1);
}

#[test]
fn integer_comparisons() {
    let state = ShellState::new();
    assert_eq!(run(&["1", "-eq", "1"], &state).unwrap(), 0);
    assert_eq!(run(&["1", "-ne", "2"], &state).unwrap(), 0);
    assert_eq!(run(&["1", "-lt", "2"], &state).unwrap(), 0);
    assert_eq!(run(&["2", "-le", "2"], &state).unwrap(), 0);
    assert_eq!(run(&["-5", "-gt", "-6"], &state).unwrap(), 0);
    assert_eq!(run(&["2", "-ge", "3"], &state).unwrap(), 1);
    // Equality boundaries: strictness of -lt/-gt, inclusiveness of -ge.
    assert_eq!(run(&["1", "-lt", "1"], &state).unwrap(), 1);
    assert_eq!(run(&["1", "-gt", "1"], &state).unwrap(), 1);
    assert_eq!(run(&["2", "-ge", "2"], &state).unwrap(), 0);
}

/// `<` / `>`: byte-wise order, no numeric coercion. Every row is what bash
/// 5.3.9 gives on this box (measured 2026-12-01); the two numeric rows are
/// the mutants' grave — they separate lexicographic from coerced comparison
/// in both directions.
#[test]
fn lexicographic_order() {
    let state = ShellState::new();
    assert_eq!(run(&["a", "<", "b"], &state).unwrap(), 0);
    assert_eq!(run(&["b", ">", "a"], &state).unwrap(), 0);
    assert_eq!(run(&["b", "<", "a"], &state).unwrap(), 1);
    assert_eq!(run(&["a", ">", "b"], &state).unwrap(), 1);
    // Equal operands: neither smaller nor greater (bash says `a < a` false).
    assert_eq!(run(&["a", "<", "a"], &state).unwrap(), 1);
    assert_eq!(run(&["a", ">", "a"], &state).unwrap(), 1);
    assert_eq!(run(&["10", "<", "9"], &state).unwrap(), 0);
    assert_eq!(run(&["2", "<", "10"], &state).unwrap(), 1);
    // Empty operands are ordinary strings: the comparison is on the
    // substituted values (bash: `test '' '<' b` is true).
    assert_eq!(run(&["", "<", "b"], &state).unwrap(), 0);
    assert_eq!(run(&["", "<", ""], &state).unwrap(), 1);
    // The existing arity rules answer a leading or trailing operator now
    // that the table reaches them.
    for args in [&["<", "b"][..], &["a", "<"][..]] {
        assert!(
            matches!(
                run(args, &state).unwrap_err().current_context(),
                BuiltinError::TestUsage
            ),
            "expected TestUsage for {args:?}",
        );
    }
}

#[test]
fn string_empty_tests() {
    let state = ShellState::new();
    assert_eq!(run(&["-z", ""], &state).unwrap(), 0);
    assert_eq!(run(&["-z", "x"], &state).unwrap(), 1);
    assert_eq!(run(&["-n", ""], &state).unwrap(), 1);
    assert_eq!(run(&["-n", "x"], &state).unwrap(), 0);
}

/// `-v` rows set their own names, and `environ` is cleared first so an
/// "unset" name is provable (`ShellState::new()` seeds it from the harness —
/// LESSONS: "Grep for literal-printing tests is not enough").
#[test]
fn var_test_reads_the_variable_store() {
    let mut state = ShellState::new();
    state.environ = Vec::new();
    state
        .strings
        .insert(ShortCStr::from(c"fd663set"), imported(c"v"));
    assert_eq!(run(&["-v", "fd663set"], &state).unwrap(), 0);
    // bash 5.3.9 on this box, measured 2026-12-01: a set-but-empty name is set.
    state
        .strings
        .insert(ShortCStr::from(c"fd663empty"), imported(c""));
    assert_eq!(run(&["-v", "fd663empty"], &state).unwrap(), 0);
    // The same name after removal is false, not an error (bash rc 1).
    state.strings.remove(&ShortCStr::from(c"fd663set"));
    assert_eq!(run(&["-v", "fd663set"], &state).unwrap(), 1);
    // The literal `$X` row of the operand-expanding shape: the key is the
    // substituted bytes, and this one names nothing (bash rc 1).
    assert_eq!(run(&["-v", "$X"], &state).unwrap(), 1);
}

fn imported(value: &'static CStr) -> ImportedStr {
    ImportedStr::shell(value.into())
}

#[test]
fn non_integer_operand_is_error() {
    let state = ShellState::new();
    assert!(matches!(
        run(&["a", "-eq", "1"], &state)
            .unwrap_err()
            .current_context(),
        BuiltinError::TestNonInteger
    ));
}

#[test]
fn malformed_expressions() {
    let state = ShellState::new();
    let cases: &[&[&str]] = &[
        &["a", "b", "c", "d"],
        &["a", "b"],
        &["a", "~", "b"],
        &["-nt", "a"], // a file-binary op with a single operand is not unary
    ];
    for args in cases {
        assert!(
            matches!(
                run(args, &state).unwrap_err().current_context(),
                BuiltinError::TestUsage
            ),
            "expected TestUsage for {args:?}"
        );
    }
}

#[test]
fn unary_and_binary_predicates() {
    // The gates read the registry: every row passes its own gate and fails
    // the other arity's, so a row cannot land on one side alone.
    for row in super::registry::UNARY {
        assert!(super::ops::is_unary(row.op), "is_unary({:?})", row.op);
        assert!(!super::ops::is_binary(row.op), "is_binary({:?})", row.op);
    }
    for row in super::registry::BINARY {
        assert!(super::ops::is_binary(row.op), "is_binary({:?})", row.op);
        assert!(!super::ops::is_unary(row.op), "is_unary({:?})", row.op);
    }
    // The file-compare group, pinned by name (the hand-written list that the
    // mechanism-pointer answer must match).
    let file: &[&[u8]] = &[b"-nt", b"-ot", b"-ef", b"-fdeq", b"-fdne"];
    for op in file {
        assert!(super::ops::is_file_binary(op), "is_file_binary({op:?})");
    }
    assert!(!super::ops::is_file_binary(b"-eq"));
    assert!(!super::ops::is_file_binary(b"-e"));
    assert!(!super::ops::is_unary(b"-nt"));
    assert!(!super::ops::is_unary(b"-ef"));
}

/// The registry's class guard: every row passes the gate **and** answers
/// through the real entry point — no row may reach the `Never` fallback or a
/// `TestUsage` bail. The fallbacks stay (STYLE §4.10, pinned by
/// `unknown_ops_are_never`); the registry makes them unreachable by
/// construction, and this proves it for every row of both arities.
#[test]
fn every_registry_row_answers_through_the_real_entry_point() {
    let state = ShellState::new();
    for row in super::registry::UNARY {
        assert!(
            super::ops::is_unary(row.op),
            "the gate rejects {:?}",
            row.op
        );
        let op = std::str::from_utf8(row.op).unwrap();
        assert_row_answers(&run(&[op, "x"], &state), &[op, "x"]);
    }
    for row in super::registry::BINARY {
        assert!(
            super::ops::is_binary(row.op),
            "the gate rejects {:?}",
            row.op
        );
        let op = std::str::from_utf8(row.op).unwrap();
        assert_row_answers(&run(&["x", op, "y"], &state), &["x", op, "y"]);
    }
}

/// A row's answer is a status, or a domain error the mechanism owns
/// (`TestNonInteger` for the integer family); never a gate miss, never the
/// `Never` fallback.
fn assert_row_answers(result: &Result<i32, error_stack::Report<BuiltinError>>, args: &[&str]) {
    match result {
        Ok(_) => {}
        Err(e) => assert!(
            !matches!(
                e.current_context(),
                BuiltinError::Never | BuiltinError::TestUsage
            ),
            "row {args:?} reached a fallback: {e:?}",
        ),
    }
}

#[test]
fn unknown_ops_are_never() {
    let s = fst(S_IFREG, 1, 0, 1, 1);
    // string_test only handles -z/-n.
    assert!(matches!(
        super::ops::string_test(b"-f", c"x")
            .unwrap_err()
            .current_context(),
        BuiltinError::Never
    ));
    // stat_test only handles the stat-derived file ops.
    assert!(matches!(
        super::filetest::stat_test(b"-z", Some(&s))
            .unwrap_err()
            .current_context(),
        BuiltinError::Never
    ));
    // binary_op only handles the file-binary ops.
    assert!(matches!(
        super::stat::binary_op(b"-eq", &s, &s)
            .unwrap_err()
            .current_context(),
        BuiltinError::Never
    ));
    // The registry never routes a non-string, non-integer op to
    // `string_or_int_test`, so its usage bail is only reachable from a direct
    // call — and it is what pins `is_int_op`: a mutant answering `true` turns
    // the `TestUsage` bail into a bogus `TestNonInteger` on these operands.
    assert!(matches!(
        super::ops::string_or_int_test(c"a", b"-nt", c"b")
            .unwrap_err()
            .current_context(),
        BuiltinError::TestUsage
    ));
}

#[test]
fn kind_and_mode_ops() {
    // A kind op is true only for its own S_IF* type.
    let kinds: [(&[u8], u32); 7] = [
        (b"-f", S_IFREG),
        (b"-d", S_IFDIR),
        (b"-b", S_IFBLK),
        (b"-c", S_IFCHR),
        (b"-p", S_IFIFO),
        (b"-S", S_IFSOCK),
        (b"-L", S_IFLNK),
    ];
    for (op, want) in kinds {
        let hit = fst(want, 0, 0, 1, 1);
        let miss = fst(S_IFREG, 0, 0, 1, 1);
        assert!(
            super::filetest::stat_test(op, Some(&hit)).unwrap(),
            "{op:?} on {want:#o}"
        );
        if want != S_IFREG {
            assert!(
                !super::filetest::stat_test(op, Some(&miss)).unwrap(),
                "{op:?} on wrong type"
            );
        }
    }
    // -e is true for any stat result.
    assert!(super::filetest::stat_test(b"-e", Some(&fst(S_IFSOCK, 0, 0, 1, 1))).unwrap());
    // Size: 0 is false, >0 is true.
    assert!(!super::filetest::stat_test(b"-s", Some(&fst(S_IFREG, 0, 0, 1, 1))).unwrap());
    assert!(super::filetest::stat_test(b"-s", Some(&fst(S_IFREG, 1, 0, 1, 1))).unwrap());
    // Mode bits.
    assert!(super::filetest::stat_test(b"-g", Some(&fst(S_IFREG | S_ISGID, 0, 0, 1, 1))).unwrap());
    assert!(!super::filetest::stat_test(b"-g", Some(&fst(S_IFREG, 0, 0, 1, 1))).unwrap());
    assert!(super::filetest::stat_test(b"-k", Some(&fst(S_IFREG | S_ISVTX, 0, 0, 1, 1))).unwrap());
    assert!(!super::filetest::stat_test(b"-k", Some(&fst(S_IFREG, 0, 0, 1, 1))).unwrap());
    assert!(super::filetest::stat_test(b"-u", Some(&fst(S_IFREG | S_ISUID, 0, 0, 1, 1))).unwrap());
    assert!(!super::filetest::stat_test(b"-u", Some(&fst(S_IFREG, 0, 0, 1, 1))).unwrap());
    // Owner and group: a plain `fst()` is owned by us (its own credentials), so
    // the `+ 1` copy is the not-ours side of each pair.
    assert!(super::filetest::stat_test(b"-O", Some(&fst(S_IFREG, 0, 0, 1, 1))).unwrap());
    assert!(super::filetest::stat_test(b"-G", Some(&fst(S_IFREG, 0, 0, 1, 1))).unwrap());
    let mut not_ours = fst(S_IFREG, 0, 0, 1, 1);
    not_ours.uid = not_ours.uid.wrapping_add(1);
    not_ours.gid = not_ours.gid.wrapping_add(1);
    assert!(!super::filetest::stat_test(b"-O", Some(&not_ours)).unwrap());
    assert!(!super::filetest::stat_test(b"-G", Some(&not_ours)).unwrap());
    // A `None` stat is false for every stat-derived op.
    assert!(!super::filetest::stat_test(b"-f", None).unwrap());
    assert!(!super::filetest::stat_test(b"-e", None).unwrap());
    assert!(!super::filetest::stat_test(b"-N", None).unwrap());
}

/// `-N`: bash answers true when the file's mtime is newer than its atime
/// (modified since last read), comparing both timestamp halves strictly — the
/// `-nt`/`-ot` rule applied to the other pair. The rows carry both answers of
/// each half, so the `>` mutants die: `>=` on the equal row, `<`/`<=` on the
/// newer row, and the seconds-vs-nanoseconds pair pins the lexicographic order.
#[test]
fn modified_since_read_primaries() {
    // Seconds apart: the newer side is the mtime.
    assert!(super::filetest::stat_test(b"-N", Some(&fst_times((200, 0), (100, 0)))).unwrap());
    assert!(!super::filetest::stat_test(b"-N", Some(&fst_times((100, 0), (200, 0)))).unwrap());
    // Equal halves: neither newer than the other — kills `>` → `>=`.
    assert!(!super::filetest::stat_test(b"-N", Some(&fst_times((100, 0), (100, 0)))).unwrap());
    // One whole second: the seconds half wins over a newer nanosecond half.
    assert!(
        super::filetest::stat_test(
            b"-N",
            Some(&fst_times((101, 100_000_000), (100, 900_000_000)))
        )
        .unwrap()
    );
    assert!(
        !super::filetest::stat_test(
            b"-N",
            Some(&fst_times((100, 100_000_000), (101, 900_000_000)))
        )
        .unwrap()
    );
    // Same second: the nanosecond half decides, in both directions.
    assert!(
        super::filetest::stat_test(
            b"-N",
            Some(&fst_times((100, 900_000_000), (100, 100_000_000)))
        )
        .unwrap()
    );
    assert!(
        !super::filetest::stat_test(
            b"-N",
            Some(&fst_times((100, 100_000_000), (100, 900_000_000)))
        )
        .unwrap()
    );
}

/// `-N` through the real entry point: files whose both timestamps are pinned
/// in-process, so no row depends on when anything read the file or on the
/// mount's atime mode. The `%fd` rows are the fdshell extension — bash has no fd
/// variables, so they pin that `fstat` carries the atime halves too, like the
/// existing `-O %f`/`-G %f` rows.
#[test]
fn modified_since_read_on_paths_and_fd_vars() {
    let _scratch = scratch("nprim");
    let mut state = ShellState::new();
    let (newer, older, equal) = (
        _scratch.join("n-newer"),
        _scratch.join("n-older"),
        _scratch.join("n-equal"),
    );
    touch_both(&newer, (100, 0), (200, 0));
    touch_both(&older, (200, 0), (100, 0));
    touch_both(&equal, (100, 0), (100, 0));
    for (path, want) in [
        (newer.to_str().unwrap(), 0),
        (older.to_str().unwrap(), 1),
        (equal.to_str().unwrap(), 1),
        // A missing path and an empty operand are false, not usage errors.
        ("/nonexistent-fdshell-test", 1),
        ("", 1),
    ] {
        assert_eq!(run(&["-N", path], &state).unwrap(), want, "{path:?}");
        // The `[ ]` spelling of the same operand (`ctx.refs` is the args after
        // the command name, so the leading `[` is not among them).
        assert_eq!(
            with_refs(&["-N", path, "]"], |r, o| {
                handle_test(&Ctx::new(c"[".into(), r, o, &state))
            })
            .unwrap(),
            want,
            "{path:?}"
        );
    }
    // The fd form rides the shared `stat_operand` fd path.
    ins(
        &mut state,
        c"f",
        sys::openat2::open(cstr(&newer), O_RDONLY).unwrap(),
    );
    ins(
        &mut state,
        c"g",
        sys::openat2::open(cstr(&equal), O_RDONLY).unwrap(),
    );
    assert_eq!(
        with_refs(&["-N", "%f"], |r, o| eval(r, o, &state)).unwrap(),
        0,
        "the fd's file was modified after its atime"
    );
    assert_eq!(
        with_refs(&["-N", "%g"], |r, o| eval(r, o, &state)).unwrap(),
        1,
        "the fd's file has equal timestamps"
    );
    // An unset name is not a file.
    assert_eq!(
        with_refs(&["-N", "%missing"], |r, o| eval(r, o, &state)).unwrap(),
        1
    );
}

#[test]
fn file_tests_on_paths() {
    let state = ShellState::new();
    let _scratch = scratch("path");
    let file = _scratch.join("path-file");
    std::fs::write(&file, b"x").unwrap();
    let link = _scratch.join("path-link");
    symlink(&file, &link).unwrap();
    let dir = std::env::temp_dir();

    let fs = file.to_str().unwrap();
    let ls = link.to_str().unwrap();
    let ds = dir.to_str().unwrap();
    assert_eq!(run(&["-f", fs], &state).unwrap(), 0);
    assert_eq!(run(&["-d", ds], &state).unwrap(), 0);
    assert_eq!(run(&["-e", fs], &state).unwrap(), 0);
    // /dev/null is a character device.
    assert_eq!(run(&["-c", "/dev/null"], &state).unwrap(), 0);
    assert_eq!(run(&["-b", "/dev/null"], &state).unwrap(), 1);
    // A symlink is `-L`; `-f`/`-d` follow it to the (regular) target.
    assert_eq!(run(&["-L", ls], &state).unwrap(), 0);
    assert_eq!(run(&["-f", ls], &state).unwrap(), 0);
    assert_eq!(run(&["-d", ls], &state).unwrap(), 1);
    // Non-empty file is `-s`; a directory is not a regular file.
    assert_eq!(run(&["-s", fs], &state).unwrap(), 0);
    assert_eq!(run(&["-f", ds], &state).unwrap(), 1);
    assert_eq!(
        run(&["-e", "/nonexistent-fdshell-test"], &state).unwrap(),
        1
    );
    // `lstat` on a missing path is `None`, so `-L` (and every other kind) is false.
    assert_eq!(
        run(&["-L", "/nonexistent-fdshell-test"], &state).unwrap(),
        1
    );
}

#[test]
fn file_tests_on_fd_vars() {
    let _scratch = scratch("fd");
    let mut state = ShellState::new();
    let file = _scratch.join("fd-file");
    std::fs::write(&file, b"x").unwrap();
    let link = _scratch.join("fd-link");
    symlink(&file, &link).unwrap();
    let dir = std::env::temp_dir();

    let file_fd = sys::openat2::open(cstr(&file), O_RDONLY).unwrap();
    let link_fd = sys::openat2::open(cstr(&link), O_RDONLY).unwrap();
    let dir_fd = sys::openat2::open(cstr(&dir), O_DIRECTORY).unwrap();
    ins(&mut state, c"f", file_fd);
    ins(&mut state, c"l", link_fd);
    ins(&mut state, c"d", dir_fd);

    // Without the original `%var`, the substituted value is just a path.
    // Scratch-rooted, never bare-relative: a relative operand resolves against
    // the process CWD (the crate root), where a leaked `0` would flip it (#476).
    let zero_abs = _scratch.join("0").to_str().unwrap().to_owned();
    assert_eq!(run(&["-f", zero_abs.as_str()], &state).unwrap(), 1);

    assert_eq!(
        with_refs(&["-f", "%f"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["-d", "%d"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["-e", "%f"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["-s", "%f"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    // Opening a symlink follows it: `-L` is false, `-f` is true.
    assert_eq!(
        with_refs(&["-L", "%l"], |r, o| eval(r, o, &state)).unwrap(),
        1
    );
    assert_eq!(
        with_refs(&["-f", "%l"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    // The owner primaries ride the shared `stat_operand` fd path: the fd names
    // our own scratch file, so the fd form answers what the path form does
    // (fdshell-only shape — bash has no fd variables, so this is a pin of the
    // shared path's answer, not a bash measurement).
    assert_eq!(
        with_refs(&["-O", "%f"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["-G", "%f"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["-u", "%f"], |r, o| eval(r, o, &state)).unwrap(),
        1,
        "the scratch file has no setuid bit"
    );
    // An unset variable is not a file.
    assert_eq!(
        with_refs(&["-e", "%missing"], |r, o| eval(r, o, &state)).unwrap(),
        1
    );
    assert_eq!(
        with_refs(&["-O", "%missing"], |r, o| eval(r, o, &state)).unwrap(),
        1
    );
}

#[test]
fn permission_tests_on_paths() {
    let _scratch = scratch("perm");
    let state = ShellState::new();
    let rw = _scratch.join("perm-rw");
    make_file(&rw, 0o666);
    let x = _scratch.join("perm-x");
    make_file(&x, 0o111);
    let rws = rw.to_str().unwrap();
    let xs = x.to_str().unwrap();
    assert_eq!(run(&["-r", rws], &state).unwrap(), 0);
    assert_eq!(run(&["-w", rws], &state).unwrap(), 0);
    assert_eq!(run(&["-x", rws], &state).unwrap(), 1);
    assert_eq!(run(&["-x", xs], &state).unwrap(), 0);
}

#[test]
fn permission_tests_on_fd_vars() {
    let _scratch = scratch("perm");
    let mut state = ShellState::new();
    let rw = _scratch.join("perm-fd");
    make_file(&rw, 0o666);
    let fd = sys::openat2::open(cstr(&rw), O_RDONLY).unwrap();
    ins(&mut state, c"p", fd);
    // A 0666 file has read+write but no execute bit: `-x` is false for all uids.
    assert_eq!(
        with_refs(&["-r", "%p"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["-w", "%p"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["-x", "%p"], |r, o| eval(r, o, &state)).unwrap(),
        1
    );
}

#[test]
fn tty_test_false_for_regular_file() {
    let _scratch = scratch("tty");
    let mut state = ShellState::new();
    let file = _scratch.join("tty-file");
    std::fs::write(&file, b"x").unwrap();
    let fd = sys::openat2::open(cstr(&file), O_RDONLY).unwrap();
    ins(&mut state, c"f", fd);
    // A regular file is not a terminal; unset vars and paths are not either.
    assert_eq!(
        with_refs(&["-t", "%f"], |r, o| eval(r, o, &state)).unwrap(),
        1
    );
    assert_eq!(
        with_refs(&["-t", "%missing"], |r, o| eval(r, o, &state)).unwrap(),
        1
    );
    assert_eq!(run(&["-t", "0"], &state).unwrap(), 1);
}

#[test]
fn tty_test_true_for_pty() {
    let mut state = ShellState::new();
    let (_master, slave) = sys::pty::openpty().unwrap();
    ins(&mut state, c"pty", slave);
    // The pty slave is a terminal (and a character device), not a regular file.
    assert_eq!(
        with_refs(&["-t", "%pty"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["-c", "%pty"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["-f", "%pty"], |r, o| eval(r, o, &state)).unwrap(),
        1
    );
}

#[test]
fn binary_mtime_tests() {
    let _scratch = scratch("mt");
    let state = ShellState::new();
    let (fa, fb, fc) = (
        _scratch.join("mt-a"),
        _scratch.join("mt-b"),
        _scratch.join("mt-c"),
    );
    touch(&fa, 100);
    touch(&fb, 200);
    touch(&fc, 100); // same mtime as fa
    let (pa, pb, pc) = (
        fa.to_str().unwrap(),
        fb.to_str().unwrap(),
        fc.to_str().unwrap(),
    );
    assert_eq!(
        run(&[pb, "-nt", pa], &state).unwrap(),
        0,
        "fb newer than fa"
    );
    assert_eq!(
        run(&[pa, "-ot", pb], &state).unwrap(),
        0,
        "fa older than fb"
    );
    assert_eq!(run(&[pa, "-nt", pb], &state).unwrap(), 1);
    assert_eq!(run(&[pb, "-ot", pa], &state).unwrap(), 1);
    // Equal mtime: neither newer nor older.
    assert_eq!(run(&[pa, "-nt", pc], &state).unwrap(), 1);
    assert_eq!(run(&[pa, "-ot", pc], &state).unwrap(), 1);
    for p in [&fa, &fb, &fc] {
        let _ = std::fs::remove_file(p);
    }
}

/// The same pair inside one whole second, ordered by the nanosecond half —
/// every status here is what bash 5.3.9 gives on this machine.
#[test]
fn binary_mtime_nanoseconds() {
    let _scratch = scratch("mtns");
    let state = ShellState::new();
    let (fa, fb) = (_scratch.join("ns-a"), _scratch.join("ns-b"));
    touch_nsec(&fa, 100, 100_000_000);
    touch_nsec(&fb, 100, 900_000_000);
    let (pa, pb) = (fa.to_str().unwrap(), fb.to_str().unwrap());
    assert_eq!(run(&[pb, "-nt", pa], &state).unwrap(), 0, "fb is newer");
    assert_eq!(run(&[pa, "-ot", pb], &state).unwrap(), 0, "fa is older");
    assert_eq!(run(&[pa, "-nt", pb], &state).unwrap(), 1);
    assert_eq!(run(&[pb, "-ot", pa], &state).unwrap(), 1);
}

/// The POSIX existence rule, measured against bash: an existing operand beats
/// a missing one for the operator that prefers the existing side; `-ef` and the
/// fdshell `-fdeq`/`-fdne` extensions still need both operands.
#[test]
fn binary_missing_operand_uses_posix_existence_rule() {
    let _scratch = scratch("mtmiss");
    let mut state = ShellState::new();
    let file = _scratch.join("existing");
    touch(&file, 100);
    let p = file.to_str().unwrap();
    let missing = "/nonexistent-fdshell-test";
    assert_eq!(run(&[p, "-nt", missing], &state).unwrap(), 0);
    assert_eq!(run(&[missing, "-ot", p], &state).unwrap(), 0);
    assert_eq!(run(&[missing, "-nt", p], &state).unwrap(), 1);
    assert_eq!(run(&[p, "-ot", missing], &state).unwrap(), 1);
    assert_eq!(run(&[missing, "-ef", p], &state).unwrap(), 1);
    assert_eq!(run(&[p, "-ef", missing], &state).unwrap(), 1);
    assert_eq!(run(&[p, "-fdeq", missing], &state).unwrap(), 1);
    assert_eq!(run(&[missing, "-fdne", p], &state).unwrap(), 1);
    assert_eq!(run(&[missing, "-nt", "also-missing"], &state).unwrap(), 1);
    // A set fd var is stat-able, so it is the existing side of the rule; an
    // unset name is the missing one.
    ins(
        &mut state,
        c"f",
        sys::openat2::open(cstr(&file), O_RDONLY).unwrap(),
    );
    assert_eq!(
        with_refs(&["%f", "-nt", "nope"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["nope", "-ot", "%f"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["%f", "-ef", "nope"], |r, o| eval(r, o, &state)).unwrap(),
        1
    );
}

#[test]
fn binary_same_inode_tests() {
    let _scratch = scratch("same");
    let mut state = ShellState::new();
    let fa = _scratch.join("same-a");
    let fb = _scratch.join("same-b");
    std::fs::write(&fa, b"x").unwrap();
    std::fs::write(&fb, b"y").unwrap();

    // Same file opened twice shares (dev, ino); the two files do not.
    ins(
        &mut state,
        c"a1",
        sys::openat2::open(cstr(&fa), O_RDONLY).unwrap(),
    );
    ins(
        &mut state,
        c"a2",
        sys::openat2::open(cstr(&fa), O_RDONLY).unwrap(),
    );
    ins(
        &mut state,
        c"b1",
        sys::openat2::open(cstr(&fb), O_RDONLY).unwrap(),
    );

    assert_eq!(
        with_refs(&["%a1", "-ef", "%a2"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["%a1", "-fdeq", "%a2"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["%a1", "-fdne", "%a1"], |r, o| eval(r, o, &state)).unwrap(),
        1
    );
    assert_eq!(
        with_refs(&["%a1", "-ef", "%b1"], |r, o| eval(r, o, &state)).unwrap(),
        1
    );
    assert_eq!(
        with_refs(&["%a1", "-fdne", "%b1"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    // Path form of the same comparison.
    let (sa, sb) = (fa.to_str().unwrap(), fb.to_str().unwrap());
    assert_eq!(run(&[sa, "-ef", sa], &state).unwrap(), 0);
    assert_eq!(run(&[sa, "-ef", sb], &state).unwrap(), 1);
    // One unstat-able operand makes the comparison false, not an error.
    assert_eq!(
        run(&["/nonexistent-fdshell-test", "-ef", sa], &state).unwrap(),
        1
    );
    // A pipe's two ends share a single inode.
    let (pr, pw) = sys::pipe::pipe2(0).unwrap();
    ins(&mut state, c"pr", pr);
    ins(&mut state, c"pw", pw);
    assert_eq!(
        with_refs(&["%pr", "-ef", "%pw"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
}

#[test]
fn fdsize_on_fd_var_boundaries() {
    let _scratch = scratch("fdsize");
    let mut state = ShellState::new();
    let file = _scratch.join("fdsize-fd");
    std::fs::write(&file, b"12345").unwrap(); // size 5
    let fd = sys::openat2::open(cstr(&file), O_RDONLY).unwrap();
    ins(&mut state, c"f", fd);
    // size == N: equality counts for both operators.
    assert_eq!(
        with_refs(&["-fdsize+5", "%f"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["-fdsize-5", "%f"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    // size < N: only `-` is true; size > N: only `+` is true.
    assert_eq!(
        with_refs(&["-fdsize-6", "%f"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["-fdsize+4", "%f"], |r, o| eval(r, o, &state)).unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["-fdsize+6", "%f"], |r, o| eval(r, o, &state)).unwrap(),
        1
    );
    assert_eq!(
        with_refs(&["-fdsize-4", "%f"], |r, o| eval(r, o, &state)).unwrap(),
        1
    );
    // An unset var is false, not an error.
    assert_eq!(
        with_refs(&["-fdsize+0", "%missing"], |r, o| eval(r, o, &state)).unwrap(),
        1
    );
}

#[test]
fn fdsize_on_path_operand() {
    let _scratch = scratch("fdsize");
    let state = ShellState::new();
    let file = _scratch.join("fdsize-path");
    std::fs::write(&file, b"12345").unwrap(); // size 5
    let p = file.to_str().unwrap();
    assert_eq!(run(&["-fdsize+5", p], &state).unwrap(), 0);
    assert_eq!(run(&["-fdsize-5", p], &state).unwrap(), 0);
    assert_eq!(run(&["-fdsize+6", p], &state).unwrap(), 1);
    assert_eq!(run(&["-fdsize-4", p], &state).unwrap(), 1);
    assert_eq!(
        run(&["-fdsize+0", "/nonexistent-fdshell-test"], &state).unwrap(),
        1
    );
}

#[test]
fn fdsize_bracket_form() {
    let _scratch = scratch("fdsize");
    let mut state = ShellState::new();
    let file = _scratch.join("fdsize-bracket");
    std::fs::write(&file, b"12345").unwrap(); // size 5
    let fd = sys::openat2::open(cstr(&file), O_RDONLY).unwrap();
    ins(&mut state, c"f", fd);
    // `ctx.name` is the `[` command; `refs` holds only the arguments.
    assert_eq!(
        with_refs(&["-fdsize+5", "%f", "]"], |r, o| {
            handle_test(&Ctx::new(c"[".into(), r, o, &state))
        })
        .unwrap(),
        0
    );
    assert_eq!(
        with_refs(&["-fdsize+6", "%f", "]"], |r, o| {
            handle_test(&Ctx::new(c"[".into(), r, o, &state))
        })
        .unwrap(),
        1
    );
}

#[test]
fn fdsize_malformed_ops_are_usage_errors() {
    let state = ShellState::new();
    let ops = [
        "-fdsize",
        "-fdsize+",
        "-fdsize-",
        "-fdsize5",
        "-fdsize+x",
        "-fdsize+18446744073709551616",
    ];
    for op in ops {
        assert!(
            matches!(
                run(&[op, "x"], &state).unwrap_err().current_context(),
                BuiltinError::TestUsage
            ),
            "expected TestUsage for {op:?}"
        );
    }
}
