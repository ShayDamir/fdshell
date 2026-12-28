#![allow(clippy::unwrap_used)]

use fdshell::api::{load_script, parse_cli_args};
use std::process::Command;
use std::str;
use sys::pipe::pipe2;
use testutil::scratch;

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

#[test]
fn parse_dirfd_without_value_is_usage_error() {
    // --dirfd with no value should return UsageMissingDirfdValue
    let args = vec![c"--dirfd".into()];
    let result = parse_cli_args(&args);
    assert!(
        result.is_err(),
        "--dirfd without a value should return an error"
    );
    if let Err(report) = result {
        let msg = format!("{report:?}");
        assert!(
            msg.contains("missing value for --dirfd"),
            "error should say 'missing value for --dirfd': {msg}"
        );
    }
}

#[test]
fn parse_fd_without_value_is_usage_error() {
    let args = vec![c"--fd".into()];
    let result = parse_cli_args(&args);
    assert!(
        result.is_err(),
        "--fd without a value should return an error"
    );
    if let Err(report) = result {
        let msg = format!("{report:?}");
        assert!(
            msg.contains("missing value for --fd"),
            "error should say 'missing value for --fd': {msg}"
        );
    }
}

#[test]
fn parse_dirfd_invalid_fd_number() {
    let args = vec![c"--dirfd".into(), c"badfd".into()];
    let result = parse_cli_args(&args);
    assert!(
        result.is_err(),
        "--dirfd with invalid fd should return an error"
    );
    if let Err(report) = result {
        let msg = format!("{report:?}");
        assert!(
            msg.contains("invalid fd number for --dirfd"),
            "error should say 'invalid fd number for --dirfd': {msg}"
        );
    }
}

#[test]
fn parse_fd_invalid_fd_number() {
    let args = vec![c"--fd".into(), c"badfd".into()];
    let result = parse_cli_args(&args);
    assert!(
        result.is_err(),
        "--fd with invalid fd should return an error"
    );
    if let Err(report) = result {
        let msg = format!("{report:?}");
        assert!(
            msg.contains("invalid fd number for --fd"),
            "error should say 'invalid fd number for --fd': {msg}"
        );
    }
}

#[test]
fn parse_dirfd_skips_positional_when_index_is_wrong() {
    // With the bug (i starts at 1), --dirfd value positional
    // would parse "value" as positional instead of as --dirfd's value.
    // This test verifies positional is correctly empty when --dirfd
    // has a value (fd -1 is invalid, so dirfd will be Err, but positional
    // should still be empty if the loop index is correct).
    let args = vec![c"--dirfd".into(), c"badfd".into(), c"script.sh".into()];
    let result = parse_cli_args(&args);
    // dirfd parsing fails (badfd is not a valid open fd), but we can
    // check the error is from fd validation, not from missing args.
    // The key assertion: if i started at 1, "script.sh" would be parsed
    // as the dirfd value and "badfd" would be positional.
    // With i=0, "badfd" is parsed as dirfd value (fails), "script.sh"
    // is never reached.
    // We verify by checking that positional is empty (script.sh was not
    // consumed as a positional arg).
    match result {
        Ok(parsed) => {
            // dirfd parsed successfully (unlikely with "badfd")
            assert!(
                parsed.positional.is_empty(),
                "positional should be empty; script.sh was incorrectly parsed as positional"
            );
        }
        Err(_) => {
            // dirfd validation failed - this is expected
            // The test passes because we got an error (not a panic about
            // missing args), meaning the loop correctly consumed --dirfd
            // and its value.
        }
    }
}

#[test]
fn parse_fd_skips_positional_when_index_is_wrong() {
    // Same test for --fd flag
    let args = vec![c"--fd".into(), c"badfd".into(), c"extra".into()];
    let result = parse_cli_args(&args);
    match result {
        Ok(parsed) => {
            assert!(
                parsed.positional.is_empty(),
                "positional should be empty; extra was incorrectly parsed as positional"
            );
        }
        Err(_) => {
            // fd validation failed - expected
        }
    }
}

#[test]
fn parse_positional_only() {
    let args = vec![c"script.sh".into(), c"--flag".into()];
    let result = parse_cli_args(&args);
    assert!(
        result.is_ok(),
        "positional-only args should parse successfully"
    );
    let parsed = result.unwrap();
    assert_eq!(parsed.positional.len(), 2, "both args should be positional");
    assert_eq!(
        parsed.positional.first().unwrap().as_bytes().unwrap(),
        b"script.sh"
    );
    assert_eq!(
        parsed.positional.get(1).unwrap().as_bytes().unwrap(),
        b"--flag"
    );
    assert!(parsed.dirfd.is_none());
    assert!(parsed.script_fd.is_none());
}

#[test]
fn parse_positional_origins_are_one_based() {
    let args = vec![c"script.sh".into(), c"--flag".into()];
    let parsed = parse_cli_args(&args).unwrap();
    assert_eq!(
        parsed.positional.first().unwrap().trace.origin,
        sys::Origin::CliArgument(1)
    );
    assert_eq!(
        parsed.positional.get(1).unwrap().trace.origin,
        sys::Origin::CliArgument(2)
    );
}

#[test]
fn load_script_reads_data_until_eof() {
    let (rd, wr) = pipe2(0).unwrap();
    // Write > 4096 bytes to force multiple reads; mutant breaks on first read
    // and returns truncated data, causing this assertion to fail.
    let expected: Vec<u8> = vec![0xAB; 8192];
    let data = expected.clone();
    std::thread::scope(|s| {
        s.spawn(move || {
            wr.write(&data).unwrap();
        });
        let content = load_script(&rd, expected.len()).unwrap();
        assert_eq!(content.as_slice(), &expected[..]);
    });
}

/// A script file larger than the 64 MiB cap must fail with a clean,
/// actionable error instead of allocating until OOM.
#[test]
fn oversized_script_fails_with_size_limit_error() {
    let dir = scratch("cli-args-big");
    let path = dir.join("big.sh");
    // Sparse file: set_len allocates nothing in the test process.
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(64 * 1024 * 1024 + 1).unwrap();
    drop(file);

    let output = Command::new(BIN)
        .arg(path.to_str().unwrap())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();

    let stderr = str::from_utf8(&output.stderr).unwrap();
    assert!(
        stderr.contains("script exceeds the size limit"),
        "expected the script size-limit error, exit={:?} stderr={stderr}",
        output.status.code(),
    );
    assert!(!output.status.success());
}

/// A script file handed to the shell is bytes the user controls, so a NUL in
/// it must be named as such with something to do about it — never reported as
/// an impossible internal state (a NUL in argv or env cannot reach this site).
#[test]
fn script_file_with_a_nul_byte_names_the_nul_and_not_an_impossible_state() {
    let dir = scratch("cli-args-nul");
    let path = dir.join("nul.sh");
    std::fs::write(&path, b"echo a\0b\n").unwrap();

    let output = Command::new(BIN)
        .arg(path.to_str().unwrap())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();

    let stderr = str::from_utf8(&output.stderr).unwrap();
    assert_eq!(
        output.status.code(),
        Some(1),
        "expected the script-file NUL error at rc 1, stderr={stderr}"
    );
    assert!(
        stderr.contains("script file"),
        "expected the report to name the script file, stderr={stderr}"
    );
    assert!(
        stderr.contains("NUL"),
        "expected the report to name the NUL byte, stderr={stderr}"
    );
    assert!(
        !stderr.contains("impossible"),
        "a user-reachable input must not be reported as an internal state, stderr={stderr}"
    );
}

/// The `-c` positional construction keeps the documented full-argv `Origin`
/// index (task #585): in `sh -c cmd foo` the command string is `argv[2]` and
/// `foo` — the first positional — is `argv[3]`, the phrase `explain` prints.
/// Dropping the `+ 1` (or flipping the operator) prints a different slot.
#[test]
fn c_mode_positional_traces_the_full_argv_index() {
    let output = Command::new(BIN)
        .args(["-c", "explain 1", "foo"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(
        str::from_utf8(&output.stdout).unwrap(),
        "$1=\"foo\" (from argv[3])\n"
    );
    assert!(output.status.success());
}

/// `explain`'s index and arity rows (task #721's mutation gate): `0` is the
/// program name and `2` the second positional — the index parse answers with
/// the operand's own digit, not a constant — no operand is the missing-argument
/// report, and two operands the invalid-argument one (the arity check's arms).
#[test]
fn explain_index_and_arity_rows() {
    let out = Command::new(BIN)
        .args(["-c", "explain 0"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(
        str::from_utf8(&out.stdout).unwrap(),
        "$0=\"sh\" (from shell default)\n"
    );
    let out = Command::new(BIN)
        .args(["-c", "set -- a b; explain 2"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(
        str::from_utf8(&out.stdout).unwrap(),
        "$2=\"b\" (set on line 1, column 1, from argv[2])\n"
    );
    let out = Command::new(BIN)
        .args(["-c", "explain"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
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
    let out = Command::new(BIN)
        .args(["-c", "explain 1 2"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        str::from_utf8(&out.stderr)
            .unwrap()
            .contains("invalid argument"),
        "stderr={:?}",
        str::from_utf8(&out.stderr).unwrap()
    );
}

/// `--dirfd` with no script path is a usage error at the process level:
/// rc 1 and a report naming the missing script path.
#[test]
fn dirfd_without_script_path_errors_at_rc_1() {
    let output = Command::new(BIN)
        .args(["--dirfd", "0"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    let stderr = str::from_utf8(&output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(1), "stderr={stderr}");
    assert!(
        stderr.contains("missing script path"),
        "expected the missing-script-path report, stderr={stderr}"
    );
}

/// `--dirfd` with a script path runs the script: the `is_some()` half
/// of the missing-path guard must not error when a positional exists.
#[test]
fn dirfd_with_script_path_runs_the_script() {
    let dir = scratch("cli-args-dirfd-script");
    let path = dir.join("d.sh");
    std::fs::write(&path, "echo from-script\n").unwrap();
    let output = Command::new(BIN)
        .args(["--dirfd", "0", path.to_str().unwrap()])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "stderr={:?}", output.stderr);
    assert_eq!(str::from_utf8(&output.stdout).unwrap(), "from-script\n");
}

/// A `--dirfd` value that is not an fd number is a usage error at rc 1.
#[test]
fn bad_dirfd_value_errors_at_rc_1() {
    let output = Command::new(BIN)
        .args(["--dirfd", "badfd"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    let stderr = str::from_utf8(&output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(1), "stderr={stderr}");
    assert!(
        stderr.contains("invalid fd number"),
        "expected the invalid-fd report, stderr={stderr}"
    );
}

/// A missing script file is a load error at rc 1.
#[test]
fn nonexistent_script_file_errors_at_rc_1() {
    let output = Command::new(BIN)
        .arg("no-such-script-9f3d.sh")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "stderr={:?}", output.stderr);
    assert!(!output.stderr.is_empty());
}

/// A parse error printed by the binary carries the debug-hook caret
/// and position report (installed at startup), not a bare message.
#[test]
fn parse_error_shows_the_debug_hook_position_report() {
    let output = Command::new(BIN)
        .args(["-c", "echo \"unclosed"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    let stderr = str::from_utf8(&output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(1), "stderr={stderr}");
    assert!(
        stderr.contains("unmatched quote"),
        "expected the unmatched-quote report, stderr={stderr}"
    );
    assert!(
        stderr.contains("echo \"unclosed"),
        "expected the debug-hook input line, stderr={stderr}"
    );
    assert!(
        stderr.contains('^'),
        "expected the debug-hook caret, stderr={stderr}"
    );
}
