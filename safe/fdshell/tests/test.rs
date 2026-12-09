#![allow(clippy::unwrap_used)]

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::process::Command;
use std::str;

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
fn test_file_exists() {
    let (out, _err, code) = run("if test -f /proc/self/exe; then printf y; else printf n; fi");
    assert_eq!(code, 0);
    assert_eq!(out, "y");
}

#[test]
fn bracket_file_is_dir() {
    let (out, _err, code) = run("if [ -d /tmp ]; then printf y; else printf n; fi");
    assert_eq!(code, 0);
    assert_eq!(out, "y");
}

#[test]
fn bracket_file_is_not_dir() {
    let (out, _err, code) = run("if [ -f /tmp ]; then printf n; else printf y; fi");
    assert_eq!(code, 0);
    assert_eq!(out, "y");
}

#[test]
fn test_missing_file_is_false() {
    let (out, _err, code) =
        run("if test -e /nonexistent-fdshell-test; then printf n; else printf y; fi");
    assert_eq!(code, 0);
    assert_eq!(out, "y");
}

#[test]
fn test_string_equality_with_variables() {
    let (out, _err, code) = run("X=abc; if test \"$X\" = abc; then printf y; else printf n; fi");
    assert_eq!(code, 0);
    assert_eq!(out, "y");
}

#[test]
fn test_string_empty_with_variables() {
    let (out, _err, code) =
        run("X=; if test -z \"$X\"; then printf a; fi; X=hi; if test -n \"$X\"; then printf b; fi");
    assert_eq!(code, 0);
    assert_eq!(out, "ab");
}

#[test]
fn set_dashdash_replaces_positional() {
    let (out, _err, code) = run(r#"X=old; set -- $X two; printf "$1 $2""#);
    assert_eq!(code, 0);
    assert_eq!(out, "old two");
}

#[test]
fn set_dashdash_clears_positional() {
    let (out, _err, code) = run(r#"set -- a b; set --; printf "z$@""#);
    assert_eq!(code, 0);
    assert_eq!(out, "z");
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

/// A pid + counter scratch dir `fdshell-test-<tag>-<pid>-<counter>`, removed
/// when the test's guard drops.
fn scratch(tag: &str) -> Scratch {
    let c = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("fdshell-test-{tag}-{}-{}", std::process::id(), c));
    std::fs::create_dir_all(&dir).unwrap();
    Scratch(dir)
}

#[test]
fn exec_redirect_only_applies_to_shell() {
    let dir = scratch("exec_redirect");
    let path = dir.join("out");
    let script = format!("exec 1>{}; printf hi", path.display());
    let (out, _err, code) = run(&script);
    assert_eq!(code, 0);
    assert_eq!(out, "");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hi");
}

#[test]
fn eval_assignment_persists_in_shell() {
    let (out, _err, code) = run(r#"eval "X=1"; printf "$X""#);
    assert_eq!(code, 0);
    assert_eq!(out, "1");
}

#[test]
fn eval_joins_args_with_spaces() {
    let (out, err, code) = run("eval printf a b");
    assert_eq!(code, 0, "args must be space-joined: {err}");
    assert_eq!(out, "a");
}

#[test]
fn eval_double_expansion() {
    let (out, _err, code) = run(r#"S="printf hi"; eval "$S""#);
    assert_eq!(code, 0);
    assert_eq!(out, "hi");
}

#[test]
fn eval_runs_conditional_and_keeps_status() {
    let (out, _err, code) = run(r#"eval "true && printf both"; eval "test 1 -eq 2"; printf "s$?""#);
    assert_eq!(code, 0);
    assert_eq!(out, "boths1");
}

#[test]
fn eval_parse_error_fails_script() {
    let (_out, err, code) = run(r#"eval "if""#);
    assert_ne!(code, 0);
    assert!(!err.is_empty());
}

#[test]
fn eval_break_exits_loop() {
    let (out, _err, code) = run(r#"while true; do eval "break"; done; printf done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "done");
}

#[test]
fn eval_continue_skips_iteration() {
    let (out, _err, code) = run(r#"for x in a b; do eval "continue"; printf X; done; printf done"#);
    assert_eq!(code, 0);
    assert_eq!(out, "done");
}

#[test]
fn eval_break_outside_loop_errors() {
    let (_out, err, code) = run(r#"eval "break""#);
    assert_ne!(code, 0);
    assert!(!err.is_empty());
}

#[test]
fn param_expansion_indirect() {
    let (out, _err, code) = run(r#"X=hello; n=X; printf "${!n}""#);
    assert_eq!(code, 0);
    assert_eq!(out, "hello");
}

#[test]
fn param_expansion_dash_and_plus_colon() {
    let (out, _err, code) =
        run(r#"X=; printf "${X:-d}"; X=hi; printf "${X:-d} ${X:+a}"; printf "${Y:+a}""#);
    assert_eq!(code, 0);
    assert_eq!(out, "dhi a");
}

#[test]
fn param_expansion_assign_colon() {
    let (out, _err, code) = run(r#"printf "${Z:=v} [$Z]""#);
    assert_eq!(code, 0);
    assert_eq!(out, "v [v]");
}

#[test]
fn param_expansion_question_colon_fails_command() {
    let (out, err, code) = run(r#"printf "a${NOPE:?boom}b""#);
    assert_eq!(code, 1);
    assert!(out.is_empty());
    assert!(err.contains("NOPE: boom"), "got: {err}");
}

#[test]
fn exec_with_command_and_redirect_still_execs() {
    let dir = scratch("exec_cmd_redirect");
    let path = dir.join("out");
    let script = format!("exec printf abc 1>{}", path.display());
    let (out, _err, code) = run(&script);
    assert_eq!(code, 0);
    assert_eq!(out, "");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "abc");
}

#[test]
fn exec_with_command_no_redirect_becomes() {
    let (out, _err, code) = run("exec printf became");
    assert_eq!(code, 0);
    assert_eq!(out, "became");
}

#[test]
fn exec_stdin_redirect_feeds_read() {
    let dir = scratch("exec_stdin_in");
    let in_path = dir.join("in");
    std::fs::write(&in_path, "abc\n").unwrap();
    let script = format!("exec <{}; read v; printf \"$v\"", in_path.display());
    let (out, _err, code) = run(&script);
    assert_eq!(code, 0);
    assert_eq!(out, "abc");
}

#[test]
fn test_integer_comparison() {
    let (out, _err, code) = run("if test 10 -gt 9; then printf y; else printf n; fi");
    assert_eq!(code, 0);
    assert_eq!(out, "y");
}

#[test]
fn test_malformed_expression_exits_2() {
    let (out, err, code) = run("test a b c d; echo $?");
    assert_eq!(code, 0);
    assert_eq!(out, "2\n");
    assert!(err.contains("test"), "stderr={err:?}");
}

#[test]
fn bracket_missing_closer_exits_2() {
    let (out, err, code) = run("[ -f /tmp; echo $?");
    assert_eq!(code, 0);
    assert_eq!(out, "2\n");
    assert!(err.contains("test"), "stderr={err:?}");
}

#[test]
fn bracket_fd_var_operand() {
    let (out, _err, code) = run("cd /tmp; if [ -d %CWD ]; then printf y; else printf n; fi");
    assert_eq!(code, 0);
    assert_eq!(out, "y");
}

#[test]
fn bare_test_is_false() {
    let (out, _err, code) = run("test; echo $?");
    assert_eq!(code, 0);
    assert_eq!(out, "1\n");
}

#[test]
fn bracket_wrong_closer_exits_2() {
    let (out, err, code) = run("[ -f /tmp foo; echo $?");
    assert_eq!(code, 0);
    assert_eq!(out, "2\n");
    assert!(err.contains("test"), "stderr={err:?}");
}

#[test]
fn test_in_conditional_list() {
    let (out, _err, code) = run("test 1 -eq 1 && printf a; test 1 -eq 2 || printf b");
    assert_eq!(code, 0);
    assert_eq!(out, "ab");
}

#[test]
fn quoted_keyword_in_block_body_does_not_break_parse() {
    // a block-opening keyword inside a quoted word used
    // to count as a nested block opener, leaving the block unclosed.
    let (out, err, code) = run(r#"while false; do echo "a for b"; done; printf ok"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "ok");
}

#[test]
fn quoted_keyword_in_wait_body_does_not_break_parse() {
    let script = "wait\n  after 0) printf \"idle for a second\" ;;\ndone";
    let (out, err, code) = run(script);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "idle for a second");
}

#[test]
fn dollar_paren_keyword_in_block_body_does_not_break_parse() {
    // a block-opening keyword inside `$( )` in the body
    // used to count as a nested opener, leaving the block unclosed.
    let (out, err, code) = run(r#"while false; do echo $(echo for); done; printf ok"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "ok");
}

#[test]
fn fdsize_operators_on_fd_var_and_path() {
    let dir = scratch("fdsize");
    let path = dir.join("f");
    std::fs::write(&path, b"12345").unwrap(); // 5 bytes
    let p = path.display().to_string();
    // Size 5 vs bounds: == true for both, < true for `-`, > true for `+`.
    let script = format!(
        "builtin openat2 --flags O_RDONLY {p} %>%f; \
         if test -fdsize+5 %f; then printf a; fi; \
         if test -fdsize-5 %f; then printf b; fi; \
         if test -fdsize+4 %f; then printf c; else printf d; fi; \
         if test -fdsize-6 %f; then printf e; else printf f; fi; \
         if test -fdsize+6 %f; then printf g; else printf h; fi; \
         if test -fdsize-4 %f; then printf i; else printf j; fi; \
         if test -fdsize+5 {p}; then printf k; fi; \
         if test -fdsize+6 {p}; then printf l; else printf m; fi"
    );
    let (out, _err, code) = run(&script);
    assert_eq!(code, 0);
    assert_eq!(out, "abcehjkm");
}

#[test]
fn fdsize_missing_operand_is_false() {
    let (out, _err, code) =
        run("if test -fdsize+1 /nonexistent-fdshell-test; then printf n; else printf y; fi");
    assert_eq!(code, 0);
    assert_eq!(out, "y");
}

#[test]
fn fdsize_malformed_exits_2() {
    let (out, err, code) = run("test -fdsize+ /proc/self/exe; echo $?");
    assert_eq!(code, 0);
    assert_eq!(out, "2\n");
    assert!(err.contains("test"), "stderr={err:?}");
}

#[test]
fn test_logical_or() {
    let (out, _err, code) = run("[ 1 -lt 2 -o 3 -lt 2 ] && echo ok");
    assert_eq!(code, 0, "true -o false");
    assert_eq!(out, "ok\n");
    let (out, _err, code) = run("[ 3 -lt 2 -o 1 -lt 2 ] && echo ok");
    assert_eq!(code, 0, "false -o true");
    assert_eq!(out, "ok\n");
    let (out, _err, code) = run("[ 3 -lt 2 -o 3 -lt 2 ] && echo no || echo ok");
    assert_eq!(code, 0, "false -o false");
    assert_eq!(out, "ok\n");
}

#[test]
fn test_logical_and() {
    let (out, _err, code) = run("[ -f /proc/self/exe -a -r /proc/self/exe ] && echo ok");
    assert_eq!(code, 0, "true -a true");
    assert_eq!(out, "ok\n");
    let (out, _err, code) = run("[ -f /proc/self/exe -a -d /proc/self/exe ] && echo no || echo ok");
    assert_eq!(code, 0, "true -a false");
    assert_eq!(out, "ok\n");
}

#[test]
fn test_paren_grouping_unquoted() {
    let (out, _err, code) = run("[ ( 1 -eq 1 ) -a ( 2 -eq 2 ) ] && echo ok");
    assert_eq!(code, 0, "unquoted groups");
    assert_eq!(out, "ok\n");
    // A group overrides the operator precedence around it.
    let (out, _err, code) = run("[ ( 1 -eq 2 -o 1 -eq 1 ) -a 1 -eq 2 ] && echo no || echo ok");
    assert_eq!(code, 0, "grouped -o inside -a");
    assert_eq!(out, "ok\n");
}

#[test]
fn test_paren_grouping_quoted() {
    let (out, _err, code) = run(r#"[ "(" 1 -eq 1 ")" -o "(" 0 -eq 1 ")" ] && echo ok"#);
    assert_eq!(code, 0, "quoted groups");
    assert_eq!(out, "ok\n");
}

#[test]
fn test_negation_with_and() {
    let (out, _err, code) =
        run("test ! -f /nonexistent-fdshell-test -a -f /proc/self/exe && echo ok");
    assert_eq!(code, 0);
    assert_eq!(out, "ok\n");
}

#[test]
fn test_logical_precedence_and_binds_tighter() {
    // `t -o f -a f` = `t -o (f -a f)` = true.
    let (out, _err, code) = run("[ 1 -eq 1 -o 1 -eq 2 -a 1 -eq 3 ] && echo ok");
    assert_eq!(code, 0);
    assert_eq!(out, "ok\n");
}

#[test]
fn test_logical_no_short_circuit() {
    // Both sides of `-o` are evaluated: the right side's integer error wins.
    let (out, err, code) = run("test 2 -eq 2 -o 1 -eq a; echo $?");
    assert_eq!(code, 0);
    assert_eq!(out, "2\n");
    assert!(err.contains("test"), "stderr={err:?}");
}

#[test]
fn test_malformed_logical_expressions_exit_2() {
    let cases = [
        "test ( 1 -eq 1; echo $?", // unclosed group
        "test 1 -o; echo $?",      // no right operand of -o
        "test 1 -o -f; echo $?",   // unary op with no operand
        "test 1 -eq 1 x; echo $?", // stray trailing token
    ];
    for script in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "script={script:?}");
        assert_eq!(out, "2\n", "script={script:?}");
        assert!(err.contains("test"), "stderr={err:?}");
    }
}

/// Both shapes that the `test` parser recurses on per input level — a `( … )`
/// group and a `!` prefix — ride the shared cap (`depth.rs`, task #523). Inside
/// it the answer is bash's; past it the builtin reports and the script keeps
/// running: the status is the usage status and the line after the failing `test`
/// still runs, which is what a stack overflow used to steal.
#[test]
fn nested_groups_and_negation_chains_are_capped() {
    fn group(body: &str) -> String {
        format!("( {body} )")
    }

    fn negation(body: &str) -> String {
        format!("! {body}")
    }

    for nest in [group as fn(&str) -> String, negation] {
        let script = |levels: usize| {
            let mut data = String::from("x");
            for _ in 0..levels {
                data = nest(&data);
            }
            // The nesting arrives as data: an unquoted expansion splits it into
            // the words the parser sees (the path a filename takes).
            format!("d='{data}'; test $d; echo $?")
        };
        for (levels, want_status, want_report) in [
            (
                900, "0
", false,
            ),
            (
                1000, "0
", false,
            ),
            (
                1001, "2
", true,
            ),
        ] {
            let (out, err, code) = run(&script(levels));
            assert_eq!(code, 0, "{levels} levels: the script survives");
            assert_eq!(out, want_status, "{levels} levels");
            assert!(!err.contains("stack overflow"), "{err}");
            if want_report {
                assert!(err.contains("nested too deeply"), "{err}");
            } else {
                assert!(err.is_empty(), "{err}");
            }
        }
    }
}

/// Create `path` with its mtime pinned to `secs` + `nsec` since the epoch: what
/// `touch -d '@100.1'` does, done in-process so the test spawns nothing but
/// fdshell (full nanosecond precision is the point of these pins).
fn touch_nsec(path: &std::path::Path, secs: u64, nsec: u32) {
    let f = std::fs::File::create(path).unwrap();
    let when = std::time::UNIX_EPOCH + std::time::Duration::new(secs, nsec);
    f.set_times(std::fs::FileTimes::new().set_modified(when))
        .unwrap();
}

/// Create `path` with **both** its timestamps pinned — atime `a`, mtime `m`, each
/// `(sec, nsec)` since the epoch. `-N` orders the two, so a pin that sets only
/// the mtime (`touch_nsec`) leaves the answer to the mount's atime mode; setting
/// both in-process keeps every row deterministic (same "spawns nothing but
/// fdshell" rationale).
fn touch_both(path: &std::path::Path, atime: (u64, u32), mtime: (u64, u32)) {
    let f = std::fs::File::create(path).unwrap();
    let when = |t: (u64, u32)| std::time::UNIX_EPOCH + std::time::Duration::new(t.0, t.1);
    f.set_times(
        std::fs::FileTimes::new()
            .set_accessed(when(atime))
            .set_modified(when(mtime)),
    )
    .unwrap();
}

/// `-N`: bash answers true when the file's mtime is newer than its atime
/// (modified since last read), comparing both timestamp halves strictly — the
/// `-nt`/`-ot` rule applied to the other pair. Every pinned row sets both times
/// in-process, so nothing depends on when the test process read the file or on
/// the mount's atime mode; the answers are what bash 5.3.20 gives on this host
/// for the same timestamps (measured 2026-12-09).
///
/// Two rows are **derived** rather than measured, because they depend on the
/// runner: a freshly created file (its atime/mtime relation is the mount's atime
/// mode — relatime ties them at creation, a write then moves the mtime), and the
/// `%fd` shape (bash has no fd variables, so it is a pin of the fdshell extension
/// against the shell's own `utimensat` builtin, like the `-O %f`/`-G %f` rows).
#[test]
fn modified_since_read_primary_matches_bash() {
    let dir = scratch("nprimary");
    let (newer, older, equal, ns_new, ns_old, missing) = (
        dir.join("newer"),
        dir.join("older"),
        dir.join("equal"),
        dir.join("ns-newer"),
        dir.join("ns-older"),
        dir.join("missing"),
    );
    touch_both(&newer, (100, 0), (200, 0));
    touch_both(&older, (200, 0), (100, 0));
    touch_both(&equal, (100, 0), (100, 0));
    touch_both(&ns_new, (100, 100_000_000), (100, 900_000_000));
    touch_both(&ns_old, (100, 900_000_000), (100, 100_000_000));
    let p = |path: &std::path::Path| path.to_str().unwrap().to_string();
    for (expr, want) in [
        // Seconds apart: the newer side is the mtime.
        (format!("test -N {}", p(&newer)), 0),
        (format!("test -N {}", p(&older)), 1),
        // Equal halves: neither newer than the other (strict `>`).
        (format!("test -N {}", p(&equal)), 1),
        // One whole second: the seconds half wins over a newer nsec half.
        (format!("test -N {}", p(&ns_new)), 0),
        (format!("test -N {}", p(&ns_old)), 1),
        // A missing path and an empty operand are false, not usage errors.
        (format!("test -N {}", p(&missing)), 1),
        ("test -N \"\"".to_string(), 1),
        // The `[ ]` spelling of the same operands.
        (format!("[ -N {} ]", p(&newer)), 0),
        (format!("[ -N {} ]", p(&older)), 1),
        (format!("[ -N {} ]", p(&equal)), 1),
    ] {
        assert_eq!(run(&expr).2, want, "{expr}");
    }
    // A freshly created file: the atime/mtime relation is the mount's (relatime
    // ties them at creation), so derive the answer from `std`'s own `stat`
    // (the `effective_ids` shape) instead of pinning it. `SystemTime` compares
    // `(sec, nsec)`, the same order the primary uses.
    let fresh = dir.join("fresh");
    std::fs::write(&fresh, b"x").unwrap();
    let md = std::fs::metadata(&fresh).unwrap();
    let modified_since_read = md.modified().unwrap() > md.accessed().unwrap();
    assert_eq!(
        run(&format!("test -N {}", p(&fresh))).2,
        i32::from(!modified_since_read),
        "freshly created file"
    );
    // `[ … ]` inside a cond list: the usage error used to stop the list, so the
    // `&&` arm never ran. bash runs it.
    for (script, want_out, want_code) in [
        (format!("[ -N {} ] && echo readnewer", p(&older)), "", 1),
        (
            format!("[ -N {} ] && echo readnewer", p(&newer)),
            "readnewer\n",
            0,
        ),
    ] {
        let (out, err, code) = run(&script);
        assert_eq!(code, want_code, "{script:?} stderr={err:?}");
        assert_eq!(err, "", "{script:?}");
        assert_eq!(out, want_out, "{script:?}");
    }
    // The `%fd` shape rides the same stat path: `fstat` must carry the atime
    // halves. `utimensat` takes integer epoch seconds only, so this row stays at
    // second granularity.
    let fdfile = dir.join("fdfile");
    std::fs::write(&fdfile, b"x").unwrap();
    let fdpath = p(&fdfile);
    for (atime, mtime, want) in [(100, 200, "rc=0\n"), (200, 100, "rc=1\n")] {
        let script = format!(
            "builtin utimensat --atime {atime} --mtime {mtime} {fdpath}; \
             builtin openat2 --flags O_RDONLY {fdpath} %>%f; \
             test -N %f; echo rc=$?"
        );
        let (out, err, code) = run(&script);
        assert_eq!(code, 0, "stderr={err:?}");
        assert_eq!(out, want, "atime={atime} mtime={mtime} stderr={err:?}");
    }
}

/// `-nt`/`-ot`/`-ef` statuses. Every expected value is what `bash -c "test
/// <expr>"` gives for the same expression on this machine (bash 5.3.9, measured
/// 2026-11-20), so each row is a measurement, not a guess.
#[test]
fn test_newer_older_uses_nanoseconds_and_posix_existence() {
    let dir = scratch("mtime_order");
    let (a, b, c, d, missing) = (
        dir.join("a"),
        dir.join("b"),
        dir.join("c"),
        dir.join("d"),
        dir.join("missing"),
    );
    touch_nsec(&a, 100, 100_000_000);
    touch_nsec(&b, 100, 900_000_000);
    touch_nsec(&c, 100, 0);
    touch_nsec(&d, 100, 0);
    let p = |path: &std::path::Path| path.to_str().unwrap().to_string();
    for (expr, want) in [
        // One whole second apart only at the nanosecond half.
        (format!("{} -nt {}", p(&b), p(&a)), 0),
        (format!("{} -ot {}", p(&a), p(&b)), 0),
        (format!("{} -nt {}", p(&a), p(&b)), 1),
        (format!("{} -ot {}", p(&b), p(&a)), 1),
        (format!("{} -nt {}", p(&a), p(&c)), 0),
        (format!("{} -ot {}", p(&c), p(&a)), 0),
        // Identical timestamps: neither newer nor older.
        (format!("{} -nt {}", p(&c), p(&d)), 1),
        (format!("{} -ot {}", p(&c), p(&d)), 1),
        // The POSIX existence rule: an existing operand beats a missing one
        // for the operator that prefers the existing side.
        (format!("{} -nt {}", p(&b), p(&missing)), 0),
        (format!("{} -nt {}", p(&a), p(&missing)), 0),
        (format!("{} -ot {}", p(&missing), p(&b)), 0),
        (format!("{} -ot {}", p(&missing), p(&a)), 0),
        (format!("{} -nt {}", p(&missing), p(&b)), 1),
        (format!("{} -ot {}", p(&b), p(&missing)), 1),
        (format!("{} -nt {}", p(&missing), p(&missing)), 1),
        // -ef needs both operands.
        (format!("{} -ef {}", p(&missing), p(&b)), 1),
        (format!("{} -ef {}", p(&b), p(&missing)), 1),
        (format!("{} -ef {}", p(&a), p(&a)), 0),
    ] {
        assert_eq!(run(&format!("test {expr}")).2, want, "{expr}");
    }
}

/// The process's effective uid and gid, read from procfs — an oracle this crate
/// does not own, so the rows that depend on the runner's credentials hold whatever
/// the runner is (this machine is uid 1000 / gid 100; the nix sandbox has ids of
/// its own, and its `chmod` answers `EPERM` for a special bit — measured
/// 2026-12-01). Both fields are `<real> <effective> <saved> <fs>`, so the second
/// one is the effective id.
fn effective_ids() -> (u32, u32) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let field = |name: &str| {
        status
            .lines()
            .find(|l| l.starts_with(name))
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap()
    };
    (field("Uid:"), field("Gid:"))
}

/// The owner/credential primaries `-O`, `-G` and `-u`, against bash 5.3.9. The
/// rows whose answer depends on the runner's credentials or on a file's special
/// bits are derived from two oracles this crate does not own — procfs for the
/// effective ids, `std`'s own `stat` for the owner and mode — because the runner
/// varies: this machine is uid 1000 / gid 100 (so `bash -c "<expr>"` gives
/// `-O <own>` 0, `-G <own>` 0, `-u <u+s file>` 0, `-g <g+s file>` 0,
/// `-O /dev/null` 1, `-G /dev/null` 1, and 1 for every missing or empty operand,
/// all measured 2026-12-01), while the nix sandbox has ids of its own and its
/// `chmod` answers `EPERM` for a special bit, which flips the derived rows there.
/// Only the always-false rows (a missing path, an empty operand, a mode test on a
/// file with no special bits) are pinned as measurements; the `[ ]` spellings and
/// the cond-list shape this bug used to stop are derived too, so the test holds in
/// either environment.
///
/// The derivation compares the *effective* ids, as POSIX and bash do; on this
/// machine real and effective ids are equal, so that half is not separable here.
#[test]
fn owner_group_and_setuid_primaries_match_bash() {
    let dir = scratch("owner_primaries");
    let (mine, suid, sgid, missing, dev) = (
        dir.join("mine"),
        dir.join("suid"),
        dir.join("sgid"),
        dir.join("missing"),
        std::path::Path::new("/dev/null"),
    );
    for path in [&mine, &suid, &sgid] {
        std::fs::write(path, b"x").unwrap();
    }
    std::fs::set_permissions(&suid, PermissionsExt::from_mode(0o4600)).ok();
    std::fs::set_permissions(&sgid, PermissionsExt::from_mode(0o2600)).ok();
    let (euid, egid) = effective_ids();
    let md = |path: &std::path::Path| std::fs::metadata(path).unwrap();
    let p = |path: &std::path::Path| path.to_str().unwrap().to_string();
    let owned = |path: &std::path::Path| i32::from(md(path).uid() != euid);
    let grouped = |path: &std::path::Path| i32::from(md(path).gid() != egid);
    let suid_bit = |path: &std::path::Path| i32::from(md(path).mode() & 0o4000 == 0);
    let sgid_bit = |path: &std::path::Path| i32::from(md(path).mode() & 0o2000 == 0);
    for (expr, want) in [
        (format!("test -O {}", p(&mine)), owned(&mine)),
        (format!("test -G {}", p(&mine)), grouped(&mine)),
        (format!("test -u {}", p(&suid)), suid_bit(&suid)),
        (format!("test -u {}", p(&mine)), 1),
        (format!("test -g {}", p(&sgid)), sgid_bit(&sgid)),
        (format!("test -O {}", p(dev)), owned(dev)),
        (format!("test -G {}", p(dev)), grouped(dev)),
        // A missing operand and an empty one are false, not usage errors.
        (format!("test -O {}", p(&missing)), 1),
        (format!("test -G {}", p(&missing)), 1),
        (format!("test -u {}", p(&missing)), 1),
        ("test -O \"\"".to_string(), 1),
        ("test -G \"\"".to_string(), 1),
        ("test -u \"\"".to_string(), 1),
        // The primaries combine like any other primary.
        (
            format!("test -O {} -a -G {}", p(&mine), p(&mine)),
            if owned(&mine) == 0 && grouped(&mine) == 0 {
                0
            } else {
                1
            },
        ),
        // The `[ ]` spelling of the same three.
        (format!("[ -O {} ]", p(&mine)), owned(&mine)),
        (format!("[ -G {} ]", p(&mine)), grouped(&mine)),
        (format!("[ -u {} ]", p(&mine)), 1),
    ] {
        assert_eq!(run(&expr).2, want, "{expr}");
    }
    // `[ … ]` inside a cond list: the usage error used to stop the list, so the
    // other arm never ran; bash runs it. The first two rows are the true arms, so
    // they print when the file is ours; the third is the false arm of a mode test.
    for (script, want_out, want_code) in [
        (
            format!("[ -O {} ] && echo o-own", p(&mine)),
            if owned(&mine) == 0 { "o-own\n" } else { "" },
            owned(&mine),
        ),
        (
            format!("[ -G {} ] && echo g-own", p(&mine)),
            if grouped(&mine) == 0 { "g-own\n" } else { "" },
            grouped(&mine),
        ),
        // The mode test on a file with no special bits is false, so the `||` arm
        // runs — in bash too.
        (format!("[ -u {} ] || echo u-no", p(&mine)), "u-no\n", 0),
    ] {
        let (out, err, code) = run(&script);
        assert_eq!(code, want_code, "{script:?} stderr={err:?}");
        assert_eq!(err, "", "{script:?}");
        assert_eq!(out, want_out, "{script:?}");
    }
}

// --- the assignment arms reach past the command that made them (task #153) ---
//
// `${name=word}` and `${name:=word}` write the name, and for a command that is
// launched they do so in the forked child that expands its words. The write is
// reported back to the parent over the same channel that carries `$_`, so the next
// command sees it, as bash measures. Every row is bash 5.3.9's answer, measured on
// both shells before pinning.

#[test]
fn an_assignment_arm_persists_to_the_next_command() {
    for (script, want) in [
        (
            r#"unset x; printf "[%s]" "${x:=unset}"; printf "[%s]" "$x""#,
            "[unset][unset]",
        ),
        (
            r#"unset x; printf "[%s]" "${x=y}"; printf "[%s]" "$x""#,
            "[y][y]",
        ),
        (r#"set -- "${x:=unset}"; printf "[%s]" "$1""#, "[unset]"),
        (
            r#"unset x; for w in "${x:=d}"; do printf "[%s]" "${x-unset}"; done"#,
            "[d]",
        ),
        (
            r#"unset x; true "${x:=d}" && printf "[%s]\n" "${x-unset}""#,
            "[d]\n",
        ),
        (
            r#"unset x; f(){ printf "[%s]" "${x:=d}"; }; f; printf "[%s]\n" "${x-unset}""#,
            "[d][d]\n",
        ),
        (
            r#"unset x; printf "[%s]" "${x:=d}" > /dev/null; printf "[%s]\n" "${x-unset}""#,
            "[d]\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err:?}");
        assert_eq!(err, "", "{script:?} must report nothing");
        assert_eq!(out, want, "{script:?}");
    }
}

/// Bash runs pipelines, command substitutions and background jobs in a subshell,
/// and a write made in a subshell does not come back — so the same arms inside one
/// of those shapes leave the name unset in the parent. Rows measured on bash 5.3.9.
#[test]
fn an_assignment_arm_does_not_persist_out_of_a_subshell_or_a_pipeline() {
    for (script, want) in [
        (
            r#"true "${w:=q}" | true; printf "[%s]\n" "${w-unset}""#,
            "[unset]\n",
        ),
        (
            r#"printf "%s" "$(: "${y:=z}")"; printf "[%s]\n" "${y-unset}""#,
            "[unset]\n",
        ),
        (
            r#"printf "%s" "`true "${y:=t}"`"; printf "[%s]\n" "${y-unset}""#,
            "[unset]\n",
        ),
        (
            r#"true "${s:=v}" & wait; printf "[%s]\n" "${s-unset}""#,
            "[unset]\n",
        ),
        (
            r#"printf "%s" "$(true "${x:=d}")"; printf "[%s]\n" "${x-unset}""#,
            "[unset]\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err:?}");
        assert_eq!(err, "", "{script:?} must report nothing");
        assert_eq!(out, want, "{script:?}");
    }
}

/// The write is in the parent's state, so anything the parent runs later sees it —
/// including a trap action, which runs after the command that made the write.
#[test]
fn an_assignment_arm_is_visible_to_a_trap() {
    let (out, err, code) =
        run("unset x; trap 'echo trap-sees-[$x]' EXIT; printf %s \"${x:=z}\"; echo main-sees-[$x]");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(err, "", "bash too");
    assert_eq!(out, "zmain-sees-[z]\ntrap-sees-[z]\n");
}
/// The controlled-env `run`: the rows passed in are the child's whole
/// environment plus the harness `PATH` (fdshell resolves a bare `echo`/
/// `printf` through it), so an "unset" row is provable and not harness luck
/// (the `tests/envvars.rs` shape). Every expectation is what bash 5.3.9 gives
/// on this box for the same rows (measured 2026-12-01).
fn run_env(rows: &[(&str, &str)], script: &str) -> (String, String, i32) {
    let mut cmd = Command::new(BIN);
    cmd.env_clear()
        .args(["-c", script])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_string());
    cmd.env("PATH", path);
    for (key, value) in rows {
        cmd.env(key, value);
    }
    let output = cmd.output().unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

/// `-v` answers whether the (expanded) operand names a set name. A
/// set-but-empty name counts as set; the operand is an ordinary expanded
/// word, so the expanding row is true and the quoted literal `$X` row is
/// false; bash keeps `-v` a pure test under `set -u` (no nounset error).
/// Rows whose answers depend on an unset name run through `run_env`.
#[test]
fn var_test_answers_whether_a_name_is_set() {
    for (script, want) in [
        (
            "FD663VAR=x; [ -v FD663VAR ] && echo answered; echo rc=$?",
            "answered\nrc=0\n",
        ),
        ("fd663e=; test -v fd663e; echo rc=$?", "rc=0\n"),
        (
            "fd663e=v; unset fd663e; test -v fd663e; echo rc=$?",
            "rc=1\n",
        ),
        ("X=FD663FOO; FD663FOO=bar; test -v $X; echo rc=$?", "rc=0\n"),
        ("X=FD663FOO; test -v '$X'; echo rc=$?", "rc=1\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), err.as_str(), code),
            (want, "", 0),
            "{script:?}"
        );
    }
    for (rows, script, want) in [
        (
            &[][..],
            "[ -v FD663NOPE ] && echo yes; echo rc=$?",
            "rc=1\n",
        ),
        (
            &[("FD663E", "y")][..],
            "test -v FD663E; echo rc=$?",
            "rc=0\n",
        ),
        (
            &[("FD663E", "y")][..],
            "test -v FD663MISS; echo rc=$?",
            "rc=1\n",
        ),
        (
            &[("FD663E", "y")][..],
            "set -u; test -v FD663MISS; echo rc=$?",
            "rc=1\n",
        ),
    ] {
        let (out, err, code) = run_env(rows, script);
        assert_eq!(
            (out.as_str(), err.as_str(), code),
            (want, "", 0),
            "{script:?}"
        );
    }
}

/// `<` / `>` compare the operands' bytes (bash's `strcmp`: byte order, no
/// collation, no numeric coercion). Every expected value is what `bash -c`
/// gives for the same script on this box (bash 5.3.9, measured 2026-12-01);
/// the numeric rows separate byte order from coercion in both directions.
#[test]
fn lexicographic_operators_compare_operand_bytes() {
    for (script, want) in [
        ("test a '<' b && echo lt", "lt\n"),
        ("test b '>' a && echo gt", "gt\n"),
        ("[ a '<' b ] && echo lt", "lt\n"),
        ("test a '>' b || echo fls", "fls\n"),
        ("[ a '>' b ] || echo fls", "fls\n"),
        ("test 10 '<' 9 && echo lt", "lt\n"),
        ("test 2 '<' 10 || echo fls", "fls\n"),
        ("test a '<' a || echo fls", "fls\n"),
        ("[ a '<' a ] || echo fls", "fls\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), err.as_str(), code),
            (want, "", 0),
            "{script:?}"
        );
    }
    // The existing arity rules answer a leading or trailing operator.
    for script in ["test '<' b; echo $?", "test a '<'; echo $?"] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?}");
        assert_eq!(out, "2\n", "{script:?}");
        assert!(err.contains("test"), "stderr={err:?}");
    }
    // The unquoted `test a < b` is a redirection in both shells: bash reports
    // `b: No such file or directory` and answers rc 1, and fdshell's redirect
    // layer reports the same fact for the same missing file (measured
    // 2026-12-01; the redirect's existing behavior).
    let (out, err, code) = run("test a < b; echo rc=$?");
    assert_eq!((out.as_str(), code), ("rc=1\n", 0));
    assert!(err.contains("No such file"), "stderr={err:?}");
}
