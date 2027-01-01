#![allow(clippy::unwrap_used)]

use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output};
use std::str;
use testutil::Scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");
/// Real helper programs (compiled by `build.rs`): `exec_ok` exits 42,
/// `arg_print` prints its arguments. Copied into a scratch dir they become
/// relative-path programs — no shebang, no `PATH`-dependent shell.
const EXEC_OK: &str = env!("EXEC_OK_PATH");
const ARG_PRINT: &str = env!("ARG_PRINT_PATH");

fn scratch() -> Scratch {
    let guard = testutil::scratch("strict");
    std::fs::write(guard.join("f"), b"hello\n").unwrap();
    guard
}

/// Copy a helper program into `dir` under `name` (an ordinary ELF binary:
/// strict's PATH search and fd exec are exercised on a real file).
fn program(dir: &std::path::Path, name: &str, helper: &str) {
    let dst = dir.join(name);
    std::fs::copy(helper, &dst).unwrap();
    std::fs::set_permissions(&dst, PermissionsExt::from_mode(0o755)).unwrap();
}

/// A scratch layout for the pin tests (task #229): the shell runs in `wd/`,
/// and `in/` is the directory a pin names. `cd ..` from `wd` lands in the
/// scratch root, so every file the test creates stays inside the guard, and
/// neither `%CWD` nor the process CWD is ever at `in`. The scripts bind the
/// pin's directory fd the way `tests/prompt_decorator_pty.rs` does:
/// `builtin openat2 --dirfd %CWD ../in --flags O_DIRECTORY %>%base`.
fn pin_scratch() -> Scratch {
    let dir = scratch();
    std::fs::create_dir(dir.join("wd")).unwrap();
    std::fs::create_dir(dir.join("in")).unwrap();
    dir
}

fn run(dir: &std::path::Path, script: &str) -> Output {
    Command::new(BIN)
        .current_dir(dir)
        .args(["-c", script])
        .output()
        .unwrap()
}

/// Run with `PATH` replaced by `path` (relative entries, and an absolute entry
/// for the ban pins) and the process CWD at `dir`.
fn run_path(dir: &std::path::Path, path: &str, script: &str) -> Output {
    Command::new(BIN)
        .current_dir(dir)
        .env("PATH", path)
        .args(["-c", script])
        .output()
        .unwrap()
}

/// Run with `HOME` replaced by `home` and the process CWD at `dir`.
fn run_home(dir: &std::path::Path, home: &str, script: &str) -> Output {
    Command::new(BIN)
        .current_dir(dir)
        .env("HOME", home)
        .args(["-c", script])
        .output()
        .unwrap()
}

/// A scratch layout whose home is reached through an **intermediate**
/// symlink: `real/home` holds `marker` and `x/`, `link -> real`, and the
/// home operand is `link/home`. Returns `(scratch, home via link, real)`.
fn linked_home_scratch() -> (Scratch, std::path::PathBuf, std::path::PathBuf) {
    let dir = scratch();
    std::fs::create_dir_all(dir.join("real/home/x")).unwrap();
    std::fs::write(dir.join("real/home/marker"), b"x").unwrap();
    std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).unwrap();
    let home = dir.join("link/home");
    let real = dir.join("real/home");
    (dir, home, real)
}

fn stdout(out: &Output) -> String {
    str::from_utf8(&out.stdout).unwrap().to_string()
}

fn stderr(out: &Output) -> String {
    str::from_utf8(&out.stderr).unwrap().to_string()
}

/// The shell's exit status (the last command's).
fn code(out: &Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

/// Strict mode rejects an absolute path, naming the strict/absolute violation.
#[test]
fn strict_bans_absolute_path() {
    let dir = scratch();
    let f = dir.join("f");
    let abs = f.to_str().unwrap();
    // A `--dirfd` is present, so the absolute-path ban (not the dirfd ban)
    // is what fires.
    let out = run(
        &dir,
        &format!("shopt -s strict; builtin openat2 --dirfd %CWD --flags O_RDONLY {abs} %>%f"),
    );
    assert!(
        !out.status.success(),
        "stdout={:?} stderr={:?}",
        stdout(&out),
        stderr(&out)
    );
    let err = stderr(&out);
    assert!(err.contains("strict"), "stderr={err:?}");
    assert!(err.contains("absolute"), "stderr={err:?}");
}

/// Strict mode accepts an explicit `--dirfd` + relative path.
#[test]
fn strict_allows_explicit_dirfd_relative() {
    let dir = scratch();
    let out = run(
        &dir,
        "shopt -s strict; builtin openat2 --dirfd %CWD --flags O_RDONLY f %>%fd",
    );
    assert!(out.status.success(), "stderr={}", stderr(&out));
}

/// Strict mode bans an omitted `--dirfd` (the `AT_FDCWD` / CWD form).
#[test]
fn strict_bans_missing_dirfd() {
    let dir = scratch();
    let out = run(&dir, "shopt -s strict; builtin mkdirat sub %>%d");
    assert!(
        !out.status.success(),
        "stdout={:?} stderr={:?}",
        stdout(&out),
        stderr(&out)
    );
    let err = stderr(&out);
    assert!(err.contains("strict"), "stderr={err:?}");
    assert!(err.contains("dirfd"), "stderr={err:?}");
}

/// Strict mode requires an explicit `--mode` on a create builtin: an omitted
/// `--mode` is refused (the mode ban, not the dirfd ban, fires).
#[test]
fn strict_requires_explicit_mode_for_create() {
    let dir = scratch();
    let out = run(
        &dir,
        "shopt -s strict; builtin mkdirat --dirfd %CWD sub %>%d",
    );
    assert!(
        !out.status.success(),
        "stdout={:?} stderr={:?}",
        stdout(&out),
        stderr(&out)
    );
    let err = stderr(&out);
    assert!(err.contains("strict"), "stderr={err:?}");
    assert!(err.contains("mode"), "stderr={err:?}");
    assert!(
        !dir.join("sub").exists(),
        "the directory must not be created"
    );
}

/// Strict mode accepts `renameat2` with both dirfds pinned and relative paths.
#[test]
fn strict_allows_renameat2_with_dirfds() {
    let dir = scratch();
    std::fs::write(dir.join("a"), b"x").unwrap();
    let out = run(
        &dir,
        "shopt -s strict; builtin renameat2 --olddirfd %CWD --newdirfd %CWD a b",
    );
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert!(dir.join("b").exists(), "b should exist after rename");
    assert!(!dir.join("a").exists(), "a should be gone after rename");
}

/// Strict is off by default: an absolute path with no dirfd still works
/// (no regression for existing CWD-based scripts).
#[test]
fn default_allows_absolute_path() {
    let dir = scratch();
    let f = dir.join("f");
    let abs = f.to_str().unwrap();
    let out = run(
        &dir,
        &format!("builtin openat2 --flags O_RDONLY {abs} %>%fd"),
    );
    assert!(out.status.success(), "stderr={}", stderr(&out));
}

/// The option list reports `strict off`, then `strict on` after enabling.
#[test]
fn shopt_lists_strict_off_then_on() {
    let dir = scratch();
    let out = run(&dir, "shopt");
    assert!(
        stdout(&out).contains("strict off"),
        "stdout={:?}",
        stdout(&out)
    );
    let out = run(&dir, "shopt -s strict; shopt");
    assert!(
        stdout(&out).contains("strict on"),
        "stdout={:?}",
        stdout(&out)
    );
}

/// `set -o strict` / `set +o strict` toggle the option (query exit codes).
#[test]
fn set_dash_o_toggles_strict() {
    let dir = scratch();
    let out = run(&dir, "set -o strict; shopt -q strict");
    assert!(out.status.success(), "stderr={}", stderr(&out));
    let out = run(&dir, "set +o strict; shopt -q strict");
    assert!(!out.status.success(), "stderr={}", stderr(&out));
}

/// Strict is bash-compatible for a relative redirect: the target is opened
/// through the shell's pinned `%CWD` fd and the command runs against it.
#[test]
fn strict_relative_redirect_creates_file() {
    let dir = scratch();
    let out = run_path(&dir, ".", "shopt -s strict; builtin echo hi > out");
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(std::fs::read_to_string(dir.join("out")).unwrap(), "hi\n");
}

/// Strict bans an absolute redirect target, naming the violation, and creates
/// nothing. The ban fires in the launcher, before the command is resolved.
#[test]
fn strict_bans_absolute_redirect_target() {
    let dir = scratch();
    let abs = dir.join("out").to_str().unwrap().to_string();
    let out = run_path(
        &dir,
        ".",
        &format!("shopt -s strict; builtin echo hi > {abs}"),
    );
    assert!(!out.status.success(), "stdout={:?}", stdout(&out));
    let err = stderr(&out);
    assert!(err.contains("strict"), "stderr={err:?}");
    assert!(err.contains("absolute"), "stderr={err:?}");
    assert!(!dir.join("out").exists(), "the target must not be created");
}

/// Strict bans an absolute target reached through a glob pattern: an absolute
/// pattern is banned before the walk, so it never reaches the filesystem root.
#[test]
fn strict_bans_absolute_globbed_target() {
    let dir = scratch();
    let out = run_path(
        &dir,
        ".",
        "shopt -s strict; builtin echo hi > /tmp/nosuchdir-t136-*",
    );
    assert!(!out.status.success(), "stdout={:?}", stdout(&out));
    let err = stderr(&out);
    assert!(err.contains("strict"), "stderr={err:?}");
    assert!(err.contains("absolute"), "stderr={err:?}");
}

/// The ban runs on the **expanded** field, not on the word as written
/// (task #278): the target `$(builtin echo <abs>)` is relative-looking text
/// whose single field is absolute, and it is banned before the walk, so a
/// strict shell never resolves a redirect at the filesystem root. bash has no
/// strict mode (it writes the file), so this row is measured against README
/// "Strict mode"; `builtin` keeps the substitution in-process, where strict's
/// ban on absolute program paths cannot shadow the redirect's own message.
#[test]
fn strict_bans_absolute_target_after_expansion() {
    let dir = scratch();
    let abs = dir.join("out").to_str().unwrap().to_string();
    let out = run_path(
        &dir,
        ".",
        &format!("shopt -s strict; builtin echo hi > $(builtin echo {abs})"),
    );
    assert!(!out.status.success(), "stdout={:?}", stdout(&out));
    let err = stderr(&out);
    assert!(err.contains("strict"), "stderr={err:?}");
    assert!(err.contains("absolute"), "stderr={err:?}");
    assert!(!dir.join("out").exists(), "the target must not be created");
}

/// A relative globbed target is globbed under strict (rooted at the `%CWD`
/// base fd) and opened as its single match.
#[test]
fn strict_globbed_relative_target_opens_the_match() {
    let dir = scratch();
    std::fs::write(dir.join("a1.t"), b"x").unwrap();
    let out = run_path(&dir, ".", "shopt -s strict; builtin echo g > a*.t");
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(std::fs::read_to_string(dir.join("a1.t")).unwrap(), "g\n");
}

/// More than one match is bash's ambiguous redirect (unchanged by strict).
#[test]
fn strict_globbed_target_ambiguous_on_multi_match() {
    let dir = scratch();
    for name in ["a1.x", "a2.x"] {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    let out = run_path(&dir, ".", "shopt -s strict; builtin echo g > a*.x");
    assert!(!out.status.success(), "stdout={:?}", stdout(&out));
    assert!(
        stderr(&out).contains("ambiguous"),
        "stderr={}",
        stderr(&out)
    );
}

/// `<` (read) opens through the same strict base, and an absolute read target
/// is banned.
#[test]
fn strict_relative_read_and_absolute_ban() {
    let dir = scratch();
    let out = run_path(&dir, ".", "shopt -s strict; read line < f; test -n $line");
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(stdout(&out), "");
    let abs = dir.join("f").to_str().unwrap().to_string();
    let out = run_path(&dir, ".", &format!("shopt -s strict; read line < {abs}"));
    assert!(!out.status.success(), "stdout={:?}", stdout(&out));
    assert!(stderr(&out).contains("strict"), "stderr={}", stderr(&out));
}

/// Strict `noclobber` is enforced through the pinned base: an existing target
/// fails with the noclobber message, a fresh one is created, and `>|` clobbers.
#[test]
fn strict_noclobber_through_the_base_fd() {
    let dir = scratch();
    let out = run_path(
        &dir,
        ".",
        "shopt -s strict; set -o noclobber; builtin echo q > f",
    );
    assert!(!out.status.success(), "stdout={:?}", stdout(&out));
    assert!(
        stderr(&out).contains("noclobber"),
        "stderr={}",
        stderr(&out)
    );
    assert_eq!(std::fs::read_to_string(dir.join("f")).unwrap(), "hello\n");
    let out = run_path(
        &dir,
        ".",
        "shopt -s strict; set -o noclobber; builtin echo q > fresh",
    );
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(std::fs::read_to_string(dir.join("fresh")).unwrap(), "q\n");
    let out = run_path(
        &dir,
        ".",
        "shopt -s strict; set -o noclobber; builtin echo q >| f",
    );
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(std::fs::read_to_string(dir.join("f")).unwrap(), "q\n");
}

/// The `>>` (append) direction opens through the base fd with the same flags
/// as before: strict adds a dirfd, not new semantics.
#[test]
fn strict_append_target() {
    let dir = scratch();
    let out = run_path(&dir, ".", "shopt -s strict; builtin echo b >> f");
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(
        std::fs::read_to_string(dir.join("f")).unwrap(),
        "hello\nb\n"
    );
}

/// The `<>` (read-write) direction opens through the base fd: it creates a
/// missing target, never truncates, and an absolute target is banned.
#[test]
fn strict_readwrite_target() {
    let dir = scratch();
    let out = run_path(
        &dir,
        ".",
        "shopt -s strict; exec 3<>fresh; builtin echo z >&3; exec 3>&-",
    );
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(std::fs::read_to_string(dir.join("fresh")).unwrap(), "z\n");
    // No truncation: the write lands at offset 0, over the existing bytes.
    let out = run_path(
        &dir,
        ".",
        "shopt -s strict; exec 3<>f; builtin echo XX >&3; exec 3>&-",
    );
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(std::fs::read_to_string(dir.join("f")).unwrap(), "XX\nlo\n");
    let abs = dir.join("f").to_str().unwrap().to_string();
    let script = format!("shopt -s strict; exec 3<>{abs}; exec 3>&-");
    let out = run_path(&dir, ".", &script);
    // The ban is a redirect-layer report, and `exec` is special: the default mode
    // converts it (report, status 1, the shell continues) while `set -o posix`
    // keeps the abort (task #631).
    assert!(out.status.success(), "stdout={:?}", stdout(&out));
    assert!(stderr(&out).contains("strict"), "stderr={}", stderr(&out));
}

/// Strict resolves a relative `PATH` entry against the pinned `%CWD` base fd
/// and runs the program from the fd it opened (`execveat` of the pinned
/// inode). An absolute entry is banned the moment the search reaches it, so a
/// root-escaping `PATH` fails loudly.
#[test]
fn strict_runs_program_from_relative_path() {
    let dir = scratch();
    std::fs::create_dir(dir.join("bin")).unwrap();
    program(&dir.join("bin"), "fdprobe", EXEC_OK);
    let out = run_path(&dir, "bin", "shopt -s strict; fdprobe");
    assert_eq!(code(&out), 42, "stderr={}", stderr(&out));
    // Nothing in the relative entries; the absolute entry must be the ban.
    let out = run_path(&dir, ".:nonexistent:/bin", "shopt -s strict; fdprobe");
    assert!(!out.status.success(), "stdout={:?}", stdout(&out));
    let err = stderr(&out);
    assert!(err.contains("strict"), "stderr={err:?}");
    assert!(err.contains("absolute"), "stderr={err:?}");
}

/// A `:`-separated empty `PATH` entry means `.` (bash) and stays relative
/// under strict: the scratch-root program is what the search finds.
#[test]
fn strict_empty_path_entry_is_the_working_dir() {
    let dir = scratch();
    program(&dir, "fdprobe", EXEC_OK);
    let out = run_path(&dir, ":nonexistent", "shopt -s strict; fdprobe");
    assert_eq!(code(&out), 42, "stderr={}", stderr(&out));
}

/// The same `:`-separated empty `PATH` entry means `.` under non-strict
/// too (bash parity — POSIX's zero-length prefix): the search finds the
/// scratch-root program (task #230).
#[test]
fn nonstrict_empty_path_entry_is_the_working_dir() {
    let dir = scratch();
    program(&dir, "fdprobe", EXEC_OK);
    let out = run_path(&dir, ":nonexistent", "fdprobe");
    assert_eq!(code(&out), 42, "stderr={}", stderr(&out));
}

/// Strict bans an absolute program word, and `exec` inherits the ban.
#[test]
fn strict_bans_absolute_program_path() {
    let dir = scratch();
    program(&dir, "fdprobe", EXEC_OK);
    let abs = dir.join("fdprobe").to_str().unwrap().to_string();
    for form in [&abs[..], &format!("exec {abs}")[..]] {
        let out = run_path(&dir, ".", &format!("shopt -s strict; {form}"));
        assert!(!out.status.success(), "{form}: stdout={:?}", stdout(&out));
        let err = stderr(&out);
        assert!(err.contains("strict"), "{form}: stderr={err:?}");
        assert!(err.contains("absolute"), "{form}: stderr={err:?}");
    }
}

/// The strict base is the shell's pinned `%CWD` fd, so it follows `cd`: after
/// `cd in` the relative target lands in `in/`, not in the launch directory.
/// The process CWD stays at the scratch root, so this is what distinguishes
/// the pinned fd from `AT_FDCWD` (LESSONS).
#[test]
fn strict_redirect_base_follows_cd() {
    let dir = scratch();
    std::fs::create_dir(dir.join("in")).unwrap();
    let out = run_path(&dir, ".", "shopt -s strict; cd in; builtin echo hi > f");
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(
        std::fs::read_to_string(dir.join("in").join("f")).unwrap(),
        "hi\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("f")).unwrap(),
        "hello\n",
        "the launch dir must not get the file"
    );
}

/// The PATH search follows `%CWD` too: `in/probe` runs after `cd in` even
/// though the process CWD holds a decoy `probe` that cannot be exec'd.
#[test]
fn strict_exec_search_base_follows_cd() {
    let dir = scratch();
    std::fs::create_dir(dir.join("in")).unwrap();
    program(&dir.join("in"), "probe", EXEC_OK);
    // Decoy: readable (so an `O_PATH` probe succeeds) but not executable.
    std::fs::write(dir.join("probe"), b"decoy").unwrap();
    std::fs::set_permissions(dir.join("probe"), PermissionsExt::from_mode(0o644)).unwrap();
    let out = run_path(&dir, ".", "shopt -s strict; cd in; probe");
    assert_eq!(code(&out), 42, "stderr={}", stderr(&out));
}

/// A relative `PATH` pin is what `hash` stores and `type` prints: the joined
/// relative pathname (no `./` prefix for a `.` entry), and re-running the name
/// re-opens the pin through the same base fd (ban and pin agree).
#[test]
fn strict_hash_and_type_print_relative_pins() {
    let dir = scratch();
    program(&dir, "fdprobe", EXEC_OK);
    let out = run_path(
        &dir,
        ".",
        "shopt -s strict; fdprobe; type fdprobe; hash fdprobe .; type fdprobe",
    );
    assert!(out.status.success(), "stderr={}", stderr(&out));
    let out = stdout(&out);
    assert!(
        out.contains("fdprobe is fdprobe"),
        "PATH-resolved pin must be relative, stdout={out:?}"
    );
}

/// Command substitution resolves external programs through the same strict
/// machinery (relative `PATH` entry, base fd, fd-based exec).
#[test]
fn strict_command_substitution_runs_relative_program() {
    let dir = scratch();
    program(&dir, "fdprint", ARG_PRINT);
    let out = run_path(&dir, ".", "shopt -s strict; builtin echo $(fdprint SUB)");
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(stdout(&out), "[SUB]\n");
}

/// An external program inside a `$( … )` is subject to strict's program and
/// `PATH` bans: with an absolute `PATH` entry the forked child resolves nothing
/// (the program is **there**, so only the ban can fire), reports its own strict
/// error on stderr — its only channel, its stdout *is* the capture pipe — and
/// contributes no bytes. The expansion is empty, so the target lands on 0 fields
/// and the parent answers with bash's own message for an empty expansion,
/// naming the word, not the cause (task #373). Both reports come from different
/// writers, so they are asserted as substrings, never as an order. Rows 2–3 are
/// bash's shape / the README-allowed path (bash has no strict mode).
#[test]
fn strict_substitution_needs_a_relative_path_for_an_external_program() {
    let dir = scratch();
    program(&dir, "fdprint", ARG_PRINT);
    let abs = dir.to_str().unwrap().to_string();
    let out = run_path(
        &dir,
        &abs,
        "shopt -s strict; builtin echo hi > $(fdprint one)",
    );
    assert!(!out.status.success(), "stdout={:?}", stdout(&out));
    let err = stderr(&out);
    assert!(err.contains("strict"), "stderr={err:?}");
    assert!(err.contains("absolute"), "stderr={err:?}");
    assert!(err.contains("ambiguous redirect"), "stderr={err:?}");
    assert!(!dir.join("[one]").exists(), "nothing may be created");
    // Strict off: the file the expansion names is written, as bash does.
    let out = run_path(&dir, &abs, "builtin echo hi > $(fdprint two)");
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(std::fs::read_to_string(dir.join("[two]")).unwrap(), "hi\n");
    // The documented allowed path: a relative `PATH` entry at the pinned base.
    let out = run_path(
        &dir,
        ".",
        "shopt -s strict; builtin echo hi > $(fdprint three)",
    );
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(
        std::fs::read_to_string(dir.join("[three]")).unwrap(),
        "hi\n"
    );
}

/// Strict off is byte-for-byte the old behavior: absolute redirect targets,
/// absolute program words and absolute `PATH` entries all still resolve.
#[test]
fn non_strict_absolute_routes_unchanged() {
    let dir = scratch();
    program(&dir, "fdprobe", EXEC_OK);
    let abs = dir.join("fdprobe").to_str().unwrap().to_string();
    let out = run(&dir, &format!("echo hi > {abs}.out"));
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(
        std::fs::read_to_string(dir.join("fdprobe.out")).unwrap(),
        "hi\n"
    );
    let out = run_path(&dir, dir.to_str().unwrap(), "fdprobe");
    assert_eq!(code(&out), 42, "stderr={}", stderr(&out));
    let out = run_path(&dir, "/bin", &abs);
    assert_eq!(code(&out), 42, "stderr={}", stderr(&out));
}

/// The pin is frozen: `shopt -s strict --dirfd %base` pins the resolution base
/// to the directory `%base` names, and `cd` cannot move it. After `cd ..` the
/// relative target still lands in the pinned directory, while neither AT_FDCWD
/// nor `%CWD` (both moved by the `cd`) would (LESSONS: a capability base that
/// tracks the process CWD must be pinned by a test that diverges them).
#[test]
fn strict_base_pin_is_independent_of_cd() {
    let dir = pin_scratch();
    let wd = dir.join("wd");
    let out = run_path(
        &wd,
        ".",
        "builtin openat2 --dirfd %CWD ../in --flags O_DIRECTORY %>%base; \
         shopt -s strict --dirfd %base; cd ..; builtin echo hi > f",
    );
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(
        std::fs::read_to_string(dir.join("in").join("f")).unwrap(),
        "hi\n",
        "the pinned directory must receive the target"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("f")).unwrap(),
        "hello\n",
        "the scratch root must not get the file"
    );
    assert!(
        !wd.join("f").exists(),
        "the launch directory must not get the file"
    );
}

/// The pin directs the PATH search: the pinned copy runs (42) after `cd ..`,
/// while the decoys at the `cd` destination and the launch directory are
/// readable but not executable — a search on `%CWD`, AT_FDCWD or the launch
/// directory would find one and fail to exec it, so only 42 proves the pin.
#[test]
fn strict_base_pin_directs_the_program_search() {
    let dir = pin_scratch();
    let wd = dir.join("wd");
    program(&dir.join("in"), "probe", EXEC_OK);
    for decoy in [dir.join("probe"), wd.join("probe")] {
        std::fs::write(&decoy, b"decoy").unwrap();
        std::fs::set_permissions(&decoy, PermissionsExt::from_mode(0o644)).unwrap();
    }
    let out = run_path(
        &wd,
        ".",
        "builtin openat2 --dirfd %CWD ../in --flags O_DIRECTORY %>%base; \
         shopt -s strict --dirfd %base; cd ..; probe",
    );
    assert_eq!(code(&out), 42, "stderr={}", stderr(&out));
}

/// `hash` re-resolves the name through the same base: the first run hashes a
/// relative pin and `type` prints it, and after `cd ..` the re-run still opens
/// the pin through the frozen base (42) — a base that followed `cd` would find
/// nothing at the `cd` destination and answer 127.
#[test]
fn strict_base_pin_survives_a_hash_pin() {
    let dir = pin_scratch();
    let wd = dir.join("wd");
    program(&dir.join("in"), "fdprobe", EXEC_OK);
    let out = run_path(
        &wd,
        ".",
        "builtin openat2 --dirfd %CWD ../in --flags O_DIRECTORY %>%base; \
         shopt -s strict --dirfd %base; fdprobe; type fdprobe; cd ..; fdprobe",
    );
    assert_eq!(code(&out), 42, "stderr={}", stderr(&out));
    assert!(
        stdout(&out).contains("fdprobe is fdprobe"),
        "the hash pin must be relative, stdout={:?}",
        stdout(&out)
    );
}

/// The reset rule: `shopt -s strict` without `--dirfd` resets the base to
/// `%CWD` — the pin does not survive a strict re-enable. After the reset the
/// relative target lands in `%CWD`'s directory (the `cd ..` destination), not
/// in the pinned one.
#[test]
fn shopt_strict_without_dirfd_resets_the_base() {
    let dir = pin_scratch();
    let wd = dir.join("wd");
    let out = run_path(
        &wd,
        ".",
        "builtin openat2 --dirfd %CWD ../in --flags O_DIRECTORY %>%base; \
         shopt -s strict --dirfd %base; cd ..; shopt -s strict; builtin echo hi > f",
    );
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert!(
        !dir.join("in").join("f").exists(),
        "the pin must be reset — the target must not land in it"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("f")).unwrap(),
        "hi\n",
        "the reset base is %CWD's directory"
    );
}

/// The glued `--dirfd=%base` spelling pins exactly like the spaced one.
#[test]
fn shopt_strict_dirfd_glued_form_pins() {
    let dir = pin_scratch();
    let wd = dir.join("wd");
    let out = run_path(
        &wd,
        ".",
        "builtin openat2 --dirfd %CWD ../in --flags O_DIRECTORY %>%base; \
         shopt -s strict --dirfd=%base; cd ..; builtin echo hi > f",
    );
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(
        std::fs::read_to_string(dir.join("in").join("f")).unwrap(),
        "hi\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("f")).unwrap(),
        "hello\n",
        "the scratch root must not get the file"
    );
}

/// Strict's resolve flag rejects a symlink redirect target: the `ELOOP` is the
/// strict violation, reported with the target word; the file the link names is
/// unchanged (task #229).
#[test]
fn strict_redirect_rejects_a_symlink_target() {
    let dir = scratch();
    std::os::unix::fs::symlink("f", dir.join("link")).unwrap();
    let out = run_path(&dir, ".", "shopt -s strict; builtin echo hi > link");
    assert!(!out.status.success(), "stdout={:?}", stdout(&out));
    let err = stderr(&out);
    assert!(err.contains("strict"), "stderr={err:?}");
    assert!(err.contains("symlink"), "stderr={err:?}");
    assert_eq!(
        std::fs::read_to_string(dir.join("f")).unwrap(),
        "hello\n",
        "the link's target must be unchanged"
    );
}

/// The same rejection for a symlinked middle component: `> d/f` where `d` is a
/// symlink to a directory is the strict violation.
#[test]
fn strict_redirect_rejects_a_symlinked_parent() {
    let dir = scratch();
    std::fs::create_dir(dir.join("sub")).unwrap();
    std::os::unix::fs::symlink("sub", dir.join("d")).unwrap();
    let out = run_path(&dir, ".", "shopt -s strict; builtin echo hi > d/f");
    assert!(!out.status.success(), "stdout={:?}", stdout(&out));
    let err = stderr(&out);
    assert!(err.contains("strict"), "stderr={err:?}");
    assert!(err.contains("symlink"), "stderr={err:?}");
    assert!(
        !dir.join("sub").join("f").exists(),
        "the symlinked parent must not receive the target"
    );
}

/// The strict search rejects a symlinked program with the strict-symlink
/// report, not `not found` — the ban escapes the search loop (LESSONS: "a ban
/// inside a search loop must escape the loop").
#[test]
fn strict_program_search_rejects_a_symlinked_program() {
    let dir = scratch();
    program(&dir, "fdprobe", EXEC_OK);
    std::os::unix::fs::symlink("fdprobe", dir.join("probe")).unwrap();
    let out = run_path(&dir, ".", "shopt -s strict; probe");
    assert!(!out.status.success(), "stdout={:?}", stdout(&out));
    let err = stderr(&out);
    assert!(err.contains("strict"), "stderr={err:?}");
    assert!(err.contains("symlink"), "stderr={err:?}");
    assert!(!err.contains("not found"), "stderr={err:?}");
}

/// Strict's resolve flag reaches the glob walk: a pattern whose middle
/// component is a symlink yields no match (the walk drops the branch, silent,
/// bash-shaped), and the redirect then fails on the literal pattern word — the
/// symlinked branch's target keeps its content.
#[test]
fn strict_glob_drops_a_symlinked_component() {
    let dir = scratch();
    std::fs::create_dir(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub").join("g"), b"x").unwrap();
    // `slink` is the only entry `sl*` matches, so the pattern's middle
    // component is exactly the symlink (the real `sub` does not match `sl*`).
    std::os::unix::fs::symlink("sub", dir.join("slink")).unwrap();
    let out = run_path(&dir, ".", "shopt -s strict; builtin echo hi > sl*/g");
    assert!(!out.status.success(), "stdout={:?}", stdout(&out));
    assert_eq!(
        std::fs::read_to_string(dir.join("sub").join("g")).unwrap(),
        "x",
        "the dropped branch must not have written through the symlink"
    );
}

/// The same drop for a **literal** middle component: `slink` carries no
/// pattern byte, so the walk resolves it with its own open, which must carry
/// the base's `RESOLVE_NO_SYMLINKS` (task #737). The branch drops, the no-match
/// policy keeps the word verbatim, and the strict open then ELOOPs over
/// `slink` — the same report as its patterned sibling, nothing written through
/// the link.
#[test]
fn strict_glob_drops_a_symlinked_literal_component() {
    let dir = scratch();
    std::fs::create_dir(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub").join("g"), b"x").unwrap();
    std::os::unix::fs::symlink("sub", dir.join("slink")).unwrap();
    let out = run_path(&dir, ".", "shopt -s strict; builtin echo hi > slink/g*");
    assert!(!out.status.success(), "stdout={:?}", stdout(&out));
    let err = stderr(&out);
    assert!(err.contains("strict"), "stderr={err:?}");
    assert!(err.contains("symlink"), "stderr={err:?}");
    assert_eq!(
        std::fs::read_to_string(dir.join("sub").join("g")).unwrap(),
        "x",
        "the dropped branch must not have written through the symlink"
    );
}

/// The accepted residual: `..` is CWD semantics — `RESOLVE_BENEATH` is
/// deliberately not applied, so `> ../f` still opens and `cd ..` remains the
/// documented escape hatch.
#[test]
fn strict_allows_dotdot_traversal() {
    let dir = scratch();
    std::fs::create_dir(dir.join("sub")).unwrap();
    let out = run_path(&dir, ".", "shopt -s strict; cd sub; builtin echo hi > ../f");
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(
        std::fs::read_to_string(dir.join("f")).unwrap(),
        "hi\n",
        "the `..` traversal must reach the parent"
    );
}

/// Strict off is byte-for-byte the old behavior: the same symlink shapes still
/// follow the link — the redirect opens through it and the search finds the
/// program.
#[test]
fn non_strict_symlinks_unchanged() {
    let dir = scratch();
    std::os::unix::fs::symlink("f", dir.join("link")).unwrap();
    let out = run_path(&dir, ".", "builtin echo hi > link");
    assert!(out.status.success(), "stderr={}", stderr(&out));
    assert_eq!(std::fs::read_to_string(dir.join("f")).unwrap(), "hi\n");
    program(&dir, "fdprobe", EXEC_OK);
    std::os::unix::fs::symlink("fdprobe", dir.join("probe")).unwrap();
    let out = run_path(&dir, ".", "probe");
    assert_eq!(code(&out), 42, "stderr={}", stderr(&out));
}

/// The two features compose: the pin directs the base, and the resolve flag
/// still rejects a symlinked target inside the pinned directory. A base that
/// followed `cd` would not find the link at all (a different error), so the
/// strict-symlink report proves the pin was used.
#[test]
fn strict_pin_and_symlink_policy_together() {
    let dir = pin_scratch();
    let wd = dir.join("wd");
    std::fs::write(dir.join("in").join("f"), b"orig\n").unwrap();
    std::os::unix::fs::symlink("f", dir.join("in").join("link")).unwrap();
    let out = run_path(
        &wd,
        ".",
        "builtin openat2 --dirfd %CWD ../in --flags O_DIRECTORY %>%base; \
         shopt -s strict --dirfd %base; cd ..; builtin echo hi > link",
    );
    assert!(!out.status.success(), "stdout={:?}", stdout(&out));
    let err = stderr(&out);
    assert!(err.contains("strict"), "stderr={err:?}");
    assert!(err.contains("symlink"), "stderr={err:?}");
}

/// Task #26: under strict the bare `cd` refuses a `$HOME` whose path
/// crosses a symlinked intermediate component — the final component is a
/// real directory, so only `RESOLVE_NO_SYMLINKS` can refuse it. The `&&`
/// short-circuits on the failed `cd`, so `landed` proves the move.
#[test]
fn strict_cd_home_through_intermediate_symlink_fails() {
    let (dir, home, _real) = linked_home_scratch();
    let home = home.to_str().unwrap().to_string();
    let out = run_home(
        &dir,
        &home,
        "shopt -s strict; cd && builtin echo landed; builtin echo done",
    );
    assert_eq!(stdout(&out), "done\n", "stderr={}", stderr(&out));
    assert!(stderr(&out).contains(&home), "stderr={}", stderr(&out));
}

/// The strict-only pin: the same layout, strict off, lands in the real
/// home and a relative marker open succeeds.
#[test]
fn non_strict_cd_home_through_intermediate_symlink_succeeds() {
    let (dir, home, _real) = linked_home_scratch();
    let out = run_home(&dir, home.to_str().unwrap(), "cd; cat marker");
    assert_eq!(stdout(&out), "x", "stderr={}", stderr(&out));
}

/// Task #26, `Path` arm: `cd ~/x` expands textually to the linked home,
/// and the strict open refuses the symlinked intermediate component.
#[test]
fn strict_cd_tilde_through_intermediate_symlink_fails() {
    let (dir, home, _real) = linked_home_scratch();
    let home = home.to_str().unwrap().to_string();
    let out = run_home(
        &dir,
        &home,
        "shopt -s strict; cd ~/x && builtin echo landed; builtin echo done",
    );
    assert_eq!(stdout(&out), "done\n", "stderr={}", stderr(&out));
    assert!(
        stderr(&out).contains(&format!("{home}/x")),
        "stderr={}",
        stderr(&out)
    );
}

/// Task #26, `Path` arm: `cd $HOME` is the same linked operand through the
/// variable expansion, and the strict open refuses it.
#[test]
fn strict_cd_dollar_home_through_intermediate_symlink_fails() {
    let (dir, home, _real) = linked_home_scratch();
    let home = home.to_str().unwrap().to_string();
    let out = run_home(
        &dir,
        &home,
        "shopt -s strict; cd $HOME && builtin echo landed; builtin echo done",
    );
    assert_eq!(stdout(&out), "done\n", "stderr={}", stderr(&out));
    assert!(stderr(&out).contains(&home), "stderr={}", stderr(&out));
}

/// Strict `cd` is not over-broad: an absolute operand naming a real
/// directory with no symlinked component still moves the base.
#[test]
fn strict_cd_into_real_dir_succeeds() {
    let (dir, _home, real) = linked_home_scratch();
    let real = real.to_str().unwrap().to_string();
    let out = run_home(
        &dir,
        "",
        &format!("shopt -s strict; cd {real}; builtin pwd"),
    );
    assert_eq!(stdout(&out), format!("{real}\n"), "stderr={}", stderr(&out));
}

/// Task #26: `~` stays textual expansion under strict — only the `cd`
/// open is hardened, so `echo ~/x` still prints the absolute `$HOME/x`.
#[test]
fn strict_echo_tilde_still_prints_absolute_home() {
    let (dir, home, _real) = linked_home_scratch();
    let home = home.to_str().unwrap().to_string();
    let out = run_home(&dir, &home, "shopt -s strict; builtin echo ~/x");
    assert_eq!(
        stdout(&out),
        format!("{home}/x\n"),
        "stderr={}",
        stderr(&out)
    );
}
