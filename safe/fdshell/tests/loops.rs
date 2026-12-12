#![allow(clippy::unwrap_used)]

use std::process::{Command, Stdio};
use std::str;
use std::time::{Duration, Instant};
use sys::Pid;
use sys::signal::{SIGKILL, kill};

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");

fn run(script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// A loop-control regression runs forever, so the child is bounded: 5 s is
/// strictly under nextest's 10 s `slow-timeout` (`.config/nextest.toml`), which
/// makes the diagnostic panic below — not a bare timeout — report the regression.
const BOUND: Duration = Duration::from_secs(5);

/// All pids whose parent is `parent` (the same helper as `tests/pipeline.rs`:
/// every integration-test file is its own binary, so the helper is local).
fn children_of(parent: u32) -> Vec<u32> {
    let mut pids = Vec::new();
    for entry in std::fs::read_dir("/proc").unwrap() {
        let name = entry.unwrap().file_name();
        let Ok(pid) = name.to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            continue;
        };
        // "pid (comm) state ppid …" — comm may contain spaces and parens.
        let fields = stat.rsplit(')').next().unwrap_or("");
        let ppid = fields
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok());
        if ppid == Some(parent) {
            pids.push(pid);
        }
    }
    pids
}

/// Run `script`, killing it and every child it forked at [`BOUND`]. Every
/// condition-control shape below hangs when the fix regresses (a dropped signal
/// makes the loop re-test its condition forever), so none of them may use the
/// unbounded [`run`].
fn run_bounded(script: &str) -> (String, String, i32) {
    let mut child = Command::new(BIN)
        .args(["-c", script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + BOUND;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {}
            Err(e) => panic!("try_wait failed: {e}"),
        }
        if Instant::now() >= deadline {
            for pid in children_of(child.id()) {
                let _ = kill(Pid::from_raw(pid as i32), SIGKILL);
            }
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "`{script}` did not finish in {BOUND:?} — a loop-control signal raised in a condition was dropped, so the loop re-tests its condition forever"
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = child.wait_with_output().unwrap();
    (
        str::from_utf8(&out.stdout).unwrap().to_string(),
        str::from_utf8(&out.stderr).unwrap().to_string(),
        out.status.code().unwrap_or(-1),
    )
}

/// `break 2` exits both nested loops: the first inner iteration runs, then both
/// loops exit. Measured against `bash -c` (5.3.9): `iterations:1`.
#[test]
fn break_2_exits_both_nested_loops() {
    let (out, err, code) = run(
        r#"i=0; for a in 1 2 3; do for b in 1 2 3; do i=$((i+1)); break 2; done; done; echo "iterations:$i""#,
    );
    assert_eq!(code, 0);
    assert_eq!(out, "iterations:1\n");
    assert_eq!(err, "");
}

/// `continue 2` advances the outer `while` (the `for` is the inner level). The
/// guarded `while` terminates. Measured: `j=3`, `inner` never printed.
#[test]
fn continue_2_advances_the_outer_loop() {
    let (out, code) = {
        let (out, _err, code) = run(
            r#"j=0; while [ $j -lt 3 ]; do for c in 1 2; do j=$((j+1)); continue 2; done; echo inner; done; echo j=$j"#,
        );
        (out, code)
    };
    assert_eq!(code, 0);
    assert_eq!(out, "j=3\n");
}

/// `break 5` in depth 1 is clamped to 1, silently (no warning). Measured: `j=1`.
#[test]
fn break_count_clamped_to_depth_silently() {
    let (out, err, code) = run("j=0; for a in 1 2 3; do j=$((j+1)); break 5; done; echo j=$j");
    assert_eq!(code, 0);
    assert_eq!(out, "j=1\n");
    assert_eq!(err, "");
}

/// `continue 5` in depth 1 is clamped to 1, so every iteration runs. Measured: `i=4`.
#[test]
fn continue_count_clamped_runs_every_iteration() {
    let (out, code) = {
        let (out, _err, code) =
            run("i=0; for a in 1 2 3 4; do i=$((i+1)); continue 5; done; echo i=$i");
        (out, code)
    };
    assert_eq!(code, 0);
    assert_eq!(out, "i=4\n");
}

/// `case` is not a loop level: `break 2` through a `case` exits the two loops.
/// Measured: `m=1`, `after` never printed.
#[test]
fn break_2_through_case_exits_both_loops() {
    let (out, code) = {
        let (out, _err, code) = run(
            r#"m=0; for a in 1 2 3; do case $a in 1) for b in 1 2 3; do m=$((m+1)); break 2; done;; esac; echo after; done; echo m=$m"#,
        );
        (out, code)
    };
    assert_eq!(code, 0);
    assert_eq!(out, "m=1\n");
}

/// `until` is a loop level: `break 2` exits the `until` and the outer `for`.
/// Measured: `i=1`.
#[test]
fn break_2_exits_until_and_outer_for() {
    let (out, code) = {
        let (out, _err, code) = run(
            "i=0; for a in 1 2 3; do until false; do i=$((i+1)); break 2; done; done; echo i=$i",
        );
        (out, code)
    };
    assert_eq!(code, 0);
    assert_eq!(out, "i=1\n");
}

/// `while` is a loop level: `continue 2` advances the outer `for`. Measured: `i=3`.
#[test]
fn continue_2_in_while_advances_outer_for() {
    let (out, code) = {
        let (out, _err, code) = run(
            "i=0; for a in 1 2 3; do while :; do i=$((i+1)); continue 2; done; done; echo i=$i",
        );
        (out, code)
    };
    assert_eq!(code, 0);
    assert_eq!(out, "i=3\n");
}

static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A per-test scratch dir (pid + counter), removed on drop. pid + counter is
/// unique among *live* processes only, so the scratch must die with its
/// process: pids are recycled, and a dir that outlives its process is a later
/// run's inherited dir with that run's files in it (LESSONS, task #255; sweep
/// task #342). The pid-named temp files live inside this dir now. Removal is
/// `.ok()`-tolerant: teardown never panics, and it runs on a failing test's
/// unwind, which is exactly the test that used to leak.
struct Scratch(std::path::PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

impl std::ops::Deref for Scratch {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// A pid + counter scratch dir `fdshell-loops-<tag>-<pid>-<counter>`,
/// removed when the test's guard drops.
fn scratch(tag: &str) -> Scratch {
    let c = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("fdshell-loops-{tag}-{}-{}", std::process::id(), c));
    std::fs::create_dir_all(&dir).unwrap();
    Scratch(dir)
}

/// `source` is **not** a loop boundary — it shares the caller's loop depth, so
/// `break 2` in a sourced file exits both loops (task #203 kept this: the
/// function-call frame is the only boundary). Measured: only `end` printed, in
/// bash too.
#[test]
fn source_break_2_exits_both_loops() {
    let dir = scratch("source");
    let path = dir.join("src.sh");
    std::fs::write(&path, "break 2\n").unwrap();
    let script = format!(
        "for a in 1 2; do for b in 1 2; do source {}; echo inner; done; echo outer; done; echo end",
        path.to_str().unwrap()
    );
    let (out, code) = {
        let (out, _err, code) = run(&script);
        (out, code)
    };
    assert_eq!(code, 0);
    assert_eq!(out, "end\n");
}

/// A `{ …; }` group is **not** a loop boundary either (task #203): its `break`
/// reaches the caller's loop and ends it at the first call. Measured: `done`
/// alone, rc 0, in bash too.
#[test]
fn a_group_is_not_a_loop_boundary() {
    let (out, err, code) = run(r#"for a in 1 2 3; do { break; }; echo "b-$a"; done; echo done"#);
    assert_eq!((out.as_str(), code), ("done\n", 0), "stderr={err}");
}

/// The function body **is** the loop boundary (task #203, bash 5.3.20-measured):
/// a `break` written in the body breaks no loop of the caller's. bash warns
/// `break: only meaningful in a 'for', 'while', or 'until' loop` and keeps
/// running; fdshell reports the outside-loop condition its own site check uses
/// and keeps running too, at the same rc. The message wording is the accepted
/// divergence (README "Accepted divergences").
#[test]
fn break_in_a_function_body_does_not_break_the_callers_loop() {
    let (out, err, code) = run(
        r#"f() { echo in-f; break; }; i=0; for a in 1 2 3; do i=$((i+1)); f; echo after; done; echo "i=$i""#,
    );
    assert_eq!(
        (out.as_str(), code),
        ("in-f\nafter\nin-f\nafter\nin-f\nafter\ni=3\n", 0),
        "stderr={err}"
    );
    assert_eq!(
        err.matches("'break' is not inside a loop").count(),
        3,
        "stderr={err}"
    );
}

/// The `continue` twin (task #203): an escaped `continue` advances no loop of the
/// caller's, so the statement after the call still runs. Measured in bash: the
/// same output, rc 0, with its own warning.
#[test]
fn continue_in_a_function_body_does_not_advance_the_callers_loop() {
    let (out, err, code) = run(
        "f() { echo in-f; continue; }; i=0; for a in 1 2 3; do i=$((i+1)); f; echo after; done; echo i=$i",
    );
    assert_eq!(
        (out.as_str(), code),
        ("in-f\nafter\nin-f\nafter\nin-f\nafter\ni=3\n", 0),
        "stderr={err}"
    );
    assert_eq!(
        err.matches("'continue' is not inside a loop").count(),
        3,
        "stderr={err}"
    );
}

/// The boundary holds at depth 2 (task #203): a `break` in a body called from
/// two nested loops reaches neither. Measured: `in-f` ×4 then `done`, rc 0, with
/// one warning per call in both shells.
#[test]
fn break_in_a_function_body_called_from_depth_two_reaches_no_loop() {
    let (out, err, code) = run(
        "f() { echo in-f; break; }; for a in 1 2; do for b in x y; do f; done; done; echo done",
    );
    assert_eq!(
        (out.as_str(), code),
        ("in-f\nin-f\nin-f\nin-f\ndone\n", 0),
        "stderr={err}"
    );
    assert_eq!(
        err.matches("'break' is not inside a loop").count(),
        4,
        "stderr={err}"
    );
}

/// The boundary holds for a counted signal too (task #203): `break 2` in a body
/// with no loop of its own is an outside-loop `break` — every caller iteration
/// runs. Measured: `inner inner outer` twice then `end`, rc 0 (this row was the
/// drift alarm that pinned the crossing behaviour before task #203).
#[test]
fn break_2_in_a_function_body_does_not_cross_the_boundary() {
    let (out, err, code) = run(
        r#"f() { break 2; }; for a in 1 2; do for b in 1 2; do f; echo inner; done; echo outer; done; echo end"#,
    );
    assert_eq!(
        (out.as_str(), code),
        ("inner\ninner\nouter\ninner\ninner\nouter\nend\n", 0),
        "stderr={err}"
    );
    assert_eq!(
        err.matches("'break' is not inside a loop").count(),
        4,
        "stderr={err}"
    );
}

/// `eval` is not a frame of its own (task #203): a `break` inside an `eval` in a
/// function body hits the same boundary. Measured: `after-f` ×3 then `done`, rc 0.
#[test]
fn eval_in_a_function_body_does_not_break_the_callers_loop() {
    let (out, err, code) =
        run(r#"f(){ eval "break"; }; for a in 1 2 3; do f; echo after-f; done; echo done"#);
    assert_eq!(
        (out.as_str(), code),
        ("after-f\nafter-f\nafter-f\ndone\n", 0),
        "stderr={err}"
    );
    assert_eq!(
        err.matches("'break' is not inside a loop").count(),
        3,
        "stderr={err}"
    );
}

/// The failed `break` leaves status **0** — the status its own run left — so
/// `set -e` does not fire on the call and the caller's loop keeps running.
/// Measured: `after`, rc 0, in both shells.
#[test]
fn a_failed_break_in_a_function_body_does_not_trip_errexit() {
    let (out, err, code) = run("set -e; f(){ break; }; for a in 1 2 3; do f; done; echo after");
    assert_eq!((out.as_str(), code), ("after\n", 0), "stderr={err}");
}

/// Accepted divergence (task #203, measured): when the **body has its own loops**
/// the count is clamped to the *global* depth, so the body's loop consumes one
/// level and the remainder escapes the boundary and is reported — bash clamps to
/// the body's own depth, prints nothing, and continues the body. The clamp
/// redesign is out of this task's scope.
#[test]
fn break_n_in_a_body_with_its_own_loops_is_clamped_to_the_global_depth() {
    let (out, err, code) = run(
        "f(){ for x in 1 2; do break 2; done; echo after; }; for a in 1 2; do for b in 1 2; do f; done; done; echo end",
    );
    assert_eq!((out.as_str(), code), ("end\n", 0), "stderr={err}");
    assert!(err.contains("'break' is not inside a loop"), "stderr={err}");
}

/// Accepted divergence: count 0 is rejected (rc 1, parse abort) where bash warns
/// "loop count out of range" and breaks one level. README "Accepted divergences".
#[test]
fn break_zero_is_rejected() {
    let (_out, err, code) = run("for a in 1 2 3; do break 0; echo x; done; echo done");
    assert_eq!(code, 1);
    assert!(err.contains("break/continue count must be a positive integer"));
}

/// Accepted divergence: negative count is rejected (rc 1) where bash warns and
/// breaks one level.
#[test]
fn break_negative_is_rejected() {
    let (_out, err, code) = run("for a in 1 2 3; do break -1; echo x; done; echo done");
    assert_eq!(code, 1);
    assert!(err.contains("break/continue count must be a positive integer"));
}

/// Accepted divergence: a non-numeric count is rejected here with rc 1, where
/// bash aborts with rc 2 ("numeric argument required").
#[test]
fn break_non_numeric_is_rejected() {
    let (_out, err, code) = run("for a in 1 2 3; do break abc; echo x; done; echo done");
    assert_eq!(code, 1);
    assert!(err.contains("break/continue count must be a positive integer"));
}

/// `break 2 3` (more than one argument) aborts with rc 1, matching bash's rc 1
/// (the message differs: bash says "too many arguments").
#[test]
fn break_extra_arguments_aborts_rc1() {
    let (_out, err, code) = run("for a in 1 2 3; do break 2 3; done; echo end");
    assert_eq!(code, 1);
    assert!(err.contains("break/continue takes at most one argument"));
}

/// Accepted divergence: the count is not expanded, so `break $n` is rejected
/// (rc 1), where bash expands `$n` to 2 and breaks two levels.
#[test]
fn break_count_is_not_expanded() {
    let (_out, err, code) = run("n=2; i=0; for a in 1 2 3; do i=$((i+1)); break $n; done; echo $i");
    assert_eq!(code, 1);
    assert!(err.contains("break/continue count must be a positive integer"));
}

/// `break 2` outside any loop aborts with rc 1 here, where bash warns "only
/// meaningful in a … loop" and continues with rc 0. This is fdshell's existing
/// accepted outside-loop behavior (README, task #99 rule 7).
#[test]
fn break_2_outside_loop_aborts_rc1() {
    let (_out, err, code) = run("break 2; echo end");
    assert_eq!(code, 1);
    assert!(err.contains("'break' is not inside a loop"));
}

/// Accepted divergence + rc change vs master: the depth-0 bail also fires for a
/// `break` nested in an `if` **condition**. master printed `y` `after` rc 0 (the
/// condition's control was dropped), bash warns "only meaningful in a … loop"
/// with rc 0; here rc 1 with the outside-loop message. README "Accepted
/// divergences"; the condition-control fix is task #205.
#[test]
fn break_in_if_condition_at_depth_zero_aborts_rc1() {
    let (_out, err, code) = run("if break; then echo y; fi; echo after");
    assert_eq!(code, 1);
    assert!(err.contains("'break' is not inside a loop"));
}

/// Same shape with `continue`: master printed `after` rc 0, bash warns rc 0,
/// here rc 1 with the outside-loop message.
#[test]
fn continue_in_if_condition_at_depth_zero_aborts_rc1() {
    let (_out, err, code) = run("if continue; then :; fi; echo after");
    assert_eq!(code, 1);
    assert!(err.contains("'continue' is not inside a loop"));
}

// Task #130: a quoted region in a loop condition is one word — its `;` does not
// end the statement, so the condition runs once. (`&&` in a `while` condition is
// task #137, now accepted — see `while_and_in_condition_runs_the_cond_list`.)
#[test]
fn quoted_region_in_a_loop_condition_runs_once() {
    let (out, err, code) = run(r#"while echo "$(echo "x; y")"; do break; done"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(err, "");
    assert_eq!(out, "x; y\n");
}

/// A quoted region in a for list is one word (task #130) and is *substituted*
/// (task #131): `"a$(printf " b")c"` expands to `a bc` and iterates once.
/// Measured against `bash -c` (5.3.9): `[a bc]`.
#[test]
fn quoted_region_in_a_for_list_is_one_word() {
    let (out, err, code) = run(r#"for w in "a$(printf " b")c"; do echo "[$w]"; done"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(err, "");
    assert_eq!(out, "[a bc]\n");
}

/// A for-list word goes through the argument substitution pipeline (task
/// #131): `$x`, `"$x"` and `${x}b` all expand. Measured: `[a]`, `[a]`, `[ab]`.
#[test]
fn for_list_word_expands_variable() {
    let (out, err, code) = run(r#"x=a; for w in $x; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[a]\n");
    let (out, _err, code) = run(r#"x=a; for w in "$x"; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[a]\n");
    let (out, _err, code) = run(r#"x=a; for w in ${x}b; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[ab]\n");
}

/// An unquoted for-list expansion is split on `IFS` and each field is one
/// iteration; `IFS=` disables the split. Measured: `[a] [b]`, `[a] [b]`,
/// `[a b]`.
#[test]
fn for_list_unquoted_expansion_splits_on_ifs() {
    let (out, err, code) = run(r#"x="a b"; for w in $x; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[a]\n[b]\n");
    let (out, _err, code) = run(r#"IFS=:; x=a:b; for w in $x; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[a]\n[b]\n");
    let (out, _err, code) = run(r#"IFS=; x="a b"; for w in $x; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[a b]\n");
}

/// A leading `~` in a for-list word expands to `$HOME`; `~` anywhere else in
/// the word stays literal. Compared against `printf "%s" "$HOME"`, never a
/// hardcoded home path.
#[test]
fn for_list_word_expands_leading_tilde() {
    let (home, _err, code) = run(r#"printf "[%s]" "$HOME""#);
    assert_eq!(code, 0);
    let (out, err, code) = run(r#"for w in ~; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, format!("{home}\n"));
    let (out, _err, code) = run(r#"for w in a~b; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[a~b]\n");
}

/// Task #282: the for-list tilde follows the `HOME` **shell variable** — a
/// `HOME=…` assignment moves `~` exactly as it moves `$HOME` (POSIX #2.6.1,
/// bash 5.3.9: `HOME=/tmp/H; for w in ~/x; do …` iterates over `/tmp/H/x`).
#[test]
fn for_list_tilde_follows_the_shell_variable_home() {
    for (script, want) in [
        (
            r#"HOME=/tmp/H; for w in ~/x; do printf "[%s]\n" "$w"; done"#,
            "[/tmp/H/x]\n",
        ),
        (
            r#"HOME=/tmp/H; for w in ~ "$HOME"; do printf "[%s]\n" "$w"; done"#,
            "[/tmp/H]\n[/tmp/H]\n",
        ),
        // A `HOME` assigned in a prefix position of the `for` word is not a
        // shell assignment; the for-list word is substituted in the shell.
        (
            r#"HOME=/tmp/H; for w in ~x; do printf "[%s]\n" "$w"; done"#,
            "[~x]\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script}: stderr={err}");
        assert_eq!(out, want, "{script}");
    }
}

/// A **quoted** leading `~` is a literal byte (POSIX expands tildes before
/// quote removal, and bash's `for w in "~"` iterates over `~`) — task #269's
/// mask gate in `substitute/tilde.rs`. With the empty mask fdshell expanded
/// `$HOME`.
///
/// Task #281 widens the gate: a quoted character anywhere in the tilde-prefix
/// (the bytes from `~` through the first `/`, the `/` included) suppresses the
/// expansion, so bash's `for w in ~"/*"` iterates over `~/*` — not `$HOME/*`.
///
/// Task #321 adds the pair that contributes no bytes (`for w in ~""`): the
/// mask has no bit for it, so the for-list words carry the tokenizer's span
/// list, and bash's `for w in ~""` iterates over `~`.
#[test]
fn for_list_quoted_leading_tilde_is_literal() {
    let (out, err, code) = run(r#"for w in "~"; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[~]\n", "bash iterates over the literal ~");
    let (out, _err, code) = run(r#"for w in "~" x; do printf "[%s]" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[~][x]");
    let (out, _err, code) = run(r#"for w in ~"/*"; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[~/*]\n", "bash iterates over [~/*]");
    let (out, _err, code) = run(r#"for w in ~"/x" y; do printf "[%s]" "$w"; done"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[~/x][y]", "bash iterates over [~/x] then [y]");
    // Task #321's zero-byte pairs: measured in bash 5.3.9, rc 0 in both shells
    // — `for w in ~""` iterates over `[~]`, `for w in ~''/x` over `[~/x]`, and
    // the empty pair at a word's end (`~x""`) keeps `[~x]`.
    for (script, want) in [
        (r#"for w in ~""; do printf "[%s]" "$w"; done"#, "[~]"),
        (r#"for w in ~''/x; do printf "[%s]" "$w"; done"#, "[~/x]"),
        (
            r#"for w in ~"" ~''/x ~x""; do printf "[%s]" "$w"; done"#,
            "[~][~/x][~x]",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script}: stderr={err}");
        assert_eq!(out, want, "{script}: bash iterates over {want}");
    }
}

/// A quoted command substitution is exactly one field (closes #132): the
/// output's whitespace is not a split point. Unquoted, the same output splits
/// on `IFS` into one iteration per field. Measured: `[x y]` (one iteration);
/// `[a] [b] [c]`.
#[test]
fn for_list_quoted_cmd_subst_is_one_word() {
    let (out, err, code) = run(r#"for w in "$(echo a b)"; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[a b]\n");
    let (out, _err, code) = run(r#"for w in "$(echo "x" "y")"; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[x y]\n");
    let (out, _err, code) = run(r#"for w in $(echo "a b" c); do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[a]\n[b]\n[c]\n");
}

/// `$@` in a for list iterates over the positionals; quoted `"$@"` keeps a
/// positional containing a space whole. Measured: `[a] [b]` and `[a b] [c]`.
#[test]
fn for_list_dollar_at_iterates_positionals() {
    let (out, err, code) = run(r#"set -- a b; for w in $@; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[a]\n[b]\n");
    let (out, _err, code) = run(r#"set -- "a b" c; for w in "$@"; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[a b]\n[c]\n");
}

/// Bash parity (task #219): `"$@"` with no positionals is **no iteration** —
/// the fully quoted whole-word `$@` *is* the positional word list, so an
/// empty deque produces no word at all. The for list inherits the rule from
/// `substitute_args`; the pair with `"$*"` shows the join word still iterates
/// once. Measured: `end`, `hitend`.
#[test]
fn for_list_empty_dollar_at_is_no_iteration() {
    let (out, err, code) = run(r#"set --; for w in "$@"; do printf hit; done; echo end"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "end\n");
    let (out, err, code) = run(r#"set --; for w in "$@" "$*"; do printf hit; done; echo end"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "hitend\n");
}

/// Whole-word backticks in a for list work through the argument pipeline
/// (task #216 deleted the whole-word arm that used to own this), including the
/// quoted-empty rule. Measured: `[hi]`, `[]` (one iteration), no iteration.
#[test]
fn for_list_whole_word_backtick_still_expands() {
    let (out, err, code) = run(r#"for w in `echo hi`; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[hi]\n");
    let (out, _err, code) = run(r#"for w in "`true`"; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[]\n");
    let (out, _err, code) = run(r#"for w in "`echo a`"; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[a]\n");
    let (out, _err, code) = run(r#"for w in `true`; do echo hit; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "");
}

/// A fully quoted command substitution in a for list is ONE word: its spaces
/// and newlines are data, never split points (task #132, measured against
/// `bash -c` 5.3.9 with `od -c`). `IFS` is irrelevant there — the third case
/// sets it to `,` and the word still stays whole.
/// Measured: `[a b]`, `[x LF y]` (one iteration), `[a b]`.
#[test]
fn for_list_quoted_backtick_is_never_split() {
    let (out, err, code) = run(r#"for w in "`echo a b`"; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[a b]\n");
    // The newline comes from a third command in the body: a `\n` escape cannot
    // survive it — the child re-parses the body with its own tokenizer, whose
    // unquoted `\n` pair folds to a literal `n` (both shells print `[xny]`).
    let (out, _err, code) =
        run(r#"for w in "`printf x; echo; printf y`"; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[x\ny]\n");
    let (out, _err, code) = run(r#"IFS=,; for w in "`echo a b`"; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[a b]\n");
}

/// An unquoted whole-word backtick's output is split on `IFS` exactly like any
/// other expansion (task #132): every IFS byte delimits (space, TAB, LF, and
/// non-whitespace bytes such as `:`), `IFS=` disables the split, CR is not an
/// `IFS` whitespace byte, and runs of `IFS` whitespace collapse.
/// Measured: `[a b]`, `[a] [b]`, `[a⇥b]`, `[a⇥b]`, `[a\rb]`, `[x] [y]`, `[a] [b]`.
#[test]
fn for_list_backtick_output_splits_on_ifs() {
    let (out, err, code) = run(r#"IFS=; for w in `echo a b`; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[a b]\n");
    let (out, _err, code) =
        run(r#"IFS=:; for w in `printf %s "a:b"`; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[a]\n[b]\n");
    // `%b` turns the escape into a real TAB in both shells; `%s` keeps it text.
    let (out, _err, code) =
        run(r#"IFS=" "; for w in `printf %b "a\tb"`; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[a\tb]\n");
    let (out, _err, code) =
        run(r#"IFS=:; for w in `printf %b "a\tb"`; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[a\tb]\n");
    let (out, _err, code) = run(r#"for w in `printf "a\rb"`; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[a\rb]\n");
    let (out, _err, code) = run(r#"for w in `printf "x\ny"`; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[x]\n[y]\n");
    let (out, _err, code) = run(r#"for w in `echo a  b`; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[a]\n[b]\n");
}

/// A for-list word that performed no expansion is one iteration (task #133,
/// POSIX 2.6.5): its own `IFS` bytes are not split points.
/// Measured against `bash -c` 5.3.9: `[a,b]` (one iteration).
#[test]
fn for_list_literal_word_with_ifs_byte_is_one_iteration() {
    let (out, err, code) = run(r#"IFS=,; for w in a,b; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[a,b]\n");
}

/// A trailing `IFS` delimiter at the end of an expansion produces no trailing
/// empty field (task #133): the whole-word backtick's output goes through the
/// same splitter. Measured: `[a]` (one iteration), `[]` `[]` (two).
#[test]
fn for_list_backtick_output_elides_trailing_empty_field() {
    let (out, err, code) = run(r#"IFS=,; for w in `echo "a,"`; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[a]\n");
    let (out, _err, code) = run(r#"IFS=,; for w in `echo ",,"`; do printf "[%s]\n" "$w"; done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "[]\n[]\n");
}

/// Task #220 (fixed free by task #216): a whole-word backtick's fields are
/// pathname-expanded, because the word now runs through the argument pipeline,
/// whose `push_word` globs every field. The `$( … )` form is the reference
/// shape — both give the same fields. Measured against `bash -c` 5.3.9 in a
/// directory with `ab ac zz`: `[ab]`, `[ac]`, `[zz]`.
#[test]
fn for_list_backtick_fields_are_globbed() {
    let dir = scratch("glob");
    for name in ["ab", "ac", "zz"] {
        std::fs::write(dir.join(name), name.as_bytes()).unwrap();
    }
    let dir = dir.to_str().unwrap().to_string();
    for script in [
        r#"for w in `echo "*"`; do printf "[%s]\n" "$w"; done"#,
        r#"for w in $(echo "*"); do printf "[%s]\n" "$w"; done"#,
    ] {
        let output = Command::new(BIN)
            .current_dir(&dir)
            .args(["-c", script])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        let out = str::from_utf8(&output.stdout).unwrap().to_string();
        let err = str::from_utf8(&output.stderr).unwrap().to_string();
        assert_eq!(output.status.code().unwrap_or(-1), 0, "{script:?}: {err}");
        assert_eq!(out, "[ab]\n[ac]\n[zz]\n", "{script:?}");
    }
}

/// Task #220: the backtick fields reach the same `glob::expand` as the
/// `$( … )` fields, so the for-list surface honours the shell's glob options on
/// both forms. A non-matching pattern is dropped by `nullglob`, and `set -f`
/// (noglob) passes the pattern through verbatim without touching the
/// filesystem. Measured against `bash -c` 5.3.9 in a directory with `ab ac zz`:
/// both forms print nothing with `nullglob`, and `[*]` with `set -f`.
#[test]
fn for_list_backtick_fields_respect_glob_options() {
    let dir = scratch("globopt");
    for name in ["ab", "ac", "zz"] {
        std::fs::write(dir.join(name), name.as_bytes()).unwrap();
    }
    let dir = dir.to_str().unwrap().to_string();
    for script in [
        r#"shopt -s nullglob; for w in `echo "nomatch*"`; do printf "[%s]\n" "$w"; done"#,
        r#"shopt -s nullglob; for w in $(echo "nomatch*"); do printf "[%s]\n" "$w"; done"#,
        r#"set -f; for w in `echo "*"`; do printf "[%s]\n" "$w"; done"#,
        r#"set -f; for w in $(echo "*"); do printf "[%s]\n" "$w"; done"#,
    ] {
        let output = Command::new(BIN)
            .current_dir(&dir)
            .args(["-c", script])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        let out = str::from_utf8(&output.stdout).unwrap().to_string();
        let err = str::from_utf8(&output.stderr).unwrap().to_string();
        let want = if script.contains("nullglob") {
            ""
        } else {
            "[*]\n"
        };
        assert_eq!(output.status.code().unwrap_or(-1), 0, "{script:?}: {err}");
        assert_eq!(out, want, "{script:?}");
    }
}

/// Task #137: `&&` / `||` in a `while`/`until` condition is the loop's own cond
/// list, exactly as bash runs it — the block text is never split at it (master:
/// `expected 'do'` / `expected 'done'` rc 1). Measured against `bash -c` 5.3.9:
/// `hi` `rc=0`, `rc=0`, and the short-circuit `i=0`.
#[test]
fn while_and_in_condition_runs_the_cond_list() {
    let (out, err, code) = run("while [ 1 ] && [ 1 ]; do echo hi; break; done; echo rc=$?");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "hi\nrc=0\n");
    let (out, err, code) =
        run("i=0; while [ $i -lt 5 ] && i=$((i+1)) && [ $i -lt 3 ]; do :; done; echo i=$i");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "i=3\n");
    let (out, err, code) = run("i=0; while [ $i -lt 3 ] && false; do i=$((i+1)); done; echo i=$i");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "i=0\n");
}

/// The `until` twin: a cond-list condition is evaluated with the same
/// short-circuit rules, so the loop runs once (`break`) and reports 0.
/// Measured: `rc=0`.
#[test]
fn until_and_in_condition_runs_the_cond_list() {
    let (out, err, code) = run("until [ 1 ] && [ 1 ]; do echo hi; break; done; echo rc=$?");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "rc=0\n");
    let (out, err, code) = run("until [ 1 ] || [ 1 ]; do echo hi; break; done; echo rc=$?");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "rc=0\n");
}

/// `&&` / `||` in a loop *body* belong to the body: the loop is parsed whole
/// (master: `expected 'done'` rc 1). Measured against bash: `after` and the
/// per-iteration `a x b x`, on single- and multi-line bodies.
#[test]
fn and_in_loop_body_stays_inside_the_block() {
    let (out, err, code) = run("while true; do false && echo a; break; done; echo after");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "after\n");
    let (out, err, code) = run("while true; do\n  false && echo a\n  break\ndone\necho after");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "after\n");
    let (out, err, code) = run("for w in a b; do echo $w && echo x; done; echo after");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "a\nx\nb\nx\nafter\n");
    let (out, err, code) = run("for w in a b; do\n  echo $w && echo x\ndone\necho after");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "a\nx\nb\nx\nafter\n");
    let (out, err, code) = run("while [ 1 ] && [ 1 ]; do\n  echo hi\n  break\ndone\necho after");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "hi\nafter\n");
}

// ——— Task #205: a loop control raised inside a condition is the loop's own ———
//
// The condition runs inside the loop's own level, so a `break`/`continue` in it
// (written directly, or in an `if` then-body, a `{ …; }` group, a `case` arm, a
// function called from the condition) is consumed by that loop: one level
// consumed, the remainder handed outward. An `if` is transparent, so its
// condition's control reaches the caller's loop whole. master dropped the signal
// (`?` on the cond-list run kept only the error), so every shape that must end a
// loop ran forever (rc 124 at the timeout) — they all run under [`run_bounded`].
// All expectations measured against `bash -c` (bash 5.3.9, 2026-10-13).

/// Row 1: a `break` in an `if` then-body inside a `while` condition ends the loop
/// before its body ever runs. master printed `body` forever, rc 124 at the timeout.
#[test]
fn break_in_an_if_condition_ends_the_while_loop() {
    let (out, err, code) =
        run_bounded("while if true; then break; fi; do echo body; done; echo end");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "end\n");
    assert_eq!(err, "");
}

/// Row 2: the same `break` written in the loop body's `if` condition; the loop
/// ends before `echo body` runs (bash prints `end` only — not `body` `end`).
#[test]
fn break_in_an_if_condition_inside_a_while_body_ends_the_loop() {
    let (out, err, code) =
        run_bounded("while :; do if break; then :; fi; echo body; done; echo end");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "end\n");
    assert_eq!(err, "");
}

/// Row 3: a `for` list is a loop level too, so a `break` in a body-`if` condition
/// ends it in the first iteration. master ran all three (`i=3`).
#[test]
fn break_in_an_if_condition_ends_the_for_list() {
    let (out, err, code) =
        run_bounded("i=0; for x in 1 2 3; do if break; then :; fi; i=$((i+1)); done; echo i=$i");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "i=0\n");
    assert_eq!(err, "");
}

/// Row 4: the bare spelling — `break` written straight in the `while` condition.
#[test]
fn bare_break_in_a_while_condition_ends_the_loop() {
    let (out, err, code) = run_bounded("while break; do echo body; done; echo end");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "end\n");
    assert_eq!(err, "");
}

/// Row 6: `break 2` in a nested loop's condition consumes the inner loop and
/// hands `Break(1)` to the outer `for`, so both exit in the first iteration.
#[test]
fn break_2_in_a_while_condition_exits_both_loops() {
    let (out, err, code) =
        run_bounded("for a in 1 2 3; do while break 2; do :; done; echo inner; done; echo end");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "end\n");
    assert_eq!(err, "");
}

/// Row 7: `continue 2` in a nested loop's condition advances the outer `for`
/// past the rest of its body, so `inner` never prints.
#[test]
fn continue_2_in_a_while_condition_advances_the_outer_for() {
    let (out, err, code) =
        run_bounded("for a in 1 2 3; do while continue 2; do :; done; echo inner; done; echo end");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "end\n");
    assert_eq!(err, "");
}

/// Row 8: an `if` is transparent, so a `continue` raised in its condition reaches
/// the caller's `for` list and advances it. master printed `inner` three times.
#[test]
fn continue_in_an_if_condition_advances_the_for_list() {
    let (out, err, code) =
        run_bounded("for a in 1 2 3; do if continue; then :; fi; echo inner; done; echo end");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "end\n");
    assert_eq!(err, "");
}

/// Row 9: an `elif` condition is a cond-list run like the `if` condition, so its
/// `break` ends the `for` list too.
#[test]
fn break_in_an_elif_condition_ends_the_for_list() {
    let (out, err, code) = run_bounded(
        "for a in 1 2 3; do if false; then :; elif break; then :; fi; echo inner; done; echo end",
    );
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "end\n");
    assert_eq!(err, "");
}

/// Row 10: the `continue` twin in an `elif` condition.
#[test]
fn continue_in_an_elif_condition_advances_the_for_list() {
    let (out, err, code) = run_bounded(
        "for a in 1 2 3; do if false; then :; elif continue; then :; fi; echo inner; done; echo end",
    );
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "end\n");
    assert_eq!(err, "");
}

/// Row 11: a `{ …; }` group in the condition is transparent, so its `break` is
/// the loop's; the `echo cond` after it never runs, and neither does the body.
#[test]
fn break_in_a_group_condition_ends_the_loop() {
    let (out, err, code) = run_bounded("while { break; echo cond; }; do echo body; done; echo end");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "end\n");
    assert_eq!(err, "");
}

/// Row 12: a `case` arm in the condition, same rule.
#[test]
fn break_in_a_case_arm_condition_ends_the_loop() {
    let (out, err, code) =
        run_bounded("while case x in x) break; echo cond;; esac; do echo body; done; echo end");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "end\n");
    assert_eq!(err, "");
}

/// The `until` twin of row 1. master exited by accident (the condition's status
/// is 0, which is what ends an `until`), so this row agrees on master and pins
/// the rule, not the accident.
#[test]
fn break_in_an_if_condition_ends_the_until_loop() {
    let (out, err, code) =
        run_bounded("until if true; then break; fi; do echo body; done; echo end");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "end\n");
    assert_eq!(err, "");
}

/// Row 14: the control crosses a nested `if` (both are transparent) and ends the
/// `for` list in its first iteration.
#[test]
fn break_in_a_nested_if_condition_ends_the_for_list() {
    let (out, err, code) = run_bounded(
        "for a in 1 2 3; do if true; then if break; then :; fi; fi; echo inner; done; echo end",
    );
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "end\n");
    assert_eq!(err, "");
}

/// Depth 2: `break 2` in an inner `for` list's condition consumes the inner list
/// and exits the outer one.
#[test]
fn break_2_in_an_if_condition_exits_both_for_lists() {
    let (out, err, code) = run_bounded(
        "for a in 1 2 3; do for b in 1 2 3; do if break 2; then :; fi; echo inner; done; done; echo end",
    );
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "end\n");
    assert_eq!(err, "");
}

/// The `until` twin at depth 2: the condition's `break 2` exits the `until` and
/// the outer `for`.
#[test]
fn break_2_in_an_until_condition_exits_both_loops() {
    let (out, err, code) = run_bounded(
        "for a in 1 2 3; do until false; do if break 2; then :; fi; echo inner; done; echo inner; done; echo end",
    );
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "end\n");
    assert_eq!(err, "");
}

/// Depth 2 with `continue 2`: the outer `for` advances, so neither `inner` runs.
#[test]
fn continue_2_in_an_if_condition_advances_the_outer_for() {
    let (out, err, code) = run_bounded(
        "for a in 1 2 3; do for b in 1 2 3; do if continue 2; then :; fi; echo inner; done; done; echo end",
    );
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "end\n");
    assert_eq!(err, "");
}

/// Row 15: a `return` raised in a loop condition propagates out of the loop, so
/// the function returns with the status the `return` set and `afterloop` never
/// prints. master looped forever.
#[test]
fn return_in_a_while_condition_leaves_the_function() {
    let (out, err, code) = run_bounded(
        "f() { while if true; then return 3; fi; do :; done; echo afterloop; }; f; echo rc=$?",
    );
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "rc=3\n");
    assert_eq!(err, "");
}

/// Row 16: the same `return` in an `if` condition leaves the function.
#[test]
fn return_in_an_if_condition_leaves_the_function() {
    let (out, err, code) =
        run_bounded("f() { if return 3; then :; fi; echo after; }; f; echo rc=$?");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "rc=3\n");
    assert_eq!(err, "");
}

/// Row 17: the `elif` twin.
#[test]
fn return_in_an_elif_condition_leaves_the_function() {
    let (out, err, code) = run_bounded(
        "f() { if false; then :; elif return 3; then :; fi; echo after; }; f; echo rc=$?",
    );
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "rc=3\n");
    assert_eq!(err, "");
}

/// Row 18: the body ran, and a later condition `break` ends the loop. The
/// status is pinned too (task #262, measured 2026-10-19): the `break` is a
/// builtin whose own run succeeded, so `echo rc=$?` is 0 — the loop's
/// condition-status rule (bash also reports 0 when its condition ends false)
/// is task #164's, and is not exercised by this shape.
#[test]
fn break_in_the_condition_after_the_body_ran_ends_the_loop() {
    let (out, err, code) = run_bounded(
        "i=0; while if [ $i -lt 2 ]; then :; else break; fi; do i=$((i+1)); echo body; done; echo i=$i rc=$?",
    );
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "body\nbody\ni=2 rc=0\n");
    assert_eq!(err, "");
}

/// Task #222: the `for … in` list runs the same splitter as a command
/// argument, so a list word splits **only on the bytes its expansions
/// produced** — a literal `IFS` byte in the list is content and glues
/// (`IFS=,; for w in x$(echo "b c"),y` is one iteration, exactly bash), and a
/// positional of an embedded `$@` starts a new iteration. bash 5.3.9 values;
/// the literal-word guard (`for w in a,b`) is task #133's rule.
#[test]
fn for_list_words_split_only_on_expansion_bytes() {
    let cases: &[(&str, &str)] = &[
        (
            r#"IFS=,; for w in x$(echo "b c"),y; do printf "[%s]\n" "$w"; done"#,
            "[xb c,y]\n",
        ),
        (
            r#"IFS=,; v="a b"; for w in x$v,y; do printf "[%s]\n" "$w"; done"#,
            "[xa b,y]\n",
        ),
        (
            r#"IFS=,; for w in $(printf "a,")$(printf ",b"); do printf "[%s]\n" "$w"; done"#,
            "[a]\n[]\n[b]\n",
        ),
        (
            r#"IFS=,; v="a,"; u="b"; for w in $v$u; do printf "[%s]\n" "$w"; done"#,
            "[a]\n[b]\n",
        ),
        (
            r#"IFS=" "; set -- "a b" c; for w in x$@y; do printf "[%s]\n" "$w"; done"#,
            "[xa]\n[b]\n[cy]\n",
        ),
        (
            r#"IFS=,; set -- "a b" c; for w in x"$@"y; do printf "[%s]\n" "$w"; done"#,
            "[xa b]\n[cy]\n",
        ),
        // Guards: a literal list word never splits (task #133), and the
        // whole-word `"$@"` is the positional words themselves.
        (
            r#"IFS=,; for w in a,b; do printf "[%s]\n" "$w"; done"#,
            "[a,b]\n",
        ),
        (
            r#"IFS=" "; set -- "a b" c; for w in "$@"; do printf "[%s]\n" "$w"; done"#,
            "[a b]\n[c]\n",
        ),
    ];
    for (script, want) in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err}");
        assert_eq!(&out, want, "{script:?}");
    }
}

/// Task #232: a loop written as a cond part (`true && while …`) and a loop
/// whose multi-line text ends with a gated operator run exactly like bash:
/// the segment scanner keeps the whole run, the cond layer splits the
/// operators around the block, and the loop's own `;` never splits the run.
#[test]
fn loops_as_cond_parts_run_like_bash() {
    let (out, err, code) = run("true && while :; do echo hi; break; done");
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err}");
    let (out, err, code) = run("true && until false; do echo u; break; done && echo tail");
    assert_eq!((out.as_str(), code), ("u\ntail\n", 0), "stderr={err}");
    let (out, err, code) = run("while :; do\necho a\nbreak\ndone && echo x");
    assert_eq!((out.as_str(), code), ("a\nx\n", 0), "stderr={err}");
    let (out, err, code) = run("true && for i in 1 2; do echo $i; done; echo tail");
    assert_eq!((out.as_str(), code), ("1\n2\ntail\n", 0), "stderr={err}");
}

/// Review F1 (task #232): the mid-run span must not swallow a loop body. Body
/// runs are re-scanned with the mid-run rule, so a builtin `wait` written
/// after `&&` inside a body took a span as soon as it was not gated on the
/// shared scorer: the swallowed text held the `break`, the loop re-tested its
/// condition forever and the statements after the swallowed `;` were dropped
/// (rc 0, no diagnostic). Every row is bounded ([`run_bounded`]) so a
/// regression panics here with the script in its message instead of hanging
/// the suite. Measured against bash 5.3.9: `tail` (rc 0).
#[test]
fn mid_run_builtin_wait_keeps_the_loop_body() {
    for (script, want) in [
        ("while :; do true && wait; echo tail; break; done", "tail\n"),
        (
            "while :; do true && time wait; echo tail; break; done",
            "tail\n",
        ),
        (
            "while :; do echo a && wait; echo tail; break; done",
            "a\ntail\n",
        ),
        (
            "for i in 1; do false || wait; echo tail; break; done",
            "tail\n",
        ),
    ] {
        let (out, err, code) = run_bounded(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
}

// ——— Task #262: `break`/`continue` are builtins whose own status is 0 ———
//
// A loop that exits through a `break`/`continue` reports the *signal's* status,
// not the status of the last command that ran: bash's builtins return 0, so
// `false; break` leaves `$?` = 0. Every expectation below was measured against
// `bash -c` (bash 5.3.9, 2026-10-19), and the `echo rc=$?` each script ends in
// is the observation. master printed `rc=1` on every row that ends via a
// control. Loops that run forever when a raised control is dropped are bounded
// ([`run_bounded`]).

/// `break` after a failing command in a `for` list. Measured `rc=0` (master `rc=1`).
#[test]
fn break_after_a_failing_command_leaves_status_zero() {
    let (out, err, code) = run("for x in 1 2 3; do false; break; done; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err}");
}

/// The `while` twin — `while :`, so a dropped `break` would run forever: bounded.
/// Measured `rc=0` (master `rc=1`).
#[test]
fn break_after_a_failing_command_in_a_while_leaves_status_zero() {
    let (out, err, code) = run_bounded("while true; do false; break; done; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err}");
}

/// An `if` is transparent, so the `break` in its then-body is the loop's signal and
/// its 0 is the loop's status; `echo x` never runs. Measured `rc=0` (master `rc=1`).
#[test]
fn break_in_an_if_then_body_after_a_failure_leaves_status_zero() {
    let (out, err, code) =
        run("for x in 1 2 3; do if true; then false; break; fi; echo x; done; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err}");
}

/// `continue` after a failing command: it is the last thing that runs in the
/// iteration, so its 0 is the loop's final status. Measured `rc=0` (master `rc=1`).
#[test]
fn continue_after_a_failing_command_leaves_status_zero() {
    let (out, err, code) = run("for x in 1 2; do false; continue; done; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err}");
}

/// Same with a tail command: the `continue` skips it, so nothing overwrites the
/// signal's 0. Measured `rc=0`, no `tail` line (master `rc=1`).
#[test]
fn continue_leaves_status_zero_and_skips_the_rest_of_the_iteration() {
    let (out, err, code) = run("for x in 1 2 3; do false; continue; echo tail; done; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err}");
}

/// `continue` in a `while` whose guard is endless and whose body breaks after a few
/// iterations: every iteration ends on the signal's 0 and the final `break` raises
/// its own 0. Measured `rc=0`; bounded, since the guard is `while :`.
#[test]
fn continue_in_a_bounded_while_leaves_status_zero() {
    let (out, err, code) = run_bounded(
        "i=0; while :; do false; i=$((i+1)); if (( i > 2 )); then break; fi; continue; done; echo rc=$?",
    );
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err}");
}

/// Two signals in one iteration: the last one raised owns the status. Measured `rc=0`
/// (master `rc=1`).
#[test]
fn continue_then_break_in_one_iteration_leaves_status_zero() {
    let (out, err, code) = run("for x in 1 2 3; do false; continue; break; done; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err}");
}

/// `break 2` crosses the inner level and hands the remainder outward: bash measures
/// `rc=0` on that propagation path too. Measured `rc=0`, no `inner` (master `rc=1`).
#[test]
fn break_2_after_a_failure_leaves_status_zero() {
    let (out, err, code) =
        run("for a in 1 2; do for b in 1 2; do false; break 2; done; echo inner; done; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err}");
}

/// The `continue 2` twin of the propagation path. Measured `rc=0`, no `inner`
/// (master `rc=1`).
#[test]
fn continue_2_after_a_failure_leaves_status_zero() {
    let (out, err, code) = run(
        "for a in 1 2; do for b in 1 2; do false; continue 2; done; echo inner; done; echo rc=$?",
    );
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err}");
}

/// A `{ …; }` group is a transparent level: the signal reaches the loop with its 0.
/// Measured `rc=0`, no `x` (master `rc=1`).
#[test]
fn break_in_a_group_after_a_failure_leaves_status_zero() {
    let (out, err, code) = run("for a in 1 2; do { false; break; }; echo x; done; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err}");
}

/// A `case` arm is transparent too. Measured `rc=0`, no `x` (master `rc=1`).
#[test]
fn break_in_a_case_arm_after_a_failure_leaves_status_zero() {
    let (out, err, code) =
        run("for a in 1 2; do case $a in 1) false; break;; esac; echo x; done; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err}");
}

/// The guard against zeroing unconditionally: a short-circuited `break` never runs,
/// so the failing command's status survives. Measured `rc=1` in both shells.
#[test]
fn short_circuited_break_keeps_the_failure_status() {
    let (out, err, code) = run("for x in 1; do false && break; done; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=1\n", 0), "stderr={err}");
    let (out, err, code) = run("for a in 1 2; do false && break; echo x; done; echo rc=$?");
    assert_eq!((out.as_str(), code), ("x\nx\nrc=0\n", 0), "stderr={err}");
}

/// The loop's 0 feeds the next cond part: with master the loop ended on 1 and the
/// `&&` tail never ran. Measured `after` + `rc=0`.
#[test]
fn continue_leaves_the_loop_status_for_the_next_cond_part() {
    let (out, err, code) = run("for x in 1 2; do false; continue; done && echo after; echo rc=$?");
    assert_eq!((out.as_str(), code), ("after\nrc=0\n", 0), "stderr={err}");
}

/// A `break` that leaves a function frame carries the same 0 — it is the status
/// the raise left, and task #203 made the body the boundary, so the loop now runs
/// every call exactly as bash does (the escaped signal is reported at the call and
/// dropped). Measured `rc=0` in both shells (master `rc=1`).
#[test]
fn break_leaving_a_function_frame_leaves_status_zero() {
    let (out, err, code) = run("f() { false; break; }; for a in 1 2; do f; done; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=0\n", 0), "stderr={err}");
}

/// A single-line loop whose body statement ends with the plain `&` (task #354):
/// the `&` is a command-list terminator inside the block's text, so the shape
/// parses and the statement runs **inside the body** as a background job. Bounded
/// because a regression in the closer rule can make the loop unbounded.
#[test]
fn loop_body_statement_with_trailing_ampersand_runs() {
    let (out, err, rc) = run_bounded("for i in 1; do echo hi & done\nwait");
    assert_eq!((out.as_str(), rc), ("hi\n", 0), "stderr={err}");
    let (out, err, rc) = run_bounded("while :; do echo hi & break; done\nwait");
    assert_eq!((out.as_str(), rc), ("hi\n", 0), "stderr={err}");
    let (out, err, rc) = run_bounded("until false; do echo hi & break; done\nwait");
    assert_eq!((out.as_str(), rc), ("hi\n", 0), "stderr={err}");
}

/// A loop-control keyword with the plain `&` in a loop **condition** is the job, so
/// the parent re-tests its own condition and runs its body (bash 5.3.9; task
/// **#362**). On `master` the signal reached the parent: the `continue &` row
/// re-tested forever (rc 124 at the bound) and the `break &` rows ended the loop
/// before its body ever ran — every row here is bounded for exactly that reason.
/// The rows are also stdout+rc parity only: bash **warns** for the `return &` row
/// ("can only `return' from a function") where fdshell is silent, because the
/// child exits with the status its `return` left and prints nothing.
#[test]
fn a_loop_control_keyword_with_the_ampersand_in_a_condition_runs_the_body() {
    let (out, err, code) = run_bounded(
        "i=0; while continue & do i=$((i+1)); echo $i; [ $i -ge 3 ] && break; done; echo tail",
    );
    assert_eq!((out.as_str(), code), ("1\n2\n3\ntail\n", 0), "stderr={err}");
    let (out, err, code) = run_bounded("while break & do echo x; break; done; echo tail");
    assert_eq!((out.as_str(), code), ("x\ntail\n", 0), "stderr={err}");
    let (out, err, code) = run_bounded("while return & do echo x; break; done; echo tail");
    assert_eq!(
        (out.as_str(), code),
        ("x\ntail\n", 0),
        "stderr={err}: bash warns"
    );
}

/// A plain `&` **anywhere** in a `for` word list is bash's async operator, not a
/// word: bash's list ends at it and its parser fails the `do` expectation there
/// (rc 2, nothing runs). fdshell rejects the same list with `expected 'do'` at
/// rc 1 — the standing rc-1-vs-2 parse-error family (README "Errors"). Task
/// #360 landed the rule and flipped the pin-as-measured of task #355, whose
/// `& ;` rows ran the `&` as a list word.
///
/// The `;`-terminated spellings are the point: `;` is the **list** separator, so
/// the `&` used to ride into the list as a word. A word list is not statement
/// text, so the body-slice rule of #355 cannot reach it; the rule there is a
/// token gate on the raw span (`parse/for_block/words.rs::rejects_operator_word`).
/// LESSONS: "A `;` token is a newline in disguise: the body-slice rule must read
/// the token's byte (task #355)"
#[test]
fn ampersand_in_a_for_word_list_before_the_do_is_a_parse_error() {
    for script in [
        // The pre-#360 shape, `&` glued to the `do`: a parse error already then.
        "for i in 1 & do echo x; done",
        // #360's rows: the `;` is the list separator, so the `&` reached the list.
        "for i in 1 & ; do echo x; done",
        "for i in 1 &; do echo x; done",
        "for i in & ; do echo x; done",
        "for i in &; do echo x; done",
        // A `&` **mid**-list, not its only word (kills an `any`→`all` mutant).
        r#"for i in 1 & 2 ; do echo "[$i]"; done"#,
        "for i in 1 2 & ; do echo x; done",
        // The tokenizer emits `;` and `&` as **separate** tokens, so the list
        // the builder saw was `1`, `;`, `&`.
        r#"for i in 1 ;&; do echo "[$i]"; done"#,
        // The `&` survives `trim_semi`, so the gate reads the **untrimmed** slice.
        r#"for i in ; & ; do echo "[$i]"; done"#,
        // The **ordering** pin: bash reports the earliest offending token, so the
        // gate precedes the closer/body validators — `expected 'do'` here, not
        // `'do' body is empty` or `expected 'done'`.
        "for i in 1 & ; do; done",
        // The newline spelling is **not** #355's accepted `&`-terminated body:
        // the word list is not statement text.
        "for i in 1 &\ndo echo x\ndone",
        // Nested, and inside a function frame: the same silent rc 1.
        "for i in 1; do for j in 1 & ; do echo y; done; done",
        "f() { for i in 1 & ; do echo x; done; }; f",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("", 1), "{script}: bash rc 2");
        assert!(err.contains("expected 'do'"), "{script}: {err}");
    }
}

/// The parse fails **before** the block tail opens its redirections: bash stops
/// at rc 2 and creates no `f`, and so does fdshell at rc 1 (measured on `master`
/// the file was written, because the list ran).
#[test]
fn a_for_word_list_with_an_ampersand_opens_no_redirection() {
    let dir = scratch("amp-list");
    let output = Command::new(BIN)
        .current_dir(&*dir)
        .args(["-c", "for i in 1 & ; do echo x; done >f"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    let err = str::from_utf8(&output.stderr).unwrap().to_string();
    assert_eq!(output.status.code().unwrap_or(-1), 1, "bash rc 2: {err}");
    assert!(
        !dir.join("f").exists(),
        "the word-list parse must fail before the redirection opens"
    );
}

/// A quoted `"&"` / `'&'`, an escaped `\&` and a `&` that **expansion** produces
/// are word data, not the async operator: the gate is the token's raw span, and
/// a `&` created after the parse is no parse-time operator. Measured identical
/// in bash 5.3.9 (rc 0, the loop runs).
/// LESSONS: "A separator-shaped word needs the span gate"
#[test]
fn a_quoted_ampersand_in_a_for_word_list_stays_a_word() {
    for (script, want) in [
        (r#"for i in "&" ; do echo "[$i]"; done"#, "[&]\n"),
        (r#"for i in '&' ; do echo "[$i]"; done"#, "[&]\n"),
        (r#"for i in \& ; do echo "[$i]"; done"#, "[&]\n"),
        (
            r#"for i in 1 "&" 2 ; do echo "[$i]"; done"#,
            "[1]\n[&]\n[2]\n",
        ),
        (r#"for i in "1 &" ; do echo "[$i]"; done"#, "[1 &]\n"),
        // The parse-time-only boundary: the `&` is expansion's output.
        (r#"for i in $(echo '&') ; do echo "[$i]"; done"#, "[&]\n"),
        // The empty list stays the empty list: no iterations, rc 0.
        ("for i in; do echo x; done", ""),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!(
            (out.as_str(), rc),
            (want, 0),
            "{script}: bash parity: {err}"
        );
    }
}

/// Every operator word the span gate keeps is word data: the glued `x&` / `x&&`,
/// the escaped `\&&` (bash stops at rc 2 for those three — #496's surviving
/// divergence family, which task #524 left alone) and the quoted `"&&"` / `"|"` /
/// `"||"` (bash parity, rc 0). The glued rows are the **text** half of the gate: a
/// `b"&"`→`b";"` mutant of the span gate would reject them and fail here.
#[test]
fn other_operator_words_in_a_for_word_list_stay_words() {
    for (script, want, bash_rc) in [
        (r#"for i in x& ; do echo "[$i]"; done"#, "[x&]\n", 2),
        (r#"for i in x&& ; do echo "[$i]"; done"#, "[x&&]\n", 2),
        (r#"for i in \&& ; do echo "[$i]"; done"#, "[&&]\n", 2),
        (r#"for i in "&&" ; do echo "[$i]"; done"#, "[&&]\n", 0),
        (r#"for i in "|" ; do echo "[$i]"; done"#, "[|]\n", 0),
        (r#"for i in "||" ; do echo "[$i]"; done"#, "[||]\n", 0),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!(
            (out.as_str(), rc),
            (want, 0),
            "{script}: bash rc {bash_rc}, #496: {err}"
        );
    }
}

/// The rows of #496's table, now read through the ONE operator-word predicate
/// (task #524): bash's `for` word list accepts **words only**, every standalone
/// operator token ends it, and its parser fails the `do` expectation there — so
/// `&&`, `||`, the pipeline `|`, the `;;` that is two `;` tokens and a `;` that is
/// not the list's own terminator before `do` are all parse errors here. fdshell
/// answers rc 1 where bash stops at rc 2 (the accepted rc asymmetry), and the
/// `trim_semi` leniency that used to drop the leading `;` is gone with them. The
/// quoted, escaped and glued spellings stay words in
/// `a_quoted_ampersand_in_a_for_word_list_stays_a_word` and
/// `other_operator_words_in_a_for_word_list_stay_words`; the brace-expanded row
/// that already converged keeps its own pin.
#[test]
fn a_standalone_operator_word_in_a_for_word_list_is_a_parse_error() {
    for script in [
        "for i in 1 && ; do echo x; done",
        "for i in 1 &&; do echo x; done",
        "for i in a && b; do echo hi; break; done",
        "for i in 1 | ; do echo x; done",
        "for i in 1 ;; 2; do echo \"[$i]\"; done",
        "for i in 1 ; 2; do echo \"[$i]\"; done",
        "for i in ; 1; do echo \"[$i]\"; done",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("", 1), "{script}: bash rc 2: {err}");
        assert!(err.contains("expected 'do'"), "{script}: {err}");
    }
}

/// Task **#470** decided the parens: POSIX 2.9.1's `for` production takes a word
/// list and `(`/`)` are control operators at that position, so the word-opening
/// `(` (the tokenizer's word byte) and the bare `)` (the tokenizer's own
/// separator token) join the rejects this gate already landed for `&`/`&&`/`|`/
/// `||` (#360/#496/#524). bash 5.3.9 rejects every unquoted spelling with rc 2
/// (measured) and fdshell answers the `do` expectation at its house rc 1. The
/// quoted and escaped spellings stay words — bash parity rc 0 — and a `(`
/// **inside** a word stays word data (the tokenizer's design, R7; LESSONS: "A
/// separator-shaped word needs the span gate"; the unit twins are pinned in
/// `parse/for_block/tests.rs`). The closer-shaped rows are task **#310**'s
/// family: the word-list gate runs **before** the closer/body validators (bash
/// reports the earliest offending token), so `done (a)` rejects and the R3 row
/// `for i in (a) done; do` takes the gate's message — pinned **as measured**
/// (rc 1 both before and after the decision). `for i in done; do` is the parity
/// control: a closer-shaped word alone is a word and the loop runs.
#[test]
fn the_parens_of_a_for_word_list_are_rejected() {
    for script in [
        "for x in (a); do echo y; break; done",
        "for x in ) ; do echo y; break; done",
        "for x in ( ; do echo y; break; done",
        "for x in (a ; do echo y; break; done",
        "for x in (a b) ; do echo y; break; done",
        "for i in done (a); do echo y; break; done",
        "for i in (a) done; do echo y; break; done",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("", 1), "{script}: bash rc 2: {err}");
        assert!(err.contains("expected 'do'"), "{script}: {err}");
    }
    // bash rc 0 parity: quoted and escaped spellings are word data, and the
    // closer-shaped word without a paren is a word — the loop runs.
    for script in [
        r#"for x in "(a)" ; do echo y; break; done"#,
        r"for x in \(a ; do echo y; break; done",
        r"for x in a\(b ; do echo y; break; done",
        "for i in done; do echo y; break; done",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("y\n", 0), "{script}: {err}");
    }
    // Accepted divergence (bash rc 2, measured): a `(` **inside** a word stays
    // word data — the tokenizer keeps `(` a word byte (R7).
    let (out, err, rc) = run("for x in a(b ; do echo y; break; done");
    assert_eq!(
        (out.as_str(), rc),
        ("y\n", 0),
        "bash rc 2, accepted divergence: {err}"
    );
}

/// A brace-expanded list row that carries `&` is a plain `&` **token** by the
/// time the list is built: fdshell expands braces as a pre-parse rewrite, so
/// `{a,&}` yields the words `a` and `&` and the word-list gate rejects the list
/// (rc 1, where `master` printed `[a][&]`). Bash stops at rc 2 on the same
/// script — its parser tokenizes the `&` before brace expansion runs — so this
/// row **converges** on bash; the divergence #496 owns is the glued `x&`, which
/// stays one word.
#[test]
fn a_brace_expanded_ampersand_in_a_for_word_list_is_a_parse_error() {
    let (out, err, rc) = run(r#"for i in {a,&} ; do echo "[$i]"; done"#);
    assert_eq!((out.as_str(), rc), ("", 1), "bash rc 2");
    assert!(err.contains("expected 'do'"), "{err}");
}

/// The word-form `for` takes bash's terminator **gap run** before the `do`: at
/// most one real `;` byte, then any run of newlines (task #559 — the twin of
/// `c_style_for_a_terminator_run_before_the_body_matches_bash`, which the byte
/// test and the run now share one owner for, `parse/semi/gap.rs`). Every row is
/// measured against `bash -c` (5.3.9), which runs each at rc 0; a comment row
/// is invisible to the tokenizer, so the newline of the row **before** it is
/// what stands in the gap, the empty list runs zero iterations, the quoted
/// `";"` word is one word (one iteration), and the wordless clause behind the
/// run reads the positional parameters. The reject rows keep the house rc
/// convention: fdshell 1, bash 2 (measured) — the second `;`, the `;` behind a
/// newline, the `&`, and the **leading** `;`, which is not the gap.
#[test]
fn a_terminator_run_before_the_word_for_body_matches_bash() {
    for (script, want) in [
        ("for i in 1 2 ;\ndo echo a; done", "a\na\n"),
        ("for i in 1 2;\ndo echo a; done", "a\na\n"),
        ("for i in 1 2 ;\n\ndo echo a; done", "a\na\n"),
        ("for i in 1 2\n\ndo echo a; done", "a\na\n"),
        ("for i in 1 2 ;\n# c\ndo echo a; done", "a\na\n"),
        ("for i in 1 2 ;\n# c\n# d\ndo echo a; done", "a\na\n"),
        ("for i in 1 2\n# c\n\ndo echo a; done", "a\na\n"),
        ("for i in 1 2 ;\ndo\n# c\necho a\ndone", "a\na\n"),
        ("for i in ;\ndo echo a; done", ""),
        ("for i in ;\n\ndo echo a; done", ""),
        ("for i in \";\" ;\ndo echo a; done", "a\n"),
        ("set -- x y; for i ;\n\ndo echo [$i]; done", "[x]\n[y]\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!(
            (out.as_str(), rc),
            (want, 0),
            "{script}: bash parity: {err}"
        );
    }
    for script in [
        "for i in 1 ; ;\ndo echo a; done",
        "for i in 1 ;;\ndo echo a; done",
        "for i in 1 ; ;\n# c\ndo echo a; done",
        "for i in 1 2\n;\ndo echo a; done",
        "for i in 1 ; &\ndo echo a; done",
        "for i in ; 1;\n\ndo echo a; done",
        "for i in 1 ; 2; do echo a; done",
        "for i in 1 && ; do echo a; done",
        "for i in (a); do echo x; done",
    ] {
        let (out, _, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("", 1), "{script}: bash rc 2");
    }
}

/// A `\`+newline pair at the end of the head row is bash's **join**, which bash
/// performs *before* tokenization, so the head becomes the plain one-`;`
/// spelling the test above accepts (task #570: the tokenizer drops a pair at a
/// word start, `parse/token/escape.rs::read_line_continuation`). Every accepted
/// row measured against `bash -c` (5.3.9) at rc 0: the `;` and the pair sharing
/// the row, a glued `;`, a space after the joined row, a blank row, a tab-only
/// row, a comment row, and a body-side here-doc on the same shape (the masked
/// copy of `tokenize_statement`). The reject rows are bash's rc-2 class, fdshell
/// rc 1: the no-`;` spellings — the join cannot rescue a head with no control
/// operator, the rule task #559 pinned — plus a second `;` and the `&`.
#[test]
fn a_line_continuation_join_at_the_word_for_gap_matches_bash() {
    for (script, want) in [
        ("for i in 1 2 ;\\\ndo echo a; done", "a\na\n"),
        ("for i in 1 2;\\\ndo echo a; done", "a\na\n"),
        ("for i in 1 2 ;\\\n do echo a; done", "a\na\n"),
        ("for i in 1 2 ;\\\n\ndo echo a; done", "a\na\n"),
        ("for i in 1 2 ;\\\n\t\ndo echo a; done", "a\na\n"),
        ("for i in 1 2 ;\\\n# c\ndo echo a; done", "a\na\n"),
        (
            "cat <<EOF; for i in 1 2 ;\\\ndo echo a; done\nx\nEOF",
            "x\na\na\n",
        ),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!(
            (out.as_str(), rc),
            (want, 0),
            "{script}: bash parity: {err}"
        );
    }
    for script in [
        "for i in 1 2\\\ndo echo a; done",
        "for i in 1 2 \\\ndo echo a; done",
        "for i in 1 2 ;\\\n; do echo a; done",
        "for i in 1 2 ;\\\n& do echo a; done",
    ] {
        let (out, _, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("", 1), "{script}: bash rc 2");
    }
}

/// fdshell parses and runs **statement by statement**, so the statement before a
/// failing loop has already run when the loop's parse fails: stdout `a`, rc 1,
/// where bash parses the whole script first and prints nothing (rc 2).
/// Script-level parse-once is an architecture question of its own; the
/// divergence is pinned so it is stated, not silently absorbed.
#[test]
fn a_for_word_list_parse_error_stops_the_script_after_the_previous_statement() {
    let (out, err, rc) = run("echo a; for i in 1 & ; do echo x; done; echo tail");
    assert_eq!(
        (out.as_str(), rc),
        ("a\n", 1),
        "bash prints nothing at rc 2: {err}"
    );
}

/// A `& ;` written **inside a loop body** runs nothing (task #355): the body
/// slice keeps the `;` glued behind the `&`, the body's own scan rejects the
/// split, and the loop never runs — fdshell rc 1, bash rc 2. Bounded like the
/// accepted shape above: a regression that lets the body run re-opens the
/// unbounded `while`/`until` hang.
#[test]
fn ampersand_then_semicolon_in_a_loop_body_runs_nothing() {
    for script in [
        "for i in 1; do echo a & ; done",
        "for i in 1 2; do echo a & ; done",
        "while :; do echo a & ; done",
        "until false; do echo a & ; done",
        "while :; do echo a & ; break; done",
        "until false; do echo a & ; break; done",
        "while : & ; do echo a; break; done",
        "until false & ; do echo a; break; done",
    ] {
        let (out, err, rc) = run_bounded(script);
        assert_eq!((out.as_str(), rc), ("", 1), "{script}: bash rc 2: {err}");
    }
}

/// The split-time guard already covers the cond-pair and glued forms behind
/// the `&` in a body: `&|` and `& &` are invalid splits that run nothing
/// (bash rc 2, fdshell rc 1). The `&& ;` row is the **dangling-pair** family
/// of task #358: the tokenizer's `&&` is one word, not the plain `&`, the
/// `;` trims off the body slice — and since task **#367** the body's own cond
/// list reports the operator with nothing behind it, so nothing runs, at
/// fdshell's rc 1 (bash rc 2).
#[test]
fn ampersand_pair_forms_in_a_loop_body_are_their_own_families() {
    for script in [
        "for i in 1; do echo a &| cat; done",
        "for i in 1; do echo a & & done",
    ] {
        let (out, _err, rc) = run_bounded(script);
        assert_eq!((out.as_str(), rc), ("", 1), "{script}: bash rc 2");
    }
    let (out, _err, rc) = run_bounded("for i in 1; do echo a && ; done");
    assert_eq!((out.as_str(), rc), ("", 1), "bash rc 2: #367's report");
}

/// A `&`-terminated loop **condition** is one background job per condition
/// evaluation (task #356): the flag is loop-level, so a three-iteration loop
/// records three jobs. The scratch file's line count **is** the iteration pin,
/// and the `$!` the script appends to it is the last job's pid — never read
/// `$!` out of stdout, which every background child shares (LESSONS). Bounded:
/// a `&`-terminated condition whose `break` is dropped is a fork bomb in bash
/// too.
#[test]
fn ampersand_terminated_condition_records_a_job_per_iteration() {
    let dir = scratch("cond-bg");
    let f = dir.join("n").to_str().unwrap().to_string();
    let script = format!(
        "i=0; while : & do i=$((i+1)); builtin echo $i >>{f}; [ $i -ge 3 ] && break; done\n\
         builtin echo \"last=$!\" >>{f}\nwait"
    );
    let (out, err, rc) = run_bounded(&script);
    assert_eq!((out.as_str(), rc), ("", 0), "stderr={err}");
    let text = std::fs::read_to_string(&f).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines.get(..3).map(<[_]>::to_vec).unwrap_or_default(),
        ["1", "2", "3"],
        "one iteration per job"
    );
    let last = lines
        .get(3)
        .and_then(|l| l.strip_prefix("last="))
        .unwrap_or_default();
    let pid: i64 = last.parse().unwrap_or_default();
    assert!(pid > 0, "$! = {last:?}, not a job pid");
}

/// The status a `&`-terminated condition gates on is the **async 0** (task
/// #356, bash parity): `while false & do echo x; break; done` runs its body,
/// where master's foreground condition ran nothing. `until` sees the same 0 and
/// stops at once, so its body never runs — in bash either.
#[test]
fn ampersand_terminated_loop_condition_gates_on_the_async_status() {
    for (script, want) in [
        ("while : & do echo x; break; done", "x\n"),
        ("while false & do echo x; break; done", "x\n"),
        ("while true & do echo x; break; done", "x\n"),
        ("until false & do echo x; break; done", ""),
        ("until true & do echo x; break; done", ""),
        ("while : &\ndo echo x; break; done", "x\n"),
    ] {
        let (out, err, rc) = run_bounded(&format!("{script}\nwait"));
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: {err}");
    }
}

/// Task #292: a keyword block written as a pipeline **stage** is a command, not
/// the previous stage's arguments. Every loop keyword runs there with bash
/// (5.3.9) parity — including the glued `|` (task #236's pair rule sets the same
/// command position) and a multi-line stage, whose newlines are clause bytes.
/// The plan's `echo a | until ! :; do echo b; break; done` row is **not** pinned
/// here: `!` is unsupported at every position (a stage's `while ! :; …` and the
/// plain `! : ; echo tail` report the unresolved command on stderr the same way),
/// so the row's stdout parity is incidental — a failed `!` is a non-zero
/// condition, which is what `until` wants. `!` negation is task **#96**'s.
/// On `master` these lines printed the block's words as data
/// (`echo a | while :; do echo w; break; done` → `while :; do echo w; break; done`).
#[test]
fn keyword_block_as_a_pipeline_stage_runs_the_loop() {
    for (script, want) in [
        ("echo a | while :; do echo w; break; done", "w\n"),
        ("echo a | until :; do echo u; break; done", ""),
        ("echo a | for i in 1 2; do echo $i; done", "1\n2\n"),
        ("echo a | if :; then echo y; else echo n; fi", "y\n"),
        ("echo a | case x in x) echo c;; *) echo d;; esac", "c\n"),
        ("echo a|while :; do echo g; break; done", "g\n"),
        ("echo a | while :\n do\n echo m\n break\ndone", "m\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: {err}");
    }
}

/// The stage's block is a statement **of the fork**: its `break` ends only its
/// own loop (never the loop that encloses the pipeline), its `exit` ends only
/// the fork (the pipeline's status reaches the parent's `$?`), and a block stage
/// inside a loop body ends that loop normally. bash parity on every row.
#[test]
fn a_stage_blocks_loop_control_stays_inside_the_fork() {
    for (script, want) in [
        (
            "while :; do echo a | while :; do echo in; break; done; echo outer; break; done",
            "in\nouter\n",
        ),
        (
            "for i in 1; do echo a | while :; do break; done; echo tail; done",
            "tail\n",
        ),
        (
            "while :; do echo a | while :; do echo b; break; done; echo tail; break; done",
            "b\ntail\n",
        ),
        (
            "echo a | while :; do exit 3; done; echo tail rc=$?",
            "tail rc=3\n",
        ),
    ] {
        let (out, err, rc) = run_bounded(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: {err}");
    }
}

/// The stage's loop reads the pipe: the first line arrives, the second `read` at
/// EOF is the condition that ends the loop, so the status is the body's last
/// command — bash parity (task #164's rule), which is what this row used to pin
/// as the `read`-class divergence.
#[test]
fn a_stage_block_reads_the_pipe_is_bash_parity() {
    let (out, err, rc) = run("echo a | while read l; do echo r-$l; done");
    assert_eq!((out.as_str(), rc), ("r-a\n", 0), "{err}: bash agrees");
}

/// The POSIX builtin `wait` behind a `|` opens **no** block span (the shared
/// scorer's gate: no pattern keyword behind the word), so it is an ordinary
/// command stage — and the stage's fork answers the intercepted table (task
/// **#381**): `wait` with no jobs is silent at rc 0, exactly bash's pair, so the
/// pipeline's own status is all there is. `run_bounded` because a `wait` that
/// found a job here would block; `tests/pipeline.rs` pins the same rows.
#[test]
fn the_builtin_wait_behind_a_pipe_is_a_command_stage() {
    let (out, err, rc) = run_bounded("echo a | wait; echo tail");
    assert_eq!((out.as_str(), rc), ("tail\n", 0), "{err}");
    assert!(err.is_empty(), "bash runs the builtin silently: {err}");
}

/// A control builtin behind the `|` is an ordinary **stage**: the fork has no
/// `break`/`continue` to run (they are not loop keywords of a stage), so it
/// reports the unresolved command on stderr and the statement behind the
/// pipeline runs — the visible pair (stdout, rc 0) is bash's, only the wording of
/// the two diagnostics differs. The stage-child gap of task **#381**.
#[test]
fn a_control_builtin_behind_a_pipe_is_a_command_stage() {
    for script in ["echo a | break; echo tail", "echo a | continue; echo tail"] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("tail\n", 0), "{script}: {err}");
        assert!(
            err.contains("failed to resolve command path"),
            "{script}: bash prints its own diagnostic: {err}"
        );
    }
}

/// A block stage's status is its loop's own last status (the `break` is the last
/// command, rc 0 — bash parity), and a `&` on the pipeline puts the **whole**
/// pipeline, block stage included, into the background job: the parent prints
/// `started`, the job's stage prints `b`, `wait` collects it, bash parity
/// (`started\nb\ndone`, 5.3.9).
///
/// The `started`/`b` pair is written by **two processes** to one shared stdout,
/// so the order they land in is a race in every shell — measured 2/40 runs of
/// `b` first on the debug binary, and bash's own ordering comes from the same
/// race. The pin is therefore the **set** of the two racing lines plus the
/// `done` that `wait` puts last: the background job is reaped before it.
#[test]
fn a_block_stage_status_and_a_trailing_ampersand_are_bash_parity() {
    let (out, err, rc) = run("echo a | while :; do false; break; done; echo rc=$?");
    assert_eq!((out.as_str(), rc), ("rc=0\n", 0), "{err}");
    let (out, err, rc) =
        run_bounded("echo a | while :; do echo b; break; done & echo started; wait; echo done");
    let mut lines: Vec<&str> = out.lines().collect();
    assert_eq!((lines.len(), rc), (3, 0), "stdout={out} stderr={err}");
    assert_eq!(
        lines.pop(),
        Some("done"),
        "`wait` reaps the job before `done`: {out}"
    );
    lines.sort_unstable();
    assert_eq!(
        lines,
        ["b", "started"],
        "the parent's line and the job stage's line are a race: {out}"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Task #164: the `while`/`until` exit status is the body's, not the condition's.
//
// POSIX #2.9.3: the status of a loop is the status of the last command its body
// ran, zero when the body never ran. Every value below was measured against
// bash 5.3.9 (`bash -c`) and this build; the shape was checked 2026-11-16.
// ─────────────────────────────────────────────────────────────────────────

/// The rule with a body status that is neither 0 nor the condition's: a body that
/// leaves 7 makes the loop report 7 on both the `while` and the `until` side (the
/// `until` exit test is a *true* one). Both rows use a body status the condition
/// never produces, so a dropped status-tracking line, or an apply that zeroes, shows
/// up here.
#[test]
fn the_loop_status_is_the_bodys_last_command() {
    for (script, want) in [
        (
            "i=0; while ((i++<3)); do sh -c 'exit 7'; done; echo rc=$?",
            "rc=7\n",
        ),
        (
            "f() { return 7; }; n=0; until [ $n -ge 3 ]; do n=$((n+1)); f; done; echo rc=$?",
            "rc=7\n",
        ),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: {err}");
    }
}

/// The granularity of "the body's **last** command": the pair below differs only in
/// whether `false` runs last, and each shell reports the one that ran last (bash
/// `rc=1` then `rc=0`). The `&&` row is the same status feeding the *list* rather
/// than the shell's `rc`: bash runs `after` (fdshell used to skip it).
#[test]
fn the_last_command_of_the_body_is_what_the_loop_reports() {
    for (script, want) in [
        (
            "i=0; while ((i++<3)); do echo hi; false; done; echo rc=$?",
            "hi\nhi\nhi\nrc=1\n",
        ),
        (
            "i=0; while ((i++<3)); do false; echo hi; done; echo rc=$?",
            "hi\nhi\nhi\nrc=0\n",
        ),
        (
            "i=0; while ((i++<3)); do echo hi; done && echo after; echo rc=$?",
            "hi\nhi\nhi\nafter\nrc=0\n",
        ),
        // Task #110's shape: the body's last command is the `echo`, so the loop is 0.
        (
            "i=0; while ((i++<3)); do echo $i; done; echo rc=$?",
            "1\n2\n3\nrc=0\n",
        ),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: {err}");
    }
}

/// The other half of the rule, the half the `!ran_body` tail owns: a loop whose
/// **first** test fails never runs a body, so the loop reports 0 — even where the
/// condition is a command that itself fails (`false`, a false `[ ]`, a false
/// `((0))`, a command that does not exist). Every row is bash `rc=0`; the
/// `nosuchcmdxyz` row's stderr is each shell's own wording, so it asserts stdout
/// and status only. The `until` row runs a body and leaves through a `break`, which
/// is the signal's own 0 (task #262's rule).
#[test]
fn a_loop_that_never_runs_its_body_reports_zero() {
    for script in [
        "while false; do :; done; echo rc=$?",
        "while [ 1 -gt 2 ]; do :; done; echo rc=$?",
        "while ((0)); do echo x; done; echo rc=$?",
        "while false; do false; done; echo rc=$?",
        "while nosuchcmdxyz; do :; done; echo rc=$?",
        "n=0; until false; do n=$((n+1)); [ $n -ge 2 ] && break; done; echo rc=$?",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("rc=0\n", 0), "{script}: {err}");
    }
}

/// The rule reaches `set -e`: the loop's status is its body's last command (`echo`,
/// 0), so the gate never fires and the shell prints its line — bash `hi`×3 `rc=0`.
/// The condition itself is exempt from the gate (task #491), which is what lets the
/// three iterations run at all.
#[test]
fn a_loop_status_of_zero_does_not_trip_errexit() {
    let (out, err, rc) = run("set -e; i=0; while ((i++<3)); do echo hi; done; echo rc=$?");
    assert_eq!((out.as_str(), rc), ("hi\nhi\nhi\nrc=0\n", 0), "{err}");
}

/// The trap boundary: a trap action does not move `$?` (pinned at
/// `tests/trap.rs::the_action_sees_the_pre_trap_status_and_restore_is_exact`), so a
/// loop that ends after a trapped signal still reports its body's last command —
/// bash `body`, `body`, `rc=0` (measured 10 runs, no flake; `run_bounded` because a
/// signal handling regression re-tests the condition forever).
#[test]
fn a_trap_action_at_a_loop_boundary_does_not_move_the_status() {
    let (out, err, rc) = run_bounded(
        "trap 'false' INT; i=0; while [ $i -lt 2 ]; do i=$((i+1)); echo body; if [ $i = 2 ]; then kill -INT $$; fi; done; echo rc=$?",
    );
    assert_eq!((out.as_str(), rc), ("body\nbody\nrc=0\n", 0), "{err}");
}

// ─────────────────────────────────────────────────────────────────────────
// The arithmetic `for ((init;cond;step)) ; do … ; done` (task #293).
//
// Every pin below was measured against bash 5.3.9 (`bash -c`) and
// `target/debug/fdshell -c` on 2026-10-22; the doc comment states both sides.
// ─────────────────────────────────────────────────────────────────────────

/// The three clauses in bash's order — init once, condition before each body,
/// step after it. bash `0 1 2` rc 0, fdshell the same.
#[test]
fn c_style_for_runs_its_three_clauses() {
    let (out, err, rc) = run("for ((i=0;i<3;i++)); do echo $i; done; echo rc=$?");
    assert_eq!((out.as_str(), rc), ("0\n1\n2\nrc=0\n", 0), "{err}");
    for spelling in [
        "for (( i=0 ; i<3 ; i++ )) ; do echo $i; done",
        "for ((i=0;i<3;i++)) do echo $i; done",
        "for ((i=0;i<3;i++)); do echo $i; done",
    ] {
        let (out, err, rc) = run(spelling);
        assert_eq!((out.as_str(), rc), ("0\n1\n2\n", 0), "{spelling}: {err}");
    }
    // A `do` glued to the region and a `do` after a newline are both accepted
    // (bash: `0 1` and `0 1 2`).
    let (out, err, rc) = run("for ((i=0;i<2;i++))do echo $i; done");
    assert_eq!((out.as_str(), rc), ("0\n1\n", 0), "{err}");
    let (out, err, rc) = run("for ((i=0;i<3;i++))\ndo echo $i\ndone");
    assert_eq!((out.as_str(), rc), ("0\n1\n2\n", 0), "{err}");
}

/// The clause is an arithmetic expression, so every operator `arith` knows is
/// clause data: compound assignment, pre-increment, plain assignment, a `$(…)`
/// (whose inner `;` is not a clause cut), a parenthesised init, a shift, and an
/// empty init with an unset variable reading 0. bash and fdshell agree on all
/// of them (measured).
#[test]
fn c_style_for_clause_shapes_match_bash() {
    for (script, want) in [
        ("for ((i=0;i<3;i+=2)); do echo $i; done", "0\n2\n"),
        ("for ((i=0;i<3;++i)); do echo $i; done", "0\n1\n2\n"),
        ("for ((i=0;i<3;i=i+1)); do echo $i; done", "0\n1\n2\n"),
        ("for ((i=0;i<$(echo 3);i++)); do echo $i; done", "0\n1\n2\n"),
        ("for ((i=(0);i<2;i++)); do echo $i; done", "0\n1\n"),
        ("for ((i=0;i<(1<<2);i++)); do echo $i; done", "0\n1\n2\n3\n"),
        // An empty init leaves `i` unset, so the first body prints an empty
        // line and the step's `i++` starts from 0 (bash's `~1~2`).
        ("for ((1;i<3;i++)); do echo $i; done", "\n1\n2\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: {err}");
    }
}

/// A step spaced away from its operand is still the step, so the loop advances
/// and terminates exactly like bash's `0 1` rc 0 — the task **#395** shape, on
/// the `do … done` and the `{ …; }` (task **#394**) body spellings and for the
/// spaced prefix `++ i` too. Whitespace cannot separate an operand from its
/// `++`/`--`: the postfix join is decided from the token stream and the prefix
/// one by a whitespace-skipping lookahead.
///
/// Every row runs under [`run_bounded`]: a step that loses its side effect makes
/// these loops infinite, so a regression must surface as that helper's diagnostic
/// panic and not as a bare timeout. The `i --` step is **not** a pin —
/// `for ((i=0;i<2;i --))` is infinite in bash as well (measured), so only a
/// `break`-bounded body could test that spelling.
#[test]
fn c_style_for_a_spaced_step_matches_bash() {
    for script in [
        "for ((i=0;i<2;i ++)); do echo $i; done",
        "for ((i = 0 ; i < 2 ; i ++)) { echo $i; }",
        "for ((i=0;i<2;++ i)); do echo $i; done",
        "for ((i = 0 ; i < 2 ; ++ i)) { echo $i; }",
    ] {
        let (out, err, rc) = run_bounded(script);
        assert_eq!((out.as_str(), rc), ("0\n1\n", 0), "{script}: {err}");
    }
}

/// The comma operator lives inside one clause: bash's `for ((i=1,j=2;i<3;i++))`
/// binds both vars and steps only `i`, so the pairs are `1 2` and `2 2` — the
/// measured second line, not `2 3`.
#[test]
fn c_style_for_comma_init_binds_both_vars() {
    let (out, err, rc) = run("for ((i=1,j=2;i<3;i++)); do echo \"$i $j\"; done");
    assert_eq!((out.as_str(), rc), ("1 2\n2 2\n", 0), "{err}");
}

/// An empty condition is true and an empty step is a no-op, so the loop is
/// infinite until its body breaks: bash prints `x`, and so does the empty
/// region's spaced spelling. Both pins are bounded (a dropped `break` here is
/// the hang this task's risk section names).
#[test]
fn c_style_for_empty_clauses_need_a_break() {
    for script in [
        "for ((;;)); do echo x; break; done",
        "for (( ; ; )) ; do echo x; break; done",
    ] {
        let (out, err, rc) = run_bounded(script);
        assert_eq!((out.as_str(), rc), ("x\n", 0), "{script}: {err}");
    }
    // `for ((i=0;;))` prints its own init value, `for ((;i<2;))` its body word.
    let (out, err, rc) = run_bounded("for ((i=0;;)); do echo $i; break; done");
    assert_eq!((out.as_str(), rc), ("0\n", 0), "{err}");
    let (out, err, rc) = run_bounded("for ((;i<2;)); do echo a; break; done");
    assert_eq!((out.as_str(), rc), ("a\n", 0), "{err}");
}

/// The status rules of task #164, in bash's measured triple: a body that never
/// ran leaves 0 (after a `false`), the body's last command is the status, and a
/// `break` leaves its own 0.
#[test]
fn c_style_for_status_rules_match_bash() {
    let (out, err, rc) = run("false; for ((i=0;i<0;i++)); do :; done; echo $?");
    assert_eq!((out.as_str(), rc), ("0\n", 0), "{err}");
    let (out, err, rc) = run("for ((i=0;i<3;i++)); do false; done; echo $?");
    assert_eq!((out.as_str(), rc), ("1\n", 0), "{err}");
    let (out, err, rc) = run("for ((i=0;i<2;i++)); do echo $i; break; done; echo $?");
    assert_eq!((out.as_str(), rc), ("0\n0\n", 0), "{err}");
    // The loop's own status is the last thing it reported, so a statement after
    // it is the shell's rc (`echo rc=$?` after the loop reads 0, bash parity).
    let (out, err, rc) = run("for ((i=0;i<0;i++)); do echo body; done; echo rc=$?");
    assert_eq!((out.as_str(), rc), ("rc=0\n", 0), "{err}");
}

/// The clauses run **in-process**, like the `((expr))` command, so the loop var
/// is an ordinary shell variable that survives the loop (bash: `3 2 1` then
/// `i=0`, the value the last step left behind).
#[test]
fn c_style_for_loop_var_survives_the_loop() {
    let (out, err, rc) = run("for ((i=3;i>0;i--)); do echo $i; done; echo i=$i");
    assert_eq!((out.as_str(), rc), ("3\n2\n1\ni=0\n", 0), "{err}");
}

/// Body control flow: `break` skips the step, `continue` runs it and re-tests
/// the condition, and a nested `break 2` leaves both loops (bash's three
/// measured shapes). Every pin can hang when the fix regresses, so all run
/// under the 5 s bound.
#[test]
fn c_style_for_body_control_flow() {
    let (out, err, rc) = run_bounded("for ((i=0;i<2;i++)); do echo a; break; done; echo rc=$?");
    assert_eq!((out.as_str(), rc), ("a\nrc=0\n", 0), "{err}");
    let (out, err, rc) =
        run_bounded("for ((i=0;i<2;i++)); do continue; echo never; done; echo done");
    assert_eq!((out.as_str(), rc), ("done\n", 0), "{err}");
    let (out, err, rc) = run_bounded(
        "for ((i=0;i<2;i++)); do for ((j=0;j<2;j++)); do break 2; done; done; echo rc=$?",
    );
    assert_eq!((out.as_str(), rc), ("rc=0\n", 0), "{err}");
    let (out, err, rc) = run_bounded(
        "for ((i=0;i<2;i++)); do for ((j=0;j<2;j++)); do [ \"$j\" = 1 ] && break 2; echo \"$i$j\"; done; done",
    );
    assert_eq!((out.as_str(), rc), ("00\n", 0), "{err}");
}

/// The arithmetic `for` is a keyword block, so it is a pipeline **stage** in
/// both directions (task #292's block stage). bash `0 1` for each; the fork of
/// a stage means the loop var dies with it, as bash's subshell stage does.
#[test]
fn c_style_for_is_a_pipeline_stage() {
    let (out, err, rc) = run("for ((i=0;i<2;i++)) do echo $i; done | cat");
    assert_eq!((out.as_str(), rc), ("0\n1\n", 0), "{err}");
    let (out, err, rc) = run("echo a | for ((i=0;i<2;i++)); do echo $i; done");
    assert_eq!((out.as_str(), rc), ("0\n1\n", 0), "{err}");
}

/// `&&`/`||` hand their part to this parser (task #232's mid-run span):
/// `true && for ((…)) …` and `false || for ((…)) …` both run the loop. bash's
/// `false || …` prints `y` twice, one per iteration — the same, measured.
#[test]
fn c_style_for_midrun_after_and_or() {
    let (out, err, rc) = run("true && for ((i=0;i<2;i++)); do echo $i; done");
    assert_eq!((out.as_str(), rc), ("0\n1\n", 0), "{err}");
    let (out, err, rc) = run("false || for ((i=0;i<2;i++)); do echo y; done");
    assert_eq!((out.as_str(), rc), ("y\ny\n", 0), "{err}");
}

/// A here-doc written in the body is re-read **per iteration** (bash prints the
/// body twice), in the single-line spelling (the bodies sit past `done`, so
/// `part_text` appends them) and in the multi-line one (the verbatim text).
#[test]
fn c_style_for_heredoc_body_repeats_per_iteration() {
    let (out, err, rc) = run("for ((i=0;i<2;i++)); do cat <<E; done\nbody\nE");
    assert_eq!((out.as_str(), rc), ("body\nbody\n", 0), "{err}");
    let (out, err, rc) = run("for ((i=0;i<2;i++)); do\ncat <<E\nbody\nE\ndone");
    assert_eq!((out.as_str(), rc), ("body\nbody\n", 0), "{err}");
}

/// In a `{ …; }` group with a redirection on the group, the loop's output is
/// what lands in the file (bash: 2 lines). The redirection written after the
/// block's own `done` is the whole block's too, since task **#298** attached it
/// (the word form behaves identically, so both `for` forms share the rule).
#[test]
fn c_style_for_in_a_group_with_a_redirect() {
    let dir = scratch("cstyle-group");
    let file = dir.join("out").to_str().unwrap().to_string();
    let (out, err, rc) = run(&format!(
        "{{ for ((i=0;i<2;i++)); do echo $i; done; }} > {file}; wc -l < {file}"
    ));
    assert_eq!((out.as_str(), rc), ("2\n", 0), "{err}");
    // The block's own trailing redirect: the same two lines go into the file.
    let (out, err, rc) = run(&format!(
        "for ((i=0;i<2;i++)); do echo $i; done > {file}; wc -l < {file}"
    ));
    assert_eq!((out.as_str(), rc), ("2\n", 0), "{err}");
}

/// The gap between the region and the body keyword is a **run** of list
/// terminators: at most one real `;` byte, then any run of newlines (task
/// **#400**). Every row measured against `bash -c` (5.3.9) — bash runs them all
/// at rc 0, and so does fdshell. The `{ …; }` row is task **#394**'s body shape
/// behind the same run: one rule answers both bodies. The last four rows are task
/// **#518**'s comment row in the same gap — bash runs it too, so the run's
/// terminator set is *not* the whole rule (the byte rule owns the comment arm);
/// both body spellings and the glued head are pinned here.
#[test]
fn c_style_for_a_terminator_run_before_the_body_matches_bash() {
    for (script, want) in [
        ("for ((i=0;i<2;i++)) ;\ndo echo a; done", "a\na\n"),
        ("for ((i=0;i<2;i++))\n\ndo echo a; done", "a\na\n"),
        ("for ((i=0;i<2;i++)) ;\n\ndo echo a; done", "a\na\n"),
        ("for ((i=0;i<2;i++)) ;\n{ echo a; }", "a\na\n"),
        ("for ((i=0;i<2;i++)) ;\n# c\ndo echo a; done", "a\na\n"),
        ("for ((i=0;i<2;i++)) ;\n# c\n{ echo a; }", "a\na\n"),
        ("for ((i=0;i<2;i++))\n# c\n{ echo a; }", "a\na\n"),
        ("for((i=0;i<2;i++)) ;\n# c\n{ echo a; }", "a\na\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: {err}");
    }
}

/// The same `\`+newline join as the word-form pin above
/// (`a_line_continuation_join_at_the_word_for_gap_matches_bash`, task #570):
/// bash joins the row before tokenization, so the head is the plain one-`;`
/// spelling this test's rows above already accept. Measured against `bash -c`
/// (5.3.9) at rc 0. The no-`;` row is the control that needs no join (the
/// arithmetic `for` gap is a newline run on its own, task #400). The last two
/// rows are bash's rc-2 class, fdshell rc 1: a second `;` and the `&`.
#[test]
fn a_line_continuation_join_at_the_c_style_for_gap_matches_bash() {
    for (script, want) in [
        ("for ((i=0;i<2;i++)) ;\\\ndo echo a; done", "a\na\n"),
        ("for ((i=0;i<2;i++));\\\ndo echo a; done", "a\na\n"),
        ("for ((i=0;i<2;i++)) ;\\\n do echo a; done", "a\na\n"),
        ("for ((i=0;i<2;i++)) ;\\\n\ndo echo a; done", "a\na\n"),
        ("for ((i=0;i<2;i++)) ;\\\n# c\ndo echo a; done", "a\na\n"),
        ("for ((i=0;i<2;i++)) \\\ndo echo a; done", "a\na\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!(
            (out.as_str(), rc),
            (want, 0),
            "{script}: bash parity: {err}"
        );
    }
    for script in [
        "for ((i=0;i<2;i++)) ;\\\n; do echo a; done",
        "for ((i=0;i<2;i++)) ;\\\n& do echo a; done",
    ] {
        let (out, _, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("", 1), "{script}: bash rc 2");
    }
}

/// Every spelling of the gap comment row, each measured against `bash -c` (5.3.9,
/// which runs every row here at rc 0): the comment on the head's own row, a glued
/// `#`, two comment rows, a quote / backtick / brace **inside** the comment text,
/// the `;` and the comment sharing a row, and the loop written inside an `if`. The
/// comment text that hides a brace is the row that needs the brace search to be
/// comment-aware, since a byte scanner must not read a brace written in comment text
/// as the body's opener (LESSONS); its definer twin `f()` + `# c {` + `{ echo a; }` +
/// `f` shares that one helper and is pinned at
/// `brace/tests.rs::a_comment_row_hides_a_brace_written_in_its_text`. The `echo tail`
/// row shows the loop is still one statement to the parser. The cond-prefixed family
/// is bash parity too, pinned in the test below (task **#560** closed the divergence
/// task **#518** pinned there).
#[test]
fn c_style_for_every_spelling_of_a_gap_comment_matches_bash() {
    for (script, want) in [
        ("for ((i=0;i<2;i++)) # c\n{ echo a; }", "a\na\n"),
        ("for ((i=0;i<2;i++))# c\n{ echo a; }", "a\na\n"),
        ("for ((i=0;i<2;i++)) ;\n# c\n# d\n{ echo a; }", "a\na\n"),
        ("for ((i=0;i<2;i++)) ;\n# \"c\n{ echo a; }", "a\na\n"),
        ("for ((i=0;i<2;i++)) ;\n# `c\n{ echo a; }", "a\na\n"),
        ("for ((i=0;i<2;i++)) ;\n# c {\n{ echo a; }", "a\na\n"),
        ("for ((i=0;i<2;i++)) ; # c\n{ echo a; }", "a\na\n"),
        (
            "for ((i=0;i<2;i++)) ;\n# c\n{ echo a; }\necho tail",
            "a\na\ntail\n",
        ),
        (
            "if true; then\nfor ((i=0;i<2;i++)) ;\n# c\n{ echo a; }\nfi",
            "a\na\n",
        ),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: {err}");
    }
}

/// The cond-prefixed family is **bash parity** (task **#560** closed the divergence
/// task **#518** pinned here): bash runs `true && for ((…)) ;` + `{ …; }` — with and
/// without a comment row in the gap — as `a a` at rc 0 (measured, bash 5.3.9), and so
/// does fdshell now. The byte rule claims a cond run through the run gate's cond arm
/// (the run's tail after its last `&&` / `||` is the head, the run-tail rule read at
/// the run's end), and the cond parse needs **no** comment arm of its own: the
/// tokenizer's comment drop serves both paths, so the tail walk gets the same
/// comment-token-free list either way (probe evidence recorded at LESSONS). Proof it
/// is the cond path and not the comment, kept from task **#518**'s pin: the row with
/// **no** comment at all was already the divergence on `master` before the comment
/// arm existed. The `echo tail` row shows the loop is still one statement to the
/// parser, and the `false &&` row is bash's short-circuit (only `echo tail` runs).
/// The last two rows keep diverging, pinned at fdshell's measured value naming
/// bash's.
#[test]
fn c_style_for_a_gap_comment_in_a_cond_list_is_bash_parity() {
    for (script, want) in [
        ("true && for ((i=0;i<2;i++)) ;\n{ echo a; }", "a\na\n"),
        ("true && for ((i=0;i<2;i++)) ;\n# c\n{ echo a; }", "a\na\n"),
        (
            "true && for ((i=0;i<2;i++)) ;\n# c {\n{ echo a; }",
            "a\na\n",
        ),
        (
            "true && for ((i=0;i<2;i++)) ;\n# c\n# d\n{ echo a; }",
            "a\na\n",
        ),
        ("true && for((i=0;i<2;i++)) ;\n# c\n{ echo a; }", "a\na\n"),
        (
            "true && true && for ((i=0;i<2;i++)) ;\n{ echo a; }",
            "a\na\n",
        ),
        (
            "true && for ((i=0;i<2;i++)) ;\n{ echo a; }\necho tail",
            "a\na\ntail\n",
        ),
        (
            "false && for ((i=0;i<2;i++)) ;\n{ echo a; }\necho tail",
            "tail\n",
        ),
        (
            "true && for ((i=0;i<2;i++)) ;\n{ echo a; } && echo b",
            "a\na\nb\n",
        ),
        (
            "if true; then\ntrue && for ((i=0;i<2;i++)) ;\n# c\n{ echo a; }\nfi",
            "a\na\n",
        ),
        (
            "true && for ((i=0;i<2;i++)) ;\n{ echo a; } &\nwait",
            "a\na\n",
        ),
        ("false || for ((i=0;i<2;i++)) ;\n{ echo a; }", "a\na\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: {err}");
    }
    // Everything bash rejects here, fdshell rejects too (bash rc 2, fdshell rc 1 —
    // the repo-wide parse-error convention), including the comment-**before**-`;`
    // row that task **#518**'s `;`-slot order keeps rejecting and the same rc-2
    // family one cond operator in from the statement-path pins.
    for script in [
        "true && for ((i=0;i<2;i++)) ;\n# c\n; { echo a; }",
        "true && for ((i=0;i<2;i++)) ;\n\"#\"\n{ echo a; }",
        "true && for ((i=0;i<2;i++)) ;\nx# c\n{ echo a; }",
        "true && for ((i=0;i<2;i++)) ;\n#c { echo a; }",
        "true && for ((i=0;i<2;i++)) ; ; { echo a; }",
        "true && for ((i=0;i<2;i++)) ;; do echo a; done",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("", 1), "{script}: {err}");
        assert!(err.contains("parse error"), "{script}: {err}");
    }
    // The pipeline row prints the body — `a a`, bash's value — and then reports the
    // group layer's inherited pipe-behind-the-body error (measured, bash 5.3.9 runs
    // it at rc 0 on the same output; LESSONS: "The arithmetic `for` is a second
    // raw-byte keyword"). Pin it, do not fix it here.
    let (out, err, rc) = run("true && for ((i=0;i<2;i++)) ;\n{ echo a; } | cat");
    assert_eq!((out.as_str(), rc), ("a\na\n", 1), "{err}");
    assert!(err.contains("parse error"), "{err}");
    // The `true ||` row keeps diverging exactly as it did on `master`: fdshell runs
    // the loop's body once (`a` rc 0) where bash skips the right side of the
    // operator entirely and prints nothing (both rc 0) — pinned at fdshell's
    // measured value naming bash's.
    let (out, err, rc) = run("true || for ((i=0;i<2;i++)) ;\n{ echo a; }");
    assert_eq!((out.as_str(), rc), ("a\n", 0), "{err}; bash prints nothing");
}

/// Everything bash rejects, fdshell rejects too (bash rc 2, fdshell rc 1 — the
/// repo-wide parse-error convention): a clause count that is not three, a word
/// between `))` and `do`, a redirection there, the `;;`/`; ;` spellings, a pipe,
/// and an empty `do` body. Nothing runs, so stdout stays empty. The last five rows
/// are task **#518**'s comment spellings that are *not* a comment row — the
/// comment-**before**-the-`;` row (the byte rule's slot order is what keeps it
/// rejecting), a **quoted** `"#"` row, an escaped `\#`, a `#` glued to a word, and a
/// comment that swallows the body's brace. Each is pinned with bash's measured rc 2
/// beside it.
#[test]
fn c_style_for_rejects_bash_rejects() {
    for script in [
        "for ((i=0))",
        "for ((i=0;i<2))",
        "for ((i=0;))",
        "for ((i=0;i<2;i++;))",
        "for (( in 1 2 ))",
        "for ((i=0\ni<2\ni++)); do echo a; break; done",
        "for ((i=0;i<2;i++))x; do :; done",
        "for ((i=0;i<2;i++)) 2>/dev/null; do :; done",
        "for ((i=0;i<2;i++)) > /dev/null; do :; done",
        "for ((i=0;i<2;i++)) ;; do :; done",
        "for ((i=0;i<2;i++)) ; ; do :; done",
        "for ((i=0;i<2;i++)) | cat",
        "for ((i=0;i<2;i++)); do; done",
        "for ((i=0;i<2;i++))\n; do :; done",
        "for ((i=0;i<2;i++))\n\n; do :; done",
        "for ((i=0;i<2;i++)) ;\n; do :; done",
        "for ((i=0;i<2;i++)) & do :; done",
        "for ((i=0;i<2;i++)) ;& do :; done",
        "for ((i=0;i<2;i++))\n# c\n; { echo a; }",
        "for ((i=0;i<2;i++)) ;\n\"#\"\n{ echo a; }",
        "for ((i=0;i<2;i++)) ;\n\\#c\n{ echo a; }",
        "for ((i=0;i<2;i++)) ;\nx# c\n{ echo a; }",
        "for ((i=0;i<2;i++)) ;\n#c { echo a; }",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("", 1), "{script}: {err}");
        assert!(err.contains("parse error"), "{script}: {err}");
    }
}

/// `<<` inside the region is the shift operator, so it claims no here-doc body:
/// the region is opaque to the heredoc layer (the statement path detects the
/// arithmetic `for` before `heredoc::layout` counts its specs). bash prints the
/// body once per iteration; so does fdshell.
#[test]
fn c_style_for_shift_in_the_region_is_not_a_heredoc() {
    let (out, err, rc) = run("for ((i=0;i<(1<<2);i++)); do cat <<B; done\nbody\nB");
    assert_eq!((out.as_str(), rc), ("body\nbody\nbody\nbody\n", 0), "{err}");
}

/// The heredoc-spec asymmetry the plan predicted for the **stage** path (the
/// stage's spec share is counted before the arithmetic `for` is detected, so a
/// `<<` hidden in the region could desync it) measured as **bash parity**: the
/// stage prints the body once per iteration, exactly like bash and like the
/// statement-path pin above. Pinned as the parity it is, so a future spec-cursor
/// change shows up here.
#[test]
fn c_style_for_a_stage_with_a_shift_and_a_heredoc_is_bash_parity() {
    let (out, err, rc) = run("echo a | for ((i=0;i<(1<<2);i++)); do cat <<B; done\nbody\nB");
    assert_eq!((out.as_str(), rc), ("body\nbody\nbody\nbody\n", 0), "{err}");
}

/// The glued `for((…))` form is **bash parity** now (task **#396**, the
/// reserved-word boundary): the `(` ends the keyword word at both
/// granularity levels, the tokenizer splits `for` off the region, and the
/// spaced form's machinery runs the loop — `0 1 2` at rc 0, exactly like bash.
/// The `{ …; }` body that used to sit in this test is implemented — task
/// **#394**, pinned in the section below.
#[test]
fn c_style_for_the_glued_form_is_bash_parity() {
    let (out, err, rc) = run("for((i=0;i<3;i++));do echo $i;done");
    assert_eq!((out.as_str(), rc), ("0\n1\n2\n", 0), "{err}");
}

/// Task **#396**'s family, each row measured against bash 5.3.9: once the
/// keyword word ends at the metacharacter, every glued spelling lands on the
/// spaced machinery — the glued `do`, the `{ …; }` body of task **#394** behind
/// a glued head, the empty-clause loop, a glued loop as a pipeline stage and
/// behind a cond operator. All parity.
#[test]
fn glued_arith_for_shapes_run_the_loop_like_bash() {
    for (script, want) in [
        ("for((i=0;i<3;i++))do echo $i;done", "0\n1\n2\n"),
        ("for((i=0;i<2;i++)) { echo $i; }", "0\n1\n"),
        ("for((;;)){ echo z; break; }", "z\n"),
        ("echo x | for((i=0;i<2;i++));do echo $i;done", "0\n1\n"),
        ("true && for((i=0;i<2;i++));do echo $i;done", "0\n1\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: {err}");
    }
}

/// The glued arith-condition keywords (task **#396**): `if((expr))`,
/// `while((expr))` and `until((expr))` split at the `(` and the condition is
/// the `((expr))` command, already implemented. All three rows are bash parity
/// now: the `while` row prints its two body lines and exits with its **body's**
/// last status (task #164's rule), exactly as bash's does.
#[test]
fn glued_arith_conditions_land_on_the_arith_command_rule() {
    let (out, err, rc) = run("x=1; if((x));then echo y;fi");
    assert_eq!((out.as_str(), rc), ("y\n", 0), "{err}");
    let (out, err, rc) = run("i=0; while((i<2));do echo w; i=$((i+1)); done");
    assert_eq!((out.as_str(), rc), ("w\nw\n", 0), "{err}");
    let (out, err, rc) = run("until((0));do echo u;break;done");
    assert_eq!((out.as_str(), rc), ("u\n", 0), "{err}");
}

/// A glued `for` whose region holds a `<<`-shaped byte inside a real here-doc
/// line: the statement path detects the arithmetic `for` before
/// `heredoc::layout` counts its specs (the spaced pin
/// [`c_style_for_shift_in_the_region_is_not_a_heredoc`]'s glued twin), and the
/// body prints once — bash parity.
#[test]
fn glued_arith_for_with_a_heredoc_line_runs_the_loop() {
    let (out, err, rc) = run("for((i=0;i<1;i++));do cat <<B; done\nbody\nB");
    assert_eq!((out.as_str(), rc), ("body\n", 0), "{err}");
}

/// `set -u` does not stop the clauses (task **#170** owns nounset in
/// arithmetic): the loop runs `0 1` at rc 0, bash parity, because the init
/// clause binds the loop var before the condition reads it.
#[test]
fn c_style_for_ignores_set_u_like_arith() {
    let (out, err, rc) = run("set -u; for ((i=0;i<2;i++)) do echo $i; done; echo rc=$?");
    assert_eq!((out.as_str(), rc), ("0\n1\nrc=0\n", 0), "{err}");
}

/// A clause that is not a valid arithmetic expression stops the loop with rc 1
/// and prints no body, as bash's does: the init's `$(false)` splices to an empty
/// operand, and `i<` has no right operand. fdshell's message is its own
/// (arithmetic syntax error), and the statement aborts — the `((expr))`
/// command's rule, not bash's "report and continue".
#[test]
fn c_style_for_arith_clause_error_stops_the_loop_like_bash() {
    for script in [
        "for ((i=$(false);i<1;i++)); do echo a; done",
        "for ((i=0;i<;i++)); do echo a; done",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("", 1), "{script}: bash rc 1");
        assert!(
            err.contains("arithmetic expression has a syntax error"),
            "{script}: {err}"
        );
    }
}

/// A `#` inside a clause is data to the byte scan, so the region stays closed
/// across the comment and the newline; the step's own arithmetic then fails
/// exactly where bash's does — the body prints once, the step errors, rc 1
/// (bash 5.3.9: `0` then `((: i++ # c~: arithmetic syntax error`).
#[test]
fn c_style_for_comment_in_a_clause_is_bash_parity() {
    let (out, err, rc) = run("for ((i=0;i<2;i++ # c\n)) ; do echo $i; done");
    assert_eq!((out.as_str(), rc), ("0\n", 1), "{err}");
    let (out, err, rc) = run_bounded("for ((i=0;i<2;i++ # c\n)) ; do echo $i; break; done");
    assert_eq!((out.as_str(), rc), ("0\n", 0), "{err}");
}

/// The nesting forms: a command substitution captures the loop's stdout, `time`
/// reports it, and an `if` condition, a `case` arm and a `while` body each run
/// it as a statement (bash's measured outputs).
#[test]
fn c_style_for_nesting_forms_match_bash() {
    let (out, err, rc) = run("x=$(for ((i=0;i<2;i++)); do echo $i; done); echo \"cap=$x\"");
    assert_eq!((out.as_str(), rc), ("cap=0\n1\n", 0), "{err}");
    let (out, err, rc) = run("if for ((i=0;i<2;i++)); do echo $i; done; then echo ok; fi");
    assert_eq!((out.as_str(), rc), ("0\n1\nok\n", 0), "{err}");
    let (out, err, rc) = run("case x in x) for ((i=0;i<2;i++)); do echo $i; done;; esac");
    assert_eq!((out.as_str(), rc), ("0\n1\n", 0), "{err}");
    let (out, err, rc) =
        run_bounded("while false; do :; done; for ((i=0;i<2;i++)); do echo $i; done");
    assert_eq!((out.as_str(), rc), ("0\n1\n", 0), "{err}");
    let (out, err, rc) = run("time for ((i=0;i<2;i++)); do echo $i; done");
    assert_eq!((out.as_str(), rc), ("0\n1\n", 0), "{err}");
}

/// A function body runs the loop and a `return` in it leaves the function with
/// the returned status (bash: `0` then `rc=3`, the body's `echo after` never
/// printed).
#[test]
fn c_style_for_in_a_function_body_returns() {
    let (out, err, rc) =
        run("f() { for ((i=0;i<2;i++)); do echo $i; return 3; done; echo after; }; f; echo rc=$?");
    assert_eq!((out.as_str(), rc), ("0\nrc=3\n", 0), "{err}");
}

/// errexit stops the shell on the body's failure, as bash's does (rc 1, no
/// output); the arithmetic `for` propagates the `Exit` control like every other
/// loop.
#[test]
fn c_style_for_under_errexit_exits_the_shell() {
    let (out, err, rc) = run("set -e; for ((i=0;i<2;i++)); do false; done; echo tail");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
}

/// A `${…}` expansion inside a clause is spliced by the arithmetic
/// pre-expansion pass (task **#397** landed: a closed region is rebuilt as the
/// tokenizer's word and run through the word path's non-split substitution
/// entry, with `region_scan/brace.rs` as the shared scanner), so every
/// arithmetic surface — the `((expr))` command, `$((…))`, `let` and this loop —
/// answers bash: the loop runs `0 1` rc 0 (measured 2026-11-02).
#[test]
fn c_style_for_a_braced_expansion_in_a_clause_matches_bash() {
    let (out, err, rc) = run("n=2; for ((i=0;i<${n:-2};i++)); do echo $i; done");
    assert_eq!((out.as_str(), rc), ("0\n1\n", 0), "{err}");
}

/// Task **#306**: a `for` **word list** is read as words, so a keyword-shaped
/// word of it never ends the block's span. The reported form is the first row:
/// `for i in done; do echo x; break; done; echo after` prints `x`/`after` at
/// rc 0, where `master` answered `expected 'do'` (rc 1) — the span scan scored
/// the list's `done` as the block's closer, so the block text stopped before
/// its own `do`. Every expectation below is bash 5.3.9's own output, measured
/// on this machine: the closer-shaped list words (`done`, `fi`, `esac`), the
/// opener-shaped ones (`then`, `do`), the brace words (`for i in { 1 2` is the
/// three words `{`, `1`, `2`; a lone `}` is a word), the nested shapes (a `for`
/// inside a `while`/`if`/`for`/`case` body, a pipeline stage, a cond part — the
/// enclosing block's list is a list too), the block tails (`&& echo y`, `| cat`,
/// a trailing comment, `&`), the newline spelling, the multi-line block, a
/// function body, and the redirect written on the closing keyword.
///
/// Every row runs under [`run_bounded`]: a closer rule that stops scoring can
/// leave a loop body unterminated, so a regression must surface as that helper's
/// diagnostic panic and never as a bare timeout. The `case` **pattern** list is
/// the opposite place (`esac` terminates it, so `case x in esac` is a complete
/// `case`), and its closer-shaped-word rows are pinned by
/// `tests/heredoc.rs::closer_shaped_case_word_list_words_reach_the_real_closer`
/// and `tests/cond_blocks.rs::a_closer_shaped_case_pattern_list_word_is_a_word`.
#[test]
fn for_list_words_including_keyword_shaped_ones_are_plain_words() {
    for (script, want) in [
        (
            "for i in done; do echo x; break; done; echo after",
            "x\nafter\n",
        ),
        ("for i in done; do echo \"$i\"; done", "done\n"),
        ("for i in fi; do echo \"$i\"; done", "fi\n"),
        ("for i in esac; do echo \"$i\"; done", "esac\n"),
        ("for i in done done; do echo \"$i\"; break; done", "done\n"),
        ("for i in a done b; do echo \"$i\"; done", "a\ndone\nb\n"),
        ("for i in then; do echo \"$i\"; done", "then\n"),
        ("for i in do; do echo \"$i\"; break; done", "do\n"),
        (
            "while :; do for i in done; do echo \"$i\"; break; done; break; done",
            "done\n",
        ),
        (
            "if :; then for i in fi; do echo \"$i\"; break; done; fi",
            "fi\n",
        ),
        (
            "for i in done; do for j in done; do echo \"$j\"; break; done; break; done",
            "done\n",
        ),
        (
            "case x in x) for i in done; do echo \"$i\"; break; done ;; esac",
            "done\n",
        ),
        (
            "echo a | for i in done; do echo \"$i\"; break; done",
            "done\n",
        ),
        (
            "true && for i in done; do echo \"$i\"; break; done",
            "done\n",
        ),
        ("for i in done\n do echo \"$i\"; done", "done\n"),
        ("for i in done\ndo echo \"$i\"\ndone", "done\n"),
        ("for i in { 1 2; do echo \"$i\"; done", "{\n1\n2\n"),
        (
            "for i in }; do echo x; break; done; echo after",
            "x\nafter\n",
        ),
        ("for i in done; do echo x; break; done && echo y", "x\ny\n"),
        ("for i in done; do echo x; break; done | cat", "x\n"),
        ("for i in done; do echo x; break; done # c && echo y", "x\n"),
        ("for i in done; do echo x; break; done &", "x\n"),
        (
            "for i in done; do echo a; break; done && for j in fi; do echo b; break; done",
            "a\nb\n",
        ),
        ("f() { for i in done; do echo \"$i\"; done }; f", "done\n"),
        (
            "until :; do for i in done; do echo \"$i\"; break; done; break; done",
            "",
        ),
    ] {
        let (out, err, rc) = run_bounded(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: stderr={err}");
    }
    // The block's redirect sits on the closing keyword, and the file carries the
    // list word the loop iterated (the `{ …; } > f` twin lives in
    // `tests/block_redirect.rs`).
    let dir = scratch("forlist");
    let (out, err, rc) = run_bounded(&format!(
        "for i in done; do echo \"$i\"; done > {}/ff",
        dir.display()
    ));
    assert_eq!((out.as_str(), rc), ("", 0), "stderr={err}");
    assert_eq!(
        std::fs::read(dir.join("ff")).unwrap(),
        b"done\n".to_vec(),
        "the list word is the loop's only iteration"
    );
}

/// Task #310 at the **pipeline stage** granularity: the stage arm reuses
/// `segment::block::midrun::span_end` verbatim, so a `case` written as a stage is
/// skipped whole inside the pipeline and its **match word** is a word there too —
/// `echo a | case esac in *) echo p;; esac` prints `p` at rc 0 (bash 5.3.9
/// measured; fdshell reported `stray ';;'`, rc 1, because the stage's span ended
/// at the match word).
#[test]
fn a_closer_shaped_case_match_word_is_a_word_in_a_pipeline_stage() {
    let (out, err, rc) = run_bounded("echo a | case esac in *) echo p;; esac");
    assert_eq!((out.as_str(), rc), ("p\n", 0), "stderr={err}");
}

/// Task #405: bash requires a **separator** after a keyword block's closing
/// keyword, so a word written there is its syntax error (rc 2) and nothing of the
/// script runs; fdshell reports its own message at the house rc 1 — the
/// keyword-block twin of the group's `group: unexpected word after '}'`, and the
/// rule `parse/block_tail/word.rs` implements for every builder. One row per
/// builder (`while`, `until`, the word-list `for`, the arithmetic `for`), plus the
/// word shapes: bare, quoted both ways, a substitution, an assignment, and a word
/// glued behind a redirection operator. Both columns measured 2026-11-03 against
/// bash 5.3.9 and this build; the `case` and `if` twins are in
/// `tests/block_redirect.rs` and `tests/cond_blocks.rs`.
#[test]
fn a_word_after_the_closing_keyword_is_a_parse_error() {
    for script in [
        "while :; do echo a; break; done x",
        "until :; do echo a; break; done x",
        "for i in a; do echo f; break; done x",
        "for ((i=0;i<1;i++)); do echo g; break; done x",
        "while :; do echo a; break; done \"c\"",
        "while :; do echo a; break; done 'c'",
        "while :; do echo a; break; done $(true)",
        "while :; do echo a; break; done x=y",
        "while :; do echo a; break; done >f x",
        "while :; do echo a; break; done \">\" f",
    ] {
        let (out, err, rc) = run_bounded(script);
        assert_eq!(
            (out.as_str(), rc),
            ("", 1),
            "{script}: stderr={err}, bash rc 2"
        );
        assert!(
            err.contains("must be followed by a separator"),
            "{script}: stderr={err}"
        );
    }
    // The exemption side of the same walk, so the boundary stays visible: a
    // separator/word-break shape behind the closer is the #316/#396 family's and
    // stays accepted (bash rc 2 there, pinned as measured), and so does the bare
    // `&` (owner #352). The `&>` family and the here-doc operators, which used to
    // sit on this list, are arms now — #408 and #409 landed; their rows are in
    // `tests/block_redirect.rs` and `tests/group.rs`, and the unit rows in
    // `parse/block_tail/tests.rs`.
    let (out, err, rc) = run_bounded("while false; do echo a; done (x)");
    assert_eq!((out.as_str(), rc), ("", 0), "stderr={err}, bash rc 2");
}

/// The same shapes keep their **own messages** where bash stops at rc 2 (the
/// rc-1-vs-2 family README pins, task #294's unclosed-construct bullet): the
/// `esac` that closes a `for` is not a closer, so the block reports
/// `expected 'done'`, and an unclosed `for i in done` reports its missing
/// closer — `master` said `expected 'do'` for both, because its span scan had
/// already ended the block at the list word.
///
/// The last four rows are the **seed boundary**: the block scan is seeded with
/// a word list for a `for` opener *only*. A `for`/`while` condition's
/// closer-shaped word is an argument, so the pair keeps its own missing-`then` /
/// missing-`do` report. They are also the `kw_len == FOR_LEN` mutants' pins:
/// seeding every opener would run these rows, and seeding none would break
/// [`for_list_words_including_keyword_shaped_ones_are_plain_words`].
///
/// Task #309's pairing moved two rows out of this list. `for i in esac; …`
/// stays (an `esac` closes no `for`, so the span never closes: rc 1 names the
/// missing `done`), and `if done; then …` leaves: the `if`'s span now reaches
/// its `fi`, so the condition word runs and fails to resolve — pinned as the
/// rc-0 divergence row below, where bash is rc 2 (`done` is a *reserved word*
/// in bash's condition grammar). `case done in esac` (the third
/// closer-shaped list) is at parity now — the pairing closes the block at the
/// real `esac`, part of task **#310** landing for free — and is pinned in
/// `tests/heredoc.rs::closer_shaped_case_word_list_words_reach_the_real_closer`.
#[test]
fn closer_shaped_list_words_keep_the_measured_messages_and_the_seed_is_for_only() {
    for (script, want) in [
        // #309's pairing: the trailing `esac` closes no `for`, so the span
        // never closes and the statement layer names the missing `done` (the
        // same rc-1 unclosed-construct family, bash rc 2).
        (
            "for i in esac; do echo x; break; esac",
            "'for' is missing its closing 'done'",
        ),
        ("for i in done", "'for' is missing its closing 'done'"),
        (
            "for i in done; do echo x",
            "'for' is missing its closing 'done'",
        ),
        // Task #436: the seed keeps the list word's score, and the *last* `done`
        // — the block's own closer in fdshell's model — sits in command position
        // with nothing open, so the preflight names it. bash rc 2 (it stops at the
        // first `done`, which is data for bash); the seed's own pin is above.
        (
            "while done; do echo W; break; done",
            "stray 'done' — it closes no open block",
        ),
    ] {
        let (_out, err, rc) = run_bounded(script);
        assert_eq!(rc, 1, "{script}: stderr={err}");
        assert!(err.contains(want), "{script}: stderr={err}");
    }
    // The `if` row's post-#309 half: with the `if`'s span reaching `fi`, the
    // closer-shaped condition word is an ordinary command, so the condition
    // fails, the body is skipped and the `if` exits 0 with the resolve error on
    // stderr (bash is rc 2, the rc-1-vs-2 reserved-word family).
    let (out, err, code) = run_bounded("if done; then echo T; fi");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
    assert!(err.contains("failed to resolve command path"), "{err}");
}

/// The body granularity of task #492: a loop body is re-scanned, so a
/// line-ending `&&`/`||` inside one joins the list onto the next physical line
/// (POSIX #2.9). Measured 2026-10-30 against bash 5.3.9 and this build; the
/// `while` row is bash parity now (task #164's rule: the loop reports its body's
/// last command — here the `i=1` assignment, not the condition that ended it).
#[test]
fn a_line_ending_on_a_cond_operator_continues_a_loop_body() {
    for (script, want, rc) in [
        ("for i in 1; do false &&\necho b\ndone", "", 1),
        ("for i in 1; do true ||\necho b\ndone", "", 0),
        ("for i in 1; do echo a ||\necho b\ndone", "a\n", 0),
        ("for i in 1; do false &&\necho b\necho c\ndone", "c\n", 0),
        ("while :; do echo a ||\necho b; break; done", "a\n", 0),
        (
            "i=0; while [ $i -eq 0 ]; do echo a ||\necho b; i=1; done",
            "a\n",
            0,
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, rc), "{script}: {err}");
    }
}

// ─────────────────────────────────────────────────────────────────────────
// The arithmetic `for` with a `{ …; }` body (task #394).
//
// bash's `for_action` ends with a compound list, so a group opener written
// behind the region is the loop's body; the parse path is the group's own
// (`parse::group_block`), and every pin below was measured against bash 5.3.9
// (`bash -c`) and `target/debug/fdshell -c`; the doc comment states both sides.
// ─────────────────────────────────────────────────────────────────────────

/// The plain body, and the spellings of the gap between the region and the body:
/// glued (`)){`), after the single separator the tail rule allows (`)); {` and
/// `)) ; {`, both run in bash). bash prints `0 1` at rc 0 for each; so does fdshell.
#[test]
fn c_style_for_a_brace_body_runs_the_loop() {
    for script in [
        "for ((i=0;i<2;i++)) { echo $i; }; echo rc=$?",
        "for ((i=0;i<2;i++)){ echo $i; }; echo rc=$?",
        "for ((i=0;i<2;i++)); { echo $i; }; echo rc=$?",
        "for ((i=0;i<2;i++)) ; { echo $i; }; echo rc=$?",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("0\n1\nrc=0\n", 0), "{script}: {err}");
    }
    // The group's own terminator rule is the group's: no `;` before the `}` inside
    // the body, and bash and fdshell both reject it (`0 1` rc 0 for bash).
    let (out, err, rc) = run("for ((i=0;i<2;i++)) { echo $i;}");
    assert_eq!((out.as_str(), rc), ("0\n1\n", 0), "{err}");
}

/// The body's trailing redirection belongs to the loop, exactly as `done > f`'s does
/// (task #298) — the group's tail rule answers it, glued or spaced. bash and fdshell
/// print only the status line at rc 0 (measured, with the body's output sent to
/// `/dev/null`).
#[test]
fn c_style_for_a_brace_body_takes_its_trailing_redirection() {
    for script in [
        "for ((i=0;i<2;i++)) { echo $i; } > /dev/null; echo rc=$?",
        "for ((i=0;i<2;i++)) { echo $i;}> /dev/null; echo rc=$?",
        "for ((i=0;i<2;i++)) { echo $i; } 2>&1 >/dev/null; echo rc=$?",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("rc=0\n", 0), "{script}: {err}");
    }
}

/// Loop control inside the body works through the group: `break` stops the loop after
/// the first iteration, `continue` runs both, `exit 3` leaves the shell with rc 3, and
/// an assignment in the body is the loop's own (`$1` stays empty). Measured bash
/// parity on every row.
#[test]
fn c_style_for_loop_control_in_a_brace_body_matches_bash() {
    for (script, want) in [
        (
            "for ((i=0;i<2;i++)) { echo $i; break; }; echo rc=$?",
            "0\nrc=0\n",
        ),
        (
            "for ((i=0;i<2;i++)) { echo $i; continue; }; echo rc=$?",
            "0\n1\nrc=0\n",
        ),
        ("for ((i=0;i<2;i++)) { x=$i; }; echo x=$1", "x=\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: {err}");
    }
    let (out, err, rc) = run("for ((i=0;i<2;i++)) { echo $i; exit 3; }; echo rc=$?");
    assert_eq!((out.as_str(), rc), ("0\n", 3), "{err}");
}

/// The body is a compound command, so it nests: inside a function definition, behind
/// a cond operator (the `time [-p]` prefix's transparency, and the `&&` arm's), and
/// with the group as the cond part's last command. Measured bash parity.
#[test]
fn c_style_for_a_brace_body_nests_like_a_group() {
    for (script, want) in [
        (
            "f() { for ((i=0;i<1;i++)) { echo $i; }; }; f; echo rc=$?",
            "0\nrc=0\n",
        ),
        (
            "false || for ((i=0;i<2;i++)) { echo $i; }; echo rc=$?",
            "0\n1\nrc=0\n",
        ),
        (
            "for ((i=0;i<2;i++)) { echo $i; } && echo yes",
            "0\n1\nyes\n",
        ),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: {err}");
    }
}

/// The shapes bash rejects with a syntax error (rc 2) fdshell rejects with its own
/// parse error (rc 1): the two-separator pair after the region, an opener glued to a
/// word, a plain word / subshell / `if` behind the region, a group with no `;` before
/// its `}`, and an empty group. Both sides fail loudly; only the wording and the
/// status differ (measured).
#[test]
fn c_style_for_brace_body_shapes_bash_also_rejects() {
    for script in [
        "for ((i=0;i<2;i++)) ;; { echo a; }",
        "for ((i=0;i<2;i++)) ; ; { echo a; }",
        "for ((i=0;i<2;i++)) {echo a; }",
        "for ((i=0;i<2;i++)) echo hi",
        "for ((i=0;i<2;i++)) ( echo x; )",
        "for ((i=0;i<2;i++)) if true; then echo a; fi",
        "for ((i=0;i<2;i++)) { echo a }",
        "for ((i=0;i<2;i++)) { }",
        "for ((i=0;i<2;i++)) { ; }",
        "for ((i=0;i<2;i++)) \"{ echo a; }\"",
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), ("", 1), "{script}: {err}");
        assert!(err.contains("parse error"), "{script}: {err}");
    }
}

/// A **pipe** behind the body, and the loop behind a pipe: both run in bash (rc 0),
/// and fdshell's divergence for those positions comes from the group layer — a pipe
/// after a group is `unexpected pipe` (#186/#190, pinned in `tests/group.rs`), and
/// the second row's `}` is the lone closer of task #467's rule: it closes no open
/// group, so the stray report answers first and **nothing runs** (house rc 1; bash
/// prints `0` and `rc=0`, measured 2026-11-07 — the divergence stands, only its
/// message is the rule's).
#[test]
fn c_style_for_a_brace_body_at_a_pipeline_boundary_is_a_divergence() {
    let (out, err, rc) = run("for ((i=0;i<2;i++)) { echo $i; } | cat; echo rc=$?");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("unexpected pipe"), "{err}");
    let (out, err, rc) = run("echo x | for ((i=0;i<1;i++)) { echo $i; }; echo rc=$?");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("stray '}' — it closes no open block"), "{err}");
}

/// A here-doc inside the construct, and a trailing `&` on it. The here-doc is the
/// group layer's pinned divergence: bash runs it at rc 0 (with a warning about the
/// delimiter), fdshell reports the group's own parse error. A `}` with a word after
/// it is the group tail's. The trailing `&` is a **different** answer now: the
/// group's background flag is **not** the loop's — a compound's own `&` runs it
/// foreground (task #326, dropped at `parse/for_block/arith/tail.rs`), so
/// `for ((…)) { … } &` loops in the foreground at rc 0 where bash backgrounds it
/// (owner **#352**, measured against bash 5.3.20 on 2026-12-08).
#[test]
fn c_style_for_a_brace_body_with_a_heredoc_or_a_ampersand_is_a_divergence() {
    let (out, err, rc) = run("for ((i=0;i<2;i++)) { cat <<E; }; echo rc=$?");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("group: unexpected word after '}'"), "{err}");
    let (out, err, rc) = run("for ((i=0;i<2;i++)) { echo $i; } &");
    assert_eq!((out.as_str(), rc), ("0\n1\n", 0), "{err}");
}

/// The head on its own line, the body on the next: bash reads the newline after the
/// region as the end of the construct and rejects the `; echo after` line with a
/// syntax error (rc 2), while fdshell reads the whole thing as one construct and runs
/// it (`0 1 after` rc 0). Pinned as measured — the divergence is the newline's, not
/// the brace body's: the same shape with `do … done` is fdshell parity (task #293).
#[test]
fn c_style_for_a_brace_body_on_the_next_line_is_a_divergence() {
    let (out, err, rc) = run("for ((i=0;i<2;i++))\n{ echo $i; }\n; echo after");
    assert_eq!((out.as_str(), rc), ("0\n1\nafter\n", 0), "{err}");
}

/// POSIX #2.9.1 makes the clause's `in word-list` **optional**, and bash reads a
/// clause without it as the positional parameters — the same words `"$@"` expands
/// to. Measured 2026-11-03 against bash 5.3.9 and this build: nothing printed with
/// no positionals (the empty deque is **no word**), `[a] [b]` with two, and the
/// newline spelling of the terminator is the same clause — as is the glued `do`
/// spelling with the `newline_list` left **empty** (task #521: `for i do …` runs at
/// rc 0, one row per parameter, a pipeline body included, and zero iterations
/// through no positionals). `for in; do`, `for fi;`,
/// `for do;` and `for then;` are keyword names in the **name** slot — bash reads
/// them as the name and iterates the parameters (the scan never scores a word
/// behind `for`), and the family is complete: the `done` member, the block's
/// **own** closer, is the name too (task **#522** — the walk starts in the word
/// list), every spelling, the `in` list included. The function-scope row is the
/// parameters of the **call**, not the shell's.
#[test]
fn for_clause_without_in_iterates_the_positional_parameters() {
    for (script, want) in [
        ("for i; do echo x; done", ""),
        (
            "set -- a b; for i; do printf \"[%s]\\n\" \"$i\"; done",
            "[a]\n[b]\n",
        ),
        ("set -- a; for in; do :; done", ""),
        (
            "set -- a; for fi; do printf \"[%s]\\n\" \"$fi\"; done",
            "[a]\n",
        ),
        (
            "set -- a; for do; do printf \"[%s]\\n\" \"$do\"; done",
            "[a]\n",
        ),
        (
            "set -- a; for then; do printf \"[%s]\\n\" \"$then\"; done",
            "[a]\n",
        ),
        (
            "set -- a b; f() { for i; do printf \"[%s]\\n\" \"$i\"; done; }; f c d",
            "[c]\n[d]\n",
        ),
        (
            "set -- a; for i\ndo printf \"[%s]\\n\" \"$i\"; done",
            "[a]\n",
        ),
        ("set -- a b; for i; do :; done; echo rc=$?", "rc=0\n"),
        (
            "set -- a; for i do printf \"[%s]\\n\" \"$i\"; done",
            "[a]\n",
        ),
        (
            "set -- a b; for i do printf \"[%s]\\n\" \"$i\"; done",
            "[a]\n[b]\n",
        ),
        ("set -- ; for i do echo a; done; echo rc=$?", "rc=0\n"),
        (
            "set -- a; for i do printf \"[%s]\\n\" \"$i\" | cat; done",
            "[a]\n",
        ),
        // The family's `done` member (task #522): the block's own closer, read
        // as the name in every spelling — bash's measured parity.
        ("set -- a; for done; do echo \"[$done]\"; done", "[a]\n"),
        ("set -- a; for done do echo \"[$done]\"; done", "[a]\n"),
        (
            "set -- a; for done in a; do echo \"[$done]\"; done",
            "[a]\n",
        ),
        ("set -- a; for done in a; do echo x; done", "x\n"),
        (
            "set -- a b; for done in a b; do printf \"[%s]\\n\" \"$done\"; done",
            "[a]\n[b]\n",
        ),
        (
            "set -- a; for done in a; do echo \"[$done]\"; done; echo rc=$?",
            "[a]\nrc=0\n",
        ),
        (
            "set -- a; for done in a; do for x in 1; do echo \"[$done]\"; done; done",
            "[a]\n",
        ),
        (
            "set -- ; for done in a; do echo x; done; echo rc=$?",
            "x\nrc=0\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
        assert_eq!(err, "", "{script}");
    }
}

/// A nested `case` with an **empty clause list** inside a `for` block is a
/// complete `case`, and the block runs at bash parity (measured 2026-11-12
/// against bash 5.3.9). This is the family task #522's fold of the word-list rule
/// into the plain rule **moves**: the merged arm is the crate's `scores` rule
/// read through
/// the place, live past the block's own list — the walk leaves the list at its
/// first separator and the nested `case` puts it back at the pattern place
/// through the `in` row, where `esac` scores. On the pre-fold arm the nested
/// `case` never closed and the `for` found no closer (a parse error); the fold is
/// the rule, so the rows are its pins. The parse-level twin is
/// `parse/semi/closing/tests.rs::a_nested_case_with_an_empty_clause_list_completes_in_the_words_walk`.
#[test]
fn a_nested_case_with_an_empty_clause_list_inside_a_for_block_runs_at_bash_parity() {
    for (script, want) in [
        (
            "set -- a; for x in a; do case x in esac; echo tail; done",
            "tail\n",
        ),
        (
            "set -- a b; for x in a b; do case x in esac; echo tail; done; echo end",
            "tail\ntail\nend\n",
        ),
        (
            "set -- a; for x in a; do true && case x in esac; echo tail; done",
            "tail\n",
        ),
        (
            "set -- a; for x in a; do { case x in esac; echo tail; }; done",
            "tail\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
        assert_eq!(err, "", "{script}");
    }
}

/// The default list is `"$@"` and nothing else: one word per parameter, verbatim —
/// no IFS split, no pathname expansion (the scratch dir has a one-character file so
/// a glob would have matched), an empty parameter is **one** iteration with an
/// empty word, and the list is fixed when the loop starts, so a body that moves the
/// positionals does not change the walk. Every row measured against bash 5.3.9; the
/// `"$@"` spelling itself is `for_list_dollar_at_iterates_positionals`, and the last
/// row is the other side of the pair task #299 pins green: `for name in; do` is the
/// **empty** list, zero iterations, not the positional default.
#[test]
fn the_default_for_list_is_quoted_dollar_at() {
    let dir = scratch("default-list");
    std::fs::write(dir.join("x"), b"").unwrap();
    for (script, want) in [
        (
            r#"set -- "a b" c; for i; do printf "[%s]\n" "$i"; done"#,
            "[a b]\n[c]\n",
        ),
        (
            r#"set -- "*"; cd PLACEHOLDER; for i; do printf "[%s]\n" "$i"; done"#,
            "[*]\n",
        ),
        (r#"set -- ""; for i; do printf "[%s]\n" "$i"; done"#, "[]\n"),
        (
            r#"set -- a b; for i; do set -- z; printf "[%s]\n" "$i"; done"#,
            "[a]\n[b]\n",
        ),
        ("set -- a b; for i in; do echo x; done", ""),
    ] {
        let script = script.replace("PLACEHOLDER", &dir.display().to_string());
        let (out, err, code) = run(&script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
}

/// The **name slot** of a word-form `for` is judged by `crate::ident`'s plain
/// rule, before the loop runs. Accepted (both shells run the body): `xy`, `x_1`,
/// `_x`, and a reserved word that lands in the slot (`if` — it is an identifier).
/// Reported, each measured on bash 5.3.20: the quoted spellings (the message names
/// the word **as written**, quotes and all), the escape fold, the leading digit,
/// the empty name and an expansion. bash prints its identifier line and runs the
/// rest of the input; fdshell's parse layer reports and stops — the repo-wide
/// parse-error convention (bash rc 2, house rc 1), pinned here as measured.
#[test]
fn the_for_variable_name_is_judged_before_the_loop_runs() {
    for script in [
        "for xy in a; do echo x; done; echo after",
        "for x_1 in a; do echo x; done; echo after",
        "for _x in a; do echo x; done; echo after",
        "for if in a; do echo x; done; echo after",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("x\nafter\n", 0), "{script}: {err}");
    }
    for (script, word) in [
        (r#"for "xy" in a; do echo x; done; echo after"#, "\"xy\""),
        (r#"for 'xy' in a; do echo x; done; echo after"#, "'xy'"),
        (r#"for x\y in a; do echo x; done; echo after"#, r"x\y"),
        ("for 1abc in a; do echo x; done; echo after", "1abc"),
        (r#"for "" in a; do echo x; done; echo after"#, r#""""#),
        ("for $v in a; do echo x; done; echo after", "$v"),
        ("for x-y in a; do echo x; done; echo after", "x-y"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: {err}");
        assert!(
            err.contains(&format!("'{word}' is not a valid identifier"))
                && err.contains("parse error"),
            "{script}: {err}"
        );
    }
    // The slot's two exemptions, each owned by its own rule: the fd-array spelling
    // (README, "File descriptor variables") — bash reports `%x` and runs the rest —
    // and the operator-word family, where fdshell's tokenizer keeps the word where
    // bash's refuses the line (rc 2, nothing runs).
    let (out, err, code) = run("for %x in a; do echo x; done; echo after");
    assert_eq!((out.as_str(), code), ("x\nafter\n", 0), "{err}");
    let (out, err, code) = run("for & do echo x; done; echo after");
    assert_eq!((out.as_str(), code), ("after\n", 0), "{err}");
}
