#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::process::Command;
use std::str;
use testutil::scratch;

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

/// Run with a bounded child (the loop rows must end on their own; a hung child is
/// killed and the shape fails with rc 124 — the harness of
/// `tests/glued_pair.rs` / `tests/cond_blocks.rs`, with this file's `unwrap` style
/// (the crate denies `expect_used`).
fn run_bounded(script: &str) -> (String, String, i32) {
    let mut child = Command::new(BIN)
        .args(["-c", script])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let started = std::time::Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > std::time::Duration::from_secs(5) {
            let _ = Command::new("kill")
                .args(["-KILL", &child.id().to_string()])
                .status();
            let _ = child.wait();
            return (String::new(), String::new(), 124);
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let output = child.wait_with_output().unwrap();
    (
        str::from_utf8(&output.stdout).unwrap().to_string(),
        str::from_utf8(&output.stderr).unwrap().to_string(),
        output.status.code().unwrap_or(-1),
    )
}

fn run_in(dir: &Path, script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .current_dir(dir)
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

// --- the `case` word's own quote mask (task #269) ---------------------------
//
// The word of `case WORD in …` is substituted with the mask of its own (joined)
// tokens, so a `\<char>` written inside double quotes keeps its backslash and a
// quoted `~` stays literal. bash 5.3.9 measurements; `m` is the clause body's
// output, so "no match" is empty stdout.
//
// The clause's **patterns** carry the same treatment (task #280): each pattern
// word travels with its own per-byte mask and is substituted with it, so `?`
// and `[...]` glob, a quoted pattern byte is literal, and an expansion's glob
// characters are quoted by the quotes around its trigger (`"$p"`/`$p`). The
// pattern rows are pinned in the task #280 section below. A clause's pattern
// list may open with the optional `(` of POSIX 2.9.4.3 (`( pattern-list )`) and
// bash 5.3.9 strips it; fdshell takes that byte off the clause's **first**
// pattern too, keyed on the byte being unquoted (task #334, section at the end
// of this file).

#[test]
fn case_word_quoted_escape_pair_keeps_the_backslash() {
    // The word is `a\ b`, so the pattern `a b` does not match (bash agrees).
    // With the empty mask fdshell folded the pair and matched.
    let (out, _err, code) = run("case \"a\\ b\" in \"a b\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    // Unquoted, the pair folds and the same pattern matches (bash: m).
    let (out, _err, code) = run("case a\\ b in \"a b\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
}

#[test]
fn case_word_quoted_dollar_pair_keeps_the_dollar() {
    // The word is the text `a$b` (`$b` is never expanded: the pair protects it).
    let (out, _err, code) = run("case \"a\\$b\" in \"ab\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "bash: no match, word is a$b");
}

#[test]
fn case_word_quote_removal_and_globbing_of_patterns_are_unchanged() {
    // A quoted word keeps its glob characters as data (they never re-glob), and
    // the pattern side matches them the same way in both spellings: quoted `*`
    // is literal, unquoted `*` globs it (task #280's parity).
    let (out, _err, code) = run("case \"a*b\" in \"a*b\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "bash prints m");
    let (out, _err, code) = run("case \"a*b\" in a*b) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "bash prints m");
    // A quoted space is one word, and the pattern carries the same space.
    let (out, _err, code) = run("case \"a b\" in \"a b\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // `*` matches a word with a space.
    let (out, _err, code) = run("case \"a b\" in *) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
}

#[test]
fn case_word_expansions_are_unchanged() {
    // `$( … )`, a variable and word-0-style expansions run in the word exactly
    // as before (the mask changes folding only).
    let (out, _err, code) = run("v=\"a b\"; case $v in \"a b\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case \"$(echo a\\ b)\" in \"a b\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // The existing escape-in-pattern pin of `tests/backslash.rs` stays green.
    let (out, _err, code) = run("case f\\*o in f\\*o) echo y;; esac");
    assert_eq!((out.as_str(), code), ("y\n", 0));
}

#[test]
fn case_word_quoted_tilde_is_literal() {
    // `case "~"` is the literal tilde (bash matches the pattern `~`; fdshell
    // with the empty mask expanded `$HOME` and matched nothing).
    let (out, _err, code) = run("case \"~\" in \"~\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // An unquoted `~` expands to `$HOME` on **both** sides, so the word and the
    // pattern meet (bash prints m; fdshell matched nothing while a pattern was
    // never substituted).
    let (out, _err, code) = run("case ~ in \"$HOME\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // A quoted `~` in the pattern stays literal, so the expanded word misses it.
    let (out, _err, code) = run("case ~/a in \"~\"/a) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "bash prints nothing");
    // Task #281: a quoted character in a tilde-prefix keeps the **word** literal
    // too, and the unquoted pattern side expands, so the two never meet — both
    // rows are bash parity (`n`), not a divergence.
    let (out, _err, code) = run("case ~\"/*\" in ~/*) echo m;; *) echo n;; esac");
    assert_eq!((out.as_str(), code), ("n\n", 0), "bash prints n");
    let (out, _err, code) = run("case \"$HOME\"/* in ~\"/*\") echo m;; *) echo n;; esac");
    assert_eq!((out.as_str(), code), ("n\n", 0), "bash prints n");
}

/// Task #282: `~` on **both** sides of a `case` follows the `HOME` shell
/// variable, so a `HOME=…` assignment moves the word and the lazily expanded
/// pattern together. bash 5.3.9 prints `m` for the first two rows and nothing
/// for the third (its `~x` is an unknown user, fdshell's is a literal tilde —
/// the same text, so both miss `/tmp/H/x`).
#[test]
fn case_tilde_follows_the_shell_variable_home() {
    for (script, want) in [
        ("HOME=/tmp/H; case ~/x in ~/x) echo m;; esac", "m\n"),
        ("HOME=/tmp/H; case /tmp/H/x in ~/x) echo m;; esac", "m\n"),
        (
            "HOME=/tmp/H; case /tmp/H/x in ~x) echo m;; *) echo n;; esac",
            "n\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script}: stderr={err}");
        assert_eq!(out, want, "{script}");
    }
}

/// Task #328: the `case` word **and** its patterns are substitution surfaces —
/// `run/case_exec.rs` threads the joined `word_span` and `pattern.spans` into
/// `substitute_arg` — so the zero-byte spans of task #321 reach the tilde gate on
/// both sides: a `""` pair keeps the word and the pattern literal end-to-end.
/// Every row is bash 5.3.20's own output, measured 2026-12-12 with
/// `HOME=/h/o/m/e`, rc 0 in both shells; all agree.
///
/// The **multi-token joined** shapes (`case ~ /"" in …`) stay out on purpose:
/// bash rejects them with a syntax error (rc 2, measured) where fdshell accepts
/// the join, and that family is the `case`-word-join gap (#319), not this pin.
#[test]
fn case_word_and_pattern_keep_the_zero_byte_quote_span() {
    for (script, want) in [
        // The word side: `~""` keeps the case word literal, so `~` matches
        // nothing and the `*` arm runs. Dropping `word_span` here makes the word
        // expand to `/h/o/m/e` and print `hit`.
        (
            r#"HOME=/h/o/m/e; case ~"" in ~) echo hit;; *) echo miss;; esac"#,
            "miss\n",
        ),
        // The pattern side: the pair keeps the pattern literal, so the expanded
        // word misses it. Dropping `pattern.spans` expands the pattern to
        // `/h/o/m/e` and prints `m`.
        (
            r#"HOME=/h/o/m/e; case ~ in ~"") echo m;; *) echo n;; esac"#,
            "n\n",
        ),
        (
            r#"HOME=/h/o/m/e; case ~/x in ~""/x) echo m;; *) echo n;; esac"#,
            "n\n",
        ),
        // The control: the same two words with **no** empty pair expand on both
        // sides and meet.
        (
            r#"HOME=/h/o/m/e; case ~/x in ~/x) echo m;; *) echo n;; esac"#,
            "m\n",
        ),
        // The seam where both sides are quoted: `$HOME` expands in the word while
        // the pattern's pair keeps `~` literal, so the pattern is `~/x` and
        // nothing matches (bash prints `n`).
        (
            r#"HOME=/h/o/m/e; case "$HOME" in ~""/x) echo m;; *) echo n;; esac"#,
            "n\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script}: stderr={err}");
        assert_eq!(out, want, "{script}");
    }
}

/// The pattern-side rows that were fdshell's divergences are bash parity now
/// (task #280): the pattern keeps the escape pair it was written with, and an
/// expansion inside a pattern is expanded — quoted, so its bytes stay literal.
#[test]
fn case_pattern_mask_and_expansion_match_bash() {
    // bash matches (m): its word is `a\ b` and the pattern `a\ b` compares the
    // same text. fdshell's unmasked pattern used to fold the pair to a space.
    let (out, _err, code) = run("case \"a\\ b\" in \"a\\ b\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // Same class: bash matches `a\b` against the pattern `a\b`.
    let (out, _err, code) = run("case \"a\\b\" in \"a\\b\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // The word is the text `a$b` and bash expands `$b` in the pattern (to
    // empty), so nothing matches; the single-quoted pattern keeps `$b` literal
    // and matches.
    let (out, _err, code) = run("case \"a\\$b\" in \"a$b\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    let (out, _err, code) = run("case \"a\\$b\" in 'a$b') echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // The variable and command-substitution spellings of the same word.
    let (out, _err, code) = run("v=\"a\\ b\"; case \"$v\" in \"a\\ b\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case \"$(echo \"a\\ b\")\" in \"a\\ b\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
}

// --- the empty `case` word and the empty clause list (task #415) -------------
//
// POSIX #2.9.1's `case_clause` production requires a `word` between `case` and
// `in`, and the slot it puts after `in` is a `newline_list`. bash 5.3.9 rejects
// an empty word in every spelling, and a real `;` **byte** in an empty clause
// list — all at rc 2 (measured 2026-11-03); fdshell answers with its own messages
// at its house rc 1, never rc 2. The unit pins sit beside the two guards in
// `parse/case_block/tests.rs`.
//
// The task #300 leniencies are **not** tightened here: a leading `;` in front of
// a **clause** (`case x in a) ; esac`, `case abc in ; (a*) …`,
// `case x in a) ;; ; esac`) keeps its measured rc 0, pinned next to its owners
// further down this file; the clause-list guard covers only the slot that holds
// no clause at all.

#[test]
fn an_empty_case_word_is_a_parse_error() {
    // bash rc 2 for every row: `;`, the newline that tokenizes as one, and a
    // comment-only word all trim to nothing, so the slot holds no word.
    for script in [
        "case; in esac",
        "case ; in esac",
        "case ; ; in *) echo m;; esac",
        "case in esac",
        "case in *) echo m;; esac",
        "case\nin esac",
        "case\nin a) echo A;; esac",
        "case # c\nin esac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: {err}");
        assert!(err.contains("case: empty word"), "{script}: {err}");
    }
    // bash rc 0: a quoted empty pair and a quoted `";"` are **words**, so the
    // slot is not empty — the rows that keep the trim's span gate honest.
    for (script, want) in [
        (r#"case "" in esac"#, ""),
        (r#"case "" in *) echo m;; esac"#, "m\n"),
        (r#"case ";" in esac"#, ""),
        ("case x in a) echo A;; esac", ""),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: {err}");
    }
}

/// A match word spelled `in` is the slot's own word, and the **second** `in`
/// opens the list (task #748): bash 5.3.20 measures rc 0 for both rows — the
/// word is `in`, the pattern `x` matches nothing, and an empty clause list is
/// green. The #415 rows above stay rc 1: there the first `in` has nothing
/// behind it and the slot really is empty.
#[test]
fn an_in_spelled_match_word_is_the_word_and_the_second_in_opens() {
    for script in ["case in in x) echo p;; esac", "case in in esac"] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 0), "{script}: {err}");
    }
}

/// A real `;` **byte** in the empty clause list is the grammar violation while
/// the newline that the tokenizer spells as the same `;` **token** is not
/// (task #415, POSIX's slot is a `newline_list`; bash rc 2 vs rc 0, measured).
/// The last two rows read the byte test from the other side. The rows behind it
/// keep the verdicts their owners pinned — the word slot's own verdicts
/// (`case: empty pattern`, `case: missing ')'`) stay in charge of every slot the
/// clause walk consumes, and task #300's leniencies stay at rc 0.
#[test]
fn a_semicolon_byte_in_an_empty_clause_list_is_a_parse_error() {
    for script in [
        "case x in; esac",
        "case x in ; esac",
        "case x in;; esac",
        "case x in ;;; esac",
        "case x in\n; esac",
        "case x in ;\nesac",
        "case x in # c\n; esac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: {err}");
        assert!(
            err.contains("';' before an empty clause list"),
            "{script}: {err}"
        );
    }
    // bash rc 0: no token at all, and newline-only tokens — both stay green.
    for script in ["case x in esac", "case x in\nesac", "case x in\n\nesac"] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 0), "{script}: {err}");
    }
    for (script, want) in [
        // bash rc 0 in both shells (task #300).
        ("case x in a) ;; esac", ""),
        ("case x in a) esac", ""),
        // bash rc 2, fdshell's accepted leniency — pinned as measured (#300).
        ("case x in a) ; esac", ""),
        ("case abc in ; (a*) echo m;; *) echo n;; esac", "m\n"),
        ("case x in a) ;; ; esac", ""),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: {err}");
    }
    for (script, needle) in [
        ("case x in ) esac", "case: empty pattern"),
        ("case x in \"\" ; esac", "case: missing ')'"),
        // The quoted `;` is a pattern word, so the list stays a pattern
        // list (task #917) and `esac` closes it: the parse layer then
        // reports the missing `)`, not the unclosed block.
        (r#"case x in ";" esac"#, "case: missing ')'"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: {err}");
        assert!(err.contains(needle), "{script}: {err}");
    }
}

/// A single-quoted word in the `case` word slot or a pattern slot is **word
/// data** and keeps the block closed (task **#519**): the byte-level
/// block-depth scan closes a `'…'` span at its closing `'` (the arm is
/// symmetric with the `"` arm and with `ScanState::advance`), so the completed
/// word splits, is scored `0` by the word gate, and puts a closer written
/// behind it in argument position — and a `case` clause may close straight at
/// `esac` (task #300's accepted leniency, via the word-list rule of #273).
/// Every row is bash parity, bash 5.3.9 values measured 2026-11-12: the three
/// fixed rows (were rc 1), the double-quote and plain spellings that were
/// already green, the empty-quote-pair rows, and the body-carrying controls
/// with their measured outputs (`m`, nothing, `n`).
#[test]
fn a_single_quoted_case_word_or_pattern_word_keeps_the_block_closed() {
    for script in [
        "case 'x' in esac",
        "case x in 'y') esac",
        "case 'x' in a) esac",
        r#"case "x" in esac"#,
        r#"case x in "y") esac"#,
        "case x in y) esac",
        "case '' in esac",
        "case x in '' ) esac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 0), "{script}: {err}");
    }
    for (script, want) in [
        ("case 'x' in *) echo m;; esac", "m\n"),
        ("case x in 'y') echo m;; esac", ""),
        ("case x in 'y') echo m;; *) echo n;; esac", "n\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: {err}");
    }
}

/// The **tab** spelling of the empty clause list is the space one (task
/// **#520**): bash's lexer breaks a word on any whitespace, and POSIX #2.9.1
/// leaves the clause list optional, so `case x in` + tab + `esac` is the three
/// words `x`, `in`, `esac` — `in` opens the word list and the `esac` written in
/// list position terminates it, rc 0 in both shells. The block scan's run split
/// is now space **or tab** (the scan-level pin is
/// `comment/tests.rs::the_run_splits_its_words_on_a_space_or_a_tab`), so every
/// tab spelling equals its space spelling; the row was a missing-`esac` report
/// before this task. The space/newline spellings were already green, the `;`
/// byte in that slot is a parse error (see
/// [`a_semicolon_byte_in_an_empty_clause_list_is_a_parse_error`]), and the
/// single-quote rows live in
/// [`a_single_quoted_case_word_or_pattern_word_keeps_the_block_closed`].
///
/// Every value is bash 5.3.9 measured on the clean tree. The control rows are
/// the bytes that are whitespace to `is_ascii_whitespace()` but are **not** word
/// breaks here (bash refuses them, rc 2, fdshell rc 1 — the rc-1-vs-2 family is
/// pinned as measured), and the closer behind an argument word never scores.
/// The other blocks' tab-before-closer rows stay as their owners pinned them
/// (`tests/block_conditions.rs::the_neighbouring_leniencies_stay_green`,
/// `tests/block_bodies.rs`, `tests/block_closers.rs`).
#[test]
fn the_tab_spelling_of_the_empty_clause_list_is_the_space_one() {
    for script in [
        "case x in\tesac",
        "case x in \tesac",
        "case x in  \tesac",
        "case x in\t esac",
        "case x in esac",
        "case x in  esac",
        "case x in\n\tesac",
        "case x in a) echo A;;\tesac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 0), "{script}: {err}");
    }
    for script in [
        "case x in a) echo\tesac",
        "case x in\x0besac",
        "case x in\x0cesac",
        "case x in\resac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: {err}");
        assert!(
            err.contains("missing its closing 'esac'"),
            "{script}: {err}"
        );
    }
    // A closer written inside a command's arguments is word data, at the top
    // level too, and the tab row equals its space row here.
    let (out, err, code) = run("echo a\tesac");
    assert_eq!((out.as_str(), code), ("a esac\n", 0), "{err}");
}

// --- the `case` pattern's own quote mask (task #280) ------------------------
//
// `CaseClause::patterns` is a `Pattern` (text + mask) per `|`-separated
// pattern, matched by the mask-aware word matcher `glob::match_component` with
// `dotglob = true`. Every row below is a bash 5.3.9 measurement, except the
// task #165 matrix rows, measured on bash 5.3.20.

/// The mask is **per byte**, so quoting one byte quotes only that byte.
#[test]
fn case_pattern_quote_mask_is_per_byte() {
    // A quoted `*`/`?` is literal, in both quote kinds.
    let (out, _err, code) = run("case abc in \"a*\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    let (out, _err, code) = run("case abc in 'a*') echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "bash prints nothing");
    let (out, _err, code) = run("case ab_c in \"a?c\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    let (out, _err, code) = run("case ab_c in 'a?c') echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "bash prints nothing");
    // The byte outside the quotes keeps globbing (the mask boundary sits between
    // the `a` and the `*`).
    let (out, _err, code) = run("case ab in \"a\"*) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case \"a*b\" in \"a\"*b) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // A single-quoted glob character is literal against the unquoted star.
    let (out, _err, code) = run("case 'a*b' in \"a\"*b) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // Fully quoted patterns: the literal word, and a space that stays one byte.
    let (out, _err, code) = run("case abc in \"abc\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case ab in \"a\"\"b\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case \"a b\" in \"a\"\"b\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
}

/// An unquoted `\X` in a pattern is a literal `X`; a quoted `\X` keeps its
/// backslash (the pairs `tests/backslash.rs` pins, in the mask's light).
#[test]
fn case_pattern_escape_pairs_are_decided_by_the_mask() {
    let (out, _err, code) = run("case f*o in f\\*o) echo y;; esac");
    assert_eq!((out.as_str(), code), ("y\n", 0));
    let (out, _err, code) = run("case foobar in f\\*o) echo y;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    let (out, _err, code) = run("case \"f\\*o\" in f\\*o) echo y;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    let (out, _err, code) = run("case \"f*o\" in f\\*o) echo y;; esac");
    assert_eq!((out.as_str(), code), ("y\n", 0), "bash prints y");
    let (out, _err, code) = run("case \"a?x\" in a\\?x) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case abc in a\\*c) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    let (out, _err, code) = run("case \"a*c\" in a\\*c) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // The pair covers the bracket characters too (bash 5.3.20): `\[` is a
    // literal `[`, so the word's own `[` matches and the `x` twin does not; the
    // `a\?b` row is the unquoted-word twin of the `a\?x` row above.
    let (out, _err, code) = run("case a[b in a\\[b) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case axb in a\\[b) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    let (out, _err, code) = run("case aab in a\\?b) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
}

/// `?` and `[...]` are pattern characters now (fdshell matched with a `*`-only
/// matcher), with the bracket family's `!`/`^` negation, classes, ranges, and
/// the FNM-style literal fallback of an unclosed `[`.
#[test]
fn case_pattern_globs_like_a_bash_pattern() {
    let (out, _err, code) = run("case aXx in a?x) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case aac in a?c) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // `?` occupies exactly one byte: it demands a byte, and never matches empty.
    let (out, _err, code) = run("case ab in a?) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case a in a?) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    let (out, _err, code) = run("case abc in a[b]c) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // A range is a member slot (bash 5.3.20): `[a-c]` takes the `b`, and the
    // non-member twin prints nothing.
    let (out, _err, code) = run("case abc in a[b-c]c) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case aac in a[b-c]c) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    // Quoted brackets are literal bytes, and so is the word's own `[`.
    let (out, _err, code) = run("case abc in \"a[b]c\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    let (out, _err, code) = run("case a in [abc]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case ab in a[!c]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case aq in a[[:alpha:]]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case ab in a[![:alpha:]]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    let (out, _err, code) = run("case a1 in a[![:alpha:]]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // An unclosed `[` is a literal byte on both sides.
    let (out, _err, code) = run("case ab in a[b) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    let (out, _err, code) = run("case \"a[b\" in a[b) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // Negation takes **two** markers: bash accepts an unquoted `^` in the very
    // slot POSIX reserves for `!` (LESSONS: "Bracket negation takes bash's `^`
    // beside POSIX's `!`"), so both spellings match and neither is a divergence.
    let (out, _err, code) = run("case ab in a[^c]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "bash matches (m)");
    let (out, _err, code) = run("case ab in a[^]c]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case 1 in [^]c]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case ad in a[^a-c]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case ab in a[^a-c]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    let (out, _err, code) = run("case a1 in a[^[:alpha:]]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case ab in a[^[:alpha:]]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    // The marker's slot is the only place `^` negates: a mid-bracket `^`, an
    // escaped `\^` and a quoted `^` are literal members (mask-gated).
    let (out, _err, code) = run("case ab in a[b^]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case a^ in a[\\^]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case a^ in a[\"^\"]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case ab in a[\"^\"c]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    let (out, _err, code) = run("case ab in a[\\^c]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    let (out, _err, code) = run("case ab in a[^^]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // `[^]` is unclosed (the `]` is the first member): the `[` is literal.
    let (out, _err, code) = run("case ab in a[^]) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
}

/// A `case` pattern is a **word** pattern, not a pathname: no `FNM_PERIOD` rule,
/// no `set -f`, no IFS splitting.
#[test]
fn case_pattern_follows_the_word_pattern_rules() {
    // Leading-dot rows: they also kill the matcher's `dotglob` argument
    // (`true`→`false` would refuse both).
    let (out, _err, code) = run("case .abc in ?abc) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case .abc in *) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // `set -f` is a pathname option: bash matches a `case` pattern with noglob on.
    let (out, _err, code) = run("set -f; case abc in a*) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // The empty word matches the empty pattern; matching is case-sensitive.
    let (out, _err, code) = run("case \"\" in \"\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case ABC in abc) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    // bash does not split a pattern word: `y` is not in the two-word value.
    let (out, _err, code) = run("v=\"x y\"; case y in $v) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "bash prints nothing");
}

/// POSIX 2.9.4.3 expands a pattern word (tilde, parameter and command
/// substitution), and bash does it lazily: pattern by pattern, stopping at the
/// first match — so the `$(touch f)` behind a matching pattern never runs.
#[test]
fn case_pattern_words_are_expanded_lazily() {
    // `$name` in a pattern: the quotes around the trigger decide its output.
    let (out, _err, code) = run("p=\"a?x\"; case aXx in $p) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("p=\"a?x\"; case aXx in \"$p\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    let (out, _err, code) = run("p=\"a?x\"; case \"a?x\" in \"$p\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    // The pattern's mask gates the `^` marker too: an unquoted expansion keeps
    // it live, a quoted one makes it a literal member.
    let (out, _err, code) = run("p=\"a[^c]\"; case ab in $p) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("p=\"a[^c]\"; case ab in \"$p\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    // A leading `~` is expanded in a pattern, quoted `~` is literal.
    let (out, _err, code) = run("case \"$HOME\" in ~) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));
    let (out, _err, code) = run("case \"~\" in ~) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0));
    // A named fd is a word surface here too (POSIX_COMPATIBILITY "%"): both
    // sides expand to the same fd number, as they do in bash's literal text.
    let (out, _err, code) = run("case %CWD in %CWD) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0));

    // The lazy half: the substitution behind the first match is never run.
    let dir = scratch("case");
    let (out, err, code) = run_in(&dir, "case a in z) echo x;; a|$(touch f)) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    assert!(
        !dir.join("f").exists(),
        "bash: the first match short-circuits the pattern expansion"
    );

    // And when no pattern matches first, the substitution runs on the way.
    let dir = scratch("case");
    let (out, err, code) = run_in(&dir, "case q in z|$(touch f)|a) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    assert!(
        dir.join("f").exists(),
        "bash creates f while matching `$(touch f)`"
    );
}

/// `set -u` and `${x:?msg}` inside a pattern bail the clause: fdshell's rc 1 and
/// its own message, where bash prints rc 127 (the shell's family rule).
#[test]
fn case_pattern_substitution_bails() {
    let (out, err, code) = run("set -u; case a in \"$undef\") echo m;; *) echo star;; esac");
    assert_eq!(code, 1, "stderr={err:?}, bash prints rc 127");
    assert_eq!(out, "");
    assert!(err.contains("unbound variable"), "stderr={err:?}");
    assert!(err.contains("undef"), "stderr={err:?}");

    let (out, err, code) = run("case a in \"${u:?boom}\") echo m;; esac");
    assert_eq!(code, 1, "stderr={err:?}, bash prints rc 127");
    assert_eq!(out, "");
    assert!(err.contains("u: boom"), "stderr={err:?}");
}

/// Task #288: the `case` word is substituted whole and compared as-is, so
/// the `$@` arm runs in the wrapper's `Join::Text` mode and **space-joins**
/// the positionals — bash's word (measured bash 5.3.20), whatever `IFS` is.
#[test]
fn quoted_dollar_at_in_a_case_word_space_joins() {
    let (out, err, code) = run(
        r#"set -- "a b" c; case "$@" in "a b c") echo spaced;; "a bc") echo glued;; *) echo other;; esac"#,
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "spaced\n");
    // The literal in front of the expansion follows the same rule.
    let (out, err, code) = run(
        r#"set -- "a b" c; case "p$@"q in "pa b cq") echo spaced;; "pa bcq") echo glued;; *) echo other;; esac"#,
    );
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "spaced\n");
}

/// Task #743: the `case` **word** reaches the `Join::Text` arm through the
/// braced `${@}`/`${*}` spellings too, so a non-default `IFS` no longer changes
/// the join (bash 5.3.20: `IFS=:; case "${@}" in "a b")` matches). The pattern
/// side keeps task #452's matrix, pinned below.
#[test]
fn braced_dollar_at_in_a_case_word_matches_bash() {
    for (script, want) in [
        (
            r#"IFS=:; set -- a b; case "${@}" in "a b") echo w;; *) echo o;; esac"#,
            "w\n",
        ),
        (
            r#"IFS=:; set -- a b; case "${*}" in "a:b") echo w;; *) echo o;; esac"#,
            "w\n",
        ),
        (
            r#"IFS=:; set -- a b; case "p${@}q" in "pa bq") echo w;; *) echo o;; esac"#,
            "w\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must succeed, stderr={err}");
        assert_eq!(out, want, "{script:?}");
    }
}

/// A `case` pattern is **one word**: bash expands it and keeps only its first
/// expanded word (`execute_case_command`, `es->word->word`), so a quoted `$@`
/// in a pattern is the **first positional** — not one pattern per positional
/// word, which is what task #319's description claimed and bash 5.3.9 measures
/// false (`set -- a b; case b in "$@")` prints nothing).
#[test]
fn dollar_at_in_a_case_pattern_is_one_word() {
    let (out, err, code) = run("set -- a b; case a in \"$@\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- a b; case b in \"$@\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
}

/// The first word of the expansion, so the positional list is never a joined
/// pattern either: `set -- "a b" c` makes the pattern `a b`, which matches
/// neither its own join `a b c` nor the bare `a`.
#[test]
fn dollar_at_in_a_case_pattern_is_neither_the_join_nor_a_later_positional() {
    let (out, err, code) = run("set -- \"a b\" c; case \"a b c\" in \"$@\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- \"a b\" c; case a in \"$@\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- \"a b\" c; case \"a b\" in \"$@\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- \"a b\" c; case c in \"$@\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
}

/// An empty `IFS` emits no word boundary, so nothing is dropped: the quoted
/// `$@` **space-joins** and the join is the pattern (measured `IFS=;` rows).
#[test]
fn an_empty_ifs_space_joins_a_quoted_dollar_at_pattern() {
    let (out, err, code) = run("IFS=; set -- a b; case \"a b\" in \"$@\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=; set -- a b; case a in \"$@\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    // The glue survives on both sides, because there is no cut at all.
    let (out, err, code) =
        run("IFS=; set -- \"a b\" c; case \"xa b cy\" in x\"$@\"y) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
}

/// An **unquoted** `$@` in a pattern space-joins whatever the `IFS` is: with
/// `IFS=,` the pattern of `p$@q` over `a b` is `pa bq`, and the `IFS` byte
/// never appears in it.
#[test]
fn an_unquoted_dollar_at_pattern_space_joins_whatever_the_ifs_is() {
    let (out, err, code) = run("IFS=,; set -- a b; case \"pa bq\" in p$@q) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- a b; case \"pa,bq\" in p$@q) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- a b; case \"ab\" in p$@) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    // Unquoted, the positional's glob chars stay live (the mask rule of #280).
    let (out, err, code) = run("set -- 'a*b'; case aXb in $@) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
}

/// `$*` (quoted or not) is one word joined with the **first `IFS` byte**, and
/// an empty `IFS` **concatenates** it — the one row where the pattern surface
/// must not reuse the word path's space-when-empty separator.
#[test]
fn dollar_star_in_a_case_pattern_joins_with_the_first_ifs_byte() {
    let (out, err, code) = run("IFS=,; set -- a b; case \"a,b\" in $*) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- a b; case \"a,b\" in \"$*\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=; set -- a b; case ab in $*) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=; set -- a b; case \"a b\" in \"$*\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
}

/// No positionals is the **empty** pattern (`"$@"` is the word list, and an
/// empty list contributes no word), while glue around it survives.
#[test]
fn a_dollar_at_pattern_with_no_positionals_is_the_empty_pattern() {
    let (out, err, code) = run("set --; case \"\" in \"$@\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set --; case x in \"$@\") echo m;; *) echo star;; esac");
    assert_eq!((out.as_str(), code), ("star\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set --; case xy in x\"$@\"y) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
}

/// Each `|` element expands on its own, and inside one element the quoted `$@`
/// is still only its first positional.
#[test]
fn each_dollar_at_pattern_element_keeps_the_first_positional() {
    let (out, err, code) = run("set -- a b; case a in z|\"$@\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- a b; case b in z|\"$@\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- a b; case a in \"$@\"|z) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
}

/// The cut keeps the piece the glue belongs to: with `IFS=,` over `a b c` the
/// pattern `x"$@"y` is `xa` — the positional touching the leading `x` — and
/// `cy` (a later positional with the trailing `y`) never matches.
#[test]
fn a_glued_dollar_at_pattern_keeps_only_the_first_piece() {
    let (out, err, code) = run("IFS=,; set -- \"a b\" c; case \"xa b\" in x\"$@\"y) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- \"a b\" c; case cy in x\"$@\"y) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- a b c; case \"xa\" in x\"$@\"y) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
}

/// An empty positional still carries its boundary, so the kept piece is the
/// text up to it (`set -- a ""` → `xa`, `set -- "" b` → `x`).
#[test]
fn an_empty_positional_cuts_a_glued_dollar_at_pattern() {
    let (out, err, code) = run("set -- a \"\"; case xa in x\"$@\"y) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- \"\" b; case x in x\"$@\"y) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- a \"\" b; case xa in x\"$@\"y) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
}

/// The trigger's quote bit is the pattern's quoting signal (task #280) through
/// the `$@` arm: a quoted `$@` keeps an expanded `*` **literal**, an unquoted
/// one lets it glob.
#[test]
fn a_dollar_at_pattern_keeps_its_glob_chars_by_the_trigger_quote_bit() {
    let (out, err, code) = run("set -- 'a*b'; case \"a*b\" in \"$@\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- 'a*b'; case aXb in \"$@\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- 'a*b'; case aXb in $@) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
}

/// Accepted divergence, pinned (task #319): `IFS=; set -- a ""` and the pattern
/// `x"$@"y`. bash's pattern text carries its quoted-null marker (0x7f) between
/// the pieces — `xa \177y` — which no word reaches, so bash matches **nothing**
/// here; fdshell space-joins (`xa y`) and matches.
#[test]
fn an_empty_positional_with_an_empty_ifs_diverges_in_a_pattern() {
    let (out, err, code) = run("IFS=; set -- a \"\"; case \"xa y\" in x\"$@\"y) echo m;; esac");
    assert_eq!(
        (out.as_str(), code),
        ("m\n", 0),
        "stderr={err:?}, bash matches nothing"
    );
}

/// Parity (task #452, superseding the task #177 D1 pin): the braced `"${@}"`
/// takes the **same matrix** as the unbraced `"$@"` — with a non-empty `IFS` the
/// cut keeps the first positional (so the `IFS`-joined word misses and the
/// space-joined word would too), the default-`IFS` row matches the **first
/// positional**, and a later positional never does.
#[test]
fn braced_dollar_at_in_a_case_pattern_takes_the_unbraced_matrix() {
    let (out, err, code) = run("IFS=,; set -- a b; case \"a b\" in \"${@}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- a b; case \"a,b\" in \"${@}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- a b; case a in \"${@}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- a b; case \"a b\" in \"${@}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- a b; case b in \"${@}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
}

/// An empty `IFS` emits no word boundary for a braced `"${@}"` either, so the
/// space join *is* the pattern — the row of
/// `an_empty_ifs_space_joins_a_quoted_dollar_at_pattern`, braced (task #452);
/// the unquoted spelling joins the same way.
#[test]
fn an_empty_ifs_space_joins_a_quoted_braced_dollar_at_pattern() {
    let (out, err, code) = run("IFS=; set -- a b; case \"a b\" in \"${@}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=; set -- a b; case ab in \"${@}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=; set -- a b; case \"a b\" in ${@}) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
}

/// An **unquoted** braced `${@}` space-joins whatever the `IFS` is, exactly as
/// the unbraced `$@` does (task #452): the `IFS=,` word is `a b`, never `a,b`,
/// and the glue touching the expansion survives because nothing is cut.
#[test]
fn an_unquoted_braced_dollar_at_pattern_space_joins_whatever_the_ifs_is() {
    let (out, err, code) = run("IFS=,; set -- a b; case \"a b\" in ${@}) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- a b; case \"a,b\" in ${@}) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- a b; case \"pa bq\" in p${@}q) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- a b; case \"pa,bq\" in p${@}q) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    // Each `|` element expands on its own, and this one is the space join.
    let (out, err, code) = run("IFS=,; set -- a b; case \"a b\" in ${@}|z) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
}

/// A braced `${*}` joins with the **first `IFS` byte** and **concatenates** on an
/// empty `IFS`, quoted or not — the matrix of
/// `dollar_star_in_a_case_pattern_joins_with_the_first_ifs_byte`, braced (task
/// #452). The default `IFS` rows are unchanged: its first byte is a space.
#[test]
fn a_braced_dollar_star_pattern_joins_with_the_first_ifs_byte() {
    let (out, err, code) = run("IFS=,; set -- a b; case \"a,b\" in \"${*}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- a b; case \"a,b\" in ${*}) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=; set -- a b; case ab in \"${*}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=; set -- a b; case \"a b\" in \"${*}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- a b; case \"a b\" in \"${*}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- a b; case \"a b\" in \"${*}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- a b; case a in \"${*}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
}

/// The braced boundary rows of `a_glued_dollar_at_pattern_keeps_only_the_first_piece`
/// (task #452): the cut keeps the piece the glue belongs to — the positional
/// touching the leading `x` — and the trailing glue leaves with the dropped
/// pieces. The `p"${@}"q` pair is the quoted shape's own cut: its pattern is
/// `pa`, so `pa` matches and the `IFS`-joined word `pa bq` does not.
#[test]
fn a_glued_braced_dollar_at_pattern_keeps_only_the_first_piece() {
    let (out, err, code) =
        run("IFS=,; set -- \"a b\" c; case \"xa b\" in x\"${@}\"y) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- a b c; case \"xa\" in x\"${@}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- a b c; case cy in x\"${@}\"y) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- a b; case \"pa bq\" in p\"${@}\"q) echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- a b; case pa in p\"${@}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) =
        run("IFS=; set -- \"a b\" c; case \"xa b cy\" in x\"${@}\"y) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
}

/// An empty positional still carries its boundary in a braced pattern, so the
/// kept piece is the text up to it — the braced rows of
/// `an_empty_positional_cuts_a_glued_dollar_at_pattern` (task #452).
#[test]
fn an_empty_positional_cuts_a_glued_braced_dollar_at_pattern() {
    let (out, err, code) = run("IFS=,; set -- a \"\"; case \"xa\" in x\"${@}\"y) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("IFS=,; set -- \"\" b; case x in x\"${@}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
}

/// Accepted divergence, pinned (task #452, the same 0x7f rule as
/// `an_empty_positional_with_an_empty_ifs_diverges_in_a_pattern`):
/// `IFS=; set -- a ""` and the braced pattern `x"${@}"y`. bash's pattern text
/// carries its quoted-null marker between the pieces — `xa \177y` — which no word
/// reaches, so bash matches **nothing** here; fdshell space-joins (`xa y`) and
/// matches.
#[test]
fn an_empty_positional_with_an_empty_ifs_diverges_in_a_braced_pattern() {
    let (out, err, code) = run("IFS=; set -- a \"\"; case \"xa y\" in x\"${@}\"y) echo m;; esac");
    assert_eq!(
        (out.as_str(), code),
        ("m\n", 0),
        "stderr={err:?}, bash matches nothing"
    );
}

/// The trigger's quote bit is the pattern's quoting signal through the braced
/// spelling too (task #452): a quoted `"${@}"` keeps an expanded `*` **literal**,
/// an unquoted `${@}` lets it glob — the braced rows of
/// `a_dollar_at_pattern_keeps_its_glob_chars_by_the_trigger_quote_bit`.
#[test]
fn a_braced_dollar_at_pattern_keeps_its_glob_chars_by_the_trigger_quote_bit() {
    let (out, err, code) = run("set -- 'a*b'; case \"a*b\" in \"${@}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- 'a*b'; case aXb in \"${@}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- 'a*b'; case aXb in ${@}) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set -- 'a*b'; case \"a*b\" in ${@}) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
}

/// No positionals is the **empty** pattern for the braced spellings as well, glue
/// survives around an expansion that produced nothing, and `set -u` never bails
/// on `${@}`/`${*}` (task #452, the braced rows of
/// `a_dollar_at_pattern_with_no_positionals_is_the_empty_pattern`).
#[test]
fn the_braced_spellings_with_no_positionals_stay_the_empty_pattern() {
    let (out, err, code) = run("set --; case \"\" in \"${@}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set --; case \"\" in \"${*}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set --; case xy in x\"${@}\"y) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set -u; set --; case \"\" in \"${@}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("set -u; set --; case \"\" in \"${*}\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
}

/// Accepted divergence, parse layer: fdshell joins a multi-token pattern with a
/// space, where bash rejects the shape with a syntax error (rc 2). fdshell
/// accepts and the joined space is a literal byte (`case_pattern_join_marks_its_inserted_space_unquoted`).
#[test]
fn multi_token_case_pattern_is_accepted() {
    let (out, err, code) = run("case \"a b\" in a b) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
    let (out, err, code) = run("case a b in \"a b\") echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err:?}");
}

/// The plain `&` is a command-list terminator **inside a `case` arm's text**
/// (task #354): every closer form of the arm — `& ;;`, `&;;`, `& ;;esac`,
/// `& esac`, the multi-line arm with the `&` glued to the arm's line, and the
/// arm whose statement is a cond list — parses, and the arm's statement runs as
/// a background job. The pin is the job's file plus `wait`, never stdout order
/// (LESSONS).
#[test]
fn ampersand_in_a_case_arm_is_a_background_job() {
    for shape in [
        "case x in x) builtin echo a >{f} & ;; esac",
        "case x in x) builtin echo a >{f} &;; esac",
        "case x in x) builtin echo a >{f} & ;;esac",
        "case x in x) builtin echo a >{f} & esac",
        "case x in x) builtin echo a >{f} &\n;;\nesac",
        "case x in x) builtin true && builtin echo a >{f} & ;; esac",
    ] {
        let dir = scratch("case");
        let f = dir.join("arm.txt").to_str().unwrap().to_string();
        let script = shape.replace("{f}", &f) + "\nwait";
        let (out, err, code) = run_in(&dir, &script);
        assert_eq!((out.as_str(), code), ("", 0), "shape {shape:?}: {err}");
        assert_eq!(
            std::fs::read_to_string(&f).unwrap_or_default(),
            "a\n",
            "shape {shape:?}"
        );
    }
}

/// A comment written **behind** an arm closed at the `&` is still a comment:
/// when the block-opener gate opens the run at the `&` it clears
/// `book.state.word_active` (the separator arm's rule, task #354's risk R2), so
/// the `esac` ends the block cleanly and the `#` that follows is never eaten as
/// word data. bash 5.3.9 runs the arm's job and ignores the comment, rc 0; the
/// pin is the job's file plus `wait`, not stdout (LESSONS).
#[test]
fn comment_after_a_case_block_closed_at_the_ampersand_is_a_comment() {
    let dir = scratch("case");
    let f = dir.join("arm.txt").to_str().unwrap().to_string();
    let script = format!("case x in x) builtin echo a >{f} & ;; esac # tail\nwait");
    let (out, err, code) = run_in(&dir, &script);
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
    assert_eq!(
        std::fs::read_to_string(&f).unwrap_or_default(),
        "a\n",
        "the tail comment swallowed the arm's job"
    );
}

/// A `case` block whose arm statement **and** the block itself both end in `&`
/// (the block-level `&` is task **#352**'s family): bash forks the block as a
/// job and the arm's statement as a job inside it, rc 0. Two jobs share stdout,
/// so the pin is the arm's file plus `wait` — never the stdout bytes or their
/// order (LESSONS).
#[test]
fn case_block_and_its_arm_statement_can_both_be_backgrounded() {
    let dir = scratch("case");
    let f = dir.join("arm.txt").to_str().unwrap().to_string();
    let script = format!("case x in x) builtin echo a >{f} & ;; esac &\nwait");
    let (out, err, code) = run_in(&dir, &script);
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
    assert_eq!(
        std::fs::read_to_string(&f).unwrap_or_default(),
        "a\n",
        "#352: the block and its arm are both jobs; bash writes `a`"
    );
}

/// Two `&` in one arm are two jobs; the arm whose closer is the bare `esac`
/// (no `;;`) behaves the same (bash prints both, rc 0).
#[test]
fn two_ampersands_in_one_case_arm_run_both_statements() {
    for shape in [
        "case x in x) builtin echo a >{a} & builtin echo b >{b} & ;; esac",
        "case x in x) builtin echo a >{a} & builtin echo b >{b} & esac",
    ] {
        let dir = scratch("case");
        let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
        let script = shape
            .replace("{a}", a.to_str().unwrap())
            .replace("{b}", b.to_str().unwrap())
            + "\nwait";
        let (out, err, code) = run_in(&dir, &script);
        assert_eq!((out.as_str(), code), ("", 0), "shape {shape:?}: {err}");
        assert_eq!(
            (
                std::fs::read_to_string(&a).unwrap_or_default(),
                std::fs::read_to_string(&b).unwrap_or_default()
            ),
            (String::from("a\n"), String::from("b\n")),
            "shape {shape:?}"
        );
    }
}

/// The arm's `&` does not loosen the clause rules: a `&` behind a `&` is
/// bash's syntax error and fdshell's invalid split (rc 1), a `;;` behind a `&`
/// **outside** a block is the same (rc 1, not the case arm's leniency), and
/// the `& ;` form inside an arm is rejected (task #355): the pair head glued
/// behind the `&` is the statement terminator, not the `;;` separator, so the
/// arm body carries `& ;` and its own scan runs nothing (bash rc 2, fdshell
/// rc 1). The **glued** `;;` forms behind the `&` (`& ;;`, `&;;`, `& ;;esac`)
/// are the clause separator bash accepts and stay rc 0 (`tests/async.rs`'s
/// `block_shapes`).
#[test]
fn ampersand_in_an_arm_keeps_the_clause_rules() {
    for script in [
        "case x in x) echo a & & echo b ;; esac",
        "case x in x) echo a & ;; echo b",
    ] {
        let (out, _err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            ("", 1),
            "script {script:?}: bash rc 2"
        );
    }
    for script in [
        "case x in x) echo a & ; ;; esac",
        "case x in x) echo a & ; echo b ;; esac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: bash rc 2");
        assert!(err.contains("unexpected character"), "{script}: {err}");
    }
}

/// The `case` **pattern list** is a word-list place of its own (task #306's two
/// granularities), and task #524 gave it the ONE operator-word predicate the `for`
/// word list already read: an operator word that lands in a pattern slot is the
/// operator, and bash fails the parse there. The pattern the operator leaves behind
/// is the empty one, so the existing message answers at fdshell's house rc 1 where
/// bash stops at rc 2 — including the `||` row, which reaches the walk as two `|`
/// tokens and keeps its verdict, and the `;&` spelled *inside* a pattern list: it stays
/// the operator here because `collect_patterns` runs first and never lets an operator
/// word into a word slot — task #420's clause-terminator predicate owns the glued
/// pair written *behind a pattern list's* `)`, so both spellings land on this
/// position's answer (rc 1 where bash stops at rc 2).
///
/// The rows the position owns stay word data, and they are the parity rows: the
/// quoted `"&"` and the escaped `\&` (the gate is the raw span), the leading `(` of
/// POSIX 2.9.4.3 (task #334), the `|` that separates patterns and the `)` that
/// closes the list. The `;&` of the **clause-terminator** position
/// (`case x in a) echo A ;& b) echo B;; esac`) is task #420's family and keeps its
/// measured answer.
#[test]
fn an_operator_word_in_the_pattern_list_is_a_parse_error() {
    for script in [
        "case x in & ) echo hit ;; esac",
        "case x in 1 & ) echo hit;; esac",
        "case x in & a) echo hit;; esac",
        "case x in a & ) echo hit;; esac",
        "case x in a && b) echo m;; esac",
        "case x in a || b) echo m;; esac",
        "case x in 1 ;& ) echo hit;; esac",
        // Task #420 moved this row here from [`a_paren_the_arm_command_list_cannot_take_is_refused`]:
        // the `;&` behind the arm's `)` is the terminator, so the paren is past the
        // window and the verdict is the next clause's empty pattern list.
        "case x in x) echo hi ;& ) ;; esac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: bash rc 2");
        assert!(err.contains("case: empty pattern"), "{script}: {err}");
    }
    for (script, want) in [
        (r#"case x in "&") echo hit;; esac"#, ""),
        (r"case x in \&) echo hit;; esac", ""),
        ("case x in (x) echo hit;; esac", "hit\n"),
        ("case x in x|y) echo hit;; esac", "hit\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: {err}");
    }
}

// --- bash's extended clause terminators: `;&` and `;;&` (task #420) ----------
//
// A clause's terminator says what happens **after the clause ran**: `;;` stops,
// `;&` runs the next clause's body, `;;&` tests the next clause's patterns against
// the same word. The tokenizer emits a token only for `;`, so `;&` and `;;&` reach
// the parser as two and three tokens and the **raw span** is what tells them from
// `; &` — only a glued pair is the terminator (the predicate is
// `parse::case_clause::terminator`, the runtime loop `case_exec.rs`; one rule, two
// halves). A `;&`-forced clause never tests — so never expands — its patterns; a
// `;;&` retest does (both pinned below). Every bash column below is a 5.3.9
// measurement of 2026-11-04, and every row here is at bash's answer.

#[test]
fn the_semi_and_ampersand_clause_terminators_run_the_next_clause() {
    for (script, want_out, want_rc) in [
        // The three kinds, one clause each.
        ("case a in a) echo y;& esac", "y\n", 0),
        ("case a in a) echo y;;& a) echo m;; esac", "y\nm\n", 0),
        ("case b in a) echo y;;& b) echo m;; esac", "m\n", 0),
        // Nothing matches, so the terminator starts nothing: rc 0, no output (the
        // row [`the_semi_family_around_an_arm_stays_as_measured`] used to carry).
        ("case x in a) echo hi;& esac", "", 0),
        // The chain: every clause of a `;&` chain runs; the last one's `;;` stops.
        (
            "case a in a) echo one;& b) echo two;& c) echo three;; esac",
            "one\ntwo\nthree\n",
            0,
        ),
        // A `;&` behind a clause that did not run starts nothing: the walk begins at
        // the matching clause, and "nothing ran" is status 0 (the row above).
        (
            "case c in a) echo one;& b) echo two;& c) echo three;; esac",
            "three\n",
            0,
        ),
        // A forced clause's patterns are not tested, so `b|c` runs whatever it is.
        (r"case a in a) echo A;& b\|c) echo B;; esac", "A\nB\n", 0),
        // The forced clause's empty body runs.
        ("case a in a) echo A;& b) ;; esac", "A\n", 0),
        // `;&` runs the next body whatever the last body's status was.
        ("case a in a) false;& b) echo two;; esac", "two\n", 0),
        // The status is the **last run body**'s: `false` ran, the retest matched
        // nothing, and bash reports 1 — the `set_last_exit(0)` arm belongs to
        // "nothing ran" only.
        ("case a in a) false;;& b) nope;; esac", "", 1),
        ("case a in a) false;;& a) echo B;; esac", "B\n", 0),
        // A terminator with no clause behind it runs nothing more.
        ("case a in a) echo A;& esac", "A\n", 0),
        ("case a in a) echo A;& b) echo B;& esac", "A\nB\n", 0),
        // The multi-line spellings. The tokenizer's `;` token doubles as a newline,
        // and a terminator's head is a real `;` byte, so the newline in `A\n;&` is
        // bash's list separator and the glued `;&` behind it is the terminator —
        // which is how bash reads it, and the answer is the chain's.
        ("case a in a) echo A;&\nb) echo B;;\nesac", "A\nB\n", 0),
        ("case a in a) echo A\n;& b) echo B;;\nesac", "A\nB\n", 0),
        ("case a in a) echo A\n;;& b) echo B;;\nesac", "A\n", 0),
        ("case a in a) echo A;& b) echo B;;\nesac", "A\nB\n", 0),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want_out, want_rc), "{script}: {err}");
    }
}

/// `exit`, `set -e` and loop control raised **inside the chain** propagate whole:
/// `case` is a transparent level (LESSONS "A cond-list run returns loop control…"),
/// and the status of the last run body survives. The loop rows run under a bounded
/// child: they must end on their own (the harness of `tests/glued_pair.rs`).
#[test]
fn control_flow_from_a_terminated_clause_propagates_whole() {
    let (out, err, code) = run("case a in a) echo A;& b) exit 3;; esac\necho tail");
    assert_eq!((out.as_str(), code), ("A\n", 3), "stderr={err}");
    let (out, err, code) = run("set -e; case a in a) false;& b) echo two;; esac; echo tail");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err}");
    for (control, want_out) in [("break", "one\ntwo\n"), ("continue", "one\ntwo\n")] {
        let script = format!(
            "for i in 1; do case a in a) echo one;& b) echo two; {control};; esac; echo tail; done"
        );
        let (out, err, code) = run_bounded(&script);
        assert_eq!((out.as_str(), code), (want_out, 0), "{script}: {err}");
    }
}

/// A plain `&` written **in front of** a glued terminator stays the job marker of
/// tasks #354/#355 — `&;&` is a background job plus the terminator, not one token.
/// The pin is the two jobs' files plus `wait`, never stdout order (LESSONS, #326).
#[test]
fn a_background_job_and_a_terminator_are_two_things() {
    let dir = scratch("case");
    let f = dir.join("job.txt").to_str().unwrap().to_string();
    let g = dir.join("next.txt").to_str().unwrap().to_string();
    let script =
        format!("case a in a) builtin echo X >{f} &;& b) builtin echo B >{g};; esac\nwait");
    let (out, err, code) = run_in(&dir, &script);
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
    assert_eq!(std::fs::read_to_string(&f).unwrap_or_default(), "X\n");
    assert_eq!(std::fs::read_to_string(&g).unwrap_or_default(), "B\n");
}

/// A `;&`-forced clause's patterns are **never tested**, so never expanded; a
/// `;;&` retest does expand and test them (POSIX 2.9.4.3, the `$(touch …)` pins of
/// task #280's laziness, one level up).
#[test]
fn a_forced_clause_does_not_expand_its_patterns_a_retest_does() {
    let dir = scratch("case");
    let (out, err, code) = run_in(
        &dir,
        "case a in a) echo A;& $(touch f; echo b)) echo B;; esac",
    );
    assert_eq!((out.as_str(), code), ("A\nB\n", 0), "stderr={err}");
    assert_eq!(
        std::fs::read_dir(&*dir).unwrap().count(),
        0,
        "forced: bash creates no file"
    );

    let dir = scratch("case");
    let (out, err, code) = run_in(&dir, "case a in a) :;;& $(touch g; echo a)) echo B;; esac");
    assert_eq!((out.as_str(), code), ("B\n", 0), "stderr={err}");
    assert!(dir.join("g").is_file(), "retest: bash creates the file");
}

/// A heredoc **body** written in a terminated clause is body text and rides with the
/// clause that owns the `<<` (LESSONS, #311) — including the clause the terminator
/// reaches. bash 5.3.9 measurements.
#[test]
fn a_heredoc_body_rides_with_the_clause_that_owns_it() {
    let (out, err, code) = run("case a in a) cat <<T;;& b) echo B;; esac\nbody\nT");
    assert_eq!((out.as_str(), code), ("body\n", 0), "stderr={err}");
    let (out, err, code) = run("case a in a) cat <<T;& b) echo B;; esac\nbody\nT");
    assert_eq!((out.as_str(), code), ("body\nB\n", 0), "stderr={err}");
}

/// The redirection written after `esac` belongs to the whole block (task #298) and
/// covers every body the chain runs — here the one the `;;&` retest reaches: bash
/// writes `A` to the file.
#[test]
fn the_block_redirect_covers_every_body_the_chain_runs() {
    let dir = scratch("case");
    let f = dir.join("block.txt").to_str().unwrap().to_string();
    let (out, err, code) = run_in(
        &dir,
        &format!("case a in a) echo A;;& b) echo B;; esac >{f}"),
    );
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
    assert_eq!(
        std::fs::read_to_string(dir.join("block.txt")).unwrap_or_default(),
        "A\n"
    );
}

/// The glued-only boundary, pinned **as measured** — every one of these rows answers
/// what it answered before task #420, and they are the reason the new arms are
/// glued-only (decision D2) and the pattern-list position keeps its own answers
/// (decision D3, task #524's). `tools/complexity.py` and the review both call this
/// the killable part of the rule: each row answers through a different half of it.
#[test]
fn the_glued_only_boundary_stays_as_measured() {
    for (script, want_out, want_rc, needle) in [
        // A pattern-slot `;&` is the operator, not the terminator (#524's position).
        (
            "case a in a;& b) echo B;; esac",
            "",
            1,
            "case: empty pattern",
        ),
        (
            "case x in 1 ;& ) echo hit;; esac",
            "",
            1,
            "case: empty pattern",
        ),
        (
            "case x in x) echo hi ;& ) ;; esac",
            "",
            1,
            "case: empty pattern",
        ),
        (
            "case a in a) echo A;& ) echo B;; esac",
            "",
            1,
            "case: empty pattern",
        ),
        // A spaced `;` is not the glued pair: the plain `;;` window owns the row.
        (
            "case a in a) builtin echo X ; ;& b) echo B;; esac",
            "",
            1,
            "case: empty pattern",
        ),
        // A `;` glued to nothing, and a `&` glued to nothing, are body data — the
        // accepted `&` family (bash rc 2 on both).
        ("case x in a) echo a ; & esac", "", 0, ""),
        // A non-keyword word keeps its whole word: `;&esac` is one word, so the
        // block never closes (the general word-break rule is #316/#470/#422/#499's).
        (
            "case a in a) echo y;&esac",
            "",
            1,
            "'case' is missing its closing 'esac'",
        ),
        // The price of decision D1: bash reads `;;` then a newline then `&` as a
        // syntax error, fdshell reads the plain `;;` and answers the `&` in the next
        // clause's pattern slot.
        (
            "case a in a) echo A;;\n& b) echo B;;\nesac",
            "",
            1,
            "case: empty pattern",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want_out, want_rc), "{script}: {err}");
        if !needle.is_empty() {
            assert!(err.contains(needle), "{script}: {err}");
        }
    }
}

// --- a clause closed directly by `esac`, and the missing `;;` (task #300) -----
//
// bash reads an arm as a **command list**, so two things follow, and fdshell
// reads them the same way. An arm may be **empty**, closed straight at `esac`
// (`case x in a) esac`: bash rc 0) — the opposite of the `then`/`do` bodies,
// which bash requires non-empty (task #233, `tests/block_bodies.rs`). And the
// `)` of the next clause's pattern list is a token the arm's command list cannot
// take, so clauses written without their `;;` are a syntax error: bash rc 2,
// fdshell rc 1 with `case: missing ';;' between clauses` (the repo-wide rc
// convention). Every row below is a bash 5.3.9 measurement of 2026-10-22.

#[test]
fn case_clause_closed_directly_by_esac_is_accepted() {
    for script in [
        "case x in a) esac",
        "case a in a) esac",
        "case x in a|b) esac",
        "case x in \"a\") esac",
        // An empty clause in the middle, and the last clause closed at `esac`.
        "case x in a) echo one;; b) esac",
        "case x in esac",
        // The multi-line spelling (a newline is the tokenizer's `;` token).
        "case x in\na)\nesac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 0), "{script}: {err}");
    }
    // The arm that matches runs its body; the `esac`-closed arm runs nothing.
    let (out, err, code) = run("case x in x) echo one;; b) esac");
    assert_eq!((out.as_str(), code), ("one\n", 0), "stderr={err}");
}

/// The redirection written after an `esac` that closed an empty arm is the
/// **block's** redirect, and it opens: bash creates the file (task #298's rule,
/// unchanged by the clause walk).
#[test]
fn case_arm_closed_by_esac_takes_the_block_redirect() {
    for (script, want) in [
        ("case x in a) esac >{f}", ""),
        ("case x in x) echo one;; b) esac >{f}", "one\n"),
    ] {
        let dir = scratch("case");
        let f = dir.join("arm.txt").to_str().unwrap().to_string();
        let (out, err, code) = run_in(&dir, &script.replace("{f}", &f));
        // The redirect takes the whole block's stdout, so the matching arm's
        // bytes land in the file, not on stdout.
        assert_eq!((out.as_str(), code), ("", 0), "{script}: {err}");
        assert!(dir.join("arm.txt").exists(), "{script}: bash opens it");
        assert_eq!(
            std::fs::read_to_string(dir.join("arm.txt")).unwrap_or_default(),
            want,
            "{script}: bash writes the block's output into the file"
        );
    }
}

#[test]
fn case_clauses_without_a_semi_separator_are_a_parse_error() {
    for script in [
        "case x in a) b) ;; esac",
        "case x in a) b) esac",
        "case x in a) *) esac",
        "case x in a) x=1) ;; esac",
        "case x in a) echo hi;; b) c) ;; esac",
        // Behind a `;` the word is in command position again.
        "case x in a) echo hi; b) ;; esac",
        // The arithmetic region ends at its own `)`, so the clause paren written
        // right behind a complete `((…))` is seen.
        "case x in a) ((1)); b) ;; esac",
        // The arm's own groups close, so the clause paren that follows a function
        // definition, a subshell, or a complete array literal is in command
        // position again (the depth rule of `parse/case_clause/stray.rs`).
        "case x in a) f() { :; }; b) ;; esac",
        "case x in a) (true); b) ;; esac",
        "case x in a) ( : ); b) ;; esac",
        "case x in a) m=(1); b) ;; esac",
        "case x in a) m=$((1)); b) ;; esac",
        // The escaped `(` of `x\(` opens no group: the mask marks the escape pair
        // unquoted, the backslash is the marker, so the `)` that follows it is the
        // clause's pattern paren.
        "case x in a) x\\() b) ;; esac",
        "case x in a) x\\() ;; esac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: bash rc 2");
        assert!(err.contains("missing ';;'"), "{script}: {err}");
    }
}

/// A `)` that is **not** in command position is arm text, as it always was: the
/// quoted and escaped parens are word tokens, `((1))`'s second `)` follows an
/// operator, the arith `for` clause's bare `)` tokens sit inside their `((`
/// region, and a subshell-shaped arm is task #316's (its arm never matches, so
/// the pin is the parse, not the output).
///
/// The parens of a group **the arm itself opened** are arm text too: a
/// definer's parameter list (`f() { …; }`, in the arm and inside the arm's
/// `if`/`while`/`for`/`{ …; }` bodies, behind a `;` that restarts command
/// position), a subshell the arm wrote (`(cat)`, `echo hi | (cat)`,
/// `g() ( : )`, `(true) && …`), and an **array-literal assignment**, whose group
/// `(` sits mid-word in the tokenizer's word (`m=(1`, so `a) m=(1) ;;` and the
/// assignments inside the arm's bodies parse; task **#422** has since landed the
/// run, so a matching arm's `m=(1)` is an assignment and files nothing).
/// bash parses all of these inside the arm, rc 0, and fdshell must parse them —
/// the arm's own paren nesting decides it, not the neighbouring word (`( : )`
/// closes its subshell behind a command-position word) and not the word's two
/// edges. Only the arm that **matches** runs, so the subshell rows pin the
/// parse: fdshell has no subshell yet (task #316) and the arm whose pattern
/// does not match never executes.
#[test]
fn a_paren_in_a_case_arm_stays_arm_text() {
    for script in [
        "case x in a) echo \")\";; esac",
        "case x in a) echo \\);; esac",
        "case a in a) ((1)) ;; esac",
        "case x in a) (echo sub) ;; esac",
        // A function definition is an arm command: at the arm's start, behind a
        // `;`, and inside the arm's own block bodies and brace group.
        "case x in a) f() { :; } ;; esac",
        "case x in a) echo hi; f() { :; } ;; esac",
        "case x in a) if true; then f() { :; }; fi ;; esac",
        "case x in a) while false; do f() { :; }; done ;; esac",
        "case x in a) for i in 1; do f() { :; }; done ;; esac",
        "case x in a) { f() { :; }; } ;; esac",
        // A subshell group the arm opened, and a definer whose body is one.
        "case x in a) (cat) ;; esac",
        "case x in a) echo hi | (cat) ;; esac",
        "case x in a) g() ( : ) ;; esac",
        "case x in a) ( : ) ;; esac",
        "case x in a) (true) && echo y ;; esac",
        // An **array-literal assignment** opens a group too, and its `(` sits
        // mid-word: the tokenizer's word is `m=(1` and the array's `)` is a token
        // of its own, so only a scan over the word's whole byte range sees the
        // group. The arm's pattern never matches, so these pin the **parse** —
        // task #422 has landed the run (the elements live in
        // `state/shell_arrays.rs`), and an arm that never runs files nothing
        // here either.
        "case x in a) m=(1) ;; esac",
        "case x in a) x=(1) y=2 ;; esac",
        "case x in a) echo hi; x=(1) ;; esac",
        "case x in a) m=(1 2) ;; esac",
        "case x in a) x=(1 2) ;; esac",
        "case x in a) m=() ;; esac",
        "case x in a) arr=(\"a\") ;; esac",
        "case x in a) arr=(\"$@\") ;; esac",
        "case x in a) m=($(echo a)) ;; esac",
        "case x in a) m=$((1)) ;; esac",
        // The same assignment inside the arm's own block bodies and brace group.
        "case x in a) if true; then m=(1); fi ;; esac",
        "case x in a) while false; do m=(1); done ;; esac",
        "case x in a) for i in 1; do m=(1); done ;; esac",
        "case x in a) { m=(1); } ;; esac",
        // A quoted backslash enters the word as a pair of quoted bytes, so the
        // `(` behind it opens its group: the arm reads as the subshell shape of
        // #316/#419 and parses (bash rejects it, rc 2).
        "case x in a) '\\'(x) ;; esac",
        "case x in a) \"\\\\\"(x) ;; esac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 0), "{script}: {err}");
    }
    // The arith `for` row with the arm that matches runs its loop (bash prints
    // 0 and 1).
    let (out, err, code) = run("case x in x) for ((i=0;i<2;i++)); do echo $i; done;; esac");
    assert_eq!((out.as_str(), code), ("0\n1\n", 0), "stderr={err}");
    // A definition made in an arm is callable there, byte for byte as bash runs
    // it (bash prints `y`).
    let (out, err, code) = run("case x in x) f() { builtin echo y; }; f ;; esac");
    assert_eq!((out.as_str(), code), ("y\n", 0), "stderr={err}");
    // The arm that **matches** runs past its array literal, and task #422 closed
    // the run: the literal is stored and nothing is dispatched, so the arm prints
    // `done` at rc 0 with nothing on stderr (bash). The store and the reads are
    // pinned in `tests/arrays.rs`.
    let (out, err, code) = run("case x in x) m=(1); echo done ;; esac");
    assert_eq!((out.as_str(), code), ("done\n", 0), "stderr={err}");
    assert_eq!(err, "", "the stored literal must report nothing");
}

/// The `;`/`;;`/`&` family around an arm, pinned **as measured**: the accepted
/// leniencies (a lone `;`, a trailing `&`, a closer-shaped word in the arm), and
/// the rejects that stay rc 1 where bash is rc 2. `case x in a) ; esac` is the
/// accepted leniency this task deliberately does not tighten (the plan's open
/// question 2). A `)` with no word before it is no longer here: task **#419**
/// closed it, pinned in [`a_paren_the_arm_command_list_cannot_take_is_refused`].
/// The glued `;;b)esac` row is bash parity now (task **#421**), pinned in
/// [`a_closer_glued_behind_a_pattern_paren_closes_the_block`].
#[test]
fn the_semi_family_around_an_arm_stays_as_measured() {
    for script in [
        "case x in a) echo hi; esac",
        "case x in a) echo hi & esac",
        // The `;&` closer of the same shape is the terminator family's row now
        // (task #420): [`the_semi_and_ampersand_clause_terminators_run_the_next_clause`]
        // carries it with the stdout assertion this loop could only leave out.
        "case x in a) echo esac;; esac",
        "case x in a) ; esac",
    ] {
        let (_out, err, code) = run(script);
        assert_eq!(code, 0, "{script}: {err}");
    }
    // The `&` row backgrounds the arm's statement: the pin is the rc only, never
    // the job's stdout (LESSONS).
    for script in [
        // The last clause has no `;;`: the block span never closes (bash rc 2).
        "case x in a) echo one;; *) echo two esac",
        // A closer-shaped pattern with no `;;` at all (bash rc 2).
        "case x in a) esac ;; esac",
    ] {
        let (_out, err, code) = run(script);
        assert_eq!(code, 1, "{script}: {err}");
    }
}

/// A `case` closer glued behind a pattern's `)` is the block's closing keyword —
/// the byte scan is the layer that reads it, because the tokenizer already splits
/// these words (which is why the spaced spelling always parsed); README's
/// closing-keyword rule, the same doctrine as the glued `esac>f`. Task **#421**,
/// every row measured against bash 5.3.9 — including the two accepted divergences
/// the rule leaves standing: the closer-shaped **pattern** word of
/// [`the_semi_family_around_an_arm_stays_as_measured`]'s family, and a plain word
/// behind the closer, which reports its own message at fdshell's rc 1.
#[test]
fn a_closer_glued_behind_a_pattern_paren_closes_the_block() {
    for (script, want) in [
        ("case x in a)esac", ""),
        ("case x in a) echo hi;;b)esac", ""),
        ("case x in a) builtin echo y;;b)esac", ""),
        // The last clause closed straight at `esac`, and the glued spelling of the
        // leading-`(` pattern whose strip's own rows live in
        // [`case_pattern_leading_paren_shapes_bash_rejects_are_accepted`].
        ("case x in b)esac", ""),
        ("case abc in (a*)esac", ""),
        // A space before the closer was already enough; kept as the rule's control.
        ("case x in a) echo hi;;b) echo z;;esac", ""),
        // The multi-line spelling: the closer is glued in the run behind a `;;`.
        ("case x in\na) echo hi;;\nb)esac\n", ""),
        // Nested blocks: the glued closer pops the `case` it belongs to, the outer
        // block reaches its own keyword (task #309's pairing).
        ("if :; then case x in a)esac; fi; echo after", "after\n"),
        (
            "while :; do case x in done)esac; break; done; echo after",
            "after\n",
        ),
        ("case x in a)esac; echo after", "after\n"),
        ("true && case x in a)esac", ""),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: {err}");
    }
    // The arm that **matches** runs, and the glued closer ends the clause list.
    let (out, err, code) = run("case a in a) echo A;;b)esac");
    assert_eq!((out.as_str(), code), ("A\n", 0), "stderr={err}");
    // The block-redirect tail: the glued closer keeps its redirection operand
    // (task #413's rule) and the scope opens for the whole block, so `f` is there
    // and empty — nothing of the body reaches it (`x` matches no pattern).
    let dir = scratch("case");
    let f = dir.join("f");
    let script = format!("case x in a) echo hi;;b)esac>{}", f.to_str().unwrap());
    let (out, err, code) = run_in(&dir, &script);
    assert_eq!((out.as_str(), code), ("", 0), "{script}: {err}");
    assert!(f.exists(), "the glued closer's operand is a target");
    assert_eq!(
        std::fs::read_to_string(&f).unwrap_or_default(),
        "",
        "the body writes nothing to the block's redirect"
    );
    // A closer-shaped **pattern** word glued to a closer: bash rejects it with rc
    // 2 and fdshell answers its own rc 0 — the word-list rule's row (task #306's
    // `case x in done) echo p;; esac` neighbour), pinned as measured.
    let (out, err, code) = run("case x in esac)esac");
    assert_eq!((out.as_str(), code), ("", 0), "bash rc 2: {err}");
    // A plain **word** behind the glued closer is that rule's own report, at
    // fdshell's rc 1 where bash stops at rc 2 (README, the closing-keyword rule).
    let (_out, err, code) = run("case x in a)esac echo y");
    assert_eq!(code, 1, "bash rc 2: {err}");
    assert!(
        err.contains("'esac' must be followed by a separator"),
        "{err}"
    );
}

/// An unquoted `)` inside an arm region that no inner construct consumes is a
/// token the arm's **command list** cannot take: bash rc 2, fdshell rc 1 (the
/// repo-wide rc convention) with the parse error naming the paren (pinned by
/// text, never by a frame — LESSONS). Task **#419** closed this family: the
/// depth-0 parens behind an argument, behind an operator token, or with no word
/// before it at all. The rows with a **matching** arm answer at the parse gate,
/// not at the runtime the shape used to reach. The `;& )` row is **gone** (task
/// **#420**): the `;&` behind the arm's `)` is the terminator, the paren is past the
/// window, and the verdict comes from the next clause's empty pattern list — pinned
/// in [`an_operator_word_in_the_pattern_list_is_a_parse_error`]. The `& )` and `| )`
/// operator-predecessor rows are what this task's depth rule closes.
#[test]
fn a_paren_the_arm_command_list_cannot_take_is_refused() {
    const NEEDLE: &str = "case arm: unexpected ')' — a command list cannot take a paren";
    for script in [
        // The four headline rows of the family (measured against bash 5.3.9).
        "case x in a) echo hi) esac",
        "case x in a) echo a[b) ;; esac",
        "case x in a) echo one ) ;; esac",
        // The two members added by task #300's review round: the arm is empty,
        // so the clause walk's command-position test never fires and the paren
        // had no predecessor at all.
        "case x in a) ) ;; esac",
        "case x in a) echo y; ) ;; esac",
        // A quoted `(` is word text and an escaped one is a literal byte, so
        // neither opens a group and the paren behind them sits at depth 0.
        "case x in a) echo \"x(\" b) ;; esac",
        "case x in a) echo x\\() ;; esac",
        // A **quoted** separator is word data (task #336), so the paren written
        // behind it lands in argument position. The unquoted twins already
        // answered `missing ';;'` (task #300) and still do.
        r#"case x in a) echo a ";" b) ;; esac"#,
        r"case x in a) echo ';' b) ;; esac",
        r"case x in a) echo a \; b) ;; esac",
        r#"case a in a) echo A ";;" b) echo B ;; esac"#,
        r#"case x in a) ";" b) ;; esac"#,
        // The same shape inside the arm's own `if` body, where the `;` of the
        // block's clauses is command position but the quoted one is not.
        r#"case x in a) if true; then echo a ";" b) fi ;; esac"#,
        // The leading-`(` pattern family: a second `)` glued behind the pattern's
        // own, and an arm that **starts** with the paren (the pattern `a*`
        // matches, so the runtime used to answer `")" not found`; the rc stays,
        // the message is the parse error now).
        r"case abc in (a)) echo m;; *) echo n;; esac",
        r"case abc in (a*) ) echo m;; *) echo n;; esac",
        // Operator predecessors: the paren closes no pattern list (task #300's
        // rule stays clean here), and the arm's command list cannot take it.
        "case x in x) echo hi | ) ;; esac",
        "case x in x) echo hi & ) ;; esac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: {err}");
        assert!(err.contains(NEEDLE), "{script}: {err}");
    }
    // A **word-start** `(` is the operator token since task #750, so the word
    // behind it is in command position and the `)` is judged there: task #300's
    // command-position row bails, and the arm's missing `;;` is the report
    // (bash's rc 2 stays fdshell's rc 1, the message is the clause's).
    for script in [
        "case x in a) echo (b) ;; esac",
        "case x in x) echo (x) ;; esac",
        "case x in x) echo (b) ;; esac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: {err}");
        assert!(err.contains("missing ';;'"), "{script}: {err}");
    }
    // A `(` glued **inside** a word stays a word byte, so the argument-position
    // verdict of the family above is what it reads.
    let (out, err, code) = run(r"case x in a) echo a(1) b) ;; esac");
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err}");
    assert!(err.contains(NEEDLE), "stderr={err}");
}

/// A heredoc **body** written in an arm is body text, never clause structure:
/// `tokenize_statement` blanks the body region, so a `)` written there (even
/// glued to a word) is not the pattern paren of the missing `;;`. bash prints
/// the body verbatim, rc 0.
#[test]
fn a_heredoc_body_in_an_arm_keeps_its_paren() {
    let (out, err, code) = run("case x in x) cat <<T\nx)\n)\nT\nesac");
    assert_eq!((out.as_str(), code), ("x)\n)\n", 0), "stderr={err}");
}

// --- the optional leading `(` of a pattern list (task #334) -----------------
//
// POSIX 2.9.4.3 spells a clause `( pattern-list )` and bash 5.3.9 accepts the
// `(` and strips it, so `case abc in (a*)` matches. fdshell takes the byte off
// the **first** pattern token of the clause (`case_clause::collect_patterns` →
// `pattern::take_open_paren`), keyed on the byte being **unquoted** — the mask
// bit, the same discriminator `stray::opens_groups` reads. One byte, one token,
// first pattern only: a quoted `"(a*` / `'('a*` and an escaped `\(a*` keep the
// byte as pattern text, the `(` behind a `|` stays text, `((a*))` keeps its
// inner `(`, and the spaced `( pattern )` spelling drops a whole token so the
// join gains no leading space. Every row is measured against bash 5.3.9.

/// The strip and the shapes that ride on it: the spaced POSIX spelling, the
/// glued `)`, `|` lists, a multi-clause walk (every clause opens its own list),
/// the `$v` / `~` / `[…]` / `?` pattern sides, and the multi-line clause.
#[test]
fn case_pattern_leading_open_paren_is_stripped() {
    for (script, want) in [
        (r"case abc in (a*) echo m;; esac", "m\n"),
        (r"case abc in (abc) echo m;; *) echo n;; esac", "m\n"),
        (r"case abc in ( a* ) echo m;; esac", "m\n"),
        (r"case abc in (  a*  ) echo m;; *) echo n;; esac", "m\n"),
        (r"case abc in ( a*|z*) echo m;; *) echo n;; esac", "m\n"),
        (r"case abc in (z|a*) echo m;; *) echo n;; esac", "m\n"),
        (r"case abc in (x) echo m;; (a*) echo n;; esac", "n\n"),
        (
            r"case abc in (a*) echo m;; (b*) echo n;; *) echo p;; esac",
            "m\n",
        ),
        (r"case abc in (a*) echo m;; b) echo n;; esac", "m\n"),
        // The multi-line clause, with the `(` opening the clause's own line.
        ("case abc in\n(a*)\necho m\n;;\nesac", "m\n"),
        (r"case abc in (a*)echo m;; esac", "m\n"),
        (r"case abc in (a*) echo m; esac", "m\n"),
        (r"case abc in (a*) esac", ""),
        (r"v=a; case abc in ($v*) echo m;; *) echo n;; esac", "m\n"),
        (r"case abc in ([a-c]*) echo m;; *) echo n;; esac", "m\n"),
        (r"case abc in (ab?) echo m;; *) echo n;; esac", "m\n"),
        // The `|` list of the stripped clause: patterns `a` and `b`.
        (r"case abc in (a | b) echo m;; *) echo n;; esac", "n\n"),
        (r"case abc in (a|b) echo m;; esac", ""),
        // `~` expands on both sides of the clause (task #282), so the word and
        // the stripped pattern meet.
        (
            r"HOME=/tmp/H; case /tmp/H/x in (~/x) echo m;; *) echo n;; esac",
            "m\n",
        ),
        (
            r"HOME=/tmp/H; case ~/x in (~/x) echo m;; *) echo n;; esac",
            "m\n",
        ),
        // The arm is untouched by the strip: the `(` is on the pattern side.
        (r#"case abc in (a*) echo "m(";; esac"#, "m(\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: {err}");
    }
}

/// The mask bit is what keeps a `(` in the pattern: a double-quoted, a
/// single-quoted and an escaped one are pattern text, so the clause never
/// matches (bash prints `n` for every row — parity, and the regression this
/// task must not cause).
#[test]
fn case_pattern_leading_paren_stays_text_when_quoted_or_escaped() {
    for script in [
        r#"case abc in "("a*) echo m;; *) echo n;; esac"#,
        r"case abc in '('a*) echo m;; *) echo n;; esac",
        // The escape pair stays in the token text (both bytes unquoted), so the
        // text test excludes it, as bash does.
        r"case abc in \(a*) echo m;; *) echo n;; esac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("n\n", 0), "{script}: {err}");
    }
}

/// Accepted divergences of the "fdshell parses what bash rejects with rc 2"
/// family (`multi_token_case_pattern_is_accepted`): every row is pinned **as
/// measured**, with the task that owns the shape named. Do not "fix" them here.
/// The closer-glued-behind-`)` row of this family is bash parity now (task
/// **#421**), pinned in
/// [`a_closer_glued_behind_a_pattern_paren_closes_the_block`]. This test owns
/// the **pattern** side of the `(` (task #334): the empty-pattern verdicts, the
/// one-byte/first-pattern-only shapes, the join and the strip-composition rows.
/// The two `case` **word**-slot rows that used to sit here — the word-opening
/// `(` and the glued `case(a)` keyword break (R1) — are task **#470**'s decision
/// now, pinned with the gate in [`a_paren_in_the_case_word_slot_is_rejected`].
#[test]
fn case_pattern_leading_paren_shapes_bash_rejects_are_accepted() {
    // The `(` is the whole token, so taking it off leaves the clause with no
    // pattern at all: fdshell's own empty-pattern verdict (the token drop), not a
    // pattern that matches the empty word. bash rejects the shape with rc 2.
    for script in [
        r"case abc in () echo m;; *) echo n;; esac",
        r"case abc in ( ) echo m;; *) echo n;; esac",
        r"case abc in (|) echo m;; *) echo n;; esac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: bash rc 2");
        assert!(err.contains("case: empty pattern"), "{script}: {err}");
    }
    for (script, want) in [
        // One byte, first pattern only: the inner `(` of `((a*))` and the `(`
        // behind a `|` stay pattern text, so nothing matches.
        (r"case abc in ((a*)) echo m;; *) echo n;; esac", "n\n"),
        (r"case abc in z|(a) echo m;; *) echo n;; esac", "n\n"),
        // The multi-token join family: the joined pattern carries the space.
        (r"case abc in (a *) echo m;; *) echo n;; esac", "n\n"),
        (r#"case abc in "(" *a*) echo m;; *) echo n;; esac"#, "n\n"),
        // A newline ends the pattern list for fdshell, and the arm's `b` runs as
        // a command that the pattern never reaches.
        ("case abc in (a*\nb) echo m;; *) echo n;; esac", "n\n"),
        // An empty quote pair contributes no byte, so the unquoted `(` is at index
        // 0 of the text and the strip applies (the raw-span test would not).
        (r#"case abc in ""(a*) echo m;; *) echo n;; esac"#, "m\n"),
        // The leading-`;` leniency (task #300) and the strip compose.
        (r"case abc in ; (a*) echo m;; *) echo n;; esac", "m\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: {err}");
    }
    // The strip makes the pattern match, so the arm's `"b"` is the command: bash
    // says rc 127, fdshell reports the same missing command at its own rc 1 (a
    // divergence of the not-found path, not of the pattern).
    let (out, err, code) = run(r#"case abc in (a*)"b" echo m;; esac"#);
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err}");
    assert!(err.contains("\"b\" not found"), "stderr={err}");
    // A `(` glued right behind the `in` keyword ends the keyword word (task
    // **#396**, the boundary rule): the words split into `in` and `(a*)`, and
    // the parenthesized clause pattern matches — **bash parity** (task **#469**
    // is this row; bash 5.3.9 prints `m` rc 0, measured, and so does the tree).
    let (out, err, code) = run(r"case abc in(a*) echo m;; esac");
    assert_eq!((out.as_str(), code), ("m\n", 0), "stderr={err}");
}

/// Task **#470**: POSIX 2.9.4.3 spells `case WORD in`, and POSIX 2.9.1 makes
/// `(` and `)` control operators at that position, so bash 5.3.9 rejects every
/// unquoted spelling of a word-opening `(` and a bare `)` with rc 2 (measured);
/// fdshell answers its own message at its house rc 1 (the documented rc
/// asymmetry — README "Conditionals and loops"). The gate is the ONE predicate's
/// word-slot rule (task #524's architecture, each site supplying its owned set),
/// and this position owns only the `;` its own `trim_semi` trims — so the
/// `&`/`|`/`&&`/`||` rows bash rejects land in the same verdict (R2, #495/#496's
/// rule: each site that listed only the words it happened to notice is one bug).
/// The quoted and escaped spellings stay word data where bash is parity; the
/// mid-word `(` stays an accepted divergence — the tokenizer keeps `(` a word
/// byte (R7) and the span gate is the whole quoting rule (LESSONS: "A
/// separator-shaped word needs the span gate"). The unit pins sit with the gate
/// in `parse/case_block/tests.rs`.
#[test]
fn a_paren_in_the_case_word_slot_is_rejected() {
    for script in [
        r"case (abc) in (a*) echo m;; *) echo n;; esac",
        r"case (abc) in a*) echo m;; *) echo n;; esac",
        r"case (abc) in esac",
        r"case ( in a*) echo m;; *) echo n;; esac",
        r"case (a) in (x) echo m;; *) echo n;; esac",
        r"case(a) in a) echo hi;; esac",
        r"case a ) b in x) echo m;; *) echo n;; esac",
        r"case a & b in x) echo m;; *) echo n;; esac",
        r"case a | b in x) echo m;; *) echo n;; esac",
        r"case a && b in x) echo m;; *) echo n;; esac",
        r"case a || b in x) echo m;; *) echo n;; esac",
        r"case a(b) in x) echo m;; esac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: bash rc 2");
        assert!(
            err.contains("case: '(' and ')' are control operators here"),
            "{script}: {err}"
        );
    }
    // bash rc 0: a quoted and an escaped `(` are word data — the parity rows.
    for script in [
        r#"case "(" in x) echo m;; *) echo n;; esac"#,
        r"case \( in x) echo m;; *) echo n;; esac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("n\n", 0), "{script}: {err}");
    }
    // Accepted divergence (bash rc 2, measured): a `(` **inside** a word stays
    // word data — the tokenizer's design (R7), pinned with the multi-token join
    // family (`multi_token_case_pattern_is_accepted`).
    let (out, err, code) = run(r"case a(b in x) echo m;; *) echo n;; esac");
    assert_eq!((out.as_str(), code), ("n\n", 0), "{err}");
}

/// The zero-byte quote spans of task #321 ride **on** the stripped byte: the
/// empty pair of `(~""/x)` must land at index 1 of the stripped text `~/x`, so
/// the tilde gate keeps `~` literal and the pattern misses `/tmp/H/x` (bash
/// prints `n`). Without the span decrement the pattern expands to `/tmp/H/x`
/// and prints `m` — that is the mutation this pin kills.
#[test]
fn case_pattern_span_survives_the_stripped_paren() {
    for script in [
        // The control: the same pattern with no `(` to strip.
        r#"HOME=/tmp/H; case /tmp/H/x in ~""/x) echo m;; *) echo n;; esac"#,
        r#"HOME=/tmp/H; case /tmp/H/x in (~""/x) echo m;; *) echo n;; esac"#,
        // The pair written in front of the `(` saturates at index 0, which is
        // still a quoted prefix of the tilde.
        r#"HOME=/tmp/H; case /tmp/H/x in (""~/x) echo m;; *) echo n;; esac"#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("n\n", 0), "{script}: {err}");
    }
}

/// Task #336: a quote-protected separator word is **pattern or body text**, never
/// clause structure. The `|` of a pattern, the `)` that closes a pattern list, the
/// `;` the clause walk skips and the `;;` that closes a clause are all read through
/// a **raw-span** gate, so a quoted spelling is data: the `|` through
/// `parse::redirect::pipe_token_span` (task #261's ONE pipe-token predicate, moved
/// to the clause walk by task #346) and the rest through
/// `parse::word_quoted::span_word`. `x"|"y` is the one pattern `x|y`, and `";"` in
/// front of a pattern is a pattern **word** (the rows bash 5.3.9 accepts, recorded;
/// its syntax errors land on fdshell's parse error at rc 1 — the rows whose `)`
/// sits behind a quoted separator, the leniency task #419 owned, are refused by
/// its rule now and pinned in [`a_paren_the_arm_command_list_cannot_take_is_refused`]).
#[test]
fn a_quoted_separator_is_pattern_or_body_text() {
    for (script, want) in [
        // The `|` inside a pattern word is pattern text: one pattern `x|y`.
        (r#"case 'x|y' in x"|"y) echo M ;; esac"#, "M\n"),
        // The unquoted twins: a real `|` splits the pattern list.
        (r#"case b in a|b) echo M ;; esac"#, "M\n"),
        (r#"case x in a"|"b) echo A ;; esac"#, ""),
        // The separator as a clause's **whole** pattern list is the one pattern
        // `|`: task #346's measured row, bash-equal (`hit`, rc 0). Reading the
        // token *text* split the clause at the quoted `|` and reported
        // `case: empty pattern` at rc 1.
        (r#"case '|' in "|") echo hit;; esac"#, "hit\n"),
        // The same quoted pattern against a word it does not match: no arm runs.
        (r#"case x in "|") echo M;; esac"#, ""),
        // The `;` and the `;;` inside an arm's body are arm text.
        (r#"case a in a) echo "A ;" ;; esac"#, "A ;\n"),
        (r#"case a in a) echo "A ;;" ;; esac"#, "A ;;\n"),
        (r#"case a in a) echo "a; b" ;; esac"#, "a; b\n"),
        // A quoted `;` in front of the pattern is a pattern word, so the clause
        // it opens is the pattern `; a`, which matches nothing here.
        (r#"case a in ";" a) echo P;; esac"#, ""),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err:?}");
    }
    // A quoted `)` is pattern text, so the pattern list never closes and the
    // block loses its structure: bash's syntax error (2) is fdshell's parse
    // error (1).
    for (script, needle) in [
        (r#"case x in "a)" echo M ;; esac"#, "case: missing ')'"),
        // The quoted `)` keeps the list a pattern list (task #917), so
        // `esac` closes it and the parse layer reports the missing `)`.
        (r#"case a in a")" esac"#, "case: missing ')'"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(err.contains(needle), "stderr={err:?}");
    }
    // The unquoted twin reports the missing `;;` (task #300). The **quoted**
    // rows moved to [`a_paren_the_arm_command_list_cannot_take_is_refused`]:
    // task **#419** closed the family, and a quoted separator keeps the paren in
    // argument position, where the command list cannot take it.
    let (out, err, code) = run(r#"case x in a) echo a; b) ;; esac"#);
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(err.contains("missing ';;'"), "stderr={err:?}");
}

/// The case-arm granularity of task #492 (POSIX #2.9): an arm body is
/// re-scanned, so a line-ending `&&`/`||` joins the list onto the next physical
/// line. Measured 2026-10-30 against bash 5.3.9 and this build.
#[test]
fn a_line_ending_on_a_cond_operator_continues_a_case_arm() {
    for (script, want, rc) in [
        ("case x in x) echo a ||\necho b;; esac", "a\n", 0),
        ("case x in x) false &&\necho b;; esac", "", 1),
        ("case x in x) true ||\necho b;; esac", "", 0),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, rc), "{script}: {err}");
    }
}

// --- a nested block in an arm keeps its own `;;` (task #418) -----------------
//
// The clause walk cuts an arm at a `;;` written **at the arm's own level**: a
// `;;` inside a nested `case` (or `for`/`while`/`if`/`{ …; }) belongs to that
// block and ends *its* arm. Every row below is a bash 5.3.9 measurement of
// 2026-11-03; the ones here agree with bash.

#[test]
fn a_nested_block_in_an_arm_keeps_its_semi_semi() {
    for (script, want) in [
        ("case a in a) case b in b) echo y;; esac;; esac", "y\n"),
        ("case a in a) case b in b) echo y;; esac ;; esac", "y\n"),
        (
            "case a in a) case b in b) echo y;; esac;; c) echo outer;; esac",
            "y\n",
        ),
        (
            "case a in a) echo pre; case b in b) echo y;; esac;; esac",
            "pre\ny\n",
        ),
        (
            "case a in a) case b in b) echo y;; esac; echo post;; esac",
            "y\npost\n",
        ),
        (
            "case a in a) while :; do case b in b) echo y;; esac; break; done ;; esac",
            "y\n",
        ),
        (
            "case a in a)\ncase b in b) echo y\n;;\nesac\n;;\nesac",
            "y\n",
        ),
        (
            "case a in a) case b in b) cat <<T;; esac;; esac\nbody\nT",
            "body\n",
        ),
        (
            "case a in a)\ncase b in b) cat <<T\nbody\nT\n;;\nesac\n;;\nesac",
            "body\n",
        ),
        // A closer-shaped nested pattern is a pattern word (task #273's rule at
        // arm granularity): the nested clause never matches, so nothing prints.
        ("case a in a) case b in done) echo pat;; esac;; esac", ""),
        // The nested clause list with a **second** clause: its pattern reads
        // in word-list place (the terminator re-seed, task #859), so the
        // arm's stray-`)` rule stays clean where it once saw the `*)` in
        // command position and bailed `missing ';;'`.
        (
            "case a in a) case b in x) echo n;; *) echo inner;; esac;; esac",
            "inner\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: {err}");
    }
}

/// The nested-block rows bash rejects (rc 2) keep fdshell's own verdicts (its rc
/// 1). Task #423 (measured 2026-11-05) extended the one-predicate rule to a `;;`
/// inside a nested `{}`/definer body in an arm — those rows now report at
/// fdshell's rc 1; the `if` row keeps its accepted verdict because the
/// closer-claim trims the pair out of the body it parses.
#[test]
fn a_semi_inside_a_nested_arm_block_stays_as_measured() {
    // Task #300's leniency inside an arm: the nested clause's `esac` sits in an
    // argument position, so the walk never closes.
    for (script, needle) in [
        (
            "case a in a) case b in b) echo y esac;; esac",
            "'case' is missing its closing 'esac'",
        ),
        // Task #436: the third `esac` closes no `case` — bash refuses the line
        // (rc 2) and the preflight names the stray closer before anything runs.
        (
            "case a in a) case b in esac;; esac;; esac",
            "stray 'esac' — it closes no open block",
        ),
        ("case a in a) (echo y;; ) ;; esac", "case: empty pattern"),
        (
            "case a in a) case b in b) echo y; c) echo z;; esac;; esac",
            "missing ';;'",
        ),
        (
            "case a in a) cat <<T;\ncase b in b) echo y;; esac\n;;\nesac\nbody\nT",
            "case: missing 'esac'",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: bash rc 2");
        assert!(err.contains(needle), "{script}: {err}");
    }
    // The accepted family, minus what task #423 pulled out. The `if` row stays:
    // the `;;` is glued to the body's last word and the token before the closer
    // is POSIX's `;` — it drops out of the body, and the body the guard reads
    // has no pair left (the same closer-claim `tests/cond_blocks.rs` pins for
    // the `||;;` row).
    let (out, err, code) = run("case a in a) if true; then echo y;; fi ;; esac");
    assert_eq!(
        (out.as_str(), code),
        ("y\n", 0),
        "bash rc 2, the closer-claim trims the pair: {err}"
    );
    // The group and definer rows flip to the report: their bodies keep both `;`
    // tokens, and the one-predicate rule answers — fdshell rc 1, bash rc 2,
    // nothing prints.
    for script in [
        "case a in a) { echo y;; } ;; esac",
        "case a in a) f() { echo y;; }; f ;; esac",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: bash rc 2: {err}");
        assert!(err.contains("stray ';;'"), "{script}: {err}");
    }
}

/// A `case` pattern word shaped like a block opener behind a `;;` is word
/// data (bash 5.3.20 rc 0, silent): the pattern word's place is a word
/// list, not a command position, so `if)` never opens an `if` block and
/// the real `esac` closes the case (task #859). Every opener twin, the
/// first-arm row, the `|`-glued pattern and the `;&`/`;;&` spellings
/// (spaced and glued to the pattern word) agree with bash; the `;;` inside
/// a nested `if` body does not re-seed, and the `&&` behind `esac` splits
/// as a cond-list boundary.
#[test]
fn an_opener_shaped_pattern_behind_a_clause_terminator_is_word_data() {
    for script in [
        "case x in a) echo p;; if) echo q;; esac",
        "case x in a) echo p;; while) echo q;; esac",
        "case x in a) echo p;; until) echo q;; esac",
        "case x in a) echo p;; for) echo q;; esac",
        "case x in a) echo p;; case) echo q;; esac",
        "case x in if) echo p;; if) echo q;; esac",
        "case x in if) echo p;; esac",
        "case x in a) echo p;; if|while) echo q;; esac",
        "case x in a) echo p;& if) echo q;; esac",
        "case x in a) echo p;;& if) echo q;; esac",
        "case x in a) echo p;;&if) echo q;; esac",
        "case x in a) echo p;&if) echo q;; esac",
        "case x in a) echo p;; if) echo q;; esac && echo tail",
        "case x in a) if true; then echo i; fi;; if) echo q;; esac",
        "case x in a) case y in b) echo n;; if) echo q;; esac;; esac",
    ] {
        let (out, err, code) = run(script);
        let want = if script.ends_with("&& echo tail") {
            "tail\n"
        } else {
            ""
        };
        assert_eq!((out.as_str(), code), (want, 0), "{script}: {err}");
    }
    // A matching opener pattern runs its clause body.
    let (out, err, code) = run("case if in if) echo hit;; esac");
    assert_eq!((out.as_str(), code), ("hit\n", 0), "{err}");
    // The `;&` terminator runs the next clause unconditionally.
    let (out, err, code) = run("case a in a) echo p;&if) echo q;; esac");
    assert_eq!((out.as_str(), code), ("p\nq\n", 0), "{err}");
    // The `;;&` terminator retests the next clause's pattern.
    let (out, err, code) = run("case if in a) echo p;;&if) echo q;; esac");
    assert_eq!((out.as_str(), code), ("q\n", 0), "{err}");
    let (out, err, code) = run("case a in a) echo p;;&if) echo q;; esac");
    assert_eq!((out.as_str(), code), ("p\n", 0), "{err}");
}

/// A **multi-word** pattern of opener-shaped words is word data through
/// every word of the list (task #917): the sticky `Place::Pattern` keeps
/// the second opener word out of command position, where #859's
/// terminator re-seed covered only the first. Bash 5.3.20 rejects these
/// spellings (rc 2, measured 2027-01-01), so the acceptance is fdshell's
/// own lenient joined-pattern grammar — the `a b)` family — not bash
/// parity: silent, rc 0, and a matching joined pattern runs its body.
#[test]
fn a_multi_word_opener_pattern_is_word_data() {
    for script in [
        "case x in a) echo p;; if while) echo q;; esac",
        "case x in if while) echo p;; esac",
        "case x in a) echo p;; while if) echo q;; esac",
        "case x in while if) echo p;; esac",
        "case x in a) echo p;; if for) echo q;; esac",
        "case x in if for) echo p;; esac",
        "case x in a) echo p;; for case) echo q;; esac",
        "case x in for case) echo p;; esac",
        "case x in a) echo p;& if while) echo q;; esac",
        "case x in a) echo p;;& if while) echo q;; esac",
        "case x in a) echo p;; if while) echo q;; esac && echo tail",
        "case x in if while) echo p;; esac && echo tail",
    ] {
        let (out, err, code) = run(script);
        let want = if script.ends_with("&& echo tail") {
            "tail\n"
        } else {
            ""
        };
        assert_eq!((out.as_str(), code), (want, 0), "{script}: {err}");
    }
    // A matching multi-word pattern runs its clause body.
    let (out, err, code) = run("case \"if while\" in if while) echo hit;; esac");
    assert_eq!((out.as_str(), code), ("hit\n", 0), "{err}");
    // The `;;&` terminator retests the next clause's multi-word pattern.
    let (out, err, code) = run("case \"if while\" in a) echo p;;& if while) echo q;; esac");
    assert_eq!((out.as_str(), code), ("q\n", 0), "{err}");
}

/// The rejections that stay rejections: an `esac)` pattern keeps fdshell's
/// stray-`esac` reading (bash rc 2, fdshell rc 1), and a spaced `; ;` is
/// no terminator (bash rc 2, fdshell rc 1) — both reject either way.
#[test]
fn an_opener_shaped_pattern_rejection_rows_stay_rejected() {
    for (script, needle) in [
        ("case x in a) echo p;; esac) echo q;; esac", "stray 'esac'"),
        (
            "case x in a) echo p; ; if) echo q;; esac",
            "missing its closing 'esac'",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: {err}");
        assert!(err.contains(needle), "{script}: {err}");
    }
}
