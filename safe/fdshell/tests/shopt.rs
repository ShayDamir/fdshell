#![allow(clippy::unwrap_used)]

use std::process::Command;
use std::str;
use testutil::{Scratch, scratch};

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// A pid + counter scratch dir `fdshell-shopt-<tag>-<pid>-<counter>`;
/// returns the path of a `.txt` file in it plus the guard — bind both.
fn temp_path(tag: &str) -> (String, Scratch) {
    let guard = scratch(&format!("shopt-{tag}"));
    (
        guard
            .join(format!("{tag}.txt"))
            .to_str()
            .unwrap()
            .to_string(),
        guard,
    )
}

#[test]
fn noclobber_blocks_overwrite() {
    let (path, _scratch) = temp_path("noclobber");
    std::fs::write(&path, b"keep\n").unwrap();
    let (out, err, code) = run(&format!("set -o noclobber; echo hi >{path}"));
    assert_ne!(code, 0);
    assert!(err.contains("noclobber"), "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
}

// POSIX #2.2 `>|`: the clobber operator opens the same file `>` does, but
// bypasses `noclobber`. bash 5.3.9: `set -o noclobber; echo NEW >|f` (f exists)
// exits 0 with `f` = `NEW`; the `>` control exits 1 and leaves `f` unchanged.
#[test]
fn clobber_bypasses_noclobber_on_an_existing_file() {
    let (path, _scratch) = temp_path("clobber");
    std::fs::write(&path, b"keep\n").unwrap();
    let (out, err, code) = run(&format!("set -o noclobber; echo NEW >|{path}"));
    let content = std::fs::read_to_string(&path).unwrap();
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert_eq!(content, "NEW\n");

    // The `>` control: noclobber still blocks, so the bypass is the operator.
    std::fs::write(&path, b"keep\n").unwrap();
    let (_out2, err2, code2) = run(&format!("set -o noclobber; echo NEW >{path}"));
    let content2 = std::fs::read_to_string(&path).unwrap();
    assert_eq!(code2, 1, "stderr={err2:?}");
    assert!(err2.contains("noclobber"), "stderr={err2:?}");
    assert_eq!(content2, "keep\n");
}

// `>|` also creates a file that does not exist (bash 5.3.9: rc 0, `hi\n`).
#[test]
fn clobber_creates_a_new_file_under_noclobber() {
    let (path, _scratch) = temp_path("clobber_new");
    let (out, err, code) = run(&format!("set -o noclobber; echo hi >|{path}"));
    let content = std::fs::read_to_string(&path);
    let _ = std::fs::remove_file(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(content.unwrap(), "hi\n");
    assert!(out.is_empty(), "stdout={out:?}");
}

// `2>|` bypasses noclobber on stderr. bash 5.3.9: `exec 2>|f` with `f` existing
// succeeds and `echo e >&2` lands in `f`.
#[test]
fn clobber_bypasses_noclobber_on_stderr() {
    let (path, _scratch) = temp_path("clobber_stderr");
    std::fs::write(&path, b"keep\n").unwrap();
    let (out, err, code) = run(&format!(
        "set -o noclobber; exec 2>|{path}; echo e >&2; echo out; cat {path}"
    ));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "out\ne\n", "stdout={out:?}");
}

// `exec >|file` is permanent, and noclobber does not block it (bash 5.3.9: rc 0,
// later output lands in the file). The `exec >file` control fails under
// noclobber and leaves the file unchanged — and `exec` is special, so the
// default mode converts the report and the shell continues at rc 0 (bash 5.3.20
// measured, task #631); `set -o posix` keeps the abort.
#[test]
fn exec_clobber_is_permanent_and_bypasses_noclobber() {
    let (path, _scratch) = temp_path("clobber_exec");
    std::fs::write(&path, b"keep\n").unwrap();
    let (out, err, code) = run(&format!("set -o noclobber; exec >|{path}; echo hi"));
    let content = std::fs::read_to_string(&path).unwrap();
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
    assert_eq!(content, "hi\n");

    std::fs::write(&path, b"keep\n").unwrap();
    let (_out2, err2, code2) = run(&format!("set -o noclobber; exec >{path}; echo hi"));
    let content2 = std::fs::read_to_string(&path).unwrap();
    assert_eq!(code2, 0, "stderr={err2:?}");
    assert!(err2.contains("noclobber"), "stderr={err2:?}");
    assert_eq!(content2, "keep\n");

    std::fs::write(&path, b"keep\n").unwrap();
    let (_out3, err3, code3) = run(&format!(
        "set -o posix; set -o noclobber; exec >{path}; echo hi"
    ));
    let content3 = std::fs::read_to_string(&path).unwrap();
    assert_eq!(code3, 1, "stderr={err3:?}");
    assert!(err3.contains("noclobber"), "stderr={err3:?}");
    assert_eq!(content3, "keep\n");
}

// The bypass is the direction, not the option: a `>|` redirect never mutates
// the `noclobber` state, so the following `>` is still blocked and `set -o`
// still reports the option on (bash 5.3.9: `set -o` prints `noclobber on`).
#[test]
fn clobber_does_not_change_the_noclobber_option() {
    let (path, _scratch) = temp_path("clobber_state");
    std::fs::write(&path, b"keep\n").unwrap();
    let (out, err, code) = run(&format!(
        "set -o noclobber; echo NEW >|{path}; set -o; echo hi >{path}"
    ));
    let content = std::fs::read_to_string(&path).unwrap();
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(out.contains("noclobber on"), "stdout={out:?}");
    // `>|` truncated the file, then the `>` control blocked on the (now
    // existing) file, so the command aborts with the file left at `NEW`.
    assert_eq!(content, "NEW\n");
}

#[test]
fn noclobber_allows_new_files() {
    let (path, _scratch) = temp_path("newfile");
    let _ = std::fs::remove_file(&path);
    let (_out, err, code) = run(&format!("set -o noclobber; echo hi >{path}"));
    let content = std::fs::read_to_string(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(content.unwrap(), "hi\n");
}

#[test]
fn shopt_u_reenables_overwrite_in_same_shell() {
    let (path, _scratch) = temp_path("toggle");
    std::fs::write(&path, b"old\n").unwrap();
    let (_out, err, code) = run(&format!(
        "shopt -s noclobber; shopt -u noclobber; echo new >{path}"
    ));
    let content = std::fs::read_to_string(&path);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(content.unwrap(), "new\n");
}

#[test]
fn shopt_query_exit_codes() {
    let (_out, _err, code) = run("shopt -s noclobber; shopt -q noclobber");
    assert_eq!(code, 0);
    let (_out, _err, code) = run("shopt -q noclobber");
    assert_eq!(code, 1);
}

/// Task #632 (bash 5.3.20 measured 2026-12-15: `rc=1`, then `rc=0`): the option
/// word is expanded before the grammar runs, so `shopt -q $opt` queries the
/// option the variable names and `-s $opt` sets it.
#[test]
fn the_option_word_is_expanded_before_the_grammar_runs() {
    let (out, err, code) =
        run("opt=nullglob; shopt -q $opt; echo rc=$?; shopt -s $opt; shopt -q $opt; echo rc=$?");
    assert_eq!(out, "rc=1\nrc=0\n", "stderr={err:?}");
    assert_eq!(code, 0, "stderr={err:?}");
}

/// Task #632 R2 (the `%` arm is **off** for this family): `--dirfd %name` keeps
/// its `%` for the fd-table lookup, so the pin resolves; an unbound name and a
/// value with no `%` stay the pin's own two answers.
#[test]
fn the_dirfd_pin_keeps_its_percent() {
    let (_out, err, code) = run("shopt -s strict --dirfd %CWD; shopt -q strict");
    assert_eq!(code, 0, "the pin resolved: stderr={err:?}");
    let (_out, err, code) = run("shopt -s strict --dirfd %nope");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("fd variable not set"), "stderr={err:?}");
}

#[test]
fn promptvars_on_by_default() {
    // bash's default too (measured `shopt promptvars` → `promptvars on`). The
    // gate itself is the prompt pipeline's, pinned in `tests/repl.rs`.
    let (_out, _err, code) = run("shopt -q promptvars");
    assert_eq!(code, 0);
    let (_out, _err, code) = run("shopt -u promptvars; shopt -q promptvars");
    assert_eq!(code, 1);
}

#[test]
fn expand_aliases_on_by_default() {
    let (_out, _err, code) = run("shopt -q expand_aliases");
    assert_eq!(code, 0);
    let (_out, _err, code) = run("shopt -u expand_aliases; shopt -q expand_aliases");
    assert_eq!(code, 1);
}

#[test]
fn histappend_is_off_by_default() {
    // The option that decides the history file's shape (task #644), measured on bash 5.3.9
    // on this host 2026-11-25: `bash -c 'shopt histappend'` and interactive bash on a pty
    // both answer `histappend off`, so it joins the table but not the defaults; `shopt -s`
    // turns it on, and the exit write appends instead of replacing (the pty rows in
    // `tests/history.rs`).
    let (_out, _err, code) = run("shopt -q histappend");
    assert_eq!(code, 1);
    let (_out, _err, code) = run("shopt -s histappend; shopt -q histappend");
    assert_eq!(code, 0);
}

#[test]
fn monitor_answers_through_the_one_table() {
    // bash rejects the `shopt` spelling (`shopt monitor` / `shopt -s monitor` →
    // `invalid shell option name`, rc 1 — measured on bash 5.3.20, 2026-12-02:
    // `monitor` is a `set -o` name there). fdshell's one table answers where bash
    // rejects — the `checkwinsize` mirror, one design, both rows in
    // POSIX_COMPATIBILITY.md.
    let (_out, _err, code) = run("shopt -s monitor; shopt -q monitor");
    assert_eq!(code, 0);
    let (_out, _err, code) = run("set +o monitor; shopt -q monitor");
    assert_eq!(code, 1);
}

#[test]
fn set_dash_o_toggles_option() {
    let (_out, _err, code) = run("set -o noclobber; shopt -q noclobber");
    assert_eq!(code, 0);
    let (_out, _err, code) = run("set +o noclobber; shopt -q noclobber");
    assert_eq!(code, 1);
}

#[test]
fn unknown_option_fails_actionably() {
    let (_out, err, code) = run("set -o bogus_option");
    assert_ne!(code, 0);
    assert!(err.contains("bogus_option"), "stderr={err:?}");
    let (_out, err, code) = run("shopt -s bogus_option");
    assert_ne!(code, 0);
    assert!(err.contains("bogus_option"), "stderr={err:?}");
}

#[test]
fn shopt_lists_options() {
    let (out, err, code) = run("shopt");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.contains("noclobber off"), "stdout={out:?}");
    assert!(out.contains("expand_aliases on"), "stdout={out:?}");
}

#[test]
fn noclobber_readonly_dir_is_open_error() {
    let dir = scratch("shopt-ro");
    let ro = std::os::unix::fs::PermissionsExt::from_mode(0o555);
    std::fs::set_permissions(&dir.0, ro).unwrap();
    let target_path = dir.join("newfile");
    let target = target_path.to_str().unwrap();
    let (_out, err, code) = run(&format!("set -o noclobber; echo hi >{target}"));
    std::fs::set_permissions(&dir.0, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    assert_ne!(code, 0);
    assert!(!err.contains("noclobber"), "stderr={err:?}");
    assert!(err.contains("open"), "stderr={err:?}");
}

#[test]
fn shopt_unknown_flag_fails() {
    let (_out, err, code) = run("shopt -z noclobber");
    assert_ne!(code, 0);
    assert!(err.contains("-z"), "stderr={err:?}");
}

#[test]
fn set_dash_o_lists_options() {
    let (out, err, code) = run("set -o noclobber; set -o");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(out.contains("noclobber on"), "stdout={out:?}");
    assert!(out.contains("expand_aliases on"), "stdout={out:?}");
}

#[test]
fn dollar_dash_expands_active_option_flags() {
    let (out, _err, code) = run("builtin echo [$-]");
    assert_eq!(code, 0);
    assert_eq!(out, "[]\n");
    let (out, _err, code) = run("set -o noclobber; builtin echo [$-]");
    assert_eq!(code, 0);
    assert_eq!(out, "[C]\n");
    let (out, _err, code) = run("set -o noclobber; set +o noclobber; builtin echo [$-]");
    assert_eq!(code, 0);
    assert_eq!(out, "[]\n");
}

// The `--dirfd` pin of the strict resolution base (task #229): the usage rows.
// A missing value and a value without `%` are the same actionable error; an
// unset name is the fd table's own message. Each is rc 1, and the pin is
// extracted and resolved before any option bit is applied, so a bad `--dirfd`
// leaves the state untouched.
#[test]
fn shopt_dirfd_usage_rows() {
    let (_out, err, code) = run("shopt -s strict --dirfd");
    assert_eq!(code, 1);
    assert!(
        err.contains("--dirfd needs an fd variable"),
        "stderr={err:?}"
    );
    let (_out, err, code) = run("shopt -s strict --dirfd plain");
    assert_eq!(code, 1);
    assert!(
        err.contains("--dirfd needs an fd variable"),
        "stderr={err:?}"
    );
    let (_out, err, code) = run("shopt -s strict --dirfd %nosuchvar");
    assert_eq!(code, 1);
    assert!(err.contains("fd variable not set"), "stderr={err:?}");
}

// The pin is orthogonal to the option words: `--dirfd %CWD` rides along a
// query and a toggle with their today's semantics, and a bare `shopt --dirfd
// %CWD` pins without listing the options. The glued `--dirfd=%CWD` spelling
// parses too (the behavioural pin that it pins is
// `tests/strict.rs::shopt_strict_dirfd_glued_form_pins`).
#[test]
fn shopt_dirfd_is_orthogonal_to_the_option_words() {
    // `-q` keeps its exit-code semantics with the pin present.
    let (_out, _err, code) = run("shopt -q strict --dirfd %CWD");
    assert_eq!(code, 1, "strict is off by default");
    let (_out, err, code) = run("shopt -s strict --dirfd %CWD; shopt -q strict");
    assert_eq!(code, 0, "stderr={err:?}");
    let (_out, err, code) = run("shopt -s strict --dirfd=%CWD; shopt -q strict");
    assert_eq!(code, 0, "stderr={err:?}");
    // A bare `shopt` still lists; `shopt --dirfd %CWD` does not.
    let (out, _err, code) = run("shopt");
    assert_eq!(code, 0);
    assert!(out.contains("strict off"), "stdout={out:?}");
    let (out, err, code) = run("shopt --dirfd %CWD");
    assert_eq!(code, 0, "a bare pin is accepted, stderr={err:?}");
    assert!(out.is_empty(), "stdout={out:?}");
}

// The pin is applied and survives the commands that must not touch it (task
// #229): `shopt -s strict --dirfd %base` pins the resolution base — a relative
// redirect lands in the pinned directory after `cd` — and a `-q` query naming
// strict does not reset it (the reset rule fires only on a strict-enable
// without `--dirfd`, pinned in `tests/strict.rs`).
#[test]
fn shopt_strict_dirfd_pins_and_a_query_does_not_reset() {
    let dir = scratch("shopt-pin");
    let ind = dir.join("in");
    std::fs::create_dir(&ind).unwrap();
    let in_str = ind.to_str().unwrap();
    let dir_str = dir.to_str().unwrap();
    let (_out, err, code) = run(&format!(
        "builtin openat2 --dirfd %CWD {in_str} --flags O_DIRECTORY %>%base; \
         shopt -s strict --dirfd %base; shopt -q strict; cd {dir_str}; builtin echo hi > f"
    ));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(
        std::fs::read_to_string(ind.join("f")).unwrap(),
        "hi\n",
        "the redirect must land in the pinned directory"
    );
}

/// Task #767: the bare `shopt` option list writes to the user's stdout, and a full
/// destination is a fact about their environment they can act on (§4.7), so the
/// write failure propagates at rc 1 through `CmdError::ListingWriteFailed` —
/// #578's coordinate, the `hash`/`jobs` precedent. bash says
/// `shopt: write error: No space left on device` at rc 1; fdshell says it in its
/// own words at rc 1. The option table is never empty, so the probe really issues
/// a syscall. The `--dirfd`-pinned form prints nothing and stays silent at rc 0
/// (pinned by `shopt_strict_dirfd_pins_and_a_query_does_not_reset`), so the `if
/// !pinned` guard is what keeps this row honest. Text and rc, never an `at …`
/// frame (debug builds add them).
#[test]
fn shopt_listing_write_failure_is_reported() {
    let (out, err, code) = run("shopt > /dev/full");
    assert_eq!(
        code, 1,
        "the write failure is reported, not dropped: stderr={err:?}"
    );
    assert!(out.is_empty(), "nothing reaches stdout: {out:?}");
    assert!(
        err.contains("shopt: failed to write to standard output"),
        "the variant's own text: {err:?}"
    );
}
