#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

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

static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A per-test scratch dir (pid + counter), removed on drop — the `tests/group.rs`
/// guard (LESSONS, task #255; sweep task #342).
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

/// A pid + counter scratch dir `fdshell-subshell-<tag>-<pid>-<counter>`;
/// returns the path of a `.txt` file in it plus the guard — bind both.
fn temp_path(tag: &str) -> (String, Scratch) {
    let c = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "fdshell-subshell-{tag}-{}-{}",
        std::process::id(),
        c
    ));
    std::fs::create_dir_all(&dir).unwrap();
    (
        dir.join(format!("{tag}.txt")).to_str().unwrap().to_string(),
        Scratch(dir),
    )
}

/// Read the redirect target and remove it.
fn body(path: &str) -> String {
    let text = std::fs::read_to_string(path).unwrap();
    let _ = std::fs::remove_file(path);
    text
}

/// The acceptance rows, every one measured against bash 5.3.9 first
/// (2026-12-12): the subshell runs its body in a forked child, so the parent's
/// status is the child's and nothing the body did escapes (task #316).
#[test]
fn the_subshell_runs_its_body_in_a_forked_child() {
    for (script, want) in [
        ("( echo a; echo b )", "a\nb\n"),
        ("( ( echo deep ) )", "deep\n"),
        ("( echo a\n echo b )", "a\nb\n"),
        ("x=$( ( echo hi ) ); echo $x", "hi\n"),
        ("( echo a ) && echo b", "a\nb\n"),
        ("( echo a ) || echo b", "a\n"),
        ("true && ( echo a )", "a\n"),
        ("false || ( echo a )", "a\n"),
        ("if ( true ); then echo y; fi", "y\n"),
        ("( false || echo y )", "y\n"),
        ("( ( echo a ) && echo b )", "a\nb\n"),
        ("( for i in a; do echo $i; done )", "a\n"),
        ("( if true; then echo y; fi )", "y\n"),
        ("( while false; do :; done; echo a )", "a\n"),
        ("( echo a | cat )", "a\n"),
        ("( true && echo y )", "y\n"),
        ("( echo \"quoted (paren)\" )", "quoted (paren)\n"),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: stderr={err}");
    }
}

/// The child's status is the shell's: `( exit 3 )` exits the child with 3, the
/// script's rc is 3, and the parent runs on (task #316).
#[test]
fn the_child_status_is_the_scripts_status() {
    let (out, err, rc) = run("( exit 3 )");
    assert_eq!((out.as_str(), rc), ("", 3), "{err}");
    let (out, err, rc) = run("( exit 3 ); echo after");
    assert_eq!((out.as_str(), rc), ("after\n", 0), "{err}");
}

/// Nothing the body did escapes the child: an assignment, a `cd` — the fork is
/// the isolation boundary (bash parity, task #316). The cwd row brackets the
/// subshell with the parent's own `pwd`, so it is deterministic wherever the
/// suite runs: the middle line is the child's, the two outer lines equal.
#[test]
fn body_state_dies_with_the_child() {
    let (out, err, rc) = run("( x=1 ); echo \"[$x]\"");
    assert_eq!((out.as_str(), err.as_str(), rc), ("[]\n", "", 0));
    let (out, err, rc) = run("pwd; ( cd /; pwd ); pwd");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(rc, 0, "{err}");
    assert_eq!(lines.len(), 3, "{err}");
    assert_eq!(lines[1], "/", "{err}");
    assert_eq!(lines[0], lines[2], "{err}");
}

/// The here-doc of the acceptance row: `( cat <<T )` + body + `T` — the region
/// the subshell's body claims feeds `cat` in the child (task #316).
#[test]
fn here_doc_of_the_subshell_body_feeds_the_command() {
    let (out, err, rc) = run("( cat <<T )\nbody\nT");
    assert_eq!((out.as_str(), err.as_str(), rc), ("body\n", "", 0));
}

/// A `break` inside a subshell of a loop dies with the child: the loop runs to
/// its end (bash rc 0 — with its own stderr warning that `break` is "only
/// meaningful in a loop", bash's subshell not inheriting the loop's scope; the
/// warning is the accepted divergence, the rc and stdout are parity).
#[test]
fn break_in_a_subshell_dies_with_the_child() {
    let (out, _err, rc) = run("for i in 1 2; do ( break ); echo $i; done");
    assert_eq!((out.as_str(), rc), ("1\n2\n", 0));
}

/// The tail redirections are the subshell's, applied in the child: the file
/// gets the body and the parent's stdout stays clean (task #316).
#[test]
fn tail_redirect_is_scoped_to_the_child() {
    let (a, _sa) = temp_path("redirect");
    let (out, err, rc) = run(&format!("( echo hi ) > {a}"));
    assert_eq!((out.as_str(), err.as_str(), rc), ("", "", 0));
    assert_eq!(body(&a), "hi\n");
}

/// The bare `&` behind the closer runs the subshell as a background job (the
/// #705 carrier gives it free: the segment's `&` split marks the closed block,
/// and the child's `wait` reaps it — bash parity, measured 2026-12-12).
#[test]
fn bare_ampersand_behind_the_closer_backgrounds_the_subshell() {
    let (out, err, rc) = run("( echo a ) &\nwait");
    assert_eq!((out.as_str(), err.as_str(), rc), ("a\n", "", 0));
}

/// The empty body and the missing closer are the parse-error family at the
/// house rc 1 (bash's rc 2 — the rc-1-vs-2 family), and the unclosed report
/// names the construct (task #277's family, task #316).
#[test]
fn empty_and_unclosed_are_the_parse_errors() {
    let (out, err, rc) = run("( )");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("subshell is empty"), "{err}");
    let (out, err, rc) = run("( echo a");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("'(' is missing its closing ')'"), "{err}");
}

/// The inner constructs the closer scan must not mistake for the subshell's:
/// a `case` clause's `)`, the arithmetic `(( … ))`, an array literal's `)` and
/// a definer's `()` pair — every one measured against bash 5.3.9 first
/// (2026-12-12), every one rc 0 (task #316).
#[test]
fn inner_constructs_keep_their_own_parens() {
    for (script, want) in [
        ("( case x in x) echo c ;; esac )", "c\n"),
        ("( case x in (a*) echo c ;; esac )", ""),
        ("( ((1)); echo a )", "a\n"),
        ("( ((1)) )", ""),
        ("( m=(1); echo ${m[0]} )", "1\n"),
        ("( m=(1 2); echo ${m[@]} )", "1 2\n"),
        ("( f() { :; }; f )", ""),
        ("( f() { echo f; } )", ""),
    ] {
        let (out, err, rc) = run(script);
        assert_eq!((out.as_str(), rc), (want, 0), "{script}: stderr={err}");
    }
}

/// The deferred shapes, pinned at their measured fdshell values with bash's in
/// the message: the subshell as a **pipeline stage** is task #749's (bash
/// prints `a` at rc 0, fdshell refuses the pipe at rc 1), and the **glued**
/// `(echo hi)` is the tokenizer word model's gap, task #750's (bash runs
/// `echo hi`, fdshell looks the word up).
#[test]
fn the_deferred_shapes_keep_their_owners() {
    let (out, err, rc) = run("( echo a ) | cat");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("unexpected pipe"), "{err}");
    let (out, err, rc) = run("(echo hi)");
    assert_eq!((out.as_str(), rc), ("", 1), "{err}");
    assert!(err.contains("\"(echo\" not found"), "{err}");
}
