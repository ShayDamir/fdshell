#![allow(clippy::unwrap_used)]

//! The reference fd-aware prompt decorator (`init/prompt-decorator.fdshell`, task
//! #671) under a real pty: the executable proof of the fd hand-off contract (README
//! "The fd hand-off contract for prompt decorators"), drawn entirely from the
//! handed directory fd — `statx`, `ls`, `readlink` and `fdexplain` on the fd, `..`
//! as a relative open with the contract's resolve flags, and never a path resolved.
//!
//! The harness is the `script -qec <bin> /dev/null` shape of `tests/starship_pty.rs`
//! and `tests/repl.rs` (LESSONS: "Test tty-gated behavior from safe-crate integration tests via `script`"):
//! piped stdin so `isatty(0)` is true, the write paced at the first thing the child
//! draws (the wait is the event, never a sleep), every row ending with `exit` so the
//! child's exit is the bounded event, `poll`-guarded reads only, and assertions by
//! `contains`/count on `\r\n`-terminated segments — the pty carries `\r\n` plus the
//! echoed input, so nothing here asserts exact stdout equality.
//!
//! Two harness facts the rows respect, both measured. **`PATH` goes through the
//! harness's own environment** (`Command::env` on the `script` child): an in-session
//! `export PATH=…` does not move the shell's own program lookup, `hash -r` included —
//! the same rule as the pty lesson about inherited names, seen from the other side.
//! And the program word is the **interpreter**, with the script as its argument: the
//! script's `#!/usr/bin/env fdshell` line — the thing that makes README's canonical
//! `prog --dirfd=%CWD` invocation work — resolves on this box but does not exist
//! inside the nix sandbox, so no row depends on it, and the script keeps parsing the
//! glued word as its own positional either way. Each row's script copy (0755) and
//! `fdshell` copy sit in its scratch root, so in the unlink row both stay
//! **reachable after the unlink**, reached by an absolute `PATH` (legal with strict
//! off).
//!
//! **Nothing pins `size=`/`mtime=`, and the `ent` block is pinned as a set**: both
//! move with the filesystem (`statx` answered `size=4096` before the unlink and
//! `size=0` after on this box), and `getdents64` order is filesystem-dependent. The
//! inode is pinned from data the harness itself created.
//!
//! What lives elsewhere: the socket form is reference-only in the script — its
//! protocol is #32's (the readiness convention #35, `fdsend` #33, the broker #60) and
//! #672 pins it, so no row here exercises it; #672 also owns the general strict rules
//! and the path fallback's caveat, and #638 the starship-facing prose. This file adds
//! no rows for them — the strict row only pins that the contract is *expressible*
//! there for the reference decorator.

use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use sys::poll::{POLLIN, PollFd, poll};

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");
const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/init/prompt-decorator.fdshell");

/// The prompt the REPL draws on a terminal with no decorator installed — the bash
/// default `PS1`, pinned byte-for-byte by `tests/repl.rs`, so the control row can
/// show the labels are the decorator's own answer and not shell noise.
const DEFAULT_PROMPT: &str = concat!("fdshell-", env!("CARGO_PKG_VERSION"), "$ ");

/// The event loop's bound — the repo's documented one (`tests/repl.rs`,
/// `tests/winsize.rs`): strictly under nextest's 10 s slow-timeout.
const SETTLE: Duration = Duration::from_secs(5);

/// The `poll` cadence, i.e. how often the loop checks for the event.
const POLL_STEP_MS: i32 = 50;

/// Bytes one poll-guarded read takes; pty lines are far shorter.
const CHUNK: usize = 1024;

/// The row's `PS1`, single-quoted so the substitution is stored literally and runs at
/// each prompt draw (promptvars is on by default). `PS1` is set on an input line, so
/// the first decorated draw belongs to the line *after* it.
///
/// The program word is the interpreter and the script is its argument, because the
/// shebang's `/usr/bin/env` is a test-environment dependency — it resolves on this box
/// and does not exist inside the nix sandbox (R3). The script keeps its
/// `#!/usr/bin/env fdshell` line, which is what makes README's canonical
/// `prog --dirfd=%CWD` invocation work on a normal box, and it keeps parsing the glued
/// word as its own positional either way. `arg` empty is the env-form row.
fn ps1(script: &str, arg: &str) -> String {
    let word = if arg.is_empty() {
        format!("fdshell {script}")
    } else {
        format!("fdshell {script} {arg}")
    };
    format!("PS1='$({word})'")
}

/// The names every row states for itself, so no expectation depends on the harness's
/// environment; a row's `None` removes the name. `FDSHELL_DIRFD` is in the set because
/// the env-form row must show the name came from the shell's own injection, not from
/// something the harness inherited (the `tests/envvars.rs` control set).
const CONTROL_NAMES: [&str; 6] = ["PWD", "SHLVL", "TERM", "HOME", "PATH", "FDSHELL_DIRFD"];

/// A row's environment: the control set (`None` **removes** the name), with the row's
/// own names applied on top.
fn control(rows: &[(&str, Option<&str>)]) -> Vec<(String, Option<String>)> {
    let mut out: Vec<(String, Option<String>)> = CONTROL_NAMES
        .iter()
        .map(|name| (name.to_string(), None))
        .collect();
    for (key, value) in rows {
        match out.iter_mut().find(|(name, _)| name == key) {
            Some(slot) => slot.1 = value.map(str::to_string),
            None => out.push((key.to_string(), value.map(str::to_string))),
        }
    }
    out
}

static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A per-test scratch dir (pid + counter), removed on drop — pids are recycled, so a
/// dir that outlives its process is a later run's inherited dir (LESSONS: "pid +
/// counter is collision-free only if the dir dies with its process"). Allocation is
/// exclusive, and teardown never panics.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

impl std::ops::Deref for Scratch {
    type Target = Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

fn scratch(tag: &str) -> Scratch {
    for _ in 0..64 {
        let c = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "fdshell-prompt-deco-{tag}-{}-{c}",
            std::process::id()
        ));
        match std::fs::create_dir(&dir) {
            Ok(()) => return Scratch(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("scratch {}: {e}", dir.display()),
        }
    }
    panic!("no scratch dir for {tag}");
}

/// A tool from the **inherited** `PATH`: the harness's own pty tool, since rows name
/// their own `PATH` for the session they drive.
fn tool(name: &str) -> Option<PathBuf> {
    let path = std::env::var("PATH").ok()?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// Poll std's own stdout pipe for [`POLL_STEP_MS`] and append what a poll-guarded read
/// yields: readiness means data or EOF is available, so the read cannot block, and
/// nothing is read after the event. The fd is std's own pipe, borrowed for one `poll`,
/// so no fd-type rule is bent (STYLE §5.1).
fn poll_into(child: &mut Child, observed: &mut Vec<u8>) {
    let Some(pipe) = child.stdout.as_mut() else {
        return;
    };
    let mut pfd = [PollFd::new(pipe.as_raw_fd(), POLLIN)];
    if poll(&mut pfd, POLL_STEP_MS).unwrap() == 0 {
        return;
    }
    let mut buf = vec![0u8; CHUNK];
    let read = pipe.read(&mut buf).unwrap();
    buf.truncate(read);
    observed.append(&mut buf);
}

/// The pace before the input lands: wait for the child's first output — the first
/// prompt, drawn after the session has entered raw mode — so the bytes the rows write
/// land under the mode the rows are about. The wait is the event, never a sleep, and
/// what it reads belongs to the observed stream.
fn pace_first_output(child: &mut Child, observed: &mut Vec<u8>) {
    let deadline = Instant::now() + SETTLE;
    while observed.is_empty() && Instant::now() < deadline {
        poll_into(child, observed);
    }
}

/// The pty run every row shares: `script` — resolved from the inherited `PATH`,
/// because the rows name their own — runs `command`; the input goes in once the first
/// prompt has landed; the pty's stdin is closed; and the row's event is the child's
/// own `exit`, whose exit closes the pipes, so the drain itself is the event. No
/// stdout read loop, and the window is bounded by [`SETTLE`].
///
/// `cwd` and `env` are stated per row; a `None` env value removes the name. The
/// returned stream is the pty's bytes: the pty echoes the input and inserts `\r\n`, so
/// assert `contains` and count matches, never exact equality.
fn run_tty(
    command: &str,
    input: &str,
    cwd: Option<&Path>,
    env: &[(String, Option<String>)],
) -> (String, Option<i32>) {
    let script = tool("script").unwrap_or_else(|| PathBuf::from("script"));
    let mut cmd = Command::new(script);
    cmd.args(["-qec", command, "/dev/null"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    for (key, value) in env {
        match value {
            Some(value) => {
                cmd.env(key, value);
            }
            None => {
                cmd.env_remove(key);
            }
        }
    }
    let mut child = cmd.spawn().unwrap();
    let mut observed: Vec<u8> = Vec::new();
    pace_first_output(&mut child, &mut observed);
    write_and_close(&mut child, input);
    let deadline = Instant::now() + SETTLE;
    loop {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        if Instant::now() >= deadline {
            break;
        }
        poll_into(&mut child, &mut observed);
    }
    let alive = child.try_wait().unwrap().is_none();
    if alive {
        let _ = child.kill();
    }
    let output = child.wait_with_output().unwrap();
    let mut bytes = observed;
    bytes.extend_from_slice(&output.stdout);
    (
        String::from_utf8_lossy(&bytes).to_string(),
        output.status.code(),
    )
}

/// Write `input`, then close the pty's stdin: the close is what delivers the pty's end
/// of input, and on a prompt session it arrives as the Ctrl+`D` byte, since raw mode
/// took the kernel's EOF away.
fn write_and_close(child: &mut Child, input: &str) {
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    drop(child.stdin.take().unwrap());
}

/// The input, one line per line, as the pty sees it.
fn typed(lines: &[&str]) -> String {
    lines.iter().fold(String::new(), |mut acc, line| {
        acc.push_str(line);
        acc.push('\n');
        acc
    })
}

/// A row's layout, built before the run so nothing depends on what the row leaves
/// behind: the **prompt dir** the decorator renders (one entry — the `link` symlink
/// whose target is the row's own marker, so the pin is data the row chose), the
/// **search dir** the program word is found through (the script copy at 0755 and the
/// `fdshell` copy — here, the interpreter the rows name), and the
/// inode and mode of the prompt dir as the harness created them — pinned from that
/// data, never from the filesystem.
///
/// `root_is_prompt` makes the search dir double as the prompt dir, which is the shape
/// strict accepts: a bare program word found by a **relative** `PATH=.`, resolved at
/// the pinned base, so the prompt dir holds three entries.
struct Row {
    scratch: Scratch,
    search: PathBuf,
    prompt: PathBuf,
    script: PathBuf,
    marker: String,
    ino: u64,
    mode: u32,
}

fn layout(tag: &str, marker: &str, root_is_prompt: bool) -> Row {
    let scratch = scratch(tag);
    let search = scratch.to_path_buf();
    let prompt = if root_is_prompt {
        scratch.to_path_buf()
    } else {
        let dir = scratch.join("d");
        std::fs::create_dir(&dir).unwrap();
        dir
    };
    let copy = search.join("prompt-decorator.fdshell");
    std::fs::write(&copy, std::fs::read(SCRIPT).unwrap()).unwrap();
    std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o755)).unwrap();
    // A copy, not a symlink: strict's resolve flag rejects a symlinked program
    // path, so the interpreter the program word resolves to must be a real file.
    std::fs::copy(BIN, search.join("fdshell")).unwrap();
    std::os::unix::fs::symlink(marker, prompt.join("link")).unwrap();
    let md = std::fs::metadata(&prompt).unwrap();
    Row {
        scratch,
        search,
        prompt,
        script: copy,
        marker: marker.to_string(),
        ino: md.ino(),
        mode: md.mode() & 0o777,
    }
}

/// The shared, fs-independent pins of a draw: the provenance answer (the startup
/// `open(".")`, `Origin::Shell`, which answers the escape text), the `..` escape answer
/// (`openat2` with `RESOLVE_BENEATH` answers `EXDEV`, exit 18 — without the flag the
/// same open succeeds, so the pin is the flag's effect, not the lookup), and each
/// mechanism's own labelled line. `draws` is how many times the row draws the line;
/// only counts the row's own structure makes exact are asserted.
fn assert_shared(out: &str, row: &Row, draws: usize) {
    assert_eq!(
        out.matches("path %CWD (from shell default)\r\n").count(),
        draws,
        "the provenance answer, once per draw: {out:?}"
    );
    assert_eq!(
        out.matches("up exdev").count(),
        draws,
        "the `..` escape answer, once per draw: {out:?}"
    );
    assert_eq!(
        out.matches("ino kind=dir ").count(),
        draws,
        "the fd's own metadata line, once per draw: {out:?}"
    );
    assert_eq!(
        out.matches(&format!("mode={:o} ino={}", row.mode, row.ino))
            .count(),
        draws,
        "the inode the harness created: {out:?}"
    );
    assert_eq!(
        out.matches(&format!("link {}\r\n", row.marker)).count(),
        draws,
        "the name read off the fd, never re-resolved: {out:?}"
    );
}

/// The `ent` block, pinned as a **set** — `getdents64` order is filesystem-dependent,
/// and the `ent ` label is glued to whichever name the kernel listed first, so a name
/// is either its own `\r\n`-terminated segment or the label's tail. `counts` is how
/// many draws of the line must list it.
fn assert_ent_set(out: &str, names: &[&str], counts: usize) {
    let lines: Vec<&str> = out.split("\r\n").collect();
    for name in names {
        let glued = lines
            .iter()
            .filter(|l| **l == format!("ent {name}"))
            .count();
        let alone = lines.iter().filter(|l| *l == name).count();
        assert_eq!(glued + alone, counts, "the ent block lists {name}: {out:?}");
    }
}

/// The three names a prompt dir holding only the row's `link` symlink answers.
const ENTRIES: [&str; 3] = [".", "..", "link"];

/// The same, for the strict row, whose prompt dir also holds the script copy and the
/// `fdshell` copy (a bare program word found by a relative `PATH=.`).
const STRICT_ENTRIES: [&str; 5] = [".", "..", "fdshell", "link", "prompt-decorator.fdshell"];

/// Row 1: the decorator installed as the prompt decorator draws the expected line for
/// a directory reached by `cd`. The argv word is the script's canonical form (README:
/// the canonical form for a decorator that can read argv), so the glued word carries
/// the number of the dup made for this child.
#[test]
fn a_directory_reached_by_cd_draws_the_expected_line() {
    let row = layout("cd", "m-cd", false);
    let input = typed(&[
        "cd d",
        &ps1(row.script.to_str().unwrap(), "--dirfd=%CWD"),
        "exit",
    ]);
    let env = control(&[("PATH", Some(row.search.to_str().unwrap()))]);
    let (out, code) = run_tty(BIN, &input, Some(&row.search), &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    assert_shared(&out, &row, 1);
    assert_ent_set(&out, &ENTRIES, 1);
    assert_eq!(
        out.matches("up exdevexit\r\n").count(),
        1,
        "one draw, for the row's own `exit`: {out:?}"
    );
}

/// Row 2: the same line for a directory whose **path no longer resolves** — the
/// property the whole contract exists for. A path-based decorator breaks here; the
/// fd-based one keeps rendering, and the inode answer proves the fd is the same
/// directory before and after. The row's own fd-only unlinks report rc 0, so the
/// emptiness afterwards is the deletion's doing: `ls` answers `ENOENT` and `readlink`
/// answers `ENOENT` (exit 2), and because the builtins report exit codes rather than
/// messages, their answer on the wire is the label with nothing after it — the pinned
/// segment is the three labels run together.
#[test]
fn a_path_that_no_longer_resolves_still_draws_the_line() {
    let row = layout("unlink", "m-unlink", false);
    let unlink = "builtin unlinkat --dirfd %CWD link; builtin echo unlink-link-rc=$?; \
                  builtin openat2 --dirfd %CWD .. %>%p; \
                  builtin unlinkat --dirfd %p --flags AT_REMOVEDIR d; builtin echo unlink-dir-rc=$?";
    let input = typed(&[
        "cd d",
        &ps1(row.script.to_str().unwrap(), "--dirfd=%CWD"),
        unlink,
        "exit",
    ]);
    let env = control(&[("PATH", Some(row.search.to_str().unwrap()))]);
    let (out, code) = run_tty(BIN, &input, Some(&row.search), &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    assert!(
        out.contains("unlink-link-rc=0\r\n") && out.contains("unlink-dir-rc=0\r\n"),
        "both fd-only unlinks succeeded: {out:?}"
    );
    assert_eq!(
        out.matches(&format!("mode={:o} ino={}", row.mode, row.ino))
            .count(),
        2,
        "the same inode, before and after the unlink: {out:?}"
    );
    assert_eq!(
        out.matches(&format!("link {}\r\n", row.marker)).count(),
        1,
        "the name resolved only while the path existed: {out:?}"
    );
    assert_eq!(
        out.matches("ent link path %CWD (from shell default)\r\n")
            .count(),
        1,
        "after the unlink, `ent` lists no names and `link` answers nothing: {out:?}"
    );
    assert_eq!(
        out.matches("path %CWD (from shell default)").count(),
        2,
        "the provenance answer is unchanged: {out:?}"
    );
    assert_eq!(
        out.matches("up exdev").count(),
        2,
        "the `..` escape answer is unchanged: {out:?}"
    );
    assert_ent_set(&out, &ENTRIES, 1);
}

/// Row 3a: the argv hand-off, the same line as row 1 — the glued word the README
/// writes as `prog --dirfd=%CWD`, the word becoming the number of the dup made for the
/// child between `fork` and `exec`.
#[test]
fn the_argv_word_hand_off_gives_the_same_line() {
    let row = layout("argv", "m-argv", false);
    let input = typed(&[
        "cd d",
        &ps1(row.script.to_str().unwrap(), "--dirfd=%CWD"),
        "exit",
    ]);
    let env = control(&[("PATH", Some(row.search.to_str().unwrap()))]);
    let (out, code) = run_tty(BIN, &input, Some(&row.search), &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    assert_shared(&out, &row, 1);
    assert_ent_set(&out, &ENTRIES, 1);
}

/// Row 3b: the env hand-off, the same line — `FDSHELL_DIRFD` injected by the fork that
/// execs the decorator (`exec/environ.rs`, task #670), naming the number *this* child
/// sees. The name is in the control set and the row removes it, so what the script
/// reads is the shell's own injection; a `$( … )` child that runs shell code has no
/// dup to name and gets no such name at all (the no-fork rule).
#[test]
fn the_env_name_hand_off_gives_the_same_line() {
    let row = layout("env", "m-env", false);
    let input = typed(&["cd d", &ps1(row.script.to_str().unwrap(), ""), "exit"]);
    let env = control(&[("PATH", Some(row.search.to_str().unwrap()))]);
    let (out, code) = run_tty(BIN, &input, Some(&row.search), &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    assert_shared(&out, &row, 1);
    assert_ent_set(&out, &ENTRIES, 1);
}

/// Row 4: the same line under `shopt -s strict` — the contract is *expressible* there,
/// because the argv form carries a number and every step is a dirfd plus a relative
/// name: a bare program word, a relative `PATH=.` resolved at the pinned base, the
/// script named by a bare relative name, and no absolute path in any statement the
/// script runs. `PATH=..` is refused, which is why the row's files sit in the prompt
/// dir. #672 pins the general strict rules.
#[test]
fn the_same_line_under_shopt_s_strict() {
    let row = layout("strict", "m-strict", true);
    let input = typed(&[
        "shopt -s strict",
        &ps1("prompt-decorator.fdshell", "--dirfd=%CWD"),
        "exit",
    ]);
    let env = control(&[("PATH", Some("."))]);
    let (out, code) = run_tty(BIN, &input, Some(&row.prompt), &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    assert_shared(&out, &row, 1);
    assert_ent_set(&out, &STRICT_ENTRIES, 1);
}

/// Row 5a: the first no-path-origin case — the startup `open(".")` (`Origin::Shell`,
/// `state/setters.rs::insert_cwd`), which the contract says answers the escape text,
/// and the decorator still renders. Nothing `cd`s: the harness's own `current_dir` is
/// the prompt dir.
#[test]
fn a_directory_with_no_path_origin_answers_the_escape_text() {
    let row = layout("startup", "m-startup", false);
    let input = typed(&[&ps1(row.script.to_str().unwrap(), "--dirfd=%CWD"), "exit"]);
    let env = control(&[("PATH", Some(row.search.to_str().unwrap()))]);
    let (out, code) = run_tty(BIN, &input, Some(&row.prompt), &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    assert_shared(&out, &row, 1);
    assert_ent_set(&out, &ENTRIES, 1);
}

/// Row 5b: the second no-path-origin case — `cd %dir` from a captured fd,
/// `Origin::Captured`, which answers the escape text naming the tag the fd arrived
/// under. The row's own `fdexplain %CWD` names that tag (`openat2`, the builtin's own
/// tag constant); the decorator's answer is unchanged, because its own `%CWD` is its
/// startup seed and it resolves nothing.
#[test]
fn a_captured_fd_origin_names_the_tag_it_arrived_under() {
    let row = layout("captured", "m-captured", false);
    let input = typed(&[
        "builtin openat2 --dirfd %CWD . --flags O_DIRECTORY %>%dir; cd %dir",
        &ps1(row.script.to_str().unwrap(), "--dirfd=%CWD"),
        "builtin fdexplain %CWD",
        "exit",
    ]);
    let env = control(&[("PATH", Some(row.search.to_str().unwrap()))]);
    let (out, code) = run_tty(BIN, &input, Some(&row.prompt), &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    assert_shared(&out, &row, 2);
    assert_ent_set(&out, &ENTRIES, 2);
    assert_eq!(
        out.matches("from tag openat2)").count(),
        1,
        "the row's own answer names the tag the captured fd arrived under: {out:?}"
    );
}

/// The control row: no decorator installed, so the default `PS1` draws its own prompt
/// and none of the labels appear anywhere on the stream — the shared pins above are
/// the decorator's own answer, not shell noise. Same layout and same `cd` as row 1.
#[test]
fn with_no_decorator_installed_none_of_the_labels_appear() {
    let row = layout("control", "m-control", false);
    let input = typed(&["cd d", "exit"]);
    let env = control(&[("PATH", Some(row.search.to_str().unwrap()))]);
    let (out, code) = run_tty(BIN, &input, Some(&row.search), &env);
    assert_eq!(code, Some(0), "pty: {out:?}");
    let shape = format!("{DEFAULT_PROMPT}cd d\r\n{DEFAULT_PROMPT}exit\r\n");
    assert!(
        out.contains(&shape),
        "the default prompt, before each of the row's two lines: {out:?}"
    );
    for label in ["ino kind=dir ", "ent ", "link m-", "path %CWD", "up exdev"] {
        assert!(
            !out.contains(label),
            "no {label:?} without a decorator: {out:?}"
        );
    }
    assert_ent_set(&out, &ENTRIES, 0);
}
