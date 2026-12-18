#![allow(clippy::unwrap_used)]

//! The fd hand-off contract, pinned end to end for the forms the reference decorator
//! (`init/prompt-decorator.fdshell`, `tests/prompt_decorator_pty.rs`) does not exercise
//! itself: the **argv** form as a forked child sees it, the **socket** form with its tag, the
//! **path fallback** and its caveat made observable, **strict mode**, **ownership and
//! CLOEXEC** (task #672, epic #200; README "The fd hand-off contract for prompt decorators"
//! states the sentences pinned here — the rows cite, never paraphrase).
//!
//! The child is `tests/bins/fd_probe.rs` — a third-party program, built by `build.rs`, that
//! reports what only a receiver can see: the word it was handed, whether the number in it is a
//! live descriptor **in its own fd table**, the close-on-exec bit on it, and work done relative
//! to it. The parent-side view of the same rules is already pinned by `substitute/tests.rs`,
//! `tests/fddup.rs`, `tests/pipeline.rs` and `tests/envvars.rs`; those rows are cited, not
//! re-derived. The socket protocol itself (readiness, `fdsend`, the broker) belongs to
//! #32/#35/#33/#60 — only the tagged round trip the contract needs is pinned here.
//!
//! Measurement rules, straight from the neighbours: entry **sets** and line **counts**, never
//! order — `getdents64` order is filesystem-dependent, and the builtins that answer (`ls`,
//! `statx`, `openat2`, `mkdirat`, `unlinkat`) run in forked children, so their writes reach the
//! pipe in completion order and nothing may be anchored to a neighbouring line; markers therefore
//! carry only the shell's own `$?` (the shell's own `echo`, in process). Inodes are pinned only
//! from files the harness itself created, never `size=`/`mtime=` (the unlink row watched `statx`
//! answer `size=0` afterwards); stdout and stderr are asserted separately (they interleave); no
//! sleeps — every answer here is a completed process. An fd's entry set is pinned from the
//! **first** reader only, because a dup or passed fd shares its file offset with its sender
//! (LESSONS: "A memfd passed via SCM_RIGHTS shares its file offset with the sender") — a second
//! reader finds the offset at the end and reports the measured empty read.
//!
//! Three places where what the plan expected turned out not to be observable as written, each
//! measured and pinned as it actually behaves, so the review can judge them. (1) After the pinned
//! directory is unlinked the **listing** fails from *both* routes — the magic path's lookup answers
//! `ENOENT`, and `getdents64` on an orphan answers `ENOENT` too — so the row pins the handle's
//! *metadata* answer holding across the unlink while listings fail on both sides, not a one-sided
//! divergence. (2) "The child's number is not the shell's own" is not robustly true: with a single
//! fd variable the two renderings can coincide (measured equal), so the argv row lets the *landing
//! directory* carry the identity and pins only that a second variable would answer a different
//! number. (3) The no-fork row's assignment surface renders the fork window's dup, not the
//! in-process number `substitute/tests.rs` pins (LESSONS: "An export dup is only ever created in a
//! forked child (task #503)"), so that row pins the child's view only and cites the renderings.
//!
//! Exit codes and errnos are pinned as measured on this box. Every row states its own environment
//! so nothing is inherited from the harness (the `tests/envvars.rs` control set, extended with
//! `FDSHELL_DIRFD` because a row pinning the injection must first remove any inherited copy). Rows
//! whose program word must not be an absolute path run with a relative `PATH` entry and a copy of
//! the child in the scratch root — `/usr/bin/env` appears in no row (it resolves on this box and
//! not inside the nix sandbox). The unlink row's directory is created *by the shell* into a fresh
//! scratch dir: `mkdirat` onto an existing name is `EEXIST`, and a silent failure would leave the
//! fd variable unset and quietly empty the row.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");
const PROBE: &str = env!("FD_PROBE_PATH");

/// The names every row states for itself, so no expectation is inherited from the harness (the
/// `tests/envvars.rs` control set). Their values are harness noise; a row that reads one says so.
const CONTROL_NAMES: [&str; 6] = ["PWD", "SHLVL", "TERM", "HOME", "PATH", "FDSHELL_DIRFD"];

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// A row's scratch root — the process `cwd`, so it is also the shell's pinned `%CWD` at startup
/// (the thing the contract is about), with its inode recorded as created. The dir is pid + counter
/// and dies with the test (LESSONS: "pid + counter is collision-free only if the dir dies with its
/// process"); teardown is `.ok()`-tolerant and never panics. The name is allocated **exclusively**
/// — `create_dir`, bumping the counter on `AlreadyExists` (same entry, Corollary 2) — so a dir
/// inherited from a killed run is never treated as this row's.
struct Row {
    root: PathBuf,
    root_ino: u64,
}

impl Drop for Row {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).ok();
    }
}

fn layout(tag: &str) -> Row {
    loop {
        let root = std::env::temp_dir().join(format!(
            "fdshell-fdcontract-{}-{}-{}",
            tag,
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        match std::fs::create_dir(&root) {
            Ok(()) => {
                let root_ino = std::fs::metadata(&root).unwrap().ino();
                return Row { root, root_ino };
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => panic!("create_dir {}: {err}", root.display()),
        }
    }
}

fn mkdir(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn touch(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, "hi\n").unwrap();
    path
}

fn symlink(dir: &Path, name: &str, target: &str) -> PathBuf {
    let path = dir.join(name);
    std::os::unix::fs::symlink(target, &path).unwrap();
    path
}

/// A copy of the child binary under a **relative** name, for rows whose program word must not be
/// an absolute path. A copy, not a placeholder file: `ENOEXEC`.
fn copy_probe(row: &Row, name: &str) {
    std::fs::copy(PROBE, row.root.join(name)).unwrap();
}

fn ino(path: &Path) -> u64 {
    std::fs::metadata(path).unwrap().ino()
}

/// Run the script with the control environment; the shell's working directory is the row's scratch
/// root, which is what it pins as `%CWD`. `path` is a **relative** `PATH` entry for rows that reach
/// the child by a bare word; otherwise the name is removed and those rows use the build path.
fn run(row: &Row, path: Option<&str>, script: &str) -> (String, String, i32) {
    let mut cmd = Command::new(BIN);
    cmd.current_dir(&row.root)
        .args(["-c", script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in CONTROL_NAMES {
        cmd.env_remove(name);
    }
    for name in ["PWD", "SHLVL", "TERM", "HOME"] {
        cmd.env(name, "x");
    }
    match path {
        Some(p) => {
            cmd.env("PATH", p);
        }
        None => {
            cmd.env("PATH", "/nonexistent-for-this-row");
        }
    }
    let output = cmd.output().unwrap();
    (
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// Lines of stdout whose text is exactly `want` (a listing entry, a child label, a marker).
fn lines_eq(out: &str, want: &str) -> usize {
    out.lines().filter(|l| *l == want).count()
}

fn lines_with(out: &str, prefix: &str) -> usize {
    out.lines().filter(|l| l.starts_with(prefix)).count()
}

/// Lines of stdout containing `needle` **anywhere**: a field in the middle of a line, such as
/// `fdexplain`'s tag — its column is never pinned in this file (the pty rows own it), so a row
/// that wants the tag cannot spell the whole line.
fn lines_containing(out: &str, needle: &str) -> usize {
    out.lines().filter(|l| l.contains(needle)).count()
}

/// The text after `prefix` on the first line carrying it; the child's labels and the shell's
/// single-answer blocks are reached this way, so nothing depends on line order.
fn label(out: &str, prefix: &str) -> Option<String> {
    out.lines()
        .find_map(|l| l.strip_prefix(prefix))
        .map(String::from)
}

fn labels(out: &str, prefix: &str) -> Vec<String> {
    let mut v: Vec<String> = out
        .lines()
        .filter_map(|l| l.strip_prefix(prefix))
        .map(String::from)
        .collect();
    v.sort();
    v
}

fn set(items: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = items.iter().map(|s| (*s).to_string()).collect();
    v.sort();
    v
}

/// The `ino=` field of a `statx` answer (its other fields move with the filesystem).
fn statx_ino(line: &str) -> Option<&str> {
    line.split_whitespace()
        .find(|field| field.starts_with("ino="))
        .and_then(|field| field.strip_prefix("ino="))
}

/// The `ino=` fields of every `statx` answer in stdout, sorted (the answers themselves may arrive
/// in completion order).
fn statx_inos(out: &str) -> Vec<String> {
    let mut v: Vec<String> = out
        .lines()
        .filter(|l| l.starts_with("kind="))
        .filter_map(statx_ino)
        .map(String::from)
        .collect();
    v.sort();
    v
}

/// The child, spelled with whatever word the row is about.
fn probe(word: &str) -> String {
    format!("\"{PROBE}\" {word}")
}

/// The shell's own `echo` of a marker carrying the previous command's status (in process, so the
/// status is the shell's own knowledge and the line is not at the mercy of completion order).
fn marker(out: &str, marker: &str) -> bool {
    out.lines().any(|l| l == marker)
}

// ------------------------------------------------------------------------ the argv form

#[test]
fn the_argv_word_arrives_verbatim_as_a_number_and_work_relative_to_it_lands_on_the_pinned_dir() {
    // README's canonical invocation is `prog --dirfd=%CWD`/`prog --fd=%d`: the substitution hands
    // the child a **number**, and the child does its work relative to that number. Two fd
    // variables, because the identity of a number is not pinnable from one (see the header): the
    // two variables answer different numbers — the in-process rule `substitute/tests.rs` pins — and
    // the word that reaches the child is the digits of the variable whose directory it lists.
    let row = layout("argv");
    let decoy = mkdir(&row.root, "other");
    let pinned = mkdir(&row.root, "d");
    touch(&pinned, "marker");
    let script = format!(
        "builtin openat2 --dirfd %CWD --flags O_RDONLY other %>%x; builtin openat2 --dirfd %CWD --flags O_RDONLY d %>%p; builtin echo m-x:%p; builtin echo m-p:%p; {}",
        probe("--fd=%p")
    );
    let (out, err, code) = run(&row, None, &script);
    assert_eq!(code, 0, "stdout={out:?} stderr={err:?}");
    assert_eq!(err, "", "nothing is reported: {err:?}");
    let word = label(&out, "arg ").unwrap();
    let number = word.strip_prefix("--fd=").unwrap();
    let parsed: u32 = number.parse().unwrap();
    assert!(
        parsed > 0,
        "the hand-off travels as a number, not a path: {word:?}"
    );
    assert!(
        marker(&out, &format!("m-p:{number}")),
        "measured: the child's number coincides with the shell's own render here, so this row
         does not pin a difference; the landing directory carries the identity: {out:?}"
    );
    assert_eq!(
        label(&out, "m-x:"),
        label(&out, "m-p:"),
        "measured: the two variables render the *same* number — each stores its own capture
         window's number — so the number cannot carry the identity; the landing directory does"
    );
    assert_ne!(
        ino(&decoy),
        ino(&pinned),
        "the two directories are distinct"
    );
    assert!(
        out.contains(&format!("fd {number} live")),
        "the number is a live descriptor in the child's own fd table: {out:?}"
    );
    assert_eq!(
        label(&out, "cloexec ").as_deref(),
        Some("no"),
        "STYLE §5.12: the hand-off's whole point is that the bit is clear"
    );
    assert_eq!(
        label(&out, "ino ").unwrap(),
        ino(&pinned).to_string(),
        "work relative to the number lands on the pinned directory"
    );
    assert_eq!(
        labels(&out, "ent "),
        set(&[".", "..", "marker"]),
        "the entry set, from the first reader"
    );
    assert_eq!(
        lines_eq(&out, "ent other"),
        0,
        "no entry names the decoy: had the number landed on the row root, whose entry set holds
         `other`, the set above would say so (a listing of the decoy itself has no `marker`)"
    );
}

#[test]
fn the_glued_dirfd_spelling_arrives_verbatim_and_answers_the_same() {
    // The glued word the reference decorator parses (`init/prompt-decorator.fdshell`) is handed to
    // the child verbatim, and both spellings name the same descriptor — the pinned `%CWD`, answered
    // by the inode the harness created. The second reader's block is the measured empty read: a dup
    // shares its file offset with its sender (LESSONS: "A memfd passed via SCM_RIGHTS shares its
    // file offset with the sender"), so the first reader owns the entry set and the second finds
    // the offset at the end.
    let row = layout("glued");
    touch(&row.root, "marker");
    let script = format!("{}; {}", probe("--fd=%CWD"), probe("--dirfd=%CWD"));
    let (out, err, code) = run(&row, None, &script);
    assert_eq!(code, 0, "stdout={out:?} stderr={err:?}");
    assert_eq!(err, "", "nothing is reported: {err:?}");
    let number = label(&out, "arg --fd=").unwrap();
    assert!(
        out.contains(&format!("arg --dirfd={number}")),
        "both spellings arrive as written, naming one number: {out:?}"
    );
    assert_eq!(
        labels(&out, "fd "),
        set(&[
            format!("{number} live").as_str(),
            format!("{number} live").as_str()
        ]),
        "one number, live for both readers"
    );
    assert_eq!(
        labels(&out, "cloexec "),
        set(&["no", "no"]),
        "and the bit is clear on both visits"
    );
    let inode = row.root_ino.to_string();
    assert_eq!(
        labels(&out, "ino "),
        set(&[inode.as_str(), inode.as_str()]),
        "both spellings land on the pinned directory"
    );
    assert_eq!(
        labels(&out, "ent "),
        set(&[".", "..", "marker"]),
        "the first reader's entry set; the second reads nothing"
    );
    assert_eq!(
        lines_with(&out, "getdents64 "),
        1,
        "measured `getdents64 0`"
    );
    assert!(
        out.contains("getdents64 0"),
        "the shared offset is at the end"
    );
}

#[test]
fn a_number_rendered_in_the_shell_is_only_a_number_to_the_child() {
    // The no-fork rule from the child's side, for both shapes the plan names: a number rendered on
    // an assignment surface, and the same number carried by the `exec` shape, reach the program as
    // text and name no descriptor there. The renderings themselves belong to `substitute/tests.rs`
    // (in-process),
    // `tests/fddup.rs::exec_hands_over_no_descriptor_for_a_shell_side_fd_number` and
    // `tests/pipeline.rs::a_shell_side_fd_evaluation_is_not_inherited_by_an_exec` (the exec'd
    // image's fd listing), and LESSONS: "An export dup is only ever created in a forked child
    // (task #503)"; this row adds the receiver's answer, and pins that the shell's own descriptor
    // answers the recorded inode in between — the renders grew the shell's fd table by nothing.
    let row = layout("nofork");
    let pinned = mkdir(&row.root, "d");
    touch(&pinned, "marker");
    let script = format!(
        "builtin openat2 --dirfd %CWD --flags O_RDONLY d %>%p; n=%p; {probe}; builtin statx %p; exec \"{PROBE}\" \"$n\"",
        probe = probe("\"$n\"")
    );
    let (out, err, code) = run(&row, None, &script);
    assert_eq!(code, 0, "stdout={out:?} stderr={err:?}");
    assert_eq!(err, "", "nothing is reported: {err:?}");
    let number = label(&out, "arg ").unwrap();
    let parsed: u32 = number.parse().unwrap();
    assert!(
        parsed > 0,
        "the word the child was given is a number: {number:?}"
    );
    assert_eq!(
        lines_eq(&out, &format!("arg {number}")),
        2,
        "the assignment surface renders the same number to both children"
    );
    assert_eq!(
        lines_eq(&out, &format!("fd {number} ebadf")),
        2,
        "and it names no descriptor in either of them"
    );
    assert_eq!(
        lines_with(&out, "ent "),
        0,
        "nothing was listed through a number"
    );
    assert!(
        out.contains(&format!("ino={}", ino(&pinned))),
        "the shell's own descriptor answered between the two: {out:?}"
    );
}

// ------------------------------------------------------------------------ the socket form

#[test]
fn a_child_that_knows_the_protocol_hands_the_pinned_dir_over_under_the_dirfd_tag() {
    // The one tagged round trip the contract needs: a third-party child that knows the protocol
    // sends the pinned directory, and the shell captures it under the tag it names. The protocol is
    // #32's (readiness #35, `fdsend` #33, the broker #60) and `tests/envvars.rs` pins the env side
    // of the same shape; the reference decorator's pty file is the argv-side contract. The
    // `fdexplain` column is not pinned — the pty rows own it — only the tag the fd arrived under.
    let row = layout("socket");
    touch(&row.root, "marker");
    let script = format!(
        "\"{BIN}\" -c 'builtin export_fd dirfd %CWD' %dirfd>%d; builtin ls %d; builtin statx %d; builtin fdexplain %d"
    );
    let (out, err, code) = run(&row, None, &script);
    assert_eq!(code, 0, "stdout={out:?} stderr={err:?}");
    assert_eq!(err, "", "the round trip needs no report: {err:?}");
    assert_eq!(
        lines_eq(&out, "marker") + lines_eq(&out, ".") + lines_eq(&out, ".."),
        3,
        "the listing is the pinned directory: the entry the harness created, plus the two dots"
    );
    assert_eq!(
        statx_inos(&out),
        vec![row.root_ino.to_string()],
        "the fd answers with the inode the harness created"
    );
    assert!(
        out.contains("from tag dirfd)"),
        "the capture word named the tag the fd arrived under: {out:?}"
    );
}

#[test]
fn a_capture_under_another_tag_aborts_the_run_and_nothing_lands() {
    // The control first: when sender and capture agree on the tag, the fd lands and the variable
    // answers with the inode the harness created. The row: the child sends under `dirfd`, the shell
    // captures under `probe`, and the run aborts — the fd the capture does not take is closed
    // (README, STYLE §5.13), so no variable is ever set and the next statement never runs. The
    // report's exact wording is `capture.rs`'s; only its subject is pinned.
    let row = layout("tag");
    touch(&row.root, "marker");
    let inode = row.root_ino.to_string();
    let control = format!(
        "\"{BIN}\" -c 'builtin export_fd probe %CWD' %probe>%d; builtin statx %d; builtin fdexplain %d"
    );
    let (out, err, code) = run(&row, None, &control);
    assert_eq!(code, 0, "stdout={out:?} stderr={err:?}");
    assert_eq!(err, "", "a matched tag needs no report: {err:?}");
    assert_eq!(
        statx_inos(&out),
        vec![inode.clone()],
        "the fd the capture took answers the pinned directory"
    );
    assert!(
        out.contains("from tag probe)"),
        "and names the tag it arrived under: {out:?}"
    );
    let row_script =
        format!("\"{BIN}\" -c 'builtin export_fd dirfd %CWD' %probe>%d; builtin echo m-unreached:");
    let (out, err, code) = run(&row, None, &row_script);
    assert_ne!(code, 0, "the unmatched capture is an error: {out:?}");
    assert!(
        err.contains("incomplete capture"),
        "the report names the capture it could not fill: {err:?}"
    );
    assert!(
        !out.contains("m-unreached"),
        "the run aborts before the next statement: {out:?}"
    );
    assert_eq!(statx_inos(&out).len(), 0, "and nothing lands");
}

// -------------------------------------------------------------------- the path fallback

#[test]
fn the_fd_handle_keeps_answering_its_inode_after_the_unlink_and_the_path_form_stops_listing() {
    // While the pinned directory has a name, both routes reach it: the fd form lists the entry made
    // through it, and so does the magic path (`tests/fdpath.rs` pins that path as a working target;
    // the pty rows pin `..` as the relative open with the contract's resolve flags). The unlink is
    // the event. Afterwards a **listing** answers `ENOENT` (2, measured) through *either* route —
    // the lookup fails, and `getdents64` on an orphan fails too — while the handle's metadata answer
    // still names the same inode it answered before. That is the caveat stated observably: the
    // handle is stable, the name is not.
    let row = layout("unlink");
    let script = "builtin mkdirat --dirfd %CWD d %>%d; builtin echo m-created:$?; builtin statx %d; builtin symlinkat m --dirfd %d l; builtin echo m-fd:; builtin ls %d; builtin echo m-path:; builtin ls /proc/self/fd/%d; builtin unlinkat --dirfd %d l; builtin echo m-unlink-l:$?; builtin unlinkat --dirfd %CWD --flags AT_REMOVEDIR d; builtin echo m-unlink-d:$?; builtin echo m-fd-after:$?; builtin ls %d; builtin echo m-fd-rc:$?; builtin echo m-path-after:$?; builtin ls /proc/self/fd/%d; builtin echo m-path-rc:$?; builtin echo m-after:; builtin statx %d";
    let (out, err, code) = run(&row, None, script);
    assert_eq!(code, 0, "stdout={out:?} stderr={err:?}");
    assert_eq!(err, "", "nothing here is reported: {err:?}");
    assert!(
        marker(&out, "m-created:0"),
        "the shell created the directory"
    );
    assert_eq!(
        lines_eq(&out, "l"),
        2,
        "both routes list the entry made through the fd"
    );
    assert!(marker(&out, "m-unlink-l:0"), "the entry went");
    assert!(
        marker(&out, "m-unlink-d:0"),
        "and the directory with it (the entry first: `ENOTEMPTY` is not the point)"
    );
    assert!(
        marker(&out, "m-fd-rc:2"),
        "after the unlink the fd form's listing fails: getdents64 on an orphan answers ENOENT"
    );
    assert!(
        marker(&out, "m-path-rc:2"),
        "and so does the magic path's: its lookup answers ENOENT"
    );
    let inos = statx_inos(&out);
    assert_eq!(inos.len(), 2, "the handle answered before and after");
    assert_eq!(
        inos.first(),
        inos.get(1),
        "the same inode both times: the handle is stable, the name was not"
    );
}

#[test]
fn a_resolve_that_refuses_magiclinks_cannot_consume_the_fallback() {
    // The concrete proof of the caveat: the decorator's contract resolves with
    // `RESOLVE_NO_MAGICLINKS` (the pty rows pin the contract's flags on the relative open), and a
    // resolve that refuses magic links cannot consume the magic path — `ELOOP` (40, measured), and
    // the capture never commits, so the variable stays unset. The same open without the flag lands
    // on the same handle, and the flag on a real relative path lands too: the refusal is the magic
    // link, not the flag.
    let row = layout("resolve");
    let real = mkdir(&row.root, "d");
    let script = "builtin mkdirat --dirfd %CWD d2 %>%d; builtin openat2 --dirfd %CWD --resolve RESOLVE_NO_MAGICLINKS /proc/self/fd/%d %>%x; builtin echo m-flagged:$?; builtin openat2 --dirfd %CWD /proc/self/fd/%d %>%y; builtin echo m-plain:$?; builtin openat2 --dirfd %CWD --resolve RESOLVE_NO_MAGICLINKS d %>%z; builtin echo m-control:$?; builtin fdexplain %x; builtin fdexplain %y; builtin fdexplain %z; builtin statx %d; builtin statx %y; builtin statx %z";
    let (out, err, code) = run(&row, None, script);
    assert_eq!(code, 0, "stdout={out:?} stderr={err:?}");
    assert_eq!(err, "", "nothing here is reported: {err:?}");
    assert!(marker(&out, "m-flagged:40"), "measured `ELOOP`");
    assert!(marker(&out, "m-plain:0"), "the same open, no flag");
    assert!(
        marker(&out, "m-control:0"),
        "the flag, a real relative path"
    );
    assert!(
        out.contains("%x is unset"),
        "the refused capture never committed, so the variable is still unset: {out:?}"
    );
    assert_eq!(
        lines_with(&out, "%y (set on line 1, column "),
        1,
        "the plain one committed (its column is not pinned — the pty rows own it)"
    );
    assert_eq!(
        lines_with(&out, "%z (set on line 1, column "),
        1,
        "the flag on a real relative path committed too"
    );
    assert_eq!(
        lines_containing(&out, "from tag openat2"),
        2,
        "both committed captures name the tag they arrived under; the refused one has no line"
    );
    let inode = ino(&real).to_string();
    let inos = statx_inos(&out);
    assert_eq!(inos.len(), 3, "three variables, three answers");
    assert_eq!(
        inos.iter().filter(|i| **i == inode).count(),
        1,
        "%z — the flag on a real relative path — is the harness's directory"
    );
    let handle = inos.iter().find(|i| **i != inode).unwrap().clone();
    assert_eq!(
        inos.iter().filter(|i| **i == handle).count(),
        2,
        "%d and %y answer the same inode: the refused capture never committed, so the plain
         open landed on the handle the row created"
    );
}

// -------------------------------------------------------------------------- strict mode

#[test]
fn the_argv_form_works_under_strict() {
    // Strict mode bans absolute *paths* in policed positions; the argv form hands the child a
    // number, so the contract is expressible here unchanged — byte-for-byte the strict-off control
    // (the program word is a bare one, found through a relative `PATH` entry, because strict bans
    // absolute program words; `tests/strict.rs` owns the general rules).
    let row = layout("strict-argv");
    let pinned = mkdir(&row.root, "d");
    touch(&pinned, "marker");
    copy_probe(&row, "probe-bin");
    let call = "builtin openat2 --dirfd %CWD --flags O_RDONLY d %>%p; probe-bin --fd=%p";
    let (control, err, code) = run(&row, Some("."), call);
    assert_eq!(code, 0, "stdout={control:?} stderr={err:?}");
    assert_eq!(err, "", "nothing is reported: {err:?}");
    assert_eq!(label(&control, "cloexec ").as_deref(), Some("no"));
    assert_eq!(label(&control, "ino ").unwrap(), ino(&pinned).to_string());
    assert_eq!(labels(&control, "ent "), set(&[".", "..", "marker"]));
    let (strict, err, code) = run(&row, Some("."), &format!("shopt -s strict; {call}"));
    assert_eq!(strict, control, "strict mode changes nothing");
    assert_eq!(err, "", "strict mode has nothing to say: {err:?}");
    assert_eq!(code, 0);
}

#[test]
fn the_env_form_works_under_strict() {
    // The env form is a name, not a path, so strict mode leaves it alone. The child reads the
    // injected `FDSHELL_DIRFD` — the harness removed the name first, so the value the child reads is
    // the shell's injection (`tests/envvars.rs` pins the injection itself, and LESSONS: "The env
    // form of the hand-off names the child's own dup, and a denied name means no dup (task #670)").
    // The answer is the strict-off control's, byte for byte.
    let row = layout("strict-env");
    touch(&row.root, "marker");
    copy_probe(&row, "probe-bin");
    let (control, err, code) = run(&row, Some("."), "probe-bin");
    assert_eq!(code, 0, "stdout={control:?} stderr={err:?}");
    assert_eq!(err, "", "nothing is reported: {err:?}");
    assert!(
        control.contains("env "),
        "the child read the name: {control:?}"
    );
    assert!(control.contains("cloexec no"), "STYLE §5.12");
    assert!(control.contains(&format!("ino {}", row.root_ino)));
    assert_eq!(
        labels(&control, "ent "),
        set(&[".", "..", "marker", "probe-bin"]),
        "the entry set of the pinned directory"
    );
    let (strict, err, code) = run(&row, Some("."), "shopt -s strict; probe-bin");
    assert_eq!(strict, control, "strict mode changes nothing");
    assert_eq!(err, "");
    assert_eq!(code, 0);
}

#[test]
fn the_socket_form_works_under_strict() {
    // The capture word names a tag and a variable and no path, so strict mode is silent and the
    // answers are the control's. The `fdexplain` column is the one field that moves (the capture
    // sits at a different column in the two scripts), so the answers are compared without it — the
    // pty file owns the column pins. The recursive shell is a **copy**, not a symlink: strict's
    // resolve flag rejects a symlinked program path, so the copy is what the search can open.
    let row = layout("strict-socket");
    touch(&row.root, "marker");
    std::fs::copy(BIN, row.root.join("fdshell-bin")).unwrap();
    let call = "fdshell-bin -c 'builtin export_fd dirfd %CWD' %dirfd>%d; builtin ls %d; builtin statx %d; builtin fdexplain %d";
    let control = run(&row, Some("."), call);
    let strict = run(&row, Some("."), &format!("shopt -s strict; {call}"));
    let inode = row.root_ino.to_string();
    assert_eq!(
        control.2, 0,
        "stdout={:?} stderr={:?}",
        control.0, control.1
    );
    assert_eq!(control.1, "", "the control needs no report");
    assert_eq!(strict.1, "", "and neither does strict mode");
    assert_eq!(strict.2, 0);
    for name in [".", "..", "marker", "fdshell-bin"] {
        assert_eq!(
            lines_eq(&strict.0, name),
            1,
            "the listing is the pinned directory, entry by entry: {name}"
        );
    }
    assert_eq!(
        statx_inos(&strict.0),
        vec![inode.clone()],
        "the fd answers with the inode the harness created"
    );
    assert!(
        strict.0.contains("from tag dirfd)"),
        "the tag the capture word named: {:?}",
        strict.0
    );
    assert_eq!(
        statx_inos(&strict.0),
        statx_inos(&control.0),
        "the control's answer"
    );
    assert_eq!(
        lines_eq(&strict.0, "marker") + lines_eq(&strict.0, ".") + lines_eq(&strict.0, ".."),
        lines_eq(&control.0, "marker") + lines_eq(&control.0, ".") + lines_eq(&control.0, ".."),
        "the control's listing"
    );
}

#[test]
fn the_path_fallback_is_banned_in_a_policed_position() {
    // A redirect target is a policed position and the magic path is absolute, so strict mode
    // answers its own report and the program never runs. `tests/strict.rs::strict_bans_absolute_redirect_target`
    // pins the general ban; `tests/fdpath.rs` pins the same magic path as a working target with the
    // mode off — which is this row's control, landing on the inode the harness created.
    let row = layout("strict-ban");
    let file = touch(&row.root, "f");
    copy_probe(&row, "probe-bin");
    let call = "exec 9<./f; probe-bin </proc/self/fd/9";
    let (control, err, code) = run(&row, Some("."), call);
    assert_eq!(code, 0, "stdout={control:?} stderr={err:?}");
    assert_eq!(err, "", "nothing is reported with the mode off: {err:?}");
    assert_eq!(label(&control, "fd0 ").unwrap(), ino(&file).to_string());
    let (strict, err, code) = run(&row, Some("."), &format!("shopt -s strict; {call}"));
    assert_ne!(code, 0, "the ban is an error: {strict:?}");
    assert!(
        err.contains("strict mode forbids absolute redirect targets"),
        "the report names the ban: {err:?}"
    );
    assert!(
        !strict.contains("fd0 "),
        "the program never ran: {strict:?}"
    );
}

#[test]
fn the_fallback_lives_in_an_argument_slot_and_under_shopt_u_strict() {
    // What a strict-mode script does instead of a policed path: the same lookup in an **argument
    // slot**, which strict mode does not police, and — for a call that must be policed — `shopt -u
    // strict` around just that call. Both doors answer the inode the harness created with the mode
    // on; the same call made under strict is banned, which the row above pins (its control is the
    // same script with the mode off). The `shopt` machinery itself belongs to `tests/strict.rs` and
    // the pty file's rows.
    let row = layout("strict-slot");
    let file = touch(&row.root, "f");
    copy_probe(&row, "probe-bin");
    let inode = ino(&file).to_string();
    let (out, err, code) = run(
        &row,
        Some("."),
        "exec 9<./f; shopt -s strict; builtin statx /proc/self/fd/9",
    );
    assert_eq!(code, 0, "stdout={out:?} stderr={err:?}");
    assert_eq!(err, "", "the argument slot is not policed: {err:?}");
    assert_eq!(
        statx_inos(&out),
        vec![inode.clone()],
        "the argument slot answers with the inode the harness created"
    );
    let (out, err, code) = run(
        &row,
        Some("."),
        "exec 9<./f; shopt -s strict; shopt -u strict; probe-bin </proc/self/fd/9",
    );
    assert_eq!(code, 0, "stdout={out:?} stderr={err:?}");
    assert_eq!(err, "", "the window covers only the one call: {err:?}");
    assert_eq!(
        label(&out, "fd0 ").unwrap(),
        inode,
        "the child's target is the inode the harness created"
    );
    assert_eq!(
        label(&out, "cloexec ").as_deref(),
        Some("no"),
        "the window's own dup is what the child read (STYLE §5.12)"
    );
    assert_eq!(
        labels(&out, "ent "),
        set(&[".", "..", "f", "probe-bin"]),
        "the entry set of the pinned directory, from the first reader"
    );
}

// ------------------------------------------------------------- ownership and CLOEXEC

#[test]
fn the_child_may_close_the_fd_it_received_and_the_shell_variable_is_unaffected() {
    // STYLE §5.13 / README: the receiver owns its copy, so closing the number it was handed is the
    // child's business and the shell's fd variable still answers — the descriptor that name belongs
    // to is the one `unset` closes, and after that the variable reports it is gone (the measured
    // report and status). The shell's own listing is the first read, so the child's block is the
    // measured empty read — the shared offset again.
    let row = layout("close");
    touch(&row.root, "marker");
    let script = format!(
        "builtin openat2 --dirfd %CWD --flags O_RDONLY . %>%d; builtin ls %d; {}; builtin echo m-close:$?; builtin statx %d; unset %d; builtin statx %d; builtin echo m-unset:$?",
        probe("--fd=%d close")
    );
    let (out, err, code) = run(&row, None, &script);
    assert_eq!(code, 0, "stdout={out:?} stderr={err:?}");
    assert!(
        lines_eq(&out, "marker") + lines_eq(&out, ".") + lines_eq(&out, "..") == 3,
        "the shell's own listing, before the child read the directory: {out:?}"
    );
    let number = label(&out, "arg --fd=").unwrap();
    assert!(
        out.contains(&format!("fd {number} live")),
        "the number the child was handed is its own descriptor: {out:?}"
    );
    assert_eq!(
        label(&out, "cloexec ").as_deref(),
        Some("no"),
        "STYLE §5.12"
    );
    assert_eq!(label(&out, "ino ").unwrap(), row.root_ino.to_string());
    assert!(
        out.contains("getdents64 0"),
        "the child read nothing: the shell's listing had already consumed the shared offset"
    );
    assert!(out.contains("closed 0"), "the child closed its own copy");
    assert!(marker(&out, "m-close:0"), "and exited cleanly");
    assert!(
        err.contains("no fd variable with that name is set"),
        "after `unset` the variable is gone: {err:?}"
    );
    assert!(marker(&out, "m-unset:1"), "measured status");
    assert_eq!(
        lines_with(&out, "kind="),
        1,
        "the shell's variable answered once, before the unset"
    );
    assert_eq!(
        statx_inos(&out),
        vec![row.root_ino.to_string()],
        "and it answered with the inode the harness created: the shell's own fd variable survived
         the child closing its copy"
    );
}

#[test]
fn a_received_descriptor_arrives_close_on_exec() {
    // The child side of the CLOEXEC rule. Through the fork window — the argv word, whose dup the
    // fork makes and clears the bit on — the received number is live in the child, bit clear, and
    // work done relative to it lands on the pinned directory. Through `exec`, which replaces the
    // shell without a fork, the number arrives as text and names no descriptor: the received fd is
    // CLOEXEC in the shell, so the exec'd image keeps nothing (LESSONS: "A received SCM_RIGHTS fd is
    // always CLOEXEC…", with its sys-layer pin; and
    // `tests/pipeline.rs::a_shell_side_fd_evaluation_is_not_inherited_by_an_exec`,
    // `tests/fddup.rs::exec_hands_over_no_descriptor_for_a_shell_side_fd_number` on the parent
    // side). Which number each shape renders is the cited rows' business; the two numbers here are
    // pinned only as far as the two answers differ in.
    let row = layout("cloexec");
    touch(&row.root, "marker");
    let script = format!(
        "\"{BIN}\" -c 'builtin export_fd dirfd %CWD' %dirfd>%d; {}; exec \"{PROBE}\" %d",
        probe("--fd=%d")
    );
    let (out, err, code) = run(&row, None, &script);
    assert_eq!(code, 0, "stdout={out:?} stderr={err:?}");
    assert_eq!(err, "", "nothing is reported: {err:?}");
    let handed = label(&out, "arg --fd=").unwrap();
    let rendered = labels(&out, "arg ")
        .into_iter()
        .find(|w| !w.starts_with("--fd="))
        .unwrap();
    assert!(
        out.contains(&format!("fd {handed} live")),
        "the fork window's dup is live in the child: {out:?}"
    );
    assert_eq!(
        label(&out, "cloexec ").as_deref(),
        Some("no"),
        "with the bit clear — the hand-off's whole point (STYLE §5.12)"
    );
    assert_eq!(
        labels(&out, "ent "),
        set(&[".", "..", "marker"]),
        "the child's own read of the pinned directory"
    );
    assert_eq!(
        label(&out, "ino ").unwrap(),
        row.root_ino.to_string(),
        "the inode the harness created, from inside the child"
    );
    assert!(
        out.contains(&format!("fd {rendered} ebadf")),
        "the no-fork shape hands over only the number: {out:?}"
    );
    assert_ne!(
        handed, rendered,
        "the two shapes render different numbers, as measured"
    );
}

/// `fdexplain`'s no-operand report (task #721's mutation gate): the
/// missing-argument line — the arity check's own arm, not the invalid-argument
/// one.
#[test]
fn fdexplain_without_an_operand_reports_the_missing_argument() {
    let out = Command::new(BIN)
        .args(["-c", "fdexplain"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        str::from_utf8(&out.stderr)
            .unwrap()
            .contains("missing argument"),
        "stderr={:?}",
        str::from_utf8(&out.stderr).unwrap()
    );
}
