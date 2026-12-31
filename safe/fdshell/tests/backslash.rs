#![allow(clippy::unwrap_used)]

use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::str;
use testutil::Scratch;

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

/// files to prove an escaped pattern byte never globs); each test gets its own.
fn scratch(names: &[&str]) -> Scratch {
    let guard = testutil::scratch("esc");
    for name in names {
        std::fs::write(guard.join(name), b"").unwrap();
    }
    guard
}

fn run_in(dir: &std::path::Path, script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .current_dir(dir)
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

/// A scratch dir of executable files, used as a scratch `PATH` so the folded
/// command name is looked up as a real file (bash runs `a\*` for a file `a*`).
fn scratch_bin(names: &[&str]) -> Scratch {
    let dir = scratch(names);
    for name in names {
        let path = dir.join(name);
        std::fs::write(&path, "#!/bin/sh\necho ran\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    dir
}

/// A scratch `PATH` dir of executable files with given script bodies.
fn scratch_bins(named: &[(&str, &str)]) -> Scratch {
    let dir = scratch(&[]);
    for (name, body) in named {
        let path = dir.join(name);
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    dir
}

/// Run in `dir` with `bin_dir` prepended to `PATH`.
fn run_with_path(
    dir: &std::path::Path,
    bin_dir: &std::path::Path,
    script: &str,
) -> (String, String, i32) {
    let path = format!("{}:{}", bin_dir.display(), std::env::var("PATH").unwrap());
    let output = Command::new(BIN)
        .current_dir(dir)
        .env("PATH", path)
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

fn names_in(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    v.sort();
    v
}

/// POSIX #4.1: the escape pair `\X` is the literal `X` (the backslash is
/// removed), so `a\*` prints `a*` and never globs the `a1`/`a2` files.
#[test]
fn escaped_star_is_a_literal_word() {
    let dir = scratch(&["a1", "a2", "ax", "foo.bar", "foo2"]);
    let (out, _err, code) = run_in(&dir, "echo a\\*");
    assert_eq!(code, 0);
    assert_eq!(out, "a*\n");
    // The escaped byte is mask-protected, so a leading escaped star is data.
    let (out, _err, code) = run_in(&dir, "echo \\*");
    assert_eq!(code, 0);
    assert_eq!(out, "*\n");
    // An escaped prefix leaves the rest of the word globs.
    let (out, _err, code) = run_in(&dir, "echo f\\oo\\.*");
    assert_eq!(code, 0);
    assert_eq!(out, "foo.bar\n");
}

/// The escaped space is one word byte: the pair is not an IFS split point.
#[test]
fn escaped_space_is_one_word() {
    let (out, _err, code) = run("builtin echo [a\\ b]");
    assert_eq!(code, 0);
    assert_eq!(out, "[a b]\n");
    // The escaped space stays inside the value: no word splitting on it.
    let (out, _err, code) = run("X=a\\ b; builtin echo [$X]");
    assert_eq!(code, 0);
    assert_eq!(out, "[a b]\n");
}

/// The escaped separators are word bytes: `;`, `|`, `&` never split the
/// command, and `>` is a word (bash backgrounds `a\&&b` — the accepted
/// divergence, README).
#[test]
fn escaped_separators_are_word_bytes() {
    let (out, _err, code) = run("builtin echo a\\;b");
    assert_eq!(code, 0);
    assert_eq!(out, "a;b\n");
    let (out, _err, code) = run("builtin echo a\\|b | cat");
    assert_eq!(code, 0);
    assert_eq!(out, "a|b\n");
    let (out, _err, code) = run("builtin echo a\\>b");
    assert_eq!(code, 0);
    assert_eq!(out, "a>b\n");
    // A `>` after an escaped `&` is still a redirect (bash: `2>1` fails).
    let (out, _err, code) = run("builtin echo 2\\>&1");
    assert_eq!(code, 0);
    assert_eq!(out, "2>&1\n");
}

/// An escaped `(`/`)` is a word byte: it never opens or closes a subshell,
/// and inside `$( … )` it keeps the body open (bash prints `a)b`).
#[test]
fn escaped_parens_are_word_bytes() {
    let (out, _err, code) = run("builtin echo a\\)b");
    assert_eq!(code, 0);
    assert_eq!(out, "a)b\n");
    let (out, _err, code) = run("builtin echo a\\(b");
    assert_eq!(code, 0);
    assert_eq!(out, "a(b\n");
    // The escaped `)` is data, so the substitution body ends at the real `)`.
    let (out, _err, code) = run("builtin echo $(echo a\\)b)");
    assert_eq!(code, 0);
    assert_eq!(out, "a)b\n");
}

/// An escaped brace is literal: brace expansion never sees a group.
#[test]
fn escaped_braces_are_literal() {
    let (out, _err, code) = run("builtin echo \\{a,b\\}");
    assert_eq!(code, 0);
    assert_eq!(out, "{a,b}\n");
    let (out, _err, code) = run("builtin echo a\\{b,c\\}");
    assert_eq!(code, 0);
    assert_eq!(out, "a{b,c}\n");
}

/// An escaped `#` is a word byte, not a comment; an escaped `~` is a literal
/// tilde; an escaped `\` folds to one backslash.
#[test]
fn escaped_comment_tilde_and_backslash() {
    let (out, _err, code) = run("builtin echo \\#hi");
    assert_eq!(code, 0);
    assert_eq!(out, "#hi\n");
    let (out, _err, code) = run("builtin echo \\~");
    assert_eq!(code, 0);
    assert_eq!(out, "~\n");
    let (out, _err, code) = run("builtin echo a\\\\b");
    assert_eq!(code, 0);
    assert_eq!(out, "a\\b\n");
}

/// `\<newline>` is a line continuation: both bytes are dropped.
#[test]
fn escaped_newline_is_a_line_continuation() {
    let (out, _err, code) = run("printf %s x\\\ny");
    assert_eq!(code, 0);
    assert_eq!(out, "xy");
}

/// The same join **at a word start** (task #570): bash removes the pair before
/// tokenization, so the tokenizer drops both bytes itself
/// (`parse/token/escape.rs::read_line_continuation`) and the row is the plain
/// command line that follows. The mid-word pin above is the folding surfaces'
/// path; the word-start gate is pinned in `parse/token/tests.rs`. Measured
/// against `bash -c` (5.3.9).
#[test]
fn a_join_at_a_word_start_happens_before_the_word() {
    let (out, err, code) = run("\\\nprintf %s ok");
    assert_eq!((out.as_str(), code), ("ok", 0), "{err}");
    // The word had already started (the empty `""` pair is a word of its own),
    // so the pair is word text and the folding surface drops it.
    let (out, err, code) = run("printf %s \"\"\\\nx");
    assert_eq!((out.as_str(), code), ("x", 0), "{err}");
}

/// Task #555 lands the same arm in the folding machine, so every mask-surface
/// word now joins across the pair and matches bash: word 0, the `builtin` and
/// `command` name words, the replacer (`exec`), and the redirect target. The
/// single-quoted control must stay parity: POSIX §2.2.3 gives a `'…'` span no
/// escape pair, and its literal backslash reaches the machine as the encoded
/// `\\` pair, so nothing is dropped (the kill row for a mask-blind arm that
/// drops too much).
#[test]
fn escaped_newline_joins_the_word_on_the_mask_surfaces() {
    for script in [
        "e\\\ncho hi",
        "builtin e\\\ncho hi",
        "command e\\\ncho hi",
        "exec ec\\\nho hi",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script}: stderr={err:?}");
        assert_eq!(out, "hi\n", "{script}: bash prints hi");
    }
    let dir = scratch(&[]);
    let (out, err, code) = run_in(&dir, "echo x > a\\\nb");
    assert_eq!((out.as_str(), code), ("", 0), "{err:?}");
    assert_eq!(names_in(&dir), vec!["ab".to_string()], "bash writes `ab`");
    assert_eq!(std::fs::read(dir.join("ab")).unwrap(), b"x\n");
    // The control: the filename is the word as written in the span, escape
    // pair and all (bash writes the same `a`+newline+`b` file).
    let (out, err, code) = run_in(&dir, "echo x > 'a\\\nb'");
    assert_eq!((out.as_str(), code), ("", 0), "{err:?}");
    assert_eq!(names_in(&dir), vec!["a\\\nb".to_string(), "ab".to_string()]);
    assert_eq!(std::fs::read(dir.join("a\\\nb")).unwrap(), b"x\n");
}

/// The escaped `$` and backtick are literal: no expansion, no command
/// substitution.
#[test]
fn escaped_dollar_and_backtick_are_literal() {
    let (out, _err, code) = run("X=hi; builtin echo a\\$X");
    assert_eq!(code, 0);
    assert_eq!(out, "a$X\n");
    let (out, _err, code) = run("printf %s a\\`b");
    assert_eq!(code, 0);
    assert_eq!(out, "a`b");
}

/// A trailing `\` at end of input keeps its backslash (bash prints `[a\]`).
#[test]
fn trailing_backslash_is_kept() {
    let (out, _err, code) = run("printf \"[%s]\" a\\");
    assert_eq!(code, 0);
    assert_eq!(out, "[a\\]");
}

/// POSIX #4.2 is unchanged: inside double quotes the pair is kept for the
/// builtin, so `printf` still interprets `\n`.
#[test]
fn quoted_escape_rules_are_unchanged() {
    let (out, _err, code) = run("printf \"a\\*b\"");
    assert_eq!(code, 0);
    assert_eq!(out, "a\\*b");
    let (out, _err, code) = run("printf \"%s\n\" hello");
    assert_eq!(code, 0);
    assert_eq!(out, "hello\n");
    let (out, _err, code) = run("builtin echo \"a\\\"b\"; builtin echo hi");
    assert_eq!(code, 0);
    assert_eq!(out, "a\"b\nhi\n");
}

/// A delimiter word folds its unquoted escape pairs (`<<E\OF` delimits `EOF`),
/// a quoted delimiter keeps the pair, and `echo a\<<X` is one word. The same
/// pair is a POSIX quote operator, so it also makes the body literal (task
/// #263): the fold is what matches the `EOF` terminator, the escape is what
/// keeps `$X` unexpanded.
#[test]
fn heredoc_delimiter_folds_escape_pairs() {
    let (out, err, code) = run("cat <<E\\OF\nbody\nEOF\n");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "body\n");
    let (out, err, code) = run("X=zzz; cat <<E\\OF\n$X\nEOF\n");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "$X\n", "a folded pair delimits AND quotes the body");
    // A quoted delimiter: the pair is literal, so the terminator is `E\OF`.
    let (out, err, code) = run("cat <<\"E\\OF\"\nbody\nE\\OF\n");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "body\n");
    // The escape pair `\<` folds to a literal `<`, so no operator is formed.
    let (out, _err, code) = run("printf %s a\\<<X");
    assert_eq!(code, 0);
    assert_eq!(out, "a<<X");
}

/// An escape pair in the name makes the word a plain command word: `\X=1`
/// runs the command `X=1` (not found), never an assignment.
#[test]
fn escaped_name_is_not_an_assignment() {
    let (out, _err, code) = run("\\X=1; builtin echo hi");
    assert_eq!(out, "hi\n");
    assert_eq!(code, 0);
    // The assignment form with a quoted name is still an assignment.
    let (out, _err, code) = run("X=a\\ b; builtin echo [$X]");
    assert_eq!(code, 0);
    assert_eq!(out, "[a b]\n");
}

/// An escaped separator byte is a word byte: the field count proves the word
/// is one (`set -- a\ b` is one positional), and `a\&&b` prints `a&&b` (the
/// accepted divergence — bash backgrounds `a&`, no job control in fdshell).
#[test]
fn escaped_separators_keep_one_field() {
    let (out, _err, code) = run("set -- a\\ b; builtin echo $#");
    assert_eq!(code, 0);
    assert_eq!(out, "1\n");
    let (out, _err, code) = run("builtin echo a\\&b");
    assert_eq!(code, 0);
    assert_eq!(out, "a&b\n");
    let (out, _err, code) = run("builtin echo a\\&&b");
    assert_eq!(code, 0);
    assert_eq!(out, "a&&b\n");
}

/// An escape pair inside a `case` pattern is a literal member: `f\*o` matches
/// the name `f*o` and never `foobar`. The pattern carries its own quote mask
/// (task #280), so the pair folds in the matcher's `\X` arm and the glob
/// characters of `?`/`[...]` are pattern characters too
/// (`tests/case.rs::case_pattern_globs_like_a_bash_pattern`).
#[test]
fn case_pattern_escape_is_literal() {
    let (out, _err, code) = run("case f*o in f\\*o) builtin echo y;; esac");
    assert_eq!(code, 0);
    assert_eq!(out, "y\n");
    let (out, _err, code) = run("case foobar in f\\*o) builtin echo y;; esac");
    assert_eq!(code, 0);
    assert_eq!(out, "");
    // The word side, task #269: a quoted word keeps its escape pair, so the
    // pattern's literal `f*o` no longer matches it (bash agrees), and a word
    // without the pair does.
    let (out, _err, code) = run("case \"f\\*o\" in f\\*o) builtin echo y;; esac");
    assert_eq!(code, 0);
    assert_eq!(out, "");
    let (out, _err, code) = run("case \"f*o\" in f\\*o) builtin echo y;; esac");
    assert_eq!(code, 0);
    assert_eq!(out, "y\n", "bash prints y");
}

/// The arith lexers do not fold escape pairs, so `$((1\+2))` is an arithmetic
/// syntax error (as in bash), rc 1.
#[test]
fn escape_pair_in_arith_is_a_syntax_error() {
    let (_out, err, code) = run("builtin echo $((1\\+2))");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(
        err.contains("arithmetic expression has a syntax error"),
        "stderr={err:?}"
    );
}

/// POSIX #4.2: inside double quotes every `\<char>` other than
/// `\$`/`\\`/`` \` `` keeps the backslash, and `\"` yields a literal quote.
#[test]
fn in_quote_escape_rules_are_unchanged() {
    let (out, _err, code) = run("builtin echo \"a\\ b\"");
    assert_eq!(code, 0);
    assert_eq!(out, "a\\ b\n");
    let (out, _err, code) = run("builtin echo \"a\\nc\"");
    assert_eq!(code, 0);
    assert_eq!(out, "a\\nc\n");
    let (out, _err, code) = run("X=hi; builtin echo \"a\\$X\"");
    assert_eq!(code, 0);
    assert_eq!(out, "a$X\n");
    let (out, _err, code) = run("builtin echo \"a\\\\b\"");
    assert_eq!(code, 0);
    assert_eq!(out, "a\\b\n");
    // `` \` `` collapses to a literal backtick, never a command substitution
    // (task #216; killable only now that the pipeline expands backticks).
    let (out, _err, code) = run("builtin echo \"a\\`b\"");
    assert_eq!(code, 0);
    assert_eq!(out, "a`b\n");
}

/// An alias body runs the normal tokenizer, so an escape pair after the alias
/// is folded by the same rule: `alias e=echo; e a\*` prints `a*`.
#[test]
fn alias_body_takes_the_same_escape_rule() {
    let (out, _err, code) = run("alias e=echo; e a\\*");
    assert_eq!(code, 0);
    assert_eq!(out, "a*\n");
}

/// Word 0 goes through the substitution pass (task #268), so its escape pairs
/// fold before every lookup surface: builtin dispatch, `command`/`builtin`
/// keywords, `if` body, and `exec` (whose command word is the same surface).
/// Bash folds word 0 at tokenization, so `e\cho hi` runs `echo` — fdshell runs
/// the same name.
#[test]
fn command_name_folds_escape_pairs() {
    for script in ["e\\cho hi", "command e\\cho hi", "builtin e\\cho hi"] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script}: stderr={err:?}");
        assert_eq!(out, "hi\n", "{script}");
    }
    let (out, _err, code) = run("if e\\cho hi; then builtin echo t; fi");
    assert_eq!(code, 0);
    assert_eq!(out, "hi\nt\n");
    // `exec` replaces the shell with the folded command word.
    let (out, err, code) = run("exec e\\cho hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n");
    // `exec builtin` folds the builtin name word (fdshell-only surface: bash
    // has no `builtin` command, so it reports `builtin` not found, rc 127).
    let (out, err, code) = run("exec builtin e\\cho hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n");
    // With `builtin_first` on, the folded `exec` word is matched against the
    // builtin table before the `PATH` lookup (a fdshell-only option).
    let (out, err, code) = run("set -o builtin_first; exec e\\cho hi");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n");
    // The fold reads word 0's own quote mask: a quoted command word keeps its
    // pair, so the literal name `e\cho` is looked up and not found (bash
    // reports `e\cho: command not found` with rc 127; fdshell's missing-command
    // exit is rc 1 — README "Limitations").
    let (_out, err, code) = run("\"e\\cho\" hi");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("e\\cho"), "stderr={err:?}");
}

/// The folded command name is what the glob and the `PATH` lookup see, so an
/// escaped star matches a file literally named `a*`, and an escaped `=` reaches
/// the executable named `X=1` (bash runs it, rc 0).
#[test]
fn folded_command_name_is_looked_up_in_path() {
    let cwd = scratch(&[]);
    let bin = scratch_bin(&["a*", "X=1"]);
    let (out, err, code) = run_with_path(&cwd, &bin, "a\\*");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "ran\n");
    // A `NAME=value`-shaped word with an escaped `=` is a command, not an
    // assignment: the folded `X=1` is the file that runs.
    let (out, err, code) = run_with_path(&cwd, &bin, "\\X=1");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "ran\n");
}

/// A redirect target is folded at open time: `> a\*b` writes the file named
/// `a*b`, never a file named `a\*b` (bash folds the target word).
#[test]
fn redirect_target_folds_escape_pairs() {
    let dir = scratch(&[]);
    let (out, err, code) = run_in(&dir, "echo hi > a\\*b");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "");
    assert_eq!(names_in(&dir), vec!["a*b".to_string()]);
    assert_eq!(std::fs::read(dir.join("a*b")).unwrap(), b"hi\n");
    // `>>` appends to the same folded name.
    let (out, err, code) = run_in(&dir, "echo yo >> a\\*b");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "");
    assert_eq!(names_in(&dir), vec!["a*b".to_string()]);
    assert_eq!(std::fs::read(dir.join("a*b")).unwrap(), b"hi\nyo\n");
    // The read form opens the folded name too (external `cat`).
    let (out, err, code) = run_in(&dir, "cat < a\\*b");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\nyo\n");
}

/// The `for … in` list words are folded before globbing: `a\ b` is one word,
/// and an escaped star is a literal member that globs nothing.
#[test]
fn for_list_words_fold_escape_pairs() {
    let dir = scratch(&["a*", "a1"]);
    let (out, _err, code) = run_in(&dir, "for x in a\\ b; do printf \"[%s]\" \"$x\"; done");
    assert_eq!(code, 0);
    assert_eq!(out, "[a b]");
    let (out, _err, code) = run_in(&dir, "for x in a\\* b; do printf \"[%s]\" \"$x\"; done");
    assert_eq!(code, 0);
    assert_eq!(out, "[a*][b]");
    // An unescaped star in the list still globs (only the pair is folded).
    let (out, _err, code) = run_in(&dir, "for x in a*; do printf \"[%s]\" \"$x\"; done");
    assert_eq!(code, 0);
    assert_eq!(out, "[a*][a1]");
}

/// Task #632 (bash 5.3.20 measured 2026-12-15: `a*: command not found`, rc 127):
/// the alias words expand before the grammar reads them, so the name folds like
/// every other word's and the lookup misses — the table is keyed on the folded
/// name in both shells (the row below is the store's own answer).
#[test]
fn the_alias_name_folds_like_any_other_word() {
    let (_, err, code) = run("alias a\\*=echo; alias");
    assert_eq!(code, 0, "stderr={err:?}");
    let (_out, err, code) = run("alias a\\*=echo; a\\* hi");
    assert_eq!(code, 1, "the lookup misses, as bash's does: {err:?}");
}

/// Accepted divergence, pinned: keyword recognition runs on the raw token text,
/// so an escaped keyword word is not a keyword. `b\uiltin echo hi` and
/// `comm\and echo hi` look the folded name (`builtin`/`command`) up on `PATH` and
/// fail (rc 1), while bash recognizes the folded word as the keyword and prints
/// `hi` rc 0; `i\if` is not the `if` keyword, so `if`/`then`/`fi` run as commands
/// (bash reports a syntax error rc 2). This follows the plan's design: the word's
/// syntax position is where the pair sits (LESSONS rule 5).
#[test]
fn keyword_recognition_runs_on_the_raw_token() {
    for (script, name) in [
        ("b\\uiltin echo hi", "builtin"),
        ("comm\\and echo hi", "command"),
    ] {
        let (_out, err, code) = run(script);
        assert_eq!(code, 1, "{script}: stderr={err:?}");
        assert!(err.contains(name), "{script}: stderr={err:?}");
    }
    // Task #436 splits this row in two: the folded name on its own still runs as
    // a command (bash rc 1, `bash: iif: command not found`), and with the `fi`
    // behind it the line is refused before anything runs — bash rc 2 with a syntax
    // error, fdshell rc 1 naming the closer that closes no block.
    let (_out, err, code) = run("i\\if true");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(
        err.contains("iif"),
        "the folded name runs as a command, stderr={err:?}"
    );
    let (_out, err, code) = run("i\\if true; then builtin echo yes; fi");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(
        err.contains("stray 'fi' — it closes no open block"),
        "bash rc 2; the closer closes nothing, stderr={err:?}"
    );
}

/// The `command` keyword path (`kw = 1`) must keep the command *name* word out of
/// the scoped-assignment range: `command X=1` runs the `PATH` file named `X=1` with
/// `X` unset, so it prints `[]` (bash prints `[]`). A range widened by one word
/// (`args_from` instead of `args_from - 1`) treats the name as the assignment
/// `X=1` and prints `[1]`.
#[test]
fn command_keyword_keeps_the_name_word_out_of_the_env_prefix() {
    let cwd = scratch(&[]);
    let bin = scratch_bins(&[("X=1", "#!/bin/sh\necho \"[$X]\"\n")]);
    for script in ["command X=1", "A=2 command X=1"] {
        let (out, err, code) = run_with_path(&cwd, &bin, script);
        assert_eq!(code, 0, "{script}: stderr={err:?}");
        assert_eq!(out, "[]\n", "{script}: bash prints []");
    }
}

/// The escape-pair twin of task **#396**'s boundary-rule gate: `\for((…)`
/// keeps the escape pair in the word text (the kill row of the LESSONS entry
/// `alias_name_keeps_the_escape_pair` mechanism), so the text is not the
/// reserved word and the metacharacter does not split it. The word runs as the
/// command the tokenizer saw, bash rejects the line with rc 2, and the answer
/// is what `master` gave.
#[test]
fn an_escaped_keyword_glued_to_a_metacharacter_stays_a_command_word() {
    // The escape pair alone: the word stays the command the tokenizer saw (bash
    // rc 2 on the syntax error, fdshell's rc-1 lookup message).
    let (out, err, code) = run("\\for((i=0;i<2;i++))");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(err.contains("\"for((i=0\" not found"), "{err:?}");
    // With `do`/`done` behind it, task #436's preflight refuses the whole line
    // before the lookup — bash rc 2, fdshell rc 1 on the stray closer.
    let (out, err, code) = run("\\for((i=0;i<2;i++));do :;done");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(
        err.contains("stray 'done' — it closes no open block"),
        "bash rc 2; nothing runs, {err:?}"
    );
}

/// Task #731 (bash 5.3.20 measured on this branch): bash folds `\$` to a
/// literal `$` and *still* rejects `echo x\$((1+1))` at rc 2, because `(` is a
/// metacharacter in argument position there — `x((1+1))`, `a(b)`, `a) b` and
/// `x\$(echo hi)` error the same way, so the fold is incidental
/// (LESSONS: "The \$+(( syntax error is the argument-position metacharacter
/// rule"). The accepted reading is POSIX_COMPATIBILITY.md "Operators are
/// recognized at word starts"; the syntax-error half is #750's operator-token
/// migration, and the fold side is already at parity in the two rows below.
#[test]
fn the_escaped_dollar_before_a_double_paren_stays_word_data() {
    // The folded `$` is not an arith trigger: the paren bytes stay word data,
    // and echo joins them (`)` is a separator, so the empty words print).
    let (out, err, code) = run("echo x\\$((1+1))");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "x$((1+1 ) )\n", "bash rejects the line at rc 2");
    let (out, err, code) = run("echo \\$((1+1))");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "$((1+1 ) )\n", "the argument is the literal `$((1+1`");
    // The redirect target is a substitution surface, so the pair folds there
    // too (task #278): the file is named `x$((1+1`, not `x\$((1+1`.
    let dir = scratch(&[]);
    let (out, err, code) = run_in(&dir, "echo hi > x\\$((1+1))");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "");
    assert_eq!(names_in(&dir), vec!["x$((1+1".to_string()]);
    // Word 0 folds the same way, and the folded `$` never opens an arith: the
    // folded name is looked up and not found (bash reports rc 2 instead).
    let (_out, err, code) = run("\\$((1+1))");
    assert_eq!(code, 1, "stderr={err:?}");
    assert!(err.contains("$((1+1"), "stderr={err:?}");
    // The fold's own rows, at parity in both shells: every paren escaped, and
    // the quoted span (no unquoted `((` region to read).
    let (out, err, code) = run("echo x\\$\\(\\(1+1\\)\\)");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "x$((1+1))\n");
    let (out, err, code) = run("echo \"x\\$((1+1))\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "x$((1+1))\n");
}

/// Task #765's surface 4 — the **mid-word** pair, which #573's edges-only fold
/// cannot reach: `d\<NL>one` is bash's `done`, and a pair between a keyword and its
/// boundary byte glues them (`done\<NL>>f` is the closer with its redirect). The
/// recognition table now reads the **full** fold (`continuations_folded`), quote
/// aware: a pair inside a plain `'…'` span stays literal (POSIX §2.2.3), inside `"`
/// and bare it drops. Measured 2026-12-19 against `bash -c` (5.3.20) on this host,
/// without a pipeline.
#[test]
fn a_mid_word_pair_is_folded_where_the_keyword_table_reads() {
    let (out, err, code) = run("for i in 1 2; do echo a; d\\\none");
    assert_eq!((out.as_str(), code), ("a\na\n", 0), "{err}");
    let dir = scratch(&[]);
    let (out, err, code) = run_in(&dir, "for i in 1 2; do echo a; done\\\n>f");
    assert_eq!((out.as_str(), code), ("", 0), "{err:?}");
    assert_eq!(names_in(&dir), vec!["f".to_string()], "bash writes `f`");
    // The guard the full fold must not cross: a `\` with no line break behind it is
    // no continuation, so the closer stays glued to its word (bash rc 2).
    let (out, err, code) = run("for i in 1 2; do echo a; done\\");
    assert_eq!((out.as_str(), code), ("", 1), "{err:?}");
}

/// Task #765's surface 1 — the **opener** side. The segment scan's run gate read the
/// first word with a word-break set that includes the pair's `\n`, so `\<NL>if` read
/// as the word `\` and `opens_run`/`keyword_delta` never saw `if`: the pairing
/// carried two `Fi` frames and the block stayed open. The pair now drops before the
/// run's first word is read, and every seed offset counts its bytes. Measured
/// 2026-12-19 against `bash -c` (5.3.20) on this host, without a pipeline.
#[test]
fn a_pair_before_a_block_opener_is_dropped_before_the_first_word() {
    // The pair shares the run with the statement before it, and the pair alone
    // opens the block — one row per opener family.
    let (out, err, code) = run("echo x; \\\nif true; then echo a; fi");
    assert_eq!((out.as_str(), code), ("x\na\n", 0), "{err}");
    let (out, err, code) = run("\\\nif true; then echo a; fi");
    assert_eq!((out.as_str(), code), ("a\n", 0), "{err}");
    let (out, err, code) = run("\\\nwhile false; do :; done");
    assert_eq!((out.as_str(), code), ("", 0), "{err}");
    let (out, err, code) = run("\\\nfor ((i=0; i<1; i=i+1)) { echo a; }");
    assert_eq!((out.as_str(), code), ("a\n", 0), "{err}");
    let (out, err, code) = run("\\\n{ echo a; }");
    assert_eq!((out.as_str(), code), ("a\n", 0), "{err}");
    // The definer: a function body runs when called, so the definition itself is
    // silent at rc 0.
    let (out, err, code) = run("\\\nf() { echo a; }");
    assert_eq!((out.as_str(), code), ("", 0), "{err}");
}

/// Task #766 — the **end-of-line** pair, the row the bug report opens with. bash
/// removes a `\<newline>` pair before tokenizing, so the join has to survive the
/// trim that hands a unit's text to the tokenizer: a plain trim ate the pair's
/// newline and left a bare `\`, which is byte-identical to bash's end-of-**input**
/// shape (the third row below) — so no site downstream of the trim could tell the
/// join from the literal. Every row is measured against `bash` 5.3.20 on this host.
#[test]
fn an_end_of_line_pair_is_joined_where_a_plain_trim_left_a_literal() {
    // The word: `echo a\` + break is `echo a`.
    let (out, err, code) = run("echo a\\\n");
    assert_eq!((out.as_str(), code), ("a\n", 0), "{err}");
    // The pair mid-word joins the two lines into one argument.
    let (out, err, code) = run("printf \"[%s]\" a\\\nb\n");
    assert_eq!((out.as_str(), code), ("[ab]", 0), "{err}");
    // End of **input**: no break to pair with, so the `\` stays literal — the row
    // the join has to leave alone.
    let (out, err, code) = run("echo a\\");
    assert_eq!((out.as_str(), code), ("a\\\n", 0), "{err}");
    // The run's parity decides it: an odd run's last `\` is the pair's head, an
    // even run's is an escaped backslash and the break is a plain line end.
    let (out, err, code) = run("echo a\\\\\\\n");
    assert_eq!((out.as_str(), code), ("a\\\n", 0), "{err}");
    let (out, err, code) = run("echo a\\\\\n");
    assert_eq!((out.as_str(), code), ("a\\\n", 0), "{err}");
    // A pair inside a plain `'…'` span is literal data (POSIX §2.2.3); inside `"`
    // and bare it folds.
    let (out, err, code) = run("printf '[%s]' 'a\\\nb'\n");
    assert_eq!((out.as_str(), code), ("[a\\\nb]", 0), "{err}");
    let (out, err, code) = run("echo \"a\\\nb\"\n");
    assert_eq!((out.as_str(), code), ("ab\n", 0), "{err}");
    // Whitespace behind the pair is still padding, and a pair behind a `#`
    // comment line joins the statement onto it.
    let (out, err, code) = run("echo a\\\n   \n");
    assert_eq!((out.as_str(), code), ("a\n", 0), "{err}");
    let (out, err, code) = run("echo a\\\n# c\n");
    assert_eq!((out.as_str(), code), ("a# c\n", 0), "{err}");
}

/// Task #766's headline row: the pair at the end of a **block's** last line. The
/// block's command text is trimmed by its own site, so a plain trim left `f\` as
/// the redirect target and wrote the file `f\` where bash writes `f`.
#[test]
fn an_end_of_line_pair_does_not_reach_a_redirect_target() {
    let dir = scratch(&[]);
    let (out, err, code) = run_in(&dir, "for i in 1 2; do echo x; done>f\\\n");
    assert_eq!((out.as_str(), code), ("", 0), "{err}");
    assert_eq!(std::fs::read(dir.join("f")).unwrap(), b"x\nx\n");
    assert!(!dir.join("f\\").exists(), "no `f\\` target beside it");
    // The same row on a plain statement: the pair joins the target's last word.
    let dir = scratch(&[]);
    let (out, err, code) = run_in(&dir, "echo x >f\\\ny\n");
    assert_eq!((out.as_str(), code), ("", 0), "{err}");
    assert_eq!(std::fs::read(dir.join("fy")).unwrap(), b"x\n");
}

/// Task #766's deferred-`&` path: the background word is buffered by the segment
/// scan's own pending text, a second trim site beside the run's. A plain trim left
/// the pair's `\` in the buffered word, so `echo a\` + break + `&` printed `a\`.
#[test]
fn an_end_of_line_pair_is_joined_in_the_deferred_background_word() {
    let (out, err, code) = run("echo a\\\n&\n");
    assert_eq!((out.as_str(), code), ("a\n", 0), "{err}");
    let (out, err, code) = run("true && echo a\\\n&\n");
    assert_eq!((out.as_str(), code), ("a\n", 0), "{err}");
}

/// Task #817: a pair whose tail holds no command — a comment-only tail
/// or end of input — is bash's empty script, not a command named `\`.
/// Measured bash parity.
#[test]
fn a_pair_with_no_command_behind_it_is_empty() {
    for script in [
        "\\\n# c",
        "\\\n  # c",
        "\\\n\t# c",
        "\\\n#",
        "\\\n# c\\\n# d",
        "\\\n",
        "echo x; \\\n# c",
    ] {
        let (out, err, code) = run(script);
        let want = if script.starts_with("echo") {
            "x\n"
        } else {
            ""
        };
        assert_eq!((out.as_str(), code), (want, 0), "{script}: {err}");
    }
    // Controls: a command behind the pair still runs, behind a comment
    // line too.
    let (out, err, code) = run("\\\necho a");
    assert_eq!((out.as_str(), code), ("a\n", 0), "{err}");
    let (out, err, code) = run("\\\n# c\necho a");
    assert_eq!((out.as_str(), code), ("a\n", 0), "{err}");
}

/// Task #816: a pair behind whitespace inside a run is no word byte,
/// so the first word starts behind every pair. Measured bash parity.
#[test]
fn a_pair_behind_whitespace_inside_a_run_is_no_word_byte() {
    for script in [
        "\\\n  \\\nf() { echo a; }; f",
        "\\\n  \\\nif true; then echo a; fi",
        "\\\n  \\\nfunction f() { echo a; }; f",
        "\\\n  if true; then echo a; fi",
        "true && \\\n  \\\nif true; then echo a; fi",
        "f\\\n() { echo a; }; f",
        "f\\\n\\\n() { echo a; }; f",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("a\n", 0), "{script}: {err}");
    }
    // The `wait` twin: a pair behind whitespace opens the builtin's
    // first word the same way — rc 0, no output.
    let (out, err, code) = run("\\\n  \\\nwait");
    assert_eq!((out.as_str(), code), ("", 0), "{err}");
}

/// Task #818: an escaped whitespace byte at the end of a line is word
/// content, not padding. The trim that hands a unit's text to the
/// tokenizer kept only the `\<newline>` pair's tail; an escaped space or
/// tab was eaten, leaving a bare `\` that printed literally. Measured
/// against bash 5.3.20 on this host.
#[test]
fn an_escaped_whitespace_byte_at_end_of_line_is_word_content() {
    let (out, err, code) = run("echo a\\ \n");
    assert_eq!((out.as_str(), code), ("a \n", 0), "{err}");
    let (out, err, code) = run("echo a\\\t\n");
    assert_eq!((out.as_str(), code), ("a\t\n", 0), "{err}");
    let (out, err, code) = run("printf '[%s]\\n' a\\ \n");
    assert_eq!((out.as_str(), code), ("[a ]\n", 0), "{err}");
    let (out, err, code) = run("echo b a\\ \n");
    assert_eq!((out.as_str(), code), ("b a \n", 0), "{err}");
    // Controls: mid-word escapes, a quoted span, and an even `\` run.
    let (out, err, code) = run("echo a\\ b\n");
    assert_eq!((out.as_str(), code), ("a b\n", 0), "{err}");
    let (out, err, code) = run("printf '[%s]\\n' 'a\\ '\n");
    assert_eq!((out.as_str(), code), ("[a\\ ]\n", 0), "{err}");
    let (out, err, code) = run("echo a\\\\ \n");
    assert_eq!((out.as_str(), code), ("a\\\n", 0), "{err}");
}

/// Task #871: a `(` joined to the preceding word only by a folded
/// `\<newline>` pair is a syntax error in bash's pre-tokenization fold
/// (rc 2 there, rc 1 here, the parse-error family) — no stdout, the error
/// names the `(`. The direct glued spelling stays word data (task #750).
#[test]
fn a_fold_created_paren_is_a_parse_error() {
    for script in [
        "echo $+\\\n(1+2)",
        "echo a\\\n(1)",
        "echo $x\\\n(1+2)",
        "echo $+\\\n((1+2))",
        "echo f\\\n(1)",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            ("", 1),
            "{script}: stdout={out:?} err={err}"
        );
        assert!(
            err.contains("line continuation joined a '('"),
            "{script}: err={err}"
        );
    }
}

/// Task #871: the folded shapes that stay word data — a pair joining a
/// plain word, the definer's `()`, the array literal's `=(…)`, and a pair
/// inside quotes — run exactly as the direct spellings do.
#[test]
fn folded_word_data_shapes_run_as_the_direct_spellings() {
    let (out, err, code) = run("echo $+\\\n+2");
    assert_eq!((out.as_str(), code), ("$++2\n", 0), "{err}");
    let (out, err, code) = run("echo a(1)");
    assert_eq!((out.as_str(), code), ("a(1 )\n", 0), "{err}");
    let (out, err, code) = run("f\\\n() { echo a; }; f");
    assert_eq!((out.as_str(), code), ("a\n", 0), "{err}");
    let (out, err, code) = run("m=\\\n(1 2); echo ${m[0]}");
    assert_eq!((out.as_str(), code), ("1\n", 0), "{err}");
    let (out, err, code) = run("echo \"x\\\n(1)\"");
    assert_eq!((out.as_str(), code), ("x(1)\n", 0), "{err}");
}

/// Task #871 (re-work): a folded `\<newline>` pair before a `(` inside
/// `[[ … ]]` keeps the conditional's `(` rule — the guard must not fire
/// when the whole statement is tokenized in statement mode before the
/// body is extracted. Matching and non-matching `=~` rows, the `if`
/// condition and the `&&` forms run as bash 5.3.20 does, with no parse
/// error; the `a\<newline>(b) == x` row answers exactly as the direct
/// `a(b)` spelling does (a `[[ ]]` grammar error, not a continuation
/// error), and a folded `(` outside `[[ … ]]` still fails.
#[test]
fn a_fold_created_paren_inside_brackets_is_word_data() {
    let (out, err, code) = run("[[ ab =~ a\\\n(b) ]]");
    assert_eq!((out.as_str(), code, err.as_str()), ("", 0, ""), "{err}");
    let (out, err, code) = run("[[ x =~ a\\\n(b) ]]");
    assert_eq!((out.as_str(), code, err.as_str()), ("", 1, ""), "{err}");
    let (out, err, code) = run("[[ a\\\n(b) == x ]]");
    assert_eq!((out.as_str(), code), ("", 1), "{err}");
    assert!(
        err.contains("malformed expression") && !err.contains("line continuation"),
        "{err}: folded row must answer as the direct `a(b)` spelling"
    );
    let (out, err, code) = run("if [[ ab =~ a\\\n(b) ]]; then echo yes; else echo no; fi");
    assert_eq!((out.as_str(), code), ("yes\n", 0), "{err}");
    let (out, err, code) = run("if [[ x =~ a\\\n(b) ]]; then echo yes; else echo no; fi");
    assert_eq!((out.as_str(), code), ("no\n", 0), "{err}");
    let (out, err, code) = run("[[ ab =~ a\\\n(b) ]] && echo yes");
    assert_eq!((out.as_str(), code), ("yes\n", 0), "{err}");
    let (out, err, code) = run("[[ x =~ a\\\n(b) ]] && echo yes || echo no");
    assert_eq!((out.as_str(), code), ("no\n", 0), "{err}");
    // The guard still fires behind `]]`, on the next command.
    let (out, err, code) = run("[[ ab =~ a\\\n(b) ]] && echo $+\\\n(1+2)");
    assert_eq!((out.as_str(), code), ("", 1), "{err}");
    assert!(err.contains("line continuation joined a '('"), "{err}");
}
