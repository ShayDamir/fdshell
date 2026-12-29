#![allow(clippy::unwrap_used)]

use super::*;
use crate::intercept::try_intercept;
use crate::mask::MaskBit;
use crate::parse::{BuiltinPrefix, CommandLine};
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use std::os::unix::fs::PermissionsExt;
use sys::{ImportedStr, Origin, Position, ShortCStr};

fn s(text: &str) -> ShortCStr {
    ShortCStr::from_vec(text.as_bytes().to_vec()).unwrap()
}

fn bytes(word: &ShortCStr) -> Vec<u8> {
    word.as_bytes().unwrap().to_vec()
}

/// A `hash` command line with **real** masks: `quoted` sets every mask bit of
/// every word, the raw form clears them. Never an empty mask — an empty mask
/// reads as fully quoted and silently disables the split and glob rows
/// (LESSONS "No substitution surface takes an empty mask").
fn cmdline(args: &[&str], quoted: bool) -> CommandLine {
    CommandLine {
        prefix: BuiltinPrefix::None,
        command: c"hash".into(),
        command_mask: vec![],
        command_span: vec![],
        command_quoted: false,
        env_assigns: vec![],
        args: args.iter().map(|a| s(a)).collect(),
        args_mask: args
            .iter()
            .map(|a| vec![MaskBit::from_quoted(quoted); a.len()])
            .collect(),
        args_span: vec![vec![]; args.len()],
        args_quoted: vec![quoted; args.len()],
        captures: vec![],
        redirects: vec![],
        pidvar: None,
        bg_force: false,
    }
}

fn line(args: &[&str]) -> Vec<u8> {
    if args.is_empty() {
        b"hash".to_vec()
    } else {
        format!("hash {}", args.join(" ")).into_bytes()
    }
}

fn run(
    args: &[&str],
    cell: &ForkCell<ShellState>,
) -> Result<Option<Vec<ShortCStr>>, Report<CmdError>> {
    run_hash(&line(args), &cmdline(args, false), cell)
}

fn set_var(cell: &ForkCell<ShellState>, name: &str, value: &str) {
    cell.borrow_mut()
        .unwrap()
        .set_var(s(name), ImportedStr::shell(s(value)));
}

/// The table's entry for `name`, if any.
fn entry(cell: &ForkCell<ShellState>, name: &str) -> Option<Vec<u8>> {
    let state = cell.borrow().unwrap();
    state.hash_table.get(&s(name)).map(|pin| bytes(&pin.path))
}

/// The status `hash` left in the state (the rc the shell reports).
fn status(cell: &ForkCell<ShellState>) -> i32 {
    cell.borrow().unwrap().last_status.exit_code()
}

/// The table key is the **expanded** name, the same shape word 0's expansion
/// stores (`prehash`), so `hash $n` and `$n` meet on the key `ls`.
#[test]
fn parameter_expansion_names_the_key() {
    let cell = ForkCell::new(ShellState::new());
    set_var(&cell, "n", "ls");
    run(&["$n", "/bin/true"], &cell).unwrap();
    assert_eq!(entry(&cell, "ls").as_deref(), Some(b"/bin/true".as_slice()));
    assert!(
        entry(&cell, "$n").is_none(),
        "the raw word must not be the key"
    );
}

/// The escape pair folds inside the substitution: the key is `a*`, and the
/// folded `*` is mask-protected, so no glob runs at the CWD.
#[test]
fn escape_pair_folds_into_the_key() {
    let cell = ForkCell::new(ShellState::new());
    run(&[r"a\*", "/tmp/pinned"], &cell).unwrap();
    assert_eq!(
        entry(&cell, "a*").as_deref(),
        Some(b"/tmp/pinned".as_slice())
    );
}

/// A fully quoted word is one literal field: no split, no glob, and the
/// `*` stays a pattern byte in the key.
#[test]
fn quoted_name_is_the_literal_key() {
    let cell = ForkCell::new(ShellState::new());
    run_hash(
        &line(&["a*", "/tmp/pinned"]),
        &cmdline(&["a*", "/tmp/pinned"], true),
        &cell,
    )
    .unwrap();
    assert_eq!(
        entry(&cell, "a*").as_deref(),
        Some(b"/tmp/pinned".as_slice())
    );
}

/// A command substitution names the key, and the option word is read **after**
/// the expansion: `hash $(echo -r)` clears the table.
#[test]
fn command_substitution_expands_the_name_and_the_option() {
    let cell = ForkCell::new(ShellState::new());
    run(&["ls", "/bin/true"], &cell).unwrap();
    assert!(entry(&cell, "ls").is_some());
    run(&["$(echo -r)"], &cell).unwrap();
    assert_eq!(status(&cell), 0);
    assert!(
        entry(&cell, "ls").is_none(),
        "the expanded option word must clear the table"
    );
}

/// 0 fields is a bare listing, not an empty name: `hash $@` with no
/// positionals (and an unset `$zz`) writes no key and exits 0.
#[test]
fn zero_fields_is_a_bare_listing() {
    let cell = ForkCell::new(ShellState::new());
    for spelling in ["$@", "$zz"] {
        run(&[spelling], &cell).unwrap();
        assert_eq!(status(&cell), 0, "{spelling}");
        assert!(
            cell.borrow().unwrap().hash_table.is_empty(),
            "{spelling} must not write a key"
        );
    }
}

/// The bare listing with entries present runs to completion and exits 0 (its
/// `name<TAB>path` bytes land on the test's own stdout, captured by nextest;
/// the listing format is pinned at integration level by
/// `tests/hash.rs::hash_pins_and_lists`).
#[test]
fn bare_hash_lists_a_non_empty_table() {
    let cell = ForkCell::new(ShellState::new());
    run(&["a", "/tmp/a"], &cell).unwrap();
    run(&["b", "/tmp/b"], &cell).unwrap();
    run(&[], &cell).unwrap();
    assert_eq!(status(&cell), 0);
    assert_eq!(entry(&cell, "a").as_deref(), Some(b"/tmp/a".as_slice()));
}

/// `hash -r name…` (fdshell's extension) removes the **expanded** name.
#[test]
fn dash_r_removes_the_expanded_name() {
    let cell = ForkCell::new(ShellState::new());
    set_var(&cell, "n", "ls");
    run(&["ls", "/bin/true"], &cell).unwrap();
    run(&["-r", "$n"], &cell).unwrap();
    assert_eq!(entry(&cell, "ls"), None);
    assert_eq!(status(&cell), 0);
}

/// `hash -d name` removes a present entry silently, rc 0.
#[test]
fn dash_d_removes_a_present_name() {
    let cell = ForkCell::new(ShellState::new());
    set_var(&cell, "n", "ls");
    run(&["ls", "/bin/true"], &cell).unwrap();
    run(&["-d", "$n"], &cell).unwrap();
    assert_eq!(entry(&cell, "ls"), None);
    assert_eq!(status(&cell), 0);
}

/// `hash -d nosuch` reports bash's `not found` shape and exits 1; a name list
/// of several names exits 1 when any of them is missing.
#[test]
fn dash_d_reports_a_missing_name_and_exits_one() {
    let cell = ForkCell::new(ShellState::new());
    run(&["ls", "/bin/true"], &cell).unwrap();
    run(&["-d", "ls", "nosuch"], &cell).unwrap();
    assert_eq!(entry(&cell, "ls"), None, "the present name is removed");
    assert_eq!(status(&cell), 1);
    run(&["-d", "nosuch"], &cell).unwrap();
    assert_eq!(status(&cell), 1);
}

/// A bare `hash -d` is fdshell's usage error (bash's getopt diagnostic, rc 1).
#[test]
fn dash_d_without_a_name_is_usage() {
    let cell = ForkCell::new(ShellState::new());
    let report = run(&["-d"], &cell);
    assert!(matches!(
        report.unwrap_err().current_context(),
        CmdError::HashUsage
    ));
}

/// The needarg family: `-t` with no names and `-p` with no names are the same
/// usage error (bash: `-t: option requires an argument`, `-p: option requires
/// an argument` / usage, rc 1/2 — fdshell's one error, rc 1).
#[test]
fn needarg_forms_are_usage() {
    let cell = ForkCell::new(ShellState::new());
    for args in [
        &["-t"][..],
        &["-p", "/bin/true"][..],
        &["-p"][..],
        &["-p/bin/true", "a"][..],
        &["-x"][..],
        &["-lx"][..],
        &["-r", "-d"][..],
    ] {
        let report = run(args, &cell);
        assert!(
            matches!(report.unwrap_err().current_context(), CmdError::HashUsage),
            "{args:?}"
        );
    }
}

/// The parser rows on the expanded fields: a flag cluster (`-lr`), the `--`
/// terminator (`hash -- -r` hashes the name `-r`), and the lone `-` as a
/// name word (measured: `hash: -: not found`).
#[test]
fn parser_cluster_terminator_and_lone_dash() {
    let cell = ForkCell::new(ShellState::new());
    run(&["ls", "/bin/true"], &cell).unwrap();
    // `--` alone is the bare listing of the table as it stands, rc 0.
    run(&["--"], &cell).unwrap();
    assert_eq!(status(&cell), 0);
    // `-lr`: the reset clears silently, rc 0, no listing.
    run(&["-lr"], &cell).unwrap();
    assert_eq!(status(&cell), 0);
    assert!(cell.borrow().unwrap().hash_table.is_empty());
    // `--` is consumed: the name `-r` is hashed, not found, rc 1.
    run(&["--", "-r"], &cell).unwrap();
    assert_eq!(status(&cell), 1);
    // A lone `-` is a name word: not found, rc 1.
    run(&["-"], &cell).unwrap();
    assert_eq!(status(&cell), 1);
}

/// 3+ bare names run bash's per-name loop (task #375): each name is
/// resolved, a hit is stored, a miss reports `not found`, rc 1 if any
/// missed — and the run does **not** abort (the old 3-field usage error is
/// gone).
#[test]
fn three_names_run_the_per_name_loop() {
    let cell = ForkCell::new(ShellState::new());
    run(&["aaa", "/tmp/aaa"], &cell).unwrap();
    run(&["aaa", "zzz1", "zzz2"], &cell).unwrap();
    assert_eq!(status(&cell), 1);
    assert_eq!(
        entry(&cell, "aaa").as_deref(),
        Some(b"/tmp/aaa".as_slice()),
        "the hit stays stored"
    );
    assert!(entry(&cell, "zzz1").is_none(), "a miss stores nothing");
}

/// `hash name path` pins and exits 0 — the pin form's rc, not just its
/// table write (task #849).
#[test]
fn insert_pins_and_exits_zero() {
    let cell = ForkCell::new(ShellState::new());
    run(&["ls", "/bin/true"], &cell).unwrap();
    assert_eq!(status(&cell), 0);
    assert_eq!(entry(&cell, "ls").as_deref(), Some(b"/bin/true".as_slice()));
}

/// 3+ bare names with only hits store every name and exit 0 (the
/// per-name loop's `missing` starts false and stays so — task #849).
#[test]
fn rehash_each_hits_only_stores_and_exits_zero() {
    let dir = testutil::scratch("hash-rehash-hits");
    for name in ["aaa", "bbb", "ccc"] {
        let path = dir.join(name);
        std::fs::write(&path, "#!/bin/sh\necho ran\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let cell = ForkCell::new(ShellState::new());
    set_var(&cell, "PATH", dir.to_str().unwrap());
    run(&["aaa", "bbb", "ccc"], &cell).unwrap();
    assert_eq!(status(&cell), 0);
    for name in ["aaa", "bbb", "ccc"] {
        assert_eq!(
            entry(&cell, name).as_deref(),
            Some(format!("{}/{}", dir.display(), name).as_bytes()),
            "{name} must be stored by the per-name loop"
        );
    }
}

/// `hash -p pathname name…` inserts each name → pathname.
#[test]
fn dash_p_inserts_each_name() {
    let cell = ForkCell::new(ShellState::new());
    run(&["-p", "/bin/true", "a", "b"], &cell).unwrap();
    assert_eq!(status(&cell), 0);
    assert_eq!(entry(&cell, "a").as_deref(), Some(b"/bin/true".as_slice()));
    assert_eq!(entry(&cell, "b").as_deref(), Some(b"/bin/true".as_slice()));
}

/// `hash -t name…` translates from the table only — a miss is `not found`
/// rc 1 even for a name PATH would resolve (measured), and several names
/// print `name<TAB>path` per line.
#[test]
fn dash_t_translates_without_searching_path() {
    let cell = ForkCell::new(ShellState::new());
    run(&["-t", "ls"], &cell).unwrap();
    assert_eq!(status(&cell), 1, "PATH is never searched");
    run(&["aaa", "/tmp/aaa"], &cell).unwrap();
    run(&["-t", "aaa"], &cell).unwrap();
    assert_eq!(status(&cell), 0);
    // `-t -l` prints the re-input line (the bytes land on this test's stdout,
    // as in `bare_hash_lists_a_non_empty_table`); the status is the pin.
    run(&["-t", "-l", "aaa"], &cell).unwrap();
    assert_eq!(status(&cell), 0);
    run(&["-t", "aaa", "zzz"], &cell).unwrap();
    assert_eq!(status(&cell), 1, "a miss sets rc 1");
}

/// The branch order (measured, GNU): `-d -t name` translates (deletes
/// nothing); `-r -t name` removes then translates (the name misses).
#[test]
fn branch_order_translates_before_deletes() {
    let cell = ForkCell::new(ShellState::new());
    run(&["aaa", "/tmp/aaa"], &cell).unwrap();
    run(&["-d", "-t", "aaa"], &cell).unwrap();
    assert_eq!(status(&cell), 0);
    assert!(entry(&cell, "aaa").is_some(), "-t wins, nothing deleted");
    run(&["-r", "-t", "aaa"], &cell).unwrap();
    assert_eq!(status(&cell), 1);
    // `-r -d name`: the removal runs, then `-d` misses (rc 1) — the acting
    // set is `translate || delete || pathname`, not their conjunction.
    run(&["-r", "-d", "aaa"], &cell).unwrap();
    assert_eq!(status(&cell), 1);
}

/// The `-l` quoting rule (bash's `printable_filename`, measured): safe bytes
/// verbatim, shell metas single-quoted, non-printables `$'…'`-escaped, and
/// every byte ≥ 0x80 verbatim — valid UTF-8 as bash prints it, an invalid one
/// as fdshell's documented divergence.
#[test]
fn quote_rule_rows() {
    for (name, want) in [
        ("abc", "abc"),
        ("a%b", "a%b"),
        ("a~b", "a~b"),
        ("a#b", "a#b"),
        ("aéb", "aéb"),
        ("a b", "'a b'"),
        ("a'b", r#"'a'\''b'"#),
        ("a$b", "'a$b'"),
        ("~a", "'~a'"),
        ("#a", "'#a'"),
        ("a=~b", "'a=~b'"),
        ("a\tb", "$'a\\tb'"),
        ("a\nb", "$'a\\nb'"),
        ("a\rb", "$'a\\rb'"),
        ("a\x07b", "$'a\\ab'"),
        ("a\x08b", "$'a\\bb'"),
        ("a\x0bb", "$'a\\vb'"),
        ("a\x0cb", "$'a\\fb'"),
        ("a\\\tb", "$'a\\\\\\tb'"),
        ("a'\tb", "$'a\\'\\tb'"),
        ("\x7f", "$'\\177'"),
        ("\x01", "$'\\001'"),
        ("\x1b", "$'\\E'"),
    ] {
        let quoted = super::quote::quote(&s(name)).unwrap();
        assert_eq!(bytes(&quoted), want.as_bytes(), "{name:?}");
    }
    // The invalid-byte row: a lone 0xff is no UTF-8, and fdshell prints it
    // verbatim where bash octal-escapes it (README's divergence list). The
    // `&str` table above cannot spell it, so this row is bytes.
    let raw = ShortCStr::from_vec(b"a\xffb".to_vec()).unwrap();
    assert_eq!(bytes(&super::quote::quote(&raw).unwrap()), b"a\xffb");
}

/// `hash -l` lists the re-input lines and stays silent on an empty table
/// (the empty message is the bare form's only — measured).
#[test]
fn dash_l_lists_and_is_silent_when_empty() {
    let cell = ForkCell::new(ShellState::new());
    run(&["a", "/tmp/a"], &cell).unwrap();
    run(&["-l"], &cell).unwrap();
    assert_eq!(status(&cell), 0);
    run(&["-r"], &cell).unwrap();
    run(&["-l"], &cell).unwrap();
    assert_eq!(status(&cell), 0);
    assert!(cell.borrow().unwrap().hash_table.is_empty());
}

/// `hash name path` pins, `hash -r` clears — the pair that ran on the raw
/// words keeps working, and their **empty** masks are the pin that an empty
/// mask stays a fully quoted word (no split, no glob).
#[test]
fn pin_and_clear_through_the_intercept() {
    let cell = ForkCell::new(ShellState::new());
    let args = ["mybin", "/bin/mybin"];
    let mut plain = cmdline(&args, false);
    plain.args_mask = vec![vec![]; args.len()];
    plain.args_quoted = vec![false; args.len()];
    let text = sys::ScriptText::new(
        s("hash mybin /bin/mybin"),
        Position::new(1, 1),
        Origin::Shell,
    );
    assert!(
        try_intercept(&text, &plain, &cell).unwrap().is_some(),
        "hash name path must be handled"
    );
    assert_eq!(
        entry(&cell, "mybin").as_deref(),
        Some(b"/bin/mybin".as_slice())
    );
    let clear = cmdline(&["-r"], false);
    let text = sys::ScriptText::new(s("hash -r"), Position::new(1, 1), Origin::Shell);
    assert!(try_intercept(&text, &clear, &cell).unwrap().is_some());
    assert!(
        cell.borrow().unwrap().hash_table.is_empty(),
        "the table must be empty"
    );
}

/// The shell's `_` variable, as the frame left it (`None` when never set).
fn last_arg(cell: &ForkCell<ShellState>) -> Option<Vec<u8>> {
    let state = cell.borrow().unwrap();
    state
        .strings
        .get(&s("_"))
        .map(|v| v.value.as_bytes().unwrap().to_vec())
}

/// Run `hash` through `try_intercept`, so the `$_` frame is part of the run
/// (the direct handler calls above stop short of it).
fn through_intercept(text: &str, args: &[&str], quoted: bool, cell: &ForkCell<ShellState>) {
    let text = sys::ScriptText::new(s(text), Position::new(1, 1), Origin::Shell);
    assert!(
        try_intercept(&text, &cmdline(args, quoted), cell)
            .unwrap()
            .is_some()
    );
}

/// Task #376: the expanded list is handed to the frame, so `$_` is the last
/// **expanded** word the command consumed — the field, not the parsed word.
/// The pair is the mask rule of #279 item 6: the expansion row runs on real
/// `false` bits, its twin on the `'…'` encoding (`\$n`, every bit set), where
/// the field is the literal `$n`.
#[test]
fn last_arg_is_the_expanded_field() {
    let cell = ForkCell::new(ShellState::new());
    set_var(&cell, "n", "/bin/true");
    through_intercept("hash ls $n", &["ls", "$n"], false, &cell);
    assert_eq!(last_arg(&cell).as_deref(), Some(b"/bin/true".as_slice()));

    let cell = ForkCell::new(ShellState::new());
    set_var(&cell, "n", "/bin/true");
    through_intercept(r"hash ls '\$n'", &["ls", r"\$n"], true, &cell);
    assert_eq!(last_arg(&cell).as_deref(), Some(b"$n".as_slice()));
}

/// A 0-field expansion has no operand word, so `$_` falls back to the command
/// word — the arm the frame shares with every no-argument intercept (bash's
/// `hash` prints `hash: hash table empty` and sets `$_` to `hash`).
#[test]
fn last_arg_of_a_zero_field_line_is_the_command_word() {
    let cell = ForkCell::new(ShellState::new());
    through_intercept("hash $zz", &["$zz"], false, &cell);
    assert_eq!(last_arg(&cell).as_deref(), Some(b"hash".as_slice()));
}
