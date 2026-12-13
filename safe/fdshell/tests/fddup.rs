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

#[test]
fn dup_redirect_sends_stderr_to_stdout() {
    let (out, err, code) = run("nonexistent_xyz_abc 2>&1");
    assert_ne!(code, 0);
    assert!(out.contains("not found"), "stdout={out:?}");
    assert!(!err.contains("not found"), "stderr={err:?}");
}

#[test]
fn dup_redirect_stdout_to_fd() {
    let (out, err, code) = run("echo err >&2");
    assert_eq!(code, 0);
    assert!(!out.contains("err"), "stdout={out:?}");
    assert!(err.contains("err"), "stderr={err:?}");
}

#[test]
fn exec_fd_dup_then_error_routes_through_fd() {
    let (out, _err, code) = run("exec 5>&1; nonexistent_xyz_abc 2>&5");
    assert_ne!(code, 0);
    assert!(out.contains("not found"), "stdout={out:?}");
}

#[test]
fn close_redirect_closes_fd_in_shell() {
    let (_out, err, code) = run("exec 3>&1; exec 3>&-; exec 4>&3");
    assert_ne!(code, 0);
    assert!(err.contains("fd 3 is not open"), "stderr={err:?}");
}

/// A dup onto the first free fd (here 4) must stay open for later use. A
/// source dup landing on the target makes `dup2` a no-op whose drop closes
/// the redirected fd.
#[test]
fn exec_dup_onto_first_free_fd_stays_open() {
    let (out, err, code) = run("exec 4>&1; echo via-4 >&4; exec 4>&-; echo done");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "via-4\ndone\n", "stdout={out:?}");
}

/// A path redirect whose target equals the first free fd must not end up
/// closed; data written through the fd must reach the file.
#[test]
fn exec_path_redirect_onto_first_free_fd_survives() {
    let (path, _scratch) = temp_path("first_free");
    let (out, err, code) = run(&format!(
        "exec 5>{path}; echo via-5 >&5; exec 5>&-; cat {path}"
    ));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "via-5\n", "stdout={out:?}");
}

/// Two path redirects whose targets interleave with the pre-opened fd
/// numbers must both keep their targets: one redirect's dup2 must not close
/// the other's target via a pre-opened descriptor that shared its number.
#[test]
fn exec_multi_redirect_targets_keep_their_files() {
    let (a, _sa) = temp_path("multi_a");
    let (b, _sb) = temp_path("multi_b");
    let (out, err, code) = run(&format!(
        "exec 5>{a} 4>{b}; echo to-fd4 >&4; echo to-fd5 >&5; exec 4>&-; exec 5>&-; cat {b} {a}"
    ));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "to-fd4\nto-fd5\n", "stdout={out:?}");
}

/// A pid + counter scratch dir `fdshell-fddup-<tag>-<pid>-<counter>`;
/// returns the path of a `.txt` file in it plus the guard — bind both.
fn temp_path(tag: &str) -> (String, Scratch) {
    let guard = scratch(&format!("fddup-{tag}"));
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
fn exec_fd_dup_writes_via_fd() {
    let (path, _scratch) = temp_path("write");
    let (out, err, code) = run(&format!(
        "exec 3>{path}; echo hi >&3; exec 3>&-; cat {path}"
    ));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n");
}

#[test]
fn exec_fd_dup_reads_via_fd() {
    let (path, _scratch) = temp_path("read");
    std::fs::write(&path, b"hi\n").unwrap();
    let (out, err, code) = run(&format!("exec 3<{path}; cat <&3; exec 3>&-"));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n");
}

#[test]
fn out_of_range_path_redirect_is_actionable() {
    let (path, _scratch) = temp_path("range");
    let (_out, err, code) = run(&format!("true 2147483647>{path}"));
    assert_ne!(code, 0);
    assert!(err.contains("out of range"), "stderr={err:?}");
}

#[test]
fn dup_of_closed_fd_is_actionable() {
    let (_out, err, code) = run("cat 2>&99");
    assert_ne!(code, 0);
    assert!(err.contains("fd 99 is not open"), "stderr={err:?}");
}

/// `>&%var` copies the fd the variable refers to onto the target: echo's
/// stdout becomes the file, so the file receives the echo.
#[test]
fn dup_var_redirect_writes_through_fd_var() {
    let (path, _scratch) = temp_path("dup_var_write");
    std::fs::write(&path, b"").unwrap();
    let (out, err, code) = run(&format!(
        "builtin openat2 --flags O_RDWR {path} %>%f; echo hi >&%f; cat {path}"
    ));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n", "stdout={out:?}");
}

/// `<&%var` copies the fd the variable refers to onto stdin: cat reads the
/// file through the duplicated descriptor.
#[test]
fn dup_var_redirect_reads_through_fd_var() {
    let (path, _scratch) = temp_path("dup_var_read");
    std::fs::write(&path, b"hi\n").unwrap();
    let (out, err, code) = run(&format!(
        "builtin openat2 --flags O_RDONLY {path} %>%f; cat <&%f"
    ));
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n", "stdout={out:?}");
}

#[test]
fn dup_var_redirect_missing_var_is_actionable() {
    let (_out, err, code) = run("cat 2>&%nope");
    assert_ne!(code, 0);
    assert!(err.contains("fd variable"), "stderr={err:?}");
}

/// `exec` replaces the shell **without** a fork, so the fd variable's number it
/// carries names the shell's own (CLOEXEC) descriptor and the exec'd image keeps
/// **no** descriptor for it (task #503, LESSONS: "An export dup is only ever
/// created in a forked child"): the export `dup` is the after-fork, pre-`exec`
/// window's, so the number the shell renders for the **unquoted** `v=%rd` — the
/// report's minimal surface — is the number `exec` passes on, and nothing is
/// handed over. The quoted spelling `v="%rd"` stores the literal `%rd` under
/// task #252's mask gate, so only the unquoted one exercises an fd number here.
/// The control is the same script with a plain word: identical fd listing.
#[test]
fn exec_hands_over_no_descriptor_for_a_shell_side_fd_number() {
    let (rendered, err, code) = run("builtin pipe %rd>%rd %wr>%wr; v=%rd; echo \"$v\"");
    assert_eq!((code, err.as_str()), (0, ""), "stdout={rendered:?}");
    let number = rendered.trim_end().to_string();

    let script = "builtin pipe %rd>%rd %wr>%wr; v=%s; \
                  exec sh -c 'echo ARG=[$0]; ls -1 /proc/self/fd' \"$v\"";
    let (out, err, code) = run(&script.replace("%s", "%rd"));
    assert_eq!(code, 0, "stderr={err}");
    let (control, err, code) = run(&script.replace("%s", "x"));
    assert_eq!((code, err.as_str()), (0, ""), "stdout={control:?}");

    let mut lines = out.lines();
    let mut control_lines = control.lines();
    assert_eq!(lines.next(), Some(format!("ARG=[{number}]").as_str()));
    assert_eq!(control_lines.next(), Some("ARG=[x]"));
    let listing: Vec<&str> = lines.collect();
    assert!(!listing.is_empty(), "the exec'd image listed nothing");
    assert_eq!(
        listing,
        control_lines.collect::<Vec<&str>>(),
        "the exec'd image gained a descriptor"
    );
}

/// The operand word of a `&`-operator expands before it is classified (task
/// #370): the fd-level rows of `tests/redirect.rs`'s
/// `the_amp_operator_operand_expands_before_it_is_classified`, seen through the
/// descriptors they land on. Every row is `bash -c` 5.3.20 measured 2026-12-13.
#[test]
fn dup_operand_word_expands_to_the_fd_it_names() {
    // `>&$(echo 2)` is `>&2`: the body lands on fd 2.
    let (out, err, code) = run("echo hi >&$(echo 2)");
    assert_eq!((out.as_str(), err.as_str(), code), ("", "hi\n", 0));
    // The spaced spelling and the arithmetic one are the same arm: both name fd
    // 2, so the body lands on stderr.
    for script in ["echo hi >& $(echo 2)", "echo hi >&$((1+1))"] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), err.as_str(), code),
            ("", "hi\n", 0),
            "{script}"
        );
    }
    // A dup of an fd that is not open fails where bash's `dup2` does.
    let (_out, err, code) = run("echo hi >&$(echo 9)");
    assert_ne!(code, 0);
    assert!(err.contains("fd 9 is not open"), "stderr={err:?}");
    // The close arm expands too: `>&$(echo -)` closes stdout.
    let (out, err, code) = run("echo hi >&$(echo -); echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "stderr={err:?}");
}

/// `<&$(echo 0)` dups the descriptor the pipeline installed on 0, so `cat`
/// reads the pipe through it (bash parity, measured 2026-12-13).
#[test]
fn dup_operand_word_reads_through_an_expanded_fd() {
    let (out, err, code) = run("printf x | cat <&$(echo 0)");
    assert_eq!((out.as_str(), code), ("x", 0), "stderr={err:?}");
}
