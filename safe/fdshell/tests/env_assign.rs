#![allow(clippy::unwrap_used)]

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
fn scoped_prefix_is_not_persisted() {
    let (out, err, code) = run("FOO=bar true; builtin echo ${FOO:-unset}");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "unset\n");
}

#[test]
fn scoped_prefix_is_exported_to_external_child() {
    // Unquoted grep pattern: quoted args in pipeline stages are a separate
    // pre-existing issue, not part of this task.
    let (out, err, code) = run("FOO=bar env | grep ^FOO=");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "FOO=bar\n");
}

#[test]
fn bare_compound_assignment_persists() {
    let (out, err, code) = run("FOO=bar BAZ=qux; builtin echo $FOO$BAZ");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "barqux\n");
}

#[test]
fn first_touch_value_is_restored() {
    // Bash restores the value from before the prefix: `FOO=old FOO=new`
    // records the original once, so the shell's `FOO=pre` comes back.
    let (out, err, code) = run("FOO=pre; FOO=old FOO=new cd /tmp; builtin echo $FOO");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "pre\n");
}

#[test]
fn first_touch_of_unset_var_restores_unset() {
    let (out, err, code) = run("FOO=old FOO=new cd /tmp; builtin echo ${FOO:-unset}");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "unset\n");
}

#[test]
fn scoped_prefix_does_not_clear_last_arg() {
    let (out, err, code) = run("FOO=bar true hi; builtin echo $_");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "hi\n");
}

#[test]
fn prefix_value_is_expanded_against_shell_state() {
    let (out, err, code) = run("A=1; FOO=$A true; builtin echo ${FOO:-unset}");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "unset\n");
    let (out, err, code) = run("A=1; FOO=$A env | grep ^FOO=");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "FOO=1\n");
}

#[test]
fn scoped_ifs_does_not_split_the_commands_own_words() {
    let (out, err, code) = run("IFS=: builtin echo a:b");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "a:b\n");
}

#[test]
fn scoped_ifs_leaves_a_literal_word_whole() {
    // Task #133 pin: the scoped value is installed when the command runs, and
    // the word performed no expansion, so its `:` is no split point — one
    // argument reaches the builtin (`IFS=:; builtin printf "[%s]" a:b` in bash
    // prints `[a:b]`).
    let (out, err, code) = run(r#"IFS=: builtin printf "[%s]" a:b"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a:b]");
}

#[test]
fn scoped_ifs_is_restored_afterward() {
    let (out, err, code) = run("IFS=: true; x=a:b; builtin echo $x");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "a:b\n");
}

#[test]
fn scoped_ifs_is_visible_to_the_command() {
    // The external child sees the scoped IFS in its environment.
    let (out, err, code) = run("IFS=: env | grep ^IFS=");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "IFS=:\n");
}

#[test]
fn scoped_prefix_is_visible_inside_a_function() {
    let (out, err, code) =
        run("f() { builtin echo in=$FOO; }; FOO=bar f; builtin echo out=${FOO:-unset}");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "in=bar\nout=unset\n");
}

#[test]
fn bare_assignment_separated_by_semicolon_persists() {
    let (out, err, code) = run("FOO=bar; builtin echo $FOO");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "bar\n");
}

#[test]
fn scoped_prefix_before_pipeline_is_a_parse_error() {
    let (_out, err, code) = run("FOO=bar | cat");
    assert_ne!(code, 0);
    assert!(!err.is_empty(), "expected a parse error on stderr");
}

#[test]
fn scoped_prefix_before_keyword_runs_keyword_as_command() {
    // Divergence from bash: `if` becomes a plain (not found) command — the row
    // without a closer keeps it.
    let (_out, err, code) = run("FOO=bar if true");
    assert_ne!(code, 0);
    assert!(
        err.contains(r#"failed to resolve command path: "if""#),
        "stderr={err:?}"
    );
    // With the `fi` behind it, task #436's preflight refuses the whole line —
    // bash rc 2 (it stops at `then`, the assignment cannot precede a keyword),
    // fdshell rc 1 naming the closer that closes no block.
    let (_out, err, code) = run("FOO=bar if true; then :; fi");
    assert_ne!(code, 0);
    assert!(
        err.contains("stray 'fi' — it closes no open block"),
        "bash rc 2; nothing runs, stderr={err:?}"
    );
}

/// Task #467's rule, seen from the assignment-prefix side (measured 2026-11-07
/// against bash 5.3.9): the prefix is **not** what decides — bash's rule is the
/// lone closing word in command position. `A=1 { echo a; }` runs nothing at the
/// house rc 1 with the stray report (bash rc 2); the guard rows prove the prefix
/// itself stays legal in bash — `A=1 fi` and `A=1 if true` stay command words
/// (bash 127, fdshell's lookup rc 1), and `A=1 { echo a;` without a closer looks
/// its `{` up (bash 127). The `!`-prefixed group now negates and runs `a` at
/// rc 1 (task #96); the `A=1 !` twin still reports the stray `}` (bash rc 2),
/// because an assignment prefix is not a statement prefix.
#[test]
fn assignment_prefix_before_a_group_reports_the_stray_closer() {
    let (out, err, code) = run("A=1 { echo a; }");
    assert_eq!(
        (out.as_str(), code),
        ("", 1),
        "bash rc 2; nothing runs, stderr={err:?}"
    );
    assert!(
        err.contains("stray '}' — it closes no open block"),
        "stderr={err:?}"
    );

    for script in ["A=1 fi", "A=1 if true"] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            ("", 1),
            "bash rc 127; the word runs: {script}, stderr={err:?}"
        );
        assert!(
            err.contains("failed to resolve command path"),
            "{script}: stderr={err:?}"
        );
    }
    let (out, err, code) = run("A=1 { echo a;");
    assert_eq!(
        (out.as_str(), code),
        ("", 1),
        "bash rc 127; the brace is the command: stderr={err:?}"
    );
    assert!(
        err.contains(r#"failed to resolve command path: "{""#),
        "stderr={err:?}"
    );

    // Negation runs the group (task #96): `a` prints, status inverted to 1.
    let (out, err, code) = run("! { echo a; }");
    assert_eq!((out.as_str(), code), ("a\n", 1), "stderr={err:?}");
    assert_eq!(err, "");
    // An assignment prefix in front of `!` is not a statement prefix: the
    // stray `}` still reports (bash rc 2).
    let (out, err, code) = run("A=1 ! { echo a; }");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(
        err.contains("stray '}' — it closes no open block"),
        "stderr={err:?}"
    );
}

#[test]
fn word_with_equals_after_command_is_an_arg() {
    let (out, err, code) = run("true FOO=bar; builtin echo $_");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "FOO=bar\n");
}

#[test]
fn scoped_prefix_on_intercepted_command_is_visible() {
    let (out, err, code) = run("FOO=bar eval \"builtin echo $FOO\"");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "bar\n");
    let (out, err, code) = run("FOO=bar eval \"builtin echo $FOO\"; builtin echo ${FOO:-unset}");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "bar\nunset\n");
}

/// Task #217, the headline case: a `\<char>` pair written **inside double
/// quotes** keeps its backslash (POSIX #4.2). With the empty quote mask the
/// value folded as an unquoted escape pair and printed `[a b]`.
#[test]
fn quoted_escape_pair_in_a_value_keeps_its_backslash() {
    let (out, err, code) = run(r#"x="a\ b"; printf "[%s]\n" "$x""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a\\ b]\n");
}

/// The escape pairs POSIX #4.1 and #4.2 agree on are unchanged by the mask:
/// `\\` collapses to one backslash, `\$` is a literal `$` (never expanded).
#[test]
fn backslash_and_dollar_pairs_are_unchanged_by_the_mask() {
    let (out, err, code) = run(r#"x="a\\b"; printf "[%s]\n" "$x""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a\\b]\n");
    let (out, err, code) = run(r#"b=1; x="a\$b"; printf "[%s]\n" "$x""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a$b]\n");
}

/// A single-quoted value is stored in the double-quote escape form, whose
/// `\$`/`\\` pairs fold identically under both mask arms — the same output
/// with and without the mask (LESSONS: "a single-quoted literal is stored in
/// the double-quote escape form").
#[test]
fn single_quoted_value_is_mask_independent() {
    let (out, err, code) = run(r#"x='a\ b'; printf "[%s]\n" "$x""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a\\ b]\n");
}

/// The first byte of the value is an escape pair: the mask slice must start at
/// the value's first byte, not at the `=` (the `name.len() + 1` offset).
#[test]
fn escape_pair_at_the_start_of_the_value_keeps_its_dollar() {
    let (out, err, code) = run(r#"b=1; x="\$b"; printf "[%s]\n" "$x""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[$b]\n");
}

/// A value is stored **whole**: `$( … )` with a space and a pattern character
/// reach the variable verbatim — no IFS splitting, no pathname expansion
/// (the mask changes folding only).
#[test]
fn value_is_stored_whole_without_splitting_or_globbing() {
    let (out, err, code) = run(r#"x="$(printf "a b")"; printf "[%s]\n" "$x""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a b]\n");
    let (out, err, code) = run(r#"x="a *"; printf "[%s]\n" "$x""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a *]\n");
}

/// The store keeps the whole value; the *use* of it still splits on IFS, and
/// the split fields carry the folded bytes — bash splits `a\ b` into `a\` and
/// `b`, fdshell (with the empty mask) produced `a` and `b`.
#[test]
fn use_of_the_value_splits_and_keeps_the_quoted_backslash() {
    let (out, err, code) = run(r#"x="a\ b"; printf "[%s]\n" $x"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a\\]\n[b]\n");
}

/// The scoped-prefix form reaches the child verbatim.
#[test]
fn scoped_prefix_value_reaches_the_child_verbatim() {
    let (out, err, code) = run(r#"x="a\ b" env | grep '^x='"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "x=a\\ b\n");
}

/// The offset pin in integration form (LESSONS: pin the offset with words of
/// **different** quoting): the quoted pair keeps its backslash, the unquoted
/// pair folds, in the same statement.
#[test]
fn two_prefixed_values_with_different_quoting_keep_their_own_masks() {
    let (out, err, code) = run(r#"x="a\ b" y=b\ c env | grep -E '^x=|^y=' | sort"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "x=a\\ b\ny=b c\n");
}

/// The same folding visible in `IFS` itself: quoted `\t` is a backslash and a
/// `t` (bash's three-byte `IFS`), not the tab an unquoted escape pair folds to
/// — so the split points are the space and the backslash, and `t` is not one.
#[test]
fn quoted_ifs_keeps_the_backslash_as_a_split_byte() {
    let (out, err, code) = run(r#"IFS=" \t"; printf "[%s]" "$IFS""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[ \\t]", "bash: [ \\t]");
    let (out, err, code) = run(r#"IFS=" \t"; v=a\ b; printf "[%s]" $v"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[a][b]", "bash: [a][b]");
}

/// Task #223: the **assignment path** of a quoted expansion glued to literal
/// text — the value of an assignment keeps every byte, and the glued literal
/// never extends the parameter name (`vb` is bound and must not win). bash:
/// `v=q; w="$v"b,c; printf "[%s]" "$w"` → `[qb,c]`. The same shapes run
/// through the **split path** in
/// `tests/wordsplit.rs::quoted_expansion_glued_to_literal_text_keeps_every_byte`;
/// this pin measures the folding of the value into the environment.
#[test]
fn quoted_expansion_glued_to_literal_text_in_an_assignment_value() {
    let cases: &[(&str, &str)] = &[
        (r#"IFS=,; v=q; w="$v"b,c; printf "[%s]" "$w""#, "[qb,c]"),
        (r#"IFS=,; v=q; w=x"$v"b,c; printf "[%s]" "$w""#, "[xqb,c]"),
        (r#"IFS=,; v=""; w="$v"a,b; printf "[%s]" "$w""#, "[a,b]"),
        (r#"v=q; vb=VB; w="$v"bc; printf "[%s]" "$w""#, "[qbc]"),
        // Task #285: a second quoted region ends the name, so the value is the
        // expansion plus the following region's bytes — never the value of `vb`.
        (r#"v=q; vb=VB; w="$v""b"; printf "[%s]" "$w""#, "[qb]"),
        (
            r#"IFS=,; v=q; vb=VB; w="$v""b",c; printf "[%s]" "$w""#,
            "[qb,c]",
        ),
    ];
    for (script, want) in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err}");
        assert_eq!(out, *want, "{script:?}");
    }
}

// Task #288: an assignment value stores the substituted text whole, so the
// `$@` arm joins it the way bash does — a **space**, whatever `IFS` is and
// however the trigger byte is quoted (the `Join::Text` rows, measured in bash
// 5.3.20). The separator-free text stays on the *splitting* path only
// (`tests/wordsplit.rs`), where the join byte would break `x"$@"y` →
// `[xa b][cy]`.
#[test]
fn quoted_dollar_at_in_an_assignment_value_space_joins() {
    let cases: &[(&str, &str)] = &[
        (
            r#"set -- "a b" c; v="$@"; printf "[%s]\n" "$v" "x$v""#,
            "[a b c]\n[xa b c]\n",
        ),
        // `IFS=,` changes nothing: bash's non-word join is always a space.
        (
            r#"IFS=,; set -- "a b" c; v="$@"; printf "[%s]" "$v""#,
            "[a b c]",
        ),
        // The scoped form reaches the child the same way.
        (r#"set -- "a b" c; v="$@" env | grep "^v=""#, "v=a b c\n"),
        // `export` runs the same pass (task #667's wrapper caller).
        (
            r#"set -- "a b" c; export v="$@"; printf "[%s]" "$v""#,
            "[a b c]",
        ),
        // Guard: the unquoted spelling space-joins too on this surface
        // (bash: `IFS=:; v=x$@` → `[xa b]` — the space, not the `IFS` byte).
        (
            r#"set -- "a b" c; v=$@; printf "[%s]\n" "$v" "x$v""#,
            "[a b c]\n[xa b c]\n",
        ),
    ];
    for (script, want) in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err}");
        assert_eq!(&out, want, "{script:?}");
    }
}

/// Task #743: the braced `${@}`/`${*}` spellings of an assignment value reach
/// the same `Join::Text` arm the unbraced ones use, so a non-default `IFS` no
/// longer changes the join (bash 5.3.20: `IFS=:; v="${@}"` → `[a b]`,
/// `IFS=:; v="${*}"` → `[a:b]`, `IFS=; v="${*}"` → `[ab]`). The D1 IFS join
/// stays on the word/argument surface (`tests/positional.rs`).
#[test]
fn braced_dollar_at_in_an_assignment_value_matches_bash() {
    let cases: &[(&str, &str)] = &[
        (
            r#"IFS=:; set -- a b; v="${@}"; printf "[%s]" "$v""#,
            "[a b]",
        ),
        (
            r#"IFS=:; set -- a b; v="${*}"; printf "[%s]" "$v""#,
            "[a:b]",
        ),
        (r#"IFS=; set -- a b; v="${*}"; printf "[%s]" "$v""#, "[ab]"),
        (r#"IFS=; set -- a b; v="${@}"; printf "[%s]" "$v""#, "[a b]"),
        // `export` and the scoped prefix run the same pass.
        (
            r#"IFS=:; set -- a b; export v="${@}"; printf "[%s]" "$v""#,
            "[a b]",
        ),
        (r#"IFS=:; set -- a b; v="${@}" env | grep "^v=""#, "v=a b\n"),
        // Guard: one positional joins separator-free, and `set -u` never
        // bails `@`/`*` on either path.
        (r#"IFS=:; set -- a; v="${@}"; printf "[%s]" "$v""#, "[a]"),
        (
            r#"set --; set -u; v="${@}"; echo "rc=$? [$v]""#,
            "rc=0 []\n",
        ),
    ];
    for (script, want) in cases {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err}");
        assert_eq!(&out, want, "{script:?}");
    }
}

/// Task #281: an assignment value carries its own quote mask into substitution,
/// so a quoted character in its tilde-prefix suppresses tilde expansion (POSIX
/// #2.6.1) — bash's `x=~"/*"` stores `~/*`, never `$HOME/*`.
///
/// Task #321 adds the shape the mask cannot represent: a quote pair that
/// contributes **no bytes** (`x=~""`) leaves no mask bit, and the value's
/// zero-byte span list suppresses the expansion too — bash's `x=~""` stores
/// `~` and `x=~''/x` stores `~/x` (measured, rc 0 in both shells).
#[test]
fn assignment_value_with_quoted_tilde_prefix_stays_literal() {
    let (out, err, code) = run(r#"x=~"/*"; printf "[%s]\n" "$x""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[~/*]\n", "bash stores [~/*]");
    let (out, err, code) = run(r#"x=~"/x"; printf "[%s]\n" "$x""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[~/x]\n", "bash stores [~/x]");
    // Contrast, read in-shell (never a hardcoded home path): the quote sits
    // **after** the `/`, so the prefix is unquoted and bash stores `<HOME>/x`.
    let (home, _err, code) = run(r#"printf "%s" "$HOME""#);
    assert_eq!(code, 0);
    let (out, err, code) = run(r#"x=~/"x"; printf "[%s]\n" "$x""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, format!("[{home}/x]\n"), "bash stores [{home}/x]");
    // The zero-byte pairs: bash 5.3.9 stores `[~]` for `x=~""` and `[~/x]` for
    // `x=~''/x`, while the same shape *after* the `/` expands (`x=~/""` is
    // `[<HOME>/]`). The value's mask is all-unquoted on these rows.
    for (script, want) in [
        (r#"x=~""; printf "[%s]\n" "$x""#, "[~]\n"),
        (r#"x=~''; printf "[%s]\n" "$x""#, "[~]\n"),
        (r#"x=~""/x; printf "[%s]\n" "$x""#, "[~/x]\n"),
        (r#"x=~''/x; printf "[%s]\n" "$x""#, "[~/x]\n"),
        (
            r#"x=~/""; printf "[%s]\n" "$x""#,
            format!("[{home}/]\n").as_str(),
        ),
        // A **long** name pins the value slice's offset arithmetic: with
        // `name.len() + 1 = 4` the pair index 7 (`abc=~/x""`) shifts to the
        // value's index 3 — past the `/`, so the tilde expands — where a 1-char
        // name cannot tell the shift from a division (`3-2 == 3/2`). Measured in
        // bash 5.3.9: `abc=~/x""` stores `[{home}/x]`, `abc=~""` stores `[~]`.
        (
            r#"abc=~/x""; printf "[%s]\n" "$abc""#,
            format!("[{home}/x]\n").as_str(),
        ),
        (r#"abc=~""; printf "[%s]\n" "$abc""#, "[~]\n"),
        (
            r#"abcd=~/x""; printf "[%s]\n" "$abcd""#,
            format!("[{home}/x]\n").as_str(),
        ),
        (r#"abcd=~""; printf "[%s]\n" "$abcd""#, "[~]\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script}: stderr={err:?}");
        assert_eq!(out, want, "{script}");
    }
    // The assignment surfaces that slice the value with the mask's own offset
    // carry the spans too: a `local` declaration (task #321) — bash's
    // `f() { local x=~""; … }` stores `[~]`.
    let (out, err, code) = run(r#"f() { local x=~""; printf "[%s]\n" "$x"; }; f"#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "[~]\n", "bash stores [~]");
    // A scoped prefix value is substituted in the shell before the prefix is
    // applied, so `~` sees the shell's own `HOME` and the pair's zero-byte span
    // stays invisible to `"$HOME"` (measured: bash prints the inherited `HOME`).
    let (out, err, code) = run(r#"HOME=~"" printf "[%s]" "$HOME""#);
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, format!("[{home}]"), "bash prints [{home}]");
}

/// Task #282: an assignment value's tilde reads the `HOME` **shell variable**
/// (POSIX #2.6.1), so a `HOME=…` assignment on the same line is already the
/// value `~` expands to — bash's `HOME=/tmp/H; x=~/x` stores `/tmp/H/x`.
#[test]
fn assignment_value_tilde_follows_the_shell_variable_home() {
    for (script, want) in [
        (
            r#"HOME=/tmp/H; x=~/x; printf "[%s]\n" "$x""#,
            "[/tmp/H/x]\n",
        ),
        (r#"HOME=/tmp/H; x=~; printf "[%s]\n" "$x""#, "[/tmp/H]\n"),
        // The value is stored whole: `HOME` carries a comma, the tilde's
        // bytes never split (task #222's provenance rule).
        (
            r#"IFS=,; HOME=a,b; x=~/x; printf "[%s]\n" "$x""#,
            "[a,b/x]\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script}: stderr={err}");
        assert_eq!(out, want, "{script}");
    }
}

/// A quoted operator word behind the assignment is the **command** word, not a
/// redirection (task #181): the assignment does not become an assignment-only
/// command, so the run reports the word and the assignment is not persisted —
/// bash 5.3.20 answers `command not found` at rc 127, fdshell at its rc-1-vs-127
/// shape, and the unquoted twin creates the file and keeps the assignment
/// (`tests/redirect_scope.rs`).
#[test]
fn a_quoted_operator_word_stays_the_command_word() {
    let (out, err, code) = run("x=1 '>a'; echo rc=$?; echo \"x=[$x]\"");
    assert_eq!(
        (out.as_str(), code),
        ("rc=1\nx=[]\n", 0),
        "bash 5.3.20 (measured): \"rc=127\\nx=[]\" — the rc-1-vs-127 family; stderr={err:?}"
    );
    assert!(err.contains("not found"), "stderr={err:?}");
}

/// `NAME+=value` on a scalar appends (task #532, bash 5.3.20 measured): the
/// trailing `+` is the append marker, and an unset name starts from nothing.
#[test]
fn scalar_append_concatenates() {
    for (script, want) in [
        ("a=hello; a+=x; echo $a", "hellox\n"),
        ("a+=x; echo $a", "x\n"),
        ("a=hello; a+=x; a+=y; echo $a", "helloxy\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            (want, 0),
            "{script:?}: stderr={err:?}"
        );
    }
}
