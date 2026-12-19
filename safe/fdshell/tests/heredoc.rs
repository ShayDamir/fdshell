#![allow(clippy::unwrap_used)]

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

/// `run` with a scratch dir as the child's **cwd**, so a pin's created-file set
/// is a real listing without putting a `cd {dir}; ` in front of a
/// position-dependent line (LESSONS: "Measure a position-dependent shape with
/// its real prefix").
fn run_in(dir: &std::path::Path, script: &str) -> (String, String, i32) {
    let output = Command::new(BIN)
        .args(["-c", script])
        .current_dir(dir)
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

/// The scratch dir's file names, sorted — the created-file set a pin asserts.
fn listing(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Run with the shell's fd 3 **closed from the start**: `sh` closes it before
/// `exec`-ing fdshell, so the fd 3 the child sees is deterministic whatever
/// the harness inherited (cargo-mutants hands every test process its
/// jobserver pipes as open fds ≥ 3 — LESSONS). A pin that asserts the
/// parent's fd 3 is *closed* through this helper; one that occupies fd 3
/// opens a pipe and passes its read end as fd 3.
fn run_fd3_closed(script: &str) -> (String, String, i32) {
    let output = Command::new("sh")
        .args(["-c", "exec 3>&-; exec \"$0\" -c \"$1\"", BIN, script])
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
fn heredoc_feeds_stdin() {
    let (out, _err, code) = run("cat <<EOF\nline1\nline2\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "line1\nline2\n");
}

#[test]
fn heredoc_body_has_no_extra_trailing_newline() {
    let (out, _err, code) = run("wc -c <<EOF\nab\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "3\n");
}

#[test]
fn heredoc_empty_body_is_zero_bytes() {
    let (out, _err, code) = run("wc -c <<EOF\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "0\n");
}

#[test]
fn heredoc_counts_lines() {
    let (out, _err, code) = run("wc -l <<EOF\na\nb\nc\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "3\n");
}

#[test]
fn heredoc_unquoted_delimiter_expands() {
    let (out, _err, code) = run("X=zzz; cat <<Q\n$X\nQ");
    assert_eq!(code, 0);
    assert_eq!(out, "zzz\n");
}

#[test]
fn heredoc_quoted_delimiter_is_literal() {
    let (out, _err, code) = run("X=zzz; cat <<\"Q\"\n$X\nQ");
    assert_eq!(code, 0);
    assert_eq!(out, "$X\n");
}

/// POSIX XCU 2.3 quotes the delimiter word on **any** quote operator, and `\`
/// is one: a word with no `"`/`'` at all is quoted by its escape pairs alone,
/// so `<<\E\O\F` delimits the folded `EOF` with a literal body.
#[test]
fn heredoc_backslash_delimiter_is_literal() {
    for (script, want) in [
        ("X=zzz; cat <<\\E\\O\\F\n$X\nEOF", "$X\n"),
        ("X=zzz; cat <<\\EOF\n$X\nEOF", "$X\n"),
        ("X=zzz; cat <<\\$HOME\n$(echo hi)\n$HOME", "$(echo hi)\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "stderr={err:?} script={script:?}");
        assert_eq!(
            out, *want,
            "the word is quoted by its pairs: script={script:?}"
        );
    }
}

/// Every position of the pair quotes the word: `<<E\OF`, `<<EO\F`, `<<\EOF`.
#[test]
fn heredoc_escaped_delimiter_is_literal() {
    for script in [
        "X=zzz; cat <<E\\OF\n$X\nEOF",
        "X=zzz; cat <<EO\\F\n$X\nEOF",
        "X=zzz; cat <<\\EOF\n$X\nEOF",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "stderr={err:?} script={script:?}");
        assert_eq!(out, "$X\n", "script={script:?}");
    }
}

/// `<<\\EOF` folds to the delimiter `\EOF` (the pair `\\` is the fold, the
/// folded pair is the quoting), so the terminator line is the literal `\EOF`
/// and the body is literal.
#[test]
fn heredoc_escaped_pair_delimiter_matches_its_folded_terminator() {
    let (out, err, code) = run("X=zzz; cat <<\\\\EOF\n$X\n\\EOF");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "$X\n");
}

/// An escaped quote is data in the delimiter text (`<<a\'b\'c` delimits
/// `a'b'c`, a balanced terminator), and the pairs quote the body (task #263).
#[test]
fn heredoc_escaped_quote_delimiter_is_literal() {
    let (out, err, code) = run("X=zzz; cat <<a\\'b\\'c\n$X\na'b'c");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "$X\n");
}

/// The `<<-` form keeps stripping tabs with an escape-quoted delimiter.
#[test]
fn heredoc_dash_escaped_delimiter_is_literal_and_stripped() {
    let (out, err, code) = run("X=zzz; cat <<-E\\OF\n\t$X\n\tb\n\tEOF");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "$X\nb\n");
}

/// The bare form inherits the marker and quotes the body the same way.
#[test]
fn heredoc_bare_escaped_delimiter_is_literal() {
    for script in [
        "X=zzz; cat <<- E\\OF\n\t$X\n\tEOF",
        "X=zzz; cat << E\\OF\n$X\nEOF",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "stderr={err:?} script={script:?}");
        assert_eq!(out, "$X\n", "script={script:?}");
    }
}

/// A quoted body is verbatim on both counts: no `$`/`$( … )`/backtick
/// expansion, and no `\<newline>` continuation stripped (same `quoted` gate).
#[test]
fn heredoc_escaped_delimiter_body_keeps_substitutions_and_continuations() {
    for (script, want) in [
        ("X=zzz; cat <<E\\OF\n$(echo hi)\nEOF", "$(echo hi)\n"),
        ("X=zzz; cat <<E\\OF\n`echo hi`\nEOF", "`echo hi`\n"),
        ("X=zzz; cat <<E\\OF\n\\$X\nEOF", "\\$X\n"),
        ("X=zzz; cat <<E\\OF\na\\\nb\nEOF", "a\\\nb\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "stderr={err:?} script={script:?}");
        assert_eq!(out, *want, "script={script:?}");
    }
}

/// Two escape-quoted heredocs on one command line: bash's fd 0 ends up the
/// **last** body, literal (`cat <<A\X <<B\Y` — the second body follows `AX`).
#[test]
fn heredoc_two_escaped_delimiters_on_one_line_are_literal() {
    let (out, err, code) = run("X=zzz; cat <<A\\X <<B\\Y\n$X\nAX\n$X\nBY");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "$X\n");
}

/// A block arm's heredoc: the command line ends at `fi`, the body follows the
/// block line, and the escape-quoted delimiter keeps it literal.
#[test]
fn heredoc_block_arm_escaped_delimiter_is_literal() {
    let (out, err, code) = run("X=zzz; if true; then cat <<E\\OF; fi\n$X\nEOF");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "$X\n");
}

#[test]
fn heredoc_bare_form_takes_next_word() {
    let (out, _err, code) = run("cat << Q\nbody\nQ");
    assert_eq!(code, 0);
    assert_eq!(out, "body\n");
}

// --- `<<-` tab-stripping form ----------------------------------------------

#[test]
fn heredoc_dash_form_strips_leading_tabs() {
    let (out, _err, code) = run("cat <<-EOF\n\tone\n\t\ttwo\nthree\n\tEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "one\ntwo\nthree\n");
}

#[test]
fn heredoc_dash_form_keeps_spaces_and_midline_tabs() {
    // Leading spaces are never stripped; a mid-line tab is kept.
    let (out, _err, code) = run("cat <<-EOF\n  sp\n\ttab\n\t\ta\tb\n\tEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "  sp\ntab\na\tb\n");
}

#[test]
fn heredoc_dash_quoted_delimiter_is_literal_and_stripped() {
    let (out, _err, code) = run("X=v; cat <<-\"Q\"\n\t$X\n\tQ");
    assert_eq!(code, 0);
    assert_eq!(out, "$X\n");
}

#[test]
fn heredoc_dash_unquoted_delimiter_expands() {
    let (out, _err, code) = run("X=v; cat <<-Q\n\t$X\n\tQ");
    assert_eq!(code, 0);
    assert_eq!(out, "v\n");
}

#[test]
fn heredoc_dash_separate_word_strips() {
    let (out, _err, code) = run("cat <<- EOF\n\tbody\n\tEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "body\n");
}

#[test]
fn heredoc_dash_form_byte_count_no_trailing_newline() {
    // The stripped body is `ab\n`: three bytes, no extra newline appended.
    let (out, _err, code) = run("wc -c <<-EOF\n\tab\n\tEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "3\n");
}

#[test]
fn heredoc_plain_form_ignores_tab_indented_terminator() {
    // The plain `<<` form never strips tabs, so `\tEOF` is not the terminator:
    // the delimiter line never arrives, the line is the body, and the run
    // carries the end-of-file warning — bash 5.3.9 measured 2026-10-29, rc 0,
    // fdshell matches.
    let (out, err, code) = run("cat <<EOF\n\tEOF");
    assert_eq!((code, out.as_str()), (0, "\tEOF\n"), "bash agrees");
    assert!(err.contains("delimited by end-of-file"), "stderr={err:?}");
}

#[test]
fn heredoc_dash_bare_operator_at_eol_is_error() {
    let (_out, err, code) = run("cat <<-");
    assert_ne!(code, 0);
    assert!(!err.is_empty(), "stderr must carry the error");
}

#[test]
fn heredoc_dash_in_if_body() {
    let (out, _err, code) = run("if true; then cat <<-E\n\tin-if\n\tE\nfi");
    assert_eq!(code, 0);
    assert_eq!(out, "in-if\n");
}

#[test]
fn heredoc_dash_pipeline_stage() {
    let (out, _err, code) = run("cat <<-E | wc -l\n\ta\n\tb\n\tE");
    assert_eq!(code, 0);
    assert_eq!(out, "2\n");
}

#[test]
fn heredoc_dash_body_is_opaque() {
    // `&&` and `;` in the body are content, not statement structure.
    let (out, _err, code) = run("cat <<-E\n\tx && y\n\t;\n\tE\necho after");
    assert_eq!(code, 0);
    assert_eq!(out, "x && y\n;\nafter\n");
}

#[test]
fn heredoc_keeps_other_args_intact() {
    let (out, _err, code) = run("echo a <<EOF b\nbody\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "a b\n");
}

#[test]
fn heredoc_near_miss_delimiter_line_is_body() {
    let (out, _err, code) = run("cat <<EOF\nxEOF\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "xEOF\n");
}

#[test]
fn heredoc_pipeline_stage() {
    let (out, _err, code) = run("cat <<EOF | wc -l\na\nb\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "2\n");
}

#[test]
fn heredoc_in_if_body() {
    let (out, _err, code) = run("if true; then cat <<EOF\nin-if\nEOF\nfi");
    assert_eq!(code, 0);
    assert_eq!(out, "in-if\n");
}

#[test]
fn heredoc_in_while_body_two_iterations() {
    // The trailing `printf` normalizes the loop's exit status.
    let (out, _err, code) = run(
        "i=1; while [ \"$i\" != \"3\" ]; do cat <<EOF\niter $i\nEOF\ni=$((i+1)); done; printf ok",
    );
    assert_eq!(code, 0);
    assert_eq!(out, "iter 1\niter 2\nok");
}

#[test]
fn heredoc_in_function_body() {
    let (out, _err, code) = run("f() { cat <<EOF\nin-func\nEOF\n}; f");
    assert_eq!(code, 0);
    assert_eq!(out, "in-func\n");
}

#[test]
fn heredoc_in_case_clause() {
    let (out, _err, code) = run("case x in x) cat <<EOF\nin-case\nEOF\n;; esac");
    assert_eq!(code, 0);
    assert_eq!(out, "in-case\n");
}

#[test]
fn heredoc_body_and_is_opaque_in_cond_list() {
    let (out, _err, code) = run("cat <<EOF\nx && y\nEOF\necho after");
    assert_eq!(code, 0);
    assert_eq!(out, "x && y\nafter\n");
}

#[test]
fn heredoc_after_semicolon_word_drives_boundary_skip() {
    // A `;`-separated word with redirect-like bytes before the here-doc: the
    // here-doc — not the `>`-shaped word bytes — drives the boundary skip, so
    // the `&&` in the body stays opaque to the cond-list split.
    let (out, _err, code) = run("echo a>/dev/null; cat <<EOF\nbody && x\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "a>/dev/null\nbody && x\n");
}

#[test]
fn heredoc_attached_operator_before_semicolon_is_not_a_delimiter() {
    // The `;` resets the run start, so the here-doc's operator search window
    // is only `cat <<EOF`: the attached `x<<A` before the `;` is a word, not
    // a here-doc operator, and the body (with its `&&`) is skipped as one
    // opaque part.
    let (out, _err, code) = run("echo a>b x<<A; cat <<EOF\nbody && x\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "a>b x<<A\nbody && x\n");
}

#[test]
fn block_heredoc_cond_run_and_and_in_body_splits_part() {
    // A `;`-terminated `<<` run inside a block condition must not widen the
    // heredoc-skip window: the `&&` in the body line splits the part, so the
    // if-parse reports the missing `fi`, not a heredoc error.
    let (_out, err, code) = run("if cat <<X; then\nbody && x\nX\nfi");
    assert_eq!(code, 1);
    assert!(err.contains("missing 'fi'"));
}

#[test]
fn heredoc_body_comment_and_substitution_text_is_literal() {
    // A quoted delimiter makes the whole body literal: `#` and `$(…)` are
    // never comments or substitutions.
    let (out, _err, code) = run("cat <<\"Q\"\n# not a comment\n$(not run)\nQ");
    assert_eq!(code, 0);
    assert_eq!(out, "# not a comment\n$(not run)\n");
}

#[test]
fn heredoc_body_keyword_lines_do_not_close_block() {
    let (out, _err, code) = run("if true; then cat <<EOF\nfi\ndone\nEOF\nfi; echo after");
    assert_eq!(code, 0);
    assert_eq!(out, "fi\ndone\nafter\n");
}

#[test]
fn heredoc_statement_after_body_runs() {
    let (out, _err, code) = run("cat <<EOF\nbody\nEOF\necho after");
    assert_eq!(code, 0);
    assert_eq!(out, "body\nafter\n");
}

#[test]
fn heredoc_operator_semicolon_reads_body_after_line() {
    // A `;` after the operator: the body is read after the whole logical
    // line (bash-compatible).
    let (out, _err, code) = run("cat <<EOF ;\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "");
}

#[test]
fn heredoc_bare_operator_at_eol_is_error() {
    let (_out, err, code) = run("cat <<");
    assert_ne!(code, 0);
    assert!(!err.is_empty(), "stderr must carry the error");
}

#[test]
fn heredoc_missing_delimiter_warns_and_runs() {
    // The delimiter line never arrives; the whole tail is the body and the run
    // carries the end-of-file warning — bash 5.3.9 measured 2026-10-29, rc 0,
    // fdshell matches (task #364).
    let (out, err, code) = run("cat <<NOPE\nbody\nnothing");
    assert_eq!((code, out.as_str()), (0, "body\nnothing\n"), "bash agrees");
    assert!(err.contains("delimited by end-of-file"), "stderr={err:?}");
}

#[test]
fn heredoc_in_comment_is_not_an_operator() {
    // A `<<EOF` inside a comment is comment text: it must not open a heredoc
    // or swallow the following `EOF`-shaped line, which stays a real command.
    let (out, err, code) = run("echo hi # <<EOF\nEOF");
    assert_eq!(out, "hi\n");
    assert_ne!(code, 0);
    assert!(err.contains("\"EOF\" not found"), "stderr={err:?}");
}

#[test]
fn heredoc_empty_quoted_delimiter() {
    // `<<""` (empty quoted delimiter): the body ends at the first blank line.
    let (out, _err, code) = run("cat <<\"\"\nbody\n\necho [AFTER]");
    assert_eq!(code, 0);
    assert_eq!(out, "body\n[AFTER]\n");
}

#[test]
fn heredoc_empty_quoted_delimiter_byte_count() {
    let (out, _err, code) = run("wc -c <<\"\"\nbody\n\nprintf [AFTER]");
    assert_eq!(code, 0);
    assert_eq!(out, "5\n[AFTER]");
}

#[test]
fn heredoc_empty_quoted_delimiter_empty_body() {
    // The blank line directly after the command line: zero-byte body.
    let (out, _err, code) = run("wc -c <<\"\"\n\nprintf [AFTER]");
    assert_eq!(code, 0);
    assert_eq!(out, "0\n[AFTER]");
}

#[test]
fn heredoc_empty_quoted_delimiter_eof_warns_and_runs() {
    // EOF right after the body: no blank line, so the delimiter line never
    // arrives — bash warns and exits 0, and fdshell matches (task #364;
    // measured 2026-10-29).
    let (out, err, code) = run("wc -c <<\"\"\nbody\n");
    assert_eq!((code, out.as_str()), (0, "5\n"), "bash agrees");
    assert!(err.contains("delimited by end-of-file"), "stderr={err:?}");
}

/// The **bare** quoted empty pair is the same delimiter as the attached
/// `<<""` above: POSIX #2.3 removes quotes after tokenization, so `""` / `''`
/// *is* a word and its quote-removed text is the **empty** delimiter a body
/// terminates on (task #330; the byte scan already counted these lines, the
/// token parser rejected them). Every row measured against bash 5.3.9
/// (`bash -c`), stdout and stderr captured separately. The EOF row is the
/// shape `heredoc_empty_quoted_delimiter_eof_warns_and_runs` pins for the
/// attached form (bash warns at rc 0 and fdshell matches, task #364); the
/// last three rows are the empty-operand **errors** that
/// must stay — `cat <<` has no operand at all (bash rc 2, fdshell rc 1), and
/// the `>` family's `> ""` is pinned by
/// `safe/fdshell/tests/redirect.rs::unquoted_operator_operands_stay_syntax_errors`.
#[test]
fn a_bare_quoted_empty_delimiter_delimits_on_the_empty_line() {
    for (script, want) in [
        ("cat << \"\"\nbody\n\n", "body\n"),
        ("cat << ''\nbody\n\n", "body\n"),
        ("wc -c << \"\"\nbody\n\n", "5\n"),
        // `<<-` untabs body and terminator, so a tabs-only line is the empty
        // delimiter line; spaces are never stripped.
        ("cat <<- \"\"\n\tbody\n\t\n", "body\n"),
        ("cat <<- \"\"\n body\n\n", " body\n"),
        ("cat << \"\"\n\necho AFTER", "AFTER\n"),
        ("cat << \"\"\nbody\n\necho AFTER", "body\nAFTER\n"),
        ("cat << \"\" && cat << \"\"\nb1\n\nb2\n\n", "b1\nb2\n"),
        ("if true; then cat << \"\"; fi\nbody\n\n", "body\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (code, out.as_str()),
            (0, want),
            "script={script:?} err={err:?}"
        );
    }
    // The io-number form writes the body to fd 3 and leaves stdin alone (bash
    // rc 0); fd 3 starts closed, since the harness may hold it (LESSONS).
    let (out, err, code) = run_fd3_closed("cat 3<< \"\"\nbody\n\n");
    assert_eq!((code, out.as_str()), (0, ""), "stderr={err:?}");
    let (out, err, code) = run_fd3_closed("exec 3<< \"\"\nbody\n\ncat <&3");
    assert_eq!((code, out.as_str()), (0, "body\n"), "stderr={err:?}");
    // No blank line after the body: no delimiter line — bash warns and exits 0,
    // and fdshell matches (task #364; measured 2026-10-29).
    let (out, err, code) = run("wc -c << \"\"\nbody");
    assert_eq!((code, out.as_str()), (0, "5\n"), "bash agrees");
    assert!(err.contains("delimited by end-of-file"), "stderr={err:?}");
    // A missing operand, and a separator standing in for one, stay the parse
    // error: the empty arm only yields to a *quoted* span.
    for script in ["cat <<", "cat <<-", "cat << ;"] {
        let (out, err, code) = run(script);
        assert_eq!((code, out.as_str()), (1, ""), "script={script:?}");
        assert!(err.contains("invalid redirect syntax"), "stderr={err:?}");
    }
}

#[test]
fn heredoc_attached_after_substitution_fails_explicitly() {
    // A `$( )`-closing `)` does not break the word, so `$(true)<<EOF` is one
    // argument: `<<EOF` is a file `cat` cannot open, and the body lines are
    // real commands. Explicit errors, never a silent swallow.
    let (out, err, code) = run("cat $(true)<<EOF\nBODY\nEOF\necho AFTER");
    assert_eq!(code, 0);
    assert_eq!(out, "AFTER\n");
    assert!(err.contains("\"BODY\" not found"), "stderr={err:?}");
    assert!(err.contains("\"EOF\" not found"), "stderr={err:?}");
}

#[test]
fn heredoc_pipe_position_is_a_redirect_only_stage() {
    // After a `|`, `<<EOF` is the **stage's** word 0, and a stage is a full
    // `simple_command`: POSIX lets it carry redirections with no command word,
    // so the body feeds the empty stage and the pipeline is silent, rc 0
    // (bash 5.3.9: rc 0, no output). Task #345; the body lines never run.
    let (out, err, code) = run("true | <<EOF\nx\nEOF");
    assert_eq!((code, out.as_str()), (0, ""));
    assert!(!err.contains("not found"), "body must not leak: {err:?}");
}

// --- A line that opens with a redirect/separator token: the `<<` is an
// operator at both the byte and the token level (the byte scan needs a preceding
// *token*, not a preceding word — task #185), so the scanner claims the body
// region and the statement fails on its operator word. The body lines are
// consumed, never executed. bash is a rc-2 syntax error on every line here;
// fdshell maps it to its rc-1 family. Since task #488 the family splits in two:
// an operator word that **carries its operand** (`>| x <<EOF`) is the
// redirections-only statement of task #345/#303 and answers bash's rc 0 with the
// operand file created, while a **bare** operator word keeps rc 1 — but its
// report is the collection loop's own `invalid redirect syntax`, the parse error
// the same shape with a command word in front already gives. ---

/// A leading bare `>`: no operand, so the collection loop's parse error answers
/// (task #488), and its body is consumed.
#[test]
fn heredoc_leading_redirect_operator_consumes_its_body() {
    let (out, err, code) = run("> <<EOF\nhi\nEOF");
    assert_eq!(code, 1);
    assert_eq!(out, "");
    assert!(err.contains("invalid redirect syntax"), "stderr={err:?}");
    assert!(
        !err.contains("\"hi\" not found"),
        "body must not leak: {err:?}"
    );
    assert!(
        !err.contains("\"EOF\" not found"),
        "body must not leak: {err:?}"
    );
}

/// The same with the POSIX #2.2 clobber operator: bare operator, no operand, so
/// the loop's parse error — the shape with a command word in front
/// (`cat >| <<EOF`) reports the same text.
#[test]
fn heredoc_leading_clobber_operator_consumes_its_body() {
    let (out, err, code) = run(">| <<EOF\nhi\nEOF");
    assert_eq!(code, 1);
    assert_eq!(out, "");
    assert!(err.contains("invalid redirect syntax"), "stderr={err:?}");
    assert!(
        !err.contains("\"hi\" not found"),
        "body must not leak: {err:?}"
    );
    assert!(
        !err.contains("\"EOF\" not found"),
        "body must not leak: {err:?}"
    );
}

/// Both operators of a `&&` cond-list are allocated in order and the failing
/// first part stops the chain: no body line runs. The report is the loop's parse
/// error since task #488 — the first part's operator has no operand.
#[test]
fn heredoc_leading_operator_in_cond_list_allocates_both_bodies() {
    let (out, err, code) = run("> <<EOF && cat <<A\nhi\nEOF\nx\nA");
    assert_eq!(code, 1);
    assert_eq!(out, "");
    assert!(err.contains("invalid redirect syntax"), "stderr={err:?}");
    assert!(
        !err.contains("\"hi\" not found"),
        "body must not leak: {err:?}"
    );
    assert!(
        !err.contains("\"x\" not found"),
        "body must not leak: {err:?}"
    );
}

/// Regression guard for the shape the divergence was found on: a word between
/// the clobber operator and the `<<` is the operator's **operand**, so task #488
/// moved the row to bash parity — the redirections-only statement of task
/// #345/#303: rc 0, silence, `x` created, the body consumed and never a command.
#[test]
fn heredoc_clobber_operator_with_word_consumes_its_body() {
    let dir = scratch("heredoc-488");
    let x = dir.join("x");
    let (out, err, code) = run_in(&dir, ">| x <<EOF\nhi\nEOF");
    assert_eq!((code, out.as_str()), (0, ""), "bash agrees: {err:?}");
    assert_eq!(err, "", "silence is part of the pin");
    assert!(x.exists(), "the operand file must be created");
    assert!(
        !err.contains("\"hi\" not found"),
        "body must not leak: {err:?}"
    );
    assert!(
        !err.contains("\"EOF\" not found"),
        "body must not leak: {err:?}"
    );
}

/// The three adjacent shapes whose here-doc word sits in **another owner's**
/// position, pinned as measured (bash 5.3.9 measured the same day, one fresh
/// directory per shell). Each keeps its owner family's reading — the here-doc
/// operator is not at a word 0 here — so only rc, stdout, the report and the
/// created-file set are pinned, plus the body never running as a command:
///
/// * **Word list** (owner #306, LESSONS: "A word-list rule lives at **two
///   granularities**: the builder's `List`, and the byte scans' place **plus
///   seed**"): the operator is a `for` word-list word. Measured on the current
///   tree rc 1 `expected 'do'` — the task description's rc 0 / `[<<EOF]` reading
///   is stale; the row is pinned with its real prefix, not a bare `<<EOF`.
/// * **`case` pattern** (owners #280/#334, LESSONS: "A `case` pattern is a word:
///   fold it, expand it, and match it with its own mask"): the arm pattern is the
///   operator word, so nothing matches and the arm body never runs.
/// * **Subshell body** (task #316): the operator sits in the subshell body's
///   word-0 position — the body is a command with no name and a here-doc
///   redirect, silent at rc 0 (bash agrees, measured 2026-12-12); the body is
///   still consumed as the region.
#[test]
fn a_heredoc_word_in_another_owner_family_keeps_its_reading() {
    for (script, want_code, want_out, needle) in [
        (
            "for x in <<EOF\nbody\nEOF\ndo echo \"[$x]\"; done",
            1,
            "",
            "expected 'do'",
        ),
        ("case x in <<EOF) echo hit;; esac", 0, "", ""),
        ("( <<EOF\nbody\nEOF\n)", 0, "", ""),
    ] {
        let dir = scratch("heredoc-488");
        let (out, err, code) = run_in(&dir, script);
        assert_eq!((code, out.as_str()), (want_code, want_out), "{script:?}");
        if needle.is_empty() {
            assert_eq!(err, "", "{script:?}");
        } else {
            assert!(err.contains(needle), "{script:?}: stderr={err:?}");
        }
        assert!(
            !err.contains("\"body\" not found"),
            "{script:?}: the body must not run as a command: stderr={err:?}"
        );
        assert!(
            listing(&dir).is_empty(),
            "{script:?}: created {:?} (bash: nothing)",
            listing(&dir)
        );
    }
}

/// `;` is a token for the tokenizer, so the `<<` after it counts and the body
/// is consumed: master ran `hi` and `EOF` as commands, the fixed scan does not.
/// Task #345 then made the statement itself the redirections-only command: rc 0,
/// silent, the body never a command — "until #487 decides".
///
/// #487 decided: a statement that **opens** on a `;` at a scan unit's head
/// reports (bash's rc-2 syntax error named the `;`, and every other family
/// member already reported rc 1). The message names the token — the exact
/// bash shape. The body stays non-command (the old asserts stand); the
/// parse layer still cannot tell `; <<EOF` from `\n<<EOF` (the twin's
/// `cond::part::reconstruct` text is identical), and the newline-led twin
/// keeps its parity rc 0 — the rule is byte-gated on the real `;`.
#[test]
fn heredoc_after_semicolon_with_no_command_word_reports_the_separator() {
    let (out, err, code) = run("; <<EOF\nhi\nEOF");
    assert_eq!((code, out.as_str()), (1, ""), "bash rc 2: {err}");
    assert!(err.contains("expected command before ';'"), "{err:?}");
    assert!(
        !err.contains("\"hi\" not found"),
        "body must not leak: {err:?}"
    );
    assert!(
        !err.contains("\"EOF\" not found"),
        "body must not leak: {err:?}"
    );
}

/// The `cat` twin of the row above: the separator opens the unit, so #487's
/// mark reports (bash rc 2 — syntax error near `;`) and the body is never a
/// command.
#[test]
fn heredoc_after_semicolon_with_a_command_word_reports_the_separator() {
    let (out, err, code) = run("; cat <<EOF\nhi\nEOF");
    assert_eq!((code, out.as_str()), (1, ""), "bash rc 2: {err}");
    assert!(err.contains("expected command before ';'"), "{err:?}");
    assert!(
        !err.contains("\"hi\" not found"),
        "body must not leak: {err:?}"
    );
    assert!(
        !err.contains("\"EOF\" not found"),
        "body must not leak: {err:?}"
    );
}

/// The `; >f` row of #487's family table: the report precedes the redirect, so
/// the file is **not** created (bash rc 2 — nothing runs). The
/// `> <<EOF`-family rows of the #185 table stay their own rules' (io_redirects,
/// not separators).
#[test]
fn separator_opened_redirect_reports_before_the_file_is_created() {
    let dir = scratch("heredoc-487");
    let f = dir.join("f");
    let (out, err, code) = run(&format!("; >{}", f.display()));
    assert_eq!((code, out.as_str()), (1, ""), "bash rc 2: {err}");
    assert!(err.contains("expected command before ';'"), "{err:?}");
    assert!(!f.exists(), "the report must precede the redirect");
}

// --- New positions: heredoc operators in cond-list and block-condition
// positions (bash-compatible: body read after the whole logical line, in
// operator order). ---

#[test]
fn heredoc_cond_and_position() {
    // `<<EOF && true`: the body is read after the whole logical line.
    let (out, _err, code) = run("cat <<EOF && true\nbody\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "body\n");
}

#[test]
fn heredoc_cond_or_position() {
    // `false || cat <<EOF`: the body is read after the whole logical line.
    let (out, _err, code) = run("false || cat <<EOF\nbody\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "body\n");
}

#[test]
fn heredoc_semicolon_position() {
    // `cat <<EOF; echo done`: the body is read after the whole logical line.
    let (out, _err, code) = run("cat <<EOF; echo done\nbody\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "body\ndone\n");
}

#[test]
fn heredoc_if_condition_position() {
    // `if cat <<EOF; then`: the body is read after the whole logical line.
    let (out, _err, code) = run("if cat <<EOF; then echo [THEN]; fi\nbody\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "body\n[THEN]\n");
}

#[test]
fn heredoc_until_condition_position() {
    // `until cat <<EOF; do`: the body is read after the whole logical line.
    // (`cat` exits 0, so the until body never runs; a `while` variant would
    // loop forever on a successful condition, and `&&` in a loop condition
    // is a separate pre-existing limitation.)
    let (out, _err, code) = run("until cat <<EOF; do echo [BODY]; done\nbody\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "body\n");
}

#[test]
fn heredoc_multi_operator_ordering() {
    // Multiple operators across `;` and `&&`: bodies are read in operator
    // order.
    let (out, _err, code) = run("cat <<A && cat <<B; cat <<C\nbodyA\nA\nbodyB\nB\nbodyC\nC");
    assert_eq!(code, 0);
    assert_eq!(out, "bodyA\nbodyB\nbodyC\n");
}

#[test]
fn heredoc_body_contains_other_delimiter() {
    // A body may contain another operator's delimiter line: the delimiters
    // are matched in operator order, so `B` inside A's body is data for A,
    // and B's own body (after A's delimiter) is empty.
    let (out, _err, code) = run("cat <<A && cat <<B\nB\nA\nB");
    assert_eq!(code, 0);
    assert_eq!(out, "B\n");
}

#[test]
fn heredoc_elif_condition_position() {
    // `elif cat <<EOF; then`: the body is read after the whole logical line,
    // before the taken arm runs.
    let (out, _err, code) =
        run("if false; then echo a; elif cat <<EOF; then echo b; fi\nbody\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "body\nb\n");
}

// --- Heredoc statements adjacent to blocks on the same line: a block must
// neither swallow a trailing heredoc statement nor hand its own body regions
// to the statements around it. ---

#[test]
fn heredoc_stmt_after_if_block_same_line() {
    // The trailing `; cat <<EOF` is a real statement, not part of the `if`
    // text: the block ends at `fi;` and the heredoc runs after it.
    let (out, _err, code) = run("if true; then echo y; fi; cat <<EOF\nbody\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "y\nbody\n");
}

#[test]
fn heredoc_stmt_after_while_block_same_line() {
    let (out, _err, code) = run("while true; do echo a; break; done; cat <<EOF\nbody\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "a\nbody\n");
}

#[test]
fn heredoc_stmt_after_for_block_same_line() {
    let (out, _err, code) = run("for x in a b; do echo $x; done; cat <<EOF\nbody\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "a\nb\nbody\n");
}

#[test]
fn heredoc_if_condition_and_trailing_stmt_same_line() {
    // A condition-position heredoc and a trailing heredoc statement on one
    // line: the condition takes the first body region, the trailing
    // statement the second (operator order).
    let (out, _err, code) = run("if cat <<A; then echo y; fi; cat <<B\nbodyA\nA\nbodyB\nB");
    assert_eq!(code, 0);
    assert_eq!(out, "bodyA\ny\nbodyB\n");
}

#[test]
fn heredoc_stmt_before_if_block_same_line() {
    // A `;`-terminated heredoc statement before the block on the same line:
    // it runs first with its own body; the block's line starts after it.
    let (out, _err, code) = run("cat <<A; if true; then echo y; fi\nbody\nA");
    assert_eq!(code, 0);
    assert_eq!(out, "body\ny\n");
}

#[test]
fn heredoc_stmt_before_function_block_same_line() {
    let (out, _err, code) = run("cat <<A; f() { echo hi; }; f\nbody\nA");
    assert_eq!(code, 0);
    assert_eq!(out, "body\nhi\n");
}

// --- All three adjacencies on one line: a `;`-terminated heredoc statement
// before a block, a condition-position heredoc in the block, and a heredoc
// statement after it. The condition must be fed its OWN body region (the
// regions are allocated per physical line, in operator order). ---

#[test]
fn heredoc_stmt_before_if_condition_and_after_same_line() {
    // bash: `bodyX bodyA y bodyB`.
    let (out, _err, code) =
        run("cat <<X; if cat <<A; then echo y; fi; cat <<B\nbodyX\nX\nbodyA\nA\nbodyB\nB");
    assert_eq!(code, 0);
    assert_eq!(out, "bodyX\nbodyA\ny\nbodyB\n");
}

#[test]
fn heredoc_two_stmts_before_if_condition_same_line() {
    // Two pre-block operators: the condition takes region 2 of the line.
    let (out, _err, code) = run(
        "cat <<X; cat <<Y; if cat <<A; then echo y; fi; cat <<B\nbodyX\nX\nbodyY\nY\nbodyA\nA\nbodyB\nB",
    );
    assert_eq!(code, 0);
    assert_eq!(out, "bodyX\nbodyY\nbodyA\ny\nbodyB\n");
}

#[test]
fn heredoc_stmt_before_while_condition_and_after_same_line() {
    let (out, _err, code) = run(
        "cat <<X; while cat <<A; do echo w; break; done; cat <<B\nbodyX\nX\nbodyA\nA\nbodyB\nB",
    );
    assert_eq!(code, 0);
    assert_eq!(out, "bodyX\nbodyA\nw\nbodyB\n");
}

#[test]
fn heredoc_stmt_before_until_condition_and_after_same_line() {
    // `cat` exits 0, so `until` stops before its body (bash parity).
    let (out, _err, code) = run(
        "cat <<X; until cat <<A; do echo u; break; done; cat <<B\nbodyX\nX\nbodyA\nA\nbodyB\nB",
    );
    assert_eq!(code, 0);
    assert_eq!(out, "bodyX\nbodyA\nbodyB\n");
}

#[test]
fn heredoc_stmt_before_elif_condition_and_after_same_line() {
    let (out, _err, code) = run(
        "cat <<X; if false; then echo a; elif cat <<E; then echo b; fi; cat <<B\nbodyX\nX\nbodyE\nE\nbodyB\nB",
    );
    assert_eq!(code, 0);
    assert_eq!(out, "bodyX\nbodyE\nb\nbodyB\n");
}

#[test]
fn heredoc_stmt_before_if_condition_no_trailing_stmt_same_line() {
    let (out, _err, code) = run("cat <<X; if cat <<A; then echo y; fi\nbodyX\nX\nbodyA\nA");
    assert_eq!(code, 0);
    assert_eq!(out, "bodyX\nbodyA\ny\n");
}

#[test]
fn heredoc_stmt_before_if_no_condition_heredoc_same_line() {
    // The block claims no region (k = 0); the pre-block statement runs first
    // and the trailing statement takes the region left over.
    let (out, _err, code) = run("cat <<X; if true; then echo y; fi; cat <<B\nbodyX\nX\nbodyB\nB");
    assert_eq!(code, 0);
    assert_eq!(out, "bodyX\ny\nbodyB\n");
}

// --- Function-definition blocks on a line that also carries heredoc statements
// (task #240): the definition claims **no** region of its physical line's body
// stream (its body's here-docs feed the statements inside it, the body is
// re-scanned), and the regions are allocated per physical line in operator
// order: the pre-block statements first, the trailing statements last. On
// master the trailing statement was fed the pre-block statement's body region
// (`bodyX` plus its delimiter line as content). Every expectation below is
// bash 5.3.9's own output for the same script. ---

#[test]
fn heredoc_stmt_before_function_block_and_after_same_line() {
    let (out, err, code) = run("cat <<X; f() { echo hi; }; f; cat <<B\nbodyX\nX\nbodyB\nB");
    assert_eq!(
        (out.as_str(), code),
        ("bodyX\nhi\nbodyB\n", 0),
        "stderr={err:?}"
    );
}

#[test]
fn heredoc_two_stmts_before_function_block_and_after_same_line() {
    let (out, err, code) =
        run("cat <<X; cat <<Y; f() { echo hi; }; f; cat <<B\nbodyX\nX\nbodyY\nY\nbodyB\nB");
    assert_eq!(
        (out.as_str(), code),
        ("bodyX\nbodyY\nhi\nbodyB\n", 0),
        "stderr={err:?}"
    );
}

#[test]
fn heredoc_stmt_before_function_block_ending_line_same_line() {
    // The definition ends the line: the scan resumes past all of the line's
    // body regions, so `bodyX` is data, never a command (master: rc 1).
    let (out, err, code) = run("cat <<X; f() { echo hi; }\nbodyX\nX");
    assert_eq!((out.as_str(), code), ("bodyX\n", 0), "stderr={err:?}");
}

#[test]
fn heredoc_stmt_before_function_keyword_form_and_after_same_line() {
    let (out, err, code) = run("cat <<X; function f { echo hi; }; f; cat <<B\nbodyX\nX\nbodyB\nB");
    assert_eq!(
        (out.as_str(), code),
        ("bodyX\nhi\nbodyB\n", 0),
        "stderr={err:?}"
    );
}

#[test]
fn heredoc_stmt_before_function_block_two_calls_and_after_same_line() {
    let (out, err, code) = run("cat <<X; f() { echo hi; }; f; f; cat <<B\nbodyX\nX\nbodyB\nB");
    assert_eq!(
        (out.as_str(), code),
        ("bodyX\nhi\nhi\nbodyB\n", 0),
        "stderr={err:?}"
    );
}

#[test]
fn heredoc_two_function_defs_redefine_and_trailing_stmt_same_line() {
    let (out, err, code) =
        run("cat <<X; f() { echo hi; }; f() { echo second; }; f; cat <<B\nbodyX\nX\nbodyB\nB");
    assert_eq!(
        (out.as_str(), code),
        ("bodyX\nsecond\nbodyB\n", 0),
        "stderr={err:?}"
    );
}

#[test]
fn heredoc_stmt_between_function_block_and_call_same_line() {
    let (out, err, code) = run("cat <<X; f() { echo hi; }; cat <<B; f\nbodyX\nX\nbodyB\nB");
    assert_eq!(
        (out.as_str(), code),
        ("bodyX\nbodyB\nhi\n", 0),
        "stderr={err:?}"
    );
}

#[test]
fn heredoc_stmt_before_function_block_and_conditional_tail_same_line() {
    let (out, err, code) = run("cat <<X; f() { echo hi; }; f && cat <<B\nbodyX\nX\nbodyB\nB");
    assert_eq!(
        (out.as_str(), code),
        ("bodyX\nhi\nbodyB\n", 0),
        "stderr={err:?}"
    );
}

#[test]
fn heredoc_stmt_before_function_block_and_redirected_call_same_line() {
    let (out, err, code) = run("cat <<X; f() { :; }; f > /dev/null; cat <<B\nbodyX\nX\nbodyB\nB");
    assert_eq!(
        (out.as_str(), code),
        ("bodyX\nbodyB\n", 0),
        "stderr={err:?}"
    );
}

#[test]
fn heredoc_stmt_before_function_block_nested_in_if_body_same_line() {
    // The same rule inside a keyword block's body (task #242 owns the
    // nested-combo xtrace shape, not these outputs).
    let (out, err, code) =
        run("if true; then cat <<X; f() { echo hi; }; f; cat <<B\nbodyX\nX\nbodyB\nB\nfi");
    assert_eq!(
        (out.as_str(), code),
        ("bodyX\nhi\nbodyB\n", 0),
        "stderr={err:?}"
    );
}

#[test]
fn heredoc_in_multiline_function_then_trailing_stmt_same_line() {
    // Multi-line definition: the trailing statement keeps master's (already
    // bash-matching) region — regression guard for the multi-line branch.
    let (out, err, code) = run("f() {\ncat <<A\nin-a\nA\n}\nf; cat <<B\nbodyB\nB");
    assert_eq!((out.as_str(), code), ("in-a\nbodyB\n", 0), "stderr={err:?}");
}

#[test]
fn heredoc_twice_last_wins() {
    // POSIX #2.5: both bodies are kept in operator order and the last redirect
    // to stdin wins, so `cat` prints the second body. bash 5.3.9 prints `y`.
    let (out, _err, code) = run("cat <<A <<B\nx\nA\ny\nB");
    assert_eq!(code, 0);
    assert_eq!(out, "y\n");
}

#[test]
fn heredoc_bodies_of_one_command_are_read_in_operator_order() {
    // The byte count pins that each `<<` operator consumes its OWN spec: the
    // second body is `yy\n` (3 bytes). A spec walk that re-reads the first spec
    // yields `x\n` (2 bytes).
    let (out, _err, code) = run("wc -c <<A <<B\nx\nA\nyy\nB");
    assert_eq!(code, 0);
    assert_eq!(out, "3\n");
}

/// Task #207: the here-doc delimiter word is a word, so every `"` byte is
/// removed (not one surrounding pair) and any quoting in it makes the body
/// literal. Each expectation is bash's own output for the same script.
#[test]
fn heredoc_delimiter_strips_every_double_quote() {
    for (script, want) in [
        // `<<"a b"` delimits `a b` (the quoted space is delimiter content).
        ("cat <<\"a b\"\na b", ""),
        // `<<a"b"c` delimits `abc`.
        ("cat <<a\"b\"c\nabc", ""),
        // `<<""Q"x"` delimits `Qx` (the pair rule sees only `"` bytes).
        ("cat <<\"\"Q\"x\"\nQx", ""),
        // A quoted delimiter word makes the body literal.
        ("X=v; cat <<a\"b\"c\n$X\nabc", "$X\n"),
        // A pipeline position keeps the same rule.
        ("cat <<\"a b\" | cat\na b", ""),
        // `{a,b}` in the delimiter is protected from brace expansion
        // (LESSONS: protect the terminating delimiter line).
        ("cat <<\"{a,b}\"\n{a,b}", ""),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err:?}");
    }
}

/// Task #207: the single-quote form in the shapes the heredoc layer is
/// sensitive to — a mid-statement operator and the brace-protected terminator.
#[test]
fn heredoc_delimiter_single_quote_forms_in_heredoc_shapes() {
    // bash: `one two three` — the operator is mid-statement.
    let (out, err, code) = run("echo one; cat <<a'b'c\ntwo\nabc\necho three");
    assert_eq!(
        (out.as_str(), code),
        ("one\ntwo\nthree\n", 0),
        "stderr={err:?}"
    );
    // bash: empty body — a quoted brace word is a delimiter, never expanded.
    let (out, err, code) = run("cat <<'{a,b}'\n{a,b}");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    // bash: `$X` — the quoted word makes the body literal, terminator `{a,b}`.
    let (out, err, code) = run("X=zzz; cat <<'{a,b}'\n$X\n{a,b}");
    assert_eq!((out.as_str(), code), ("$X\n", 0), "stderr={err:?}");
}

/// Task #323: the bare form's delimiter guard is mask-gated, so a **quoted**
/// delimiter word beginning with an operator byte is a delimiter — bash reads
/// the body (rc 0), the terminator line is the quote-removed word, and the
/// quoting makes the body literal. The `<<-` form keeps its tab-stripping
/// marker (tab-indented body *and* terminator). Unquoted operator-shaped
/// delimiters stay syntax errors
/// (`layout_bare_operator_before_redirect_word_is_invalid`, `cat << <x`).
#[test]
fn heredoc_bare_quoted_operator_delimiter_is_a_delimiter() {
    for (script, want) in [
        ("cat << \"<x\"\nbody\n<x", "body\n"),
        ("cat << \"&x\"\nbody\n&x", "body\n"),
        ("cat << \"%x\"\nbody\n%x", "body\n"),
        ("cat <<- \"<x\"\n\tbody\n\t<x", "body\n"),
        // A quoted delimiter makes the body literal.
        ("X=v; cat << \"<x\"\n$X\n<x", "$X\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err:?}");
    }
}

// --- `;`-terminated heredocs in a single-line block body (task #238) -------
//
// A single-line block's text carries its body regions **after** the closing
// keyword (append mode), so each arm's text is rebuilt from the regions its own
// `<<` operators claim and parses as a self-contained heredoc. Every
// expectation below is bash 5.3.9's own output for the same script.

#[test]
fn single_line_block_body_heredoc_runs() {
    let (out, err, code) = run("if true; then cat <<T; fi\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err:?}");
}

#[test]
fn single_line_loop_body_heredoc_runs() {
    let (out, err, code) = run("while true; do cat <<T; break; done\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err:?}");
}

#[test]
fn single_line_until_body_heredoc_runs() {
    let (out, err, code) = run("until false; do cat <<T; break; done\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err:?}");
}

/// A `while` body that never runs never parses its heredoc: with no delimiter
/// line below, the loop simply produces nothing (bash parity).
#[test]
fn single_line_loop_body_heredoc_of_an_unrun_body_is_silent() {
    let (out, err, code) = run("while false; do cat <<T; done\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
}

#[test]
fn elif_arm_body_heredoc_runs() {
    let (out, err, code) = run("if false; then :; elif true; then cat <<E; fi\nbodyE\nE");
    assert_eq!((out.as_str(), code), ("bodyE\n", 0), "stderr={err:?}");
}

#[test]
fn else_body_heredoc_runs() {
    let (out, err, code) = run("if false; then :; else cat <<T; fi\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err:?}");
}

/// The sharpest ordering shape: the `elif` **condition** and the arm **body**
/// under it sit on one physical line, so the condition claims the region its
/// own operator writes and the arm takes the next one.
#[test]
fn elif_condition_and_arm_body_heredocs_run_in_order() {
    let (out, err, code) =
        run("if false; then :; elif cat <<C; then cat <<T; fi\nbodyC\nC\nbodyT\nT");
    assert_eq!(
        (out.as_str(), code),
        ("bodyC\nbodyT\n", 0),
        "stderr={err:?}"
    );
}

#[test]
fn single_line_block_body_two_heredocs_run_in_order() {
    let (out, err, code) = run("if true; then cat <<A; cat <<B; fi\nbodyA\nA\nbodyB\nB");
    assert_eq!(
        (out.as_str(), code),
        ("bodyA\nbodyB\n", 0),
        "stderr={err:?}"
    );
}

/// The three adjacencies of `heredoc_stmt_before_if_condition_and_after_same_line`
/// **inside one block body** — a block body that is itself a block, so the body
/// is re-run through `run_script` and the region slicing applies to the body
/// subslice. Measured 2026-11-30 against bash 5.3.9 (and this build):
/// `bodyX`/`bodyA`/`y`/`bodyB`, rc 0, empty stderr; before task #138 master
/// printed the body region twice (`bodyX\nbodyX\nX\nbodyA\ny\nbodyB`).
#[test]
fn nested_block_body_heredocs_before_condition_and_after_run_in_order() {
    let (out, err, code) = run(
        "if true; then cat <<X; if cat <<A; then echo y; fi; cat <<B; fi\nbodyX\nX\nbodyA\nA\nbodyB\nB",
    );
    assert_eq!(
        (out.as_str(), code),
        ("bodyX\nbodyA\ny\nbodyB\n", 0),
        "stderr={err:?}"
    );
    assert_eq!(err, "");
}

#[test]
fn single_line_block_body_heredoc_keeps_trailing_statement() {
    let (out, err, code) = run("if true; then cat <<T; fi; echo after\nbodyT\nT");
    assert_eq!(
        (out.as_str(), code),
        ("bodyT\nafter\n", 0),
        "stderr={err:?}"
    );
}

#[test]
fn single_line_block_body_heredoc_keeps_statement_after_the_bodies() {
    let (out, err, code) = run("if true; then cat <<T; fi\nbodyT\nT\necho after");
    assert_eq!(
        (out.as_str(), code),
        ("bodyT\nafter\n", 0),
        "stderr={err:?}"
    );
}

/// The arm's whole text (statements + heredoc) is rebuilt, so the arm's
/// statements and exit status behave as bash's: `false` leaves rc 1.
#[test]
fn single_line_block_body_heredoc_keeps_the_arm_statements() {
    let (out, err, code) = run("if true; then true; cat <<T; false; fi\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 1), "stderr={err:?}");
    let (out, err, code) = run("if true; then cat <<T; fi\nbodyT\nT\necho $?");
    assert_eq!((out.as_str(), code), ("bodyT\n0\n", 0), "stderr={err:?}");
}

#[test]
fn single_line_block_body_heredocs_of_two_blocks_run_in_order() {
    let (out, err, code) =
        run("if true; then cat <<T; fi; if true; then cat <<U; fi\nbodyT\nT\nbodyU\nU");
    assert_eq!(
        (out.as_str(), code),
        ("bodyT\nbodyU\n", 0),
        "stderr={err:?}"
    );
}

/// The block's own trailing pipeline/background form: the block text ends at
/// the closing keyword's separator, so the bodies are appended to the block.
#[test]
fn single_line_block_body_heredoc_survives_pipeline_and_background_forms() {
    let (out, err, code) = run("if true; then cat <<T; fi | cat\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err:?}");
    let (out, err, code) = run("if true; then cat <<T; fi &\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err:?}");
}

/// A body line that is exactly a keyword stays body text at arm granularity
/// (the multi-line `heredoc_body_keyword_lines_do_not_close_block` rule).
#[test]
fn single_line_block_body_heredoc_body_keywords_are_data() {
    let (out, err, code) = run("if true; then cat <<T; fi\nfi\nT");
    assert_eq!((out.as_str(), code), ("fi\n", 0), "stderr={err:?}");
    let (out, err, code) = run("while true; do cat <<T; break; done\ndone\nT");
    assert_eq!((out.as_str(), code), ("done\n", 0), "stderr={err:?}");
    let (out, err, code) = run("if false; then :; else cat <<T; fi\nelse\nT");
    assert_eq!((out.as_str(), code), ("else\n", 0), "stderr={err:?}");
    let (out, err, code) = run("if false; then :; elif true; then cat <<T; fi\nelif\nT");
    assert_eq!((out.as_str(), code), ("elif\n", 0), "stderr={err:?}");
}

/// Body lines stay opaque: `#` is not a comment, and an unquoted delimiter
/// keeps the `$(…)` expansion rule.
#[test]
fn single_line_block_body_heredoc_body_lines_are_opaque() {
    let (out, err, code) = run("if true; then cat <<T; fi\nbody $(echo sub)\nT");
    assert_eq!((out.as_str(), code), ("body sub\n", 0), "stderr={err:?}");
    let (out, err, code) = run("if true; then cat <<T; fi\n# comment\nT");
    assert_eq!((out.as_str(), code), ("# comment\n", 0), "stderr={err:?}");
}

#[test]
fn single_line_block_body_heredoc_survives_quoted_and_dash_delimiters() {
    let (out, err, code) = run("if true; then cat <<\"T\"; fi\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err:?}");
    let (out, err, code) = run("if true; then cat <<-T; fi\n\tbodyT\n\tT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err:?}");
}

/// Task #234: the **appended** body of a single-line block is no longer
/// re-split on its `&&`. An append-mode block hands its body regions to
/// `run_cond_list` as its bodies (like a statement) instead of inlining them
/// in the block text, so the split is the block's own `&&` and the body travels
/// with the part that owns the operator. Measured against bash 5.3.9:
/// `body && x`, rc 0 — fdshell agrees (master was a parse error rc 1).
#[test]
fn single_line_block_body_heredoc_with_and_in_body_runs_the_body() {
    let (out, err, code) = run("if true; then cat <<T; fi\nbody && x\nT");
    assert_eq!((out.as_str(), code), ("body && x\n", 0), "stderr={err:?}");
}

/// Task #234: a cond-list operator written in a heredoc-carrying block's **own
/// command text** (its condition, its body) belongs to the block's cond list,
/// exactly as in the heredoc-free shape — the block text is opaque and only its
/// heredoc **body regions** are scanned for an operator. Measured against bash
/// 5.3.9 on both shapes: `body` `a` `b`, rc 0 (master split the block text and
/// reported `expected 'done'` / `missing 'fi'` rc 1).
#[test]
fn block_with_heredoc_keeps_its_operators_in_its_own_cond_list() {
    let (out, err, code) = run("while cat <<X; do echo a && echo b; break; done\nbody\nX");
    assert_eq!((out.as_str(), code), ("body\na\nb\n", 0), "stderr={err:?}");
    let (out, err, code) = run("if cat <<X; then echo a && echo b; fi\nbody\nX");
    assert_eq!((out.as_str(), code), ("body\na\nb\n", 0), "stderr={err:?}");
}

/// Task #234, the failing-body twin of the pin above: `a && b` is the block's
/// own cond list, `a` is the shell's missing-command report (rc 1, README
/// "Errors"), and the `break` that ends the loop leaves rc 0 — bash's, measured
/// 2026-10-19; the gap this pin used to assert (rc 1) was task #262's, now
/// fixed. stdout is the block's heredoc plus nothing else.
#[test]
fn block_with_heredoc_runs_a_failing_body_cond_list() {
    let (out, _err, code) = run("while cat <<X; do a && b; break; done\nbody\nX");
    assert_eq!((out.as_str(), code), ("body\n", 0));
}

/// Task #234: the operator written on a heredoc's **delimiter line** is region
/// data, never a cond-list split. In a multi-line block the body region starts
/// on the block's own lines, so the region swallows `break`/`done` (its
/// delimiter line never arrives — the end-of-file claim, task #364) and the
/// block's parser reports the missing `done` (rc 1; fdshell prints no warning
/// for a heredoc it never runs, measured 2026-10-29) — bash's region rule is
/// the same and ends in a syntax error (rc 2, warning included).
#[test]
fn block_body_heredoc_delimiter_line_operator_is_region_data() {
    let (_out, err, code) = run("while :; do\ncat <<Q\nbody\nQ && echo x\nbreak\ndone");
    assert_eq!(code, 1, "bash rc 2");
    assert!(err.contains("missing its closing 'done'"), "stderr={err:?}");
}

/// Task #234 (review F2): a `#`-comment **block closer written inside a heredoc
/// body region** is inert. The region is skipped whole by the cond-boundary
/// region rule, so its bytes never reach the block-keyword counter and the block
/// closes on its real closer. Measured against bash 5.3.9 on both shapes:
/// `# done` / `# esac`, the body, `a`, `b`, rc 0 — parity gained (master
/// reported `expected 'done'` and `case: missing 'esac'`, rc 1).
#[test]
fn comment_block_closer_in_a_heredoc_body_region_is_inert() {
    let (out, err, code) =
        run("while :; do\ncat <<Q\n# done\nbody\nQ\necho a && echo b\nbreak\ndone");
    assert_eq!(
        (out.as_str(), code),
        ("# done\nbody\na\nb\n", 0),
        "stderr={err:?}"
    );
    let (out, err, code) =
        run("case q in\nq)\ncat <<Q\n# esac\nbody\nQ\necho a && echo b\n;;\nesac");
    assert_eq!(
        (out.as_str(), code),
        ("# esac\nbody\na\nb\n", 0),
        "stderr={err:?}"
    );
}

/// Task #236 (with #237's gap closing on this shape): the same comment written
/// in the block's **own** body line is inert too. The command-position rule
/// (`keywords/position.rs`) puts the words behind a `#` in argument position —
/// the `done` in `# done` is data, the counter stays, the tail `&&` stays
/// inside the body and the loop closes on its real closer. Measured against
/// bash 5.3.9: `body`, `a`, `b`, rc 0 — parity gained (master dropped the
/// counter at the comment's `done`, split the block text at the `&&` and
/// reported `expected 'done'`, rc 1; task #237's comment rule lands with
/// #236's shared one).
#[test]
fn comment_block_closer_in_a_block_body_line_is_inert() {
    let (out, err, code) =
        run("while :; do\ncat <<Q\nbody\nQ\n# done\necho a && echo b\nbreak\ndone");
    assert_eq!((out.as_str(), code), ("body\na\nb\n", 0), "stderr={err:?}");
}

/// Task #304 (the consequence task #234's review filed): the region rule scans a
/// heredoc **body region** for a top-level `&&` / `||` only where the `<<` that
/// claimed it sits in the block's **clause** text. A region claimed by a word of
/// the block's **body** is the body's own data, exactly as the same line outside
/// any heredoc: bash prints it, rc 0. This is the shape whose pin carried the
/// `…_until_304` name until #304's position gate landed. Measured 2026-10-23
/// against bash 5.3.9(1)-release (rc 0, body printed): master 1adbef0 has parity
/// **by accident** (its `block_rule` gate turned the block counter off for any
/// heredoc-carrying text), task #234's tree lost it (rc 1 `missing 'fi'` /
/// `case: missing 'esac'` / `expected 'done'`), and #304 restores the parity
/// while keeping the clause-position split pinned by
/// [`block_heredoc_cond_run_and_and_in_body_splits_part`].
#[test]
fn and_in_a_body_position_heredoc_region_is_body_data() {
    // The `if` body, `&&` in the body line: the body prints, rc 0.
    let (out, err, code) = run("if :; then cat <<Q\nz && y\nQ\nfi");
    assert_eq!((out.as_str(), code), ("z && y\n", 0), "stderr={err}");
    // With a tail operator behind the closer: the block runs, the tail runs.
    let (out, err, code) = run("if :; then cat <<Q\nz && y\nQ\nfi && echo tail");
    assert_eq!((out.as_str(), code), ("z && y\ntail\n", 0), "stderr={err}");
    // A quoted delimiter, `||` in the body, tail operator: bash's parity row.
    let (out, err, code) = run("if :; then cat <<'Q'\nz || y\nQ\nfi && echo tail");
    assert_eq!((out.as_str(), code), ("z || y\ntail\n", 0), "stderr={err}");
    // The `case` twin (bounded arm): bash prints the body, rc 0.
    let (out, err, code) = run("case q in q) cat <<'Q'\nz && y\nQ\n;;\nesac");
    assert_eq!((out.as_str(), code), ("z && y\n", 0), "stderr={err}");
    // The bounded `while` twin: master looped (bash-identical, rc 124 under a
    // timeout); with `break` the loop body's operator is body data and the tail
    // runs, rc 0 — bash's.
    let (out, err, code) = run("while :; do cat <<Q\nz && y\nQ\nbreak\ndone && echo tail");
    assert_eq!((out.as_str(), code), ("z && y\ntail\n", 0), "stderr={err}");
}

/// Task #304: the body-position rule covers every block shape — a `for` and an
/// `until` body, an `else` arm, a nested block, a group written in a body, a
/// run that enters the block behind a `&&`, a `case` arm's nested block, and a
/// two-operator line whose **both** regions are body data. Measured 2026-10-23
/// against bash 5.3.9(1)-release; every row is rc 1 (`missing 'fi'` /
/// `expected 'done'` / `case: missing 'esac'`) on master and rc 0 here, with the
/// stdout bash prints.
#[test]
fn a_body_position_heredoc_region_in_every_block_shape_prints_its_body() {
    // A `for` body (bounded by the one-item word list).
    let (out, err, code) = run("for x in a; do cat <<Q\nz && y\nQ\ndone");
    assert_eq!((out.as_str(), code), ("z && y\n", 0), "stderr={err}");
    // An `until` body that never runs: bash's rc 0 with no output at all.
    let (out, err, code) = run("until :; do cat <<Q\nz && y\nQ\nbreak\ndone");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
    // An `else` arm's body (never taken): rc 0, no output.
    let (out, err, code) = run("if :; then :; else cat <<Q\nz && y\nQ\nfi");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
    // A nested block: the innermost block's mode is the body.
    let (out, err, code) = run("if :; then if :; then cat <<Q\nz && y\nQ\nfi\nfi");
    assert_eq!((out.as_str(), code), ("z && y\n", 0), "stderr={err}");
    // A `{ …; }` group written in a block body keeps the body mode.
    let (out, err, code) = run("if :; then { cat <<Q\nz && y\nQ\n} fi");
    assert_eq!((out.as_str(), code), ("z && y\n", 0), "stderr={err}");
    // A group wrapping the block.
    let (out, err, code) = run("{ if :; then cat <<Q\nz && y\nQ\nfi\n}");
    assert_eq!((out.as_str(), code), ("z && y\n", 0), "stderr={err}");
    // One line, two operators: **both** regions are body data.
    let (out, err, code) = run("if :; then cat <<Q; cat <<R\nz && y\nQ\nu && v\nR\nfi");
    assert_eq!(
        (out.as_str(), code),
        ("z && y\nu && v\n", 0),
        "stderr={err}"
    );
    // The block entered behind a `&&`, and a statement behind its closer.
    let (out, err, code) = run("echo pre && if :; then cat <<Q\nz && y\nQ\nfi");
    assert_eq!((out.as_str(), code), ("pre\nz && y\n", 0), "stderr={err}");
    let (out, err, code) = run("if :; then cat <<Q\nz && y\nQ\nfi\necho after");
    assert_eq!((out.as_str(), code), ("z && y\nafter\n", 0), "stderr={err}");
    // The body's own lines after the region keep splitting (the block's text is
    // opaque, the region is data, and the block's `echo a && echo b` is the
    // block's own cond list).
    let (out, err, code) = run("if :; then\ncat <<Q\nz && y\nQ\necho a && echo b\nfi");
    assert_eq!((out.as_str(), code), ("z && y\na\nb\n", 0), "stderr={err}");
    // A body heredoc in a nested block of a loop body / a `case` arm, bounded.
    let (out, err, code) = run("while :; do\nif :; then cat <<Q\nz && y\nQ\nfi\nbreak\ndone");
    assert_eq!((out.as_str(), code), ("z && y\n", 0), "stderr={err}");
    let (out, err, code) = run("case q in\nq)\nif :; then cat <<Q\nz && y\nQ\nfi\n;;\nesac");
    assert_eq!((out.as_str(), code), ("z && y\n", 0), "stderr={err}");
}

/// Task #304: the **clause**-position family does **not** move. A `<<` written in
/// a block's condition (the condition, the word list, an `elif` condition, a
/// group in a condition) travels inside the block's span, its region is scanned,
/// and the split ends where bash also rejects the text — bash rc 2, fdshell rc 1
/// (the accepted rc-1-vs-2 family the README names). Measured 2026-10-23 against
/// bash 5.3.9(1)-release; identical on master 1adbef0 and on #304.
#[test]
fn a_clause_position_region_still_splits_the_block_text() {
    // The pinned clause split (`block_heredoc_cond_run_and_and_in_body_splits_part`),
    // the `elif` condition, a group in a condition, a condition with two
    // operators, and a nested block's condition.
    for script in [
        "if cat <<X; then\nbody && x\nX\nfi",
        "if :; then :; elif cat <<Q; then\nz && y\nQ\nfi",
        "if { cat <<Q; } then\nz && y\nQ\nfi",
        "if cat <<Q; cat <<R; then\nz && y\nQ\nu && v\nR\nfi",
        "if :; then\nif cat <<X; then\nb && x\nX\nfi\nfi",
    ] {
        let (_out, err, code) = run(script);
        assert_eq!(code, 1, "bash rc 2 for {script:?}");
        assert!(err.contains("parse error"), "stderr={err} for {script:?}");
    }
}

/// Task #430, the row task #304 pinned as measured-and-divergent and left to this
/// task: a word that **ends** with `)` ends a block's clause — so its mode is
/// **Body** and a heredoc region behind it stops splitting — only in a block whose
/// clause *ends* with an arm `)`: a `case`, and the event-`wait` block. In an `if`
/// clause such a word is a subshell tail and the clause stays open, so the headline
/// shape is back in the accepted rc-1-vs-bash-2 family: bash's syntax error at rc 2,
/// fdshell's parse error (`missing 'fi'`) at rc 1. Measured 2026-11-06 against bash
/// 5.3.9(1)-release, `master` 4cef3009 and `task430`; the gate's own pins are the
/// `keywords/position/tests.rs` set and
/// `cond/boundary/block/clause/tests.rs::the_close_paren_row_is_gated_on_the_block_kind`.
/// The rows below stay divergent **by rule**, and their mechanism is not the gate:
/// their Body answer arrives one word later, through `keywords/position::after`'s
/// still-ungated `)` row — `a)` is judged there, so the `then` behind it is a
/// recognised clause keyword in command position and the region stays opaque.
#[test]
fn a_word_ending_in_close_paren_in_an_if_clause_splits_the_region_again() {
    // The gated row: no clause keyword sits between the `)`-ending word and the
    // `<<`, so the mode stays `Clause`, the region is scanned, and the split lands
    // where bash also rejects (bash: `syntax error near unexpected token 'fi'`).
    let (out, err, code) = run("if (cat) && cat <<X; then\nz && y\nX\nfi");
    assert_eq!((out.as_str(), code), ("", 1), "bash rc 2: stderr={err}");
    assert!(err.contains("missing 'fi'"), "stderr={err}");
    // Re-measured for task #750: `(echo a)` is a real subshell now, so the
    // condition runs, prints `a`, and the region stays scanned — the second
    // `then` is a command word fdshell cannot resolve (bash's rc 2 is fdshell's
    // rc 1, and the report names the word).
    let (out, err, code) = run("if (echo a); then cat <<X; then\nz && y\nX\nfi");
    assert_eq!(
        (out.as_str(), code),
        ("a\nz && y\n", 1),
        "bash rc 2: stderr={err}"
    );
    assert!(
        err.contains("failed to resolve command path"),
        "stderr={err}"
    );
    // Stays: the same `then` row answers `Body` here too, and the acceptance half of
    // the shape prints what it runs (bash rejects the `)` at rc 2).
    let (out, err, code) = run("if echo a); then cat <<X; then\nz && y\nX\nfi");
    assert_eq!(
        (out.as_str(), code),
        ("a )\nz && y\n", 1),
        "bash rc 2: stderr={err}"
    );
    assert!(
        err.contains("failed to resolve command path"),
        "stderr={err}"
    );
    // Stays, and it is the row LESSONS names for this task: `then` set the `Body`
    // mode **before** the word, so the gate never applies and fdshell prints both
    // lines at rc 0 where bash is rc 2 — a documented accepted divergence.
    let (out, err, code) = run("if :; then echo a); cat <<X\nz && y\nX\nfi");
    assert_eq!(
        (out.as_str(), code),
        ("a )\nz && y\n", 0),
        "bash rc 2: stderr={err}"
    );
    // The heredoc-free twins — no region, so no mode. The second `then` is the
    // one row task #750 moves: `(echo a)` runs as a subshell, so the gated `then`
    // behind it is a command word and the line is a resolve error at rc 1 where
    // the word model answered rc 0 with nothing run (bash is rc 2 either way).
    let (out, err, code) = run("if (echo a); then echo t; then echo u; fi");
    assert_eq!(
        (out.as_str(), code),
        ("a\nt\n", 1),
        "bash rc 2: stderr={err}"
    );
    let (_out, err, code) = run("if echo a); then echo t; then echo u; fi");
    assert_eq!(
        code, 1,
        "bash rc 2, rc 1 before and after the gate: stderr={err}"
    );
}

/// Task #304: the event-case `wait` block's arm pattern ends with `)` too, so its
/// arm's heredoc region is body data and the block reaches the parser. bash has
/// no `wait …)` grammar at all (rc 2); master reported the *parse* failure
/// `expected 'done'` (the region split the block in half), here the block parses
/// and the run-level report is the shell's own (the `%s` fd variable is unset).
/// Measured 2026-10-23; both rc 1.
#[test]
fn a_wait_block_arm_heredoc_region_is_a_body_region() {
    let (_out, err, code) = run("wait readable %s) cat <<Q\nz && y\nQ\n;;\ndone");
    assert_eq!(code, 1, "bash rc 2 (no such grammar)");
    assert!(err.contains("s is not set"), "stderr={err}");
}

/// Task #304, the `# c` twin of the body-position pin. Its **region-rule** half
/// (a region claimed by a word of the block's body is opaque) is pinned above;
/// its **statement-level** half — a `#` comment written behind a here-doc
/// delimiter word, which reproduces with no block at all — reached parity in
/// tasks **#333** and **#429** and is pinned by
/// `a_comment_terminated_line_owns_its_body_stream` and here (`cat <<Q # c` +
/// body + `Q` prints `q && y` at rc 0, the block twin likewise); the
/// starved-stream twins of the same shape keep their owners in
/// `a_comment_terminated_line_starved_rows_reach_parity_and_deferred_rows_keep_their_owners`.
/// Measured 2026-11-06 against bash 5.3.9 and `target/debug/fdshell`.
#[test]
fn a_comment_behind_a_heredoc_line_is_the_statement_level_parity() {
    let (out, err, code) = run("if :; then cat <<Q # c\nq && y\nQ\nfi");
    assert_eq!((out.as_str(), code), ("q && y\n", 0), "stderr={err}");
    // The statement twin, with no block at all: the comment's newline is where
    // the body starts, so `q && y` is region data.
    let (out, err, code) = run("cat <<Q # c\nq && y\nQ");
    assert_eq!((out.as_str(), code), ("q && y\n", 0), "stderr={err}");
    // The same shape with a body that is a single word: one body line, no
    // operator inside it, and the delimiter line still arrives on its own line.
    let (out, err, code) = run("cat <<Q # c\nq\nQ");
    assert_eq!((out.as_str(), code), ("q\n", 0), "stderr={err}");
    // The loop-body twin: the comment ends the command line inside the loop body,
    // so the loop's body line owns its region and `q && y` stays body data.
    let (out, err, code) = run("while :; do cat <<Q # c\nq && y\nQ\nbreak\ndone");
    assert_eq!((out.as_str(), code), ("q && y\n", 0), "stderr={err}");
}

/// Task #275 (measured 2026-10-21, bash 5.3.9; warnings re-measured
/// 2026-10-29): the line's regions are allocated **greedily, one entry per
/// operator**, so an unterminated `<<E` in the `elif` condition claims the
/// (empty) rest of the stream and the `then` arm keeps its own complete body:
/// `bodyT`, rc 0 — both shells print the same. bash warns
/// `here-document at line 3 delimited by end-of-file (wanted 'E')` for the
/// `E` heredoc; fdshell warns for each EOF region it **runs**, and the `E`
/// heredoc sits in an arm that never runs, so fdshell stays silent here (the
/// named divergence of task **#364**).
#[test]
fn single_line_block_body_heredoc_of_an_incomplete_line_stream_prints_the_complete_arm() {
    let (out, err, code) = run("if true; then cat <<T; elif cat <<E; then echo b; fi\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0));
    assert!(
        err.is_empty(),
        "fdshell warns only for run arms: stderr={err:?}"
    );
}

/// Task #275, the statement twins of the acceptance shape (measured 2026-10-21,
/// bash 5.3.9 — stdout and rc identical, bash adds the end-of-file warning): the
/// statement whose delimiter line arrived keeps its body, and the unterminated
/// operator behind it takes what is left of the stream as its own body.
#[test]
fn an_unterminated_heredoc_behind_a_complete_one_keeps_the_complete_body() {
    // The end-of-file warning is task **#364**'s and fires in both shells now
    // (fdshell's wording), measured 2026-10-29.
    let (out, err, code) = run("cat <<T; cat <<E\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "bash: bodyT, rc 0");
    assert!(err.contains("delimited by end-of-file"), "stderr={err:?}");
    // The rest-of-stream claim: the lines left after the complete body are the
    // unterminated operator's **body**, never commands (`extra` prints, rc 0).
    let (out, err, code) = run("cat <<T; cat <<E\nbodyT\nT\nextra");
    assert_eq!(
        (out.as_str(), code),
        ("bodyT\nextra\n", 0),
        "bash: bodyT extra, rc 0"
    );
    assert!(err.contains("delimited by end-of-file"), "stderr={err:?}");
    let (out, err, code) = run("cat <<T; cat <<E\nbodyT\nT\nextra\nmore");
    assert_eq!(
        (out.as_str(), code),
        ("bodyT\nextra\nmore\n", 0),
        "bash: bodyT extra more, rc 0"
    );
    assert!(err.contains("delimited by end-of-file"), "stderr={err:?}");
}

/// Task #275, the condition position (measured 2026-10-21: bash prints `bodyT`
/// and `y`, rc 0): a complete condition heredoc and a starved arm heredoc on the
/// same line — the condition claims its region, the arm reads an empty body.
#[test]
fn a_complete_block_condition_heredoc_survives_an_unterminated_arm_one() {
    let (out, err, code) = run("if cat <<T; then echo y; cat <<E; fi\nbodyT\nT");
    assert_eq!(
        (out.as_str(), code),
        ("bodyT\ny\n", 0),
        "bash: bodyT y, rc 0"
    );
    assert!(
        err.contains("delimited by end-of-file"),
        "the #364 warning fires in both shells (measured 2026-10-29)"
    );
}

/// Task #275, the arm-shape twins (measured 2026-10-21: `bodyT`, rc 0 in bash):
/// a `case` clause, a `for` arm and a `while` arm with one complete and one
/// unterminated operator on the same line. The unterminated one is an
/// end-of-file claim (task **#364**) and warns in both shells here — the arm
/// runs (measured 2026-10-29).
#[test]
fn an_unterminated_heredoc_behind_a_complete_one_in_a_case_clause_and_a_loop_arm() {
    for script in [
        "case x in x) cat <<T; cat <<E;; esac\nbodyT\nT",
        "for i in 1; do cat <<T; cat <<E; done\nbodyT\nT",
        "while :; do cat <<T; cat <<E; break; done\nbodyT\nT",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("bodyT\n", 0), "bash: bodyT, rc 0");
        assert!(
            err.contains("delimited by end-of-file"),
            "the #364 warning fires in both shells (measured 2026-10-29): script {script:?}: stderr={err:?}"
        );
    }
}

/// Task #275, the `<<-` form (measured 2026-10-21, warnings re-measured
/// 2026-10-29: `bodyT`, rc 0 in bash): the starved operator's claim is the
/// end-of-file shape of task **#364** — bash warns for it; the `elif` arm never
/// runs, so fdshell warns for nothing (the named divergence — compare
/// `single_line_block_body_heredoc_of_an_incomplete_line_stream_prints_the_complete_arm`).
#[test]
fn an_unterminated_dashed_heredoc_behind_a_complete_one_keeps_the_complete_arm() {
    let (out, err, code) = run("if true; then cat <<-T; elif cat <<-E; then echo b; fi\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "bash: bodyT, rc 0");
    assert!(
        err.is_empty(),
        "fdshell warns only for run arms: stderr={err:?}"
    );
}

/// Task #275, a block with a trailing statement on its line (measured
/// 2026-10-21, warnings re-measured 2026-10-29: bash `bodyT`, rc 0 + warning):
/// the tail claim consumes the rest of the stream, so the scan resumes at the
/// text end and the trailing `cat <<E` runs with an empty body, printing
/// nothing. The end-of-file warning (task **#364**) fires in both shells here —
/// the claiming operator runs.
#[test]
fn a_tail_claim_past_a_block_leaves_the_trailing_statement_an_empty_body() {
    let (out, err, code) = run("if true; then cat <<T; fi; cat <<E\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "bash: bodyT, rc 0");
    assert!(err.contains("delimited by end-of-file"), "stderr={err:?}");
}

/// Task #275's **residual**, the end-of-file family task **#364** owns: a line
/// whose **first** `<<` operator has no delimiter line takes the claim over the
/// remaining lines and runs. bash 5.3.9 measured 2026-10-29, stdout captured
/// separately; fdshell matches byte-for-byte (its warning wording differs, and
/// it warns for each EOF region it runs — the two-warnings row shows that).
#[test]
fn a_line_whose_first_heredoc_is_unterminated_claims_the_stream() {
    for (script, want) in [
        ("cat <<E; cat <<T\nbodyT\nT", "bodyT\nT\n"),
        ("echo a; cat <<E; echo b\nbody", "a\nbody\nb\n"),
        ("cat <<E", ""),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            (want, 0),
            "script={script:?} err={err:?}"
        );
        assert!(
            err.contains("delimited by end-of-file"),
            "script={script:?} err={err:?}"
        );
    }
}

/// Task #275's **residual**, the block mirror of the acceptance shape, the
/// end-of-file family task **#364** owns: the line's first operator (`<<T`, in
/// the `then` arm) has no delimiter line and claims the stream; the `elif`
/// condition runs on its own claim and the arm prints `b`. bash 5.3.9 measured
/// 2026-10-29 (`b`, rc 0, **two** warnings — one per EOF heredoc); fdshell
/// matches stdout/rc and warns **once**: the `then`-arm operator it never ran
/// stays silent (named divergence).
#[test]
fn a_block_line_whose_first_operator_is_unterminated_claims_the_stream() {
    let (out, err, code) = run("if false; then cat <<T; elif cat <<E; then echo b; fi\nbodyE\nE");
    assert_eq!((out.as_str(), code), ("b\n", 0), "bash: b, rc 0");
    assert!(err.contains("delimited by end-of-file"), "err={err:?}");
    assert_eq!(
        err.matches("delimited by end-of-file").count(),
        1,
        "fdshell warns only for the arm it ran (bash: 2)"
    );
}

/// Task #275, accepted divergence (measured 2026-10-21, re-measured
/// 2026-10-29): a multi-line block whose stream runs past the closer. The tail
/// claim extends the extension-mode span to the end of the text, so `fi`
/// becomes body data and the block never closes. bash consumes the same lines
/// as body data (the `<<E` gets its end-of-file warning) and stops at a
/// **syntax error (rc 2)**; fdshell's parse layer accepts the heredoc and its
/// block parser reports the missing `fi` (rc 1) — same family, its own wording.
#[test]
fn a_multi_line_block_with_a_tail_claim_past_the_closer_is_a_parse_error() {
    let (out, err, code) = run("if true; then\ncat <<T\nT\ncat <<E\nfi");
    assert_eq!((out.as_str(), code), ("", 1), "bash rc 2, syntax error");
    assert!(err.contains("is missing its closing 'fi'"), "err={err:?}");
}

/// Task #238's out-of-scope interaction, pinned at bash parity since task
/// **#298** fixed the family: a redirection written after a block's closer
/// belongs to the whole block, so the here-doc body (or the heredoc-free
/// output) lands in `out` and **nothing** reaches stdout. Before #298 the
/// trailing redirect was dropped silently — the body went to stdout and the
/// target was never even opened (`if true; then echo hi; fi > out` behaved that
/// way on master); the `for`/`case` twins were additionally the parse errors of
/// the untruncated closer search (`expected 'done'` / `case: missing 'esac'`,
/// heredoc-carrying and heredoc-free alike, task #273). Pinned: `> out` and its
/// `>>` twin for every block, plus the heredoc-free twins.
#[test]
fn single_line_block_body_heredoc_with_block_trailing_redirect() {
    let dir = scratch("heredoc-task238");
    for (script, want) in [
        ("if true; then cat <<T; fi > out\nbodyT\nT", "bodyT\n"),
        ("for x in a; do cat <<T; done > out\nbodyT\nT", "bodyT\n"),
        ("for x in a; do cat <<T; done >> out\nbodyT\nT", "bodyT\n"),
        ("case x in x) cat <<T;; esac > out\nbodyT\nT", "bodyT\n"),
        ("case x in x) cat <<T;; esac >> out\nbodyT\nT", "bodyT\n"),
        // The heredoc-free twins.
        ("if true; then echo hi; fi > out", "hi\n"),
        ("for x in a; do echo A; done > out", "A\n"),
        ("case x in x) echo C;; esac > out", "C\n"),
    ] {
        let _ = std::fs::remove_file(dir.join("out"));
        let script = format!("cd {}; {}", dir.display(), script);
        let (out, err, code) = run(&script);
        // Every byte of the block's output went into `out`, not to stdout.
        assert_eq!((out.as_str(), code), ("", 0), "{script}: stderr={err:?}");
        assert_eq!(
            std::fs::read(dir.join("out")).unwrap(),
            want.as_bytes(),
            "{script}: bash writes {want:?} into `out`"
        );
    }
}

// --- `;`-terminated heredocs in a single-line `for`/`case` body (task #273) --
//
// The same append-mode shape as the section above, for the two block builders
// that were left out of it: their bodies sit past `done`/`esac`, so each body is
// rebuilt from the regions its own `<<` claims and the closer search walks the
// block's word list as bash reads it (patterns and `for` words are word data).
// Every expectation below is bash 5.3.9's own output for the same script.

#[test]
fn single_line_for_body_heredoc_runs() {
    let (out, err, code) = run("for x in a; do cat <<T; done\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err:?}");
}

#[test]
fn single_line_case_clause_body_heredoc_runs() {
    let (out, err, code) = run("case x in x) cat <<T;; esac\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err:?}");
}

/// The matched arm of a multi-arm `case` takes its own body, in order, exactly
/// as bash's per-arm here-docs do.
#[test]
fn single_line_case_clause_body_heredocs_run_in_arm_order() {
    let script = "case a in a) cat <<A;; b) cat <<B;; esac\nbodyA\nA\nbodyB\nB";
    let (out, err, code) = run(script);
    assert_eq!((out.as_str(), code), ("bodyA\n", 0), "stderr={err:?}");
    let (out, err, code) = run(&script.replace("case a in", "case b in"));
    assert_eq!((out.as_str(), code), ("bodyB\n", 0), "stderr={err:?}");
    let (out, err, code) = run("case z in a) cat <<A;; b) cat <<B;; esac\nbodyA\nA\nbodyB\nB");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
}

/// A `for` body's two heredoc operators are claimed in order and the body runs
/// once per word, so both bodies go out on every iteration (bash's own output).
#[test]
fn single_line_for_body_two_heredocs_run_per_iteration() {
    let (out, err, code) = run("for x in a b; do cat <<A <<B; done\nbodyA\nA\nbodyB\nB");
    assert_eq!(
        (out.as_str(), code),
        ("bodyB\nbodyB\n", 0),
        "stderr={err:?}"
    );
}

/// The remaining single-line `for` body positions, all bash 5.3.9 parity: a
/// body that continues after the heredoc, a delimiter line that *is* the whole
/// body (an empty region), an **empty word list** (the body never runs, so the
/// region is never read — the #238 unrun-body rule), a `break` raised after the
/// body command, and a statement that follows the block on the same line.
#[test]
fn single_line_for_body_heredoc_of_a_longer_or_never_run_body_runs() {
    for (script, want) in [
        (
            "for x in a; do cat <<T; echo mid; done\nbodyT\nT",
            "bodyT\nmid\n",
        ),
        ("for x in a; do cat <<T; done\nT", ""),
        ("for x in ; do cat <<T; done\nbodyT\nT", ""),
        ("for x in a; do cat <<T; break; done\nbodyT\nT", "bodyT\n"),
        (
            "for x in a; do cat <<T; done\nbodyT\nT\necho tail",
            "bodyT\ntail\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err:?}");
    }
}

/// The body's cond list runs inside the body, both for a `for` and for a `case`
/// arm: the `&&`/`||` is the block's own cond list, and the body region travels
/// with the part that owns the operator (the #234 rule, now for #273's blocks).
#[test]
fn single_line_for_and_case_body_heredoc_runs_the_bodys_cond_list() {
    for (script, want) in [
        (
            "for q in 1; do cat <<Q; echo a && echo b; done\nbodyQ\nQ",
            "bodyQ\na\nb\n",
        ),
        (
            "case q in q) cat <<Q; echo a && echo b;; esac\nbodyQ\nQ",
            "bodyQ\na\nb\n",
        ),
        (
            "true && for q in 1; do cat <<Q; echo a || echo b; done\nbodyQ\nQ",
            "bodyQ\na\n",
        ),
        (
            "true && case q in q) cat <<Q; echo a || echo b;; esac\nbodyQ\nQ",
            "bodyQ\na\n",
        ),
        (
            "for q in 1; do echo start && cat <<Q; done\nbodyQ\nQ",
            "start\nbodyQ\n",
        ),
        (
            "case q in q) echo start && cat <<Q;; esac\nbodyQ\nQ",
            "start\nbodyQ\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err:?}");
    }
}

/// The operator *outside* the block, on a block whose bodies sit past the closer.
#[test]
fn single_line_for_and_case_body_heredoc_keeps_the_outer_cond_list() {
    for (script, want) in [
        ("true && for x in a; do cat <<T; done\nbodyT\nT", "bodyT\n"),
        ("true && case x in x) cat <<T;; esac\nbodyT\nT", "bodyT\n"),
        (
            "for x in a; do cat <<T; done && echo after\nbodyT\nT",
            "bodyT\nafter\n",
        ),
        (
            "case x in x) cat <<T;; esac && echo after\nbodyT\nT",
            "bodyT\nafter\n",
        ),
        (
            "for x in a; do cat <<T; done || echo after\nbodyT\nT",
            "bodyT\n",
        ),
        ("for x in a; do cat <<T; done | cat\nbodyT\nT", "bodyT\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err:?}");
    }
}

/// Blocks nested in a block body, each with its own body-position heredoc: the
/// closers nest, so the two bodies go out in order (bash parity).
#[test]
fn nested_single_line_block_body_heredocs_of_for_and_case_run_in_order() {
    let (out, err, code) =
        run("for x in a; do while :; do cat <<W; break; done; cat <<T; done\nbodyW\nW\nbodyT\nT");
    assert_eq!(
        (out.as_str(), code),
        ("bodyW\nbodyT\n", 0),
        "stderr={err:?}"
    );
    let (out, err, code) = run("while :; do case x in x) cat <<T;; esac; break; done\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err:?}");
}

#[test]
fn single_line_for_and_case_body_heredocs_of_two_blocks_run_in_order() {
    let (out, err, code) =
        run("for x in a; do cat <<T; done; for x in a; do cat <<U; done\nbodyT\nT\nbodyU\nU");
    assert_eq!(
        (out.as_str(), code),
        ("bodyT\nbodyU\n", 0),
        "stderr={err:?}"
    );
}

/// A body line that is exactly a keyword stays body text in the `for` and
/// `case` bodies too (the #238 rule, same arm granularity).
#[test]
fn single_line_for_and_case_body_heredoc_body_keywords_are_data() {
    let (out, err, code) = run("for x in a; do cat <<T; done\ndone\nT");
    assert_eq!((out.as_str(), code), ("done\n", 0), "stderr={err:?}");
    let (out, err, code) = run("case x in x) cat <<T;; esac\nesac\nT");
    assert_eq!((out.as_str(), code), ("esac\n", 0), "stderr={err:?}");
    let (out, err, code) = run("case x in x) cat <<T;; esac\n;;\nT");
    assert_eq!((out.as_str(), code), (";;\n", 0), "stderr={err:?}");
}

/// Body lines stay opaque in a multi-line `for`/`case` too: the region is
/// scanned as data, so an operator and a keyword inside it change nothing.
#[test]
fn single_line_for_and_case_body_heredoc_body_lines_are_opaque() {
    let (out, err, code) = run("for x in a; do cat <<T; done\nbody && x\nT");
    assert_eq!((out.as_str(), code), ("body && x\n", 0), "stderr={err:?}");
    let (out, err, code) = run("for x in a; do\ncat <<T\nbodyT\nT\ndone");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err:?}");
    let (out, err, code) = run("case x in x) cat <<T\nbodyT\nT\n;; esac");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err:?}");
}

/// A body line is **data**: brace expansion never touches it, at every heredoc
/// site including a single-line keyword block's arm body (append mode), where
/// the arm's text is rebuilt from the regions its own operators claim and the
/// body bytes therefore travel *inside* that text. Task **#311** made the
/// whole-text body scan (`scan::heredoc::body_regions`) resolve a
/// `;`-terminated command line from its physical line's end, so the pre-parse
/// `brace_expand::expand` pass blanks the body there exactly as it does in a
/// newline-terminated statement (`tests/brace_expand.rs::heredoc_body_is_verbatim`).
/// Every expectation below is bash 5.3.9's own output; the body's `$`-expansion
/// neighbours (`$X` → `zzz`, `$(echo sub)` → `sub`, a literal `a,b` body →
/// `a,b`) stay in the same parity — bash's body expansion is `$`-expansion
/// only, never brace expansion.
#[test]
fn single_line_block_body_heredoc_of_a_brace_word_body_is_verbatim() {
    for (script, want) in [
        ("for x in a; do cat <<T; done\n{a,b}\nT", "{a,b}\n"),
        ("for x in a b; do cat <<T; done\n{a,b}\nT", "{a,b}\n{a,b}\n"),
        ("case x in x) cat <<T;; esac\n{a,b}\nT", "{a,b}\n"),
        ("case x in x) cat <<T; ;; esac\n{a,b}\nT", "{a,b}\n"),
        ("if true; then cat <<T; fi\n{a,b}\nT", "{a,b}\n"),
        ("if false; then :; else cat <<T; fi\n{a,b}\nT", "{a,b}\n"),
        (
            "if false; then :; elif true; then cat <<T; fi\n{a,b}\nT",
            "{a,b}\n",
        ),
        ("while :; do cat <<T; break; done\n{a,b}\nT", "{a,b}\n"),
        ("until false; do cat <<T; break; done\n{a,b}\nT", "{a,b}\n"),
        ("if true; then cat <<-T; fi\n\t{a,b}\n\tT", "{a,b}\n"),
        // Brace-shaped body bytes that are not a group stay literal too.
        (
            "if true; then cat <<T; fi\n{1..3} x{a,b}y {a,b\nT",
            "{1..3} x{a,b}y {a,b\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            (want, 0),
            "{script}: bash prints the body verbatim, rc 0; stderr={err:?}"
        );
    }
}

/// The arm's *delimiter* is protected from brace expansion at arm granularity
/// too (the block-text twin of
/// `tests/brace_expand.rs::heredoc_brace_delimiter_is_verbatim`, rc 1 on
/// `master`): the operator word and its terminating line both stay literal, so
/// the heredoc terminates and its body runs.
#[test]
fn single_line_block_heredoc_of_a_brace_word_delimiter_is_verbatim() {
    let (out, err, code) = run("if true; then cat <<{a,b}; fi\nBODY\n{a,b}");
    assert_eq!((out.as_str(), code), ("BODY\n", 0), "stderr={err:?}");
    let (out, err, code) = run("for x in a; do cat <<{a,b}; done\nBODY\n{a,b}");
    assert_eq!((out.as_str(), code), ("BODY\n", 0), "stderr={err:?}");
}

/// The same body rule covers every shape that puts a heredoc command line in a
/// block's text: the multi-line arm whose arm line ends at a `;`, a block nested
/// in a block, a pipeline and cond-list tail on the block's closer, the block
/// inside `$( … )`, a condition-position heredoc, and a block behind a
/// separator. Every expectation is bash 5.3.9's own output.
#[test]
fn block_body_heredoc_of_a_brace_word_body_is_verbatim_in_every_shape() {
    for (script, want) in [
        // The multi-line arm whose arm line ends at a `;`.
        (
            "if true; then\ncat <<T; echo hi\n{a,b}\nT\nfi",
            "{a,b}\nhi\n",
        ),
        (
            "if true; then if true; then cat <<T; fi; fi\n{a,b}\nT",
            "{a,b}\n",
        ),
        ("if true; then cat <<T; fi | cat\n{a,b}\nT", "{a,b}\n"),
        (
            "echo \"$(if true; then cat <<T; fi\n{a,b}\nT\n)\"",
            "{a,b}\n",
        ),
        (
            "case x in x) cat <<T;; esac; echo tail\n{a,b}\nT",
            "{a,b}\ntail\n",
        ),
        (
            "if true; then cat <<T; fi && echo tail\n{a,b}\nT",
            "{a,b}\ntail\n",
        ),
        (
            "echo a && if true; then cat <<T; fi\n{a,b}\nT",
            "a\n{a,b}\n",
        ),
        // A condition-position heredoc: the body is the condition's data.
        ("if cat <<T; then echo y; fi\n{a,b}\nT", "{a,b}\ny\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            (want, 0),
            "{script}: bash prints the body verbatim, rc 0; stderr={err:?}"
        );
    }
}

/// The append-mode shape reaches the text every pre-parse pass sees, so the
/// same opacity covers all of them: an unbalanced quote byte in the body no
/// longer reaches the statement tokenizer's quote check (task **#311**, the
/// **body-line** half of #266's class; bash prints the body, rc 0). The
/// **terminator-line** half is closed too: the terminator's structure bytes
/// are blanked by the same pre-parse passes, so `cat <<'a <<b'` + body +
/// `a <<b` and `cat <<a\"b` + body + `a"b` each print the body, rc 0 = bash,
/// pinned by `tests/heredoc.rs::a_terminator_line_with_a_chevron_is_data`
/// and `tests/heredoc.rs::a_terminator_line_with_an_unbalanced_quote_is_data`.
#[test]
fn single_line_block_body_heredoc_of_a_quoted_delimiter_and_unbalanced_body_is_verbatim() {
    for (script, want) in [
        (
            "for x in a; do cat <<'Q'; done\nbody Q unbalanced '\nQ",
            "body Q unbalanced '\n",
        ),
        (
            "case q in q) cat <<'Q';; esac\nbody Q unbalanced '\nQ",
            "body Q unbalanced '\n",
        ),
        (
            "if true; then cat <<'Q'; fi\nbody Q unbalanced '\nQ",
            "body Q unbalanced '\n",
        ),
        (
            "while :; do cat <<'Q'; break; done\nbody Q unbalanced '\nQ",
            "body Q unbalanced '\n",
        ),
        ("if true; then cat <<T; fi\n'\nT", "'\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            (want, 0),
            "{script}: bash prints the body, rc 0; stderr={err:?}"
        );
    }
}

#[test]
fn single_line_for_body_heredoc_survives_quoted_and_dash_delimiters() {
    let (out, err, code) = run("for x in a; do cat <<\"T\"; done\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err:?}");
    let (out, err, code) = run("for x in a; do cat <<-T; done\n\tbodyT\n\tT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err:?}");
}

/// The closer search reads a `case` pattern list and a `for` word list as word
/// data (bash's rule), so a closer-shaped **pattern** never closes the block: the
/// clause keeps its body region and the block closes on its real `esac` — these
/// rows run (rc 0, the arm takes no body because `done)`/`fi)` match nothing)
/// where `master` reported `case: missing 'esac'`, rc 1. The shapes whose
/// *pattern matches* the closer-shaped word are task **#310**'s span-scan gap,
/// pinned below.
#[test]
fn closer_shaped_pattern_words_of_for_and_case_do_not_close_the_block() {
    let (out, err, code) = run("case x in done) echo hit;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("case x in done) cat <<T;; esac\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("case x in fi) cat <<T;; esac\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    // A `case` list that *is* a lone `esac` stays a complete block.
    let (out, err, code) = run("case x in esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
    let (out, err, code) = run("for x in a; do cat <<T; done\ndone\nT");
    assert_eq!((out.as_str(), code), ("done\n", 0), "stderr={err:?}");
}

/// Task #306 landed the **`for`** half of the span rule this pin used to carry:
/// a closer-shaped word of a `for` **word list** is word data, so the block's
/// span reaches its real `done` and the loop iterates over the word (bash's
/// answer, rc 0). The here-doc twin pins the same shape with a body region: the
/// list's `done` is a word, the clause keeps its region and the body prints.
/// `master` rejected both with `expected 'do'`, rc 1.
#[test]
fn closer_shaped_for_word_list_words_reach_the_real_closer() {
    let (out, err, code) = run("for x in done; do echo \"$x\"; done");
    assert_eq!((out.as_str(), code), ("done\n", 0), "stderr={err}");
    let (out, err, code) = run("for x in done; do cat <<T; echo body; done\nT\n");
    assert_eq!((out.as_str(), code), ("body\n", 0), "stderr={err}");
}

/// The **`case`** twin of
/// [`closer_shaped_for_word_list_words_reach_the_real_closer`], at bash parity
/// since task **#309**: the span scan is seeded with the block's own closer, so
/// a `done` of the `case` **pattern** list mismatches the `case`'s `esac` and is
/// word data — the block reaches its real `esac`, `done)` is a clause pattern and
/// bash's rc 0 follows (it was rc 1 on `master`, the third divergence of task
/// #273). The same rule lands in the **token** walk of `case_block` (the seed
/// `Closer::Esac`), so the token side agrees.
///
/// What task **#310** added to this rule is the `case` **match word** — the word
/// between `case` and `in` — pinned in
/// [`closer_shaped_case_match_words_reach_the_real_closer`].
#[test]
fn closer_shaped_case_word_list_words_reach_the_real_closer() {
    let (out, err, code) = run("case done in done) echo p;; esac");
    assert_eq!((out.as_str(), code), ("p\n", 0), "stderr={err}");
    let (out, err, code) = run("case done in done) cat <<T;; esac\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err}");
    let (out, err, code) = run("case done in esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
}

/// Task #310: the `case` **match word** — the word between `case` and `in` — is
/// a word, at both granularities. Bash recognizes no reserved word there, so
/// `case esac in x) echo p;; esac` matches the word `esac` and runs, and an
/// opener-shaped match word (`case if in …`) opens no block of its own; fdshell
/// read the slot in command position and reported `stray 'esac'` / `'case' is
/// missing its closing 'esac'`, rc 1 (measured bash 5.3.9: rc 0 for every row).
///
/// The byte-level half seeds the span scan at [`Place::Data`] (nothing scores
/// there), the token-level half walks the closing search from the `in` token.
/// Both stay: `case x in esac` is still a complete `case`, and
/// `case x in esac) …` stays the accepted divergence pinned by
/// `parse::tests::case_esac_as_pattern_word` (bash rc 2).
#[test]
fn closer_shaped_case_match_words_reach_the_real_closer() {
    // The match word `esac` is matched against `*`, so the clause runs.
    let (out, err, code) = run("case esac in *) echo p;; esac");
    assert_eq!((out.as_str(), code), ("p\n", 0), "stderr={err}");
    // A pattern that matches nothing stays silent, at rc 0 both shells.
    let (out, err, code) = run("case esac in x) :;; esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
    // The region survives to the real `esac`: the clause keeps its body.
    let (out, err, code) = run("case esac in *) cat <<T;; esac\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err}");
    // An opener-shaped match word opens no block of its own.
    for script in [
        "case if in x) :;; esac",
        "case for in x) :;; esac",
        "case while in x) :;; esac",
        "case until in x) :;; esac",
        "case case in x) :;; esac",
        "case { in x) :;; esac",
        "case } in x) :;; esac",
    ] {
        let (_out, err, code) = run(script);
        assert_eq!(code, 0, "{script}: stderr={err}");
    }
    // An empty pattern list still closes on the match word's own `esac`.
    let (out, err, code) = run("case esac in esac");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
}

/// Bash applies no brace expansion to a `case` clause pattern, and fdshell
/// protects the pattern region of a clause that carries a body heredoc: the
/// arm matches the brace word and its body runs (the multi-arm twin too).
#[test]
fn case_clause_pattern_of_a_body_heredoc_is_protected_from_brace_expansion() {
    let (out, err, code) = run("case '{a,b}' in {a,b}) cat <<T;; esac\nhit\nT");
    assert_eq!((out.as_str(), code), ("hit\n", 0), "stderr={err:?}");
    let (out, err, code) = run("case '{a,b}' in {a,b}) cat <<T;; z) cat <<U;; esac\nhit\nT\nuu\nU");
    assert_eq!((out.as_str(), code), ("hit\n", 0), "stderr={err:?}");
    // A pattern that does not match takes no body, in fdshell and in bash.
    let (out, err, code) = run("case a in {a,b}) cat <<T;; esac\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err:?}");
}

/// Task #273's second measured divergence, reshaped by task **#309**'s pairing:
/// a `; done` inside a clause body is a word (an `if`/`while` closer, not a
/// `case`'s), so it no longer ends the block — the clause keeps its region, its
/// body heredoc prints, and the clause's own statement then runs `done`, which
/// is no command: rc 1 with the resolve error, where bash is rc 2 (the rc-1-vs-2
/// family of `midrun_adjacent_shapes_stay_measured_divergences`). `master` read
/// the `done` as the block's closer and reported `missing 'esac'`, rc 1.
#[test]
fn case_body_heredoc_of_a_clause_terminated_by_done_runs_the_body() {
    let (out, err, code) = run("case x in x) cat <<T; done;; esac\nbodyT\nT");
    // Task #436: the `done` behind the `;` closes no block, so the preflight
    // refuses the whole input — bash rc 2, nothing runs (the body heredoc that
    // printed here before is the run-this-anyway half of the old divergence).
    assert_eq!((out.as_str(), code), ("", 1), "stderr={err:?}");
    assert!(
        err.contains("stray 'done' — it closes no open block"),
        "bash rc 2; nothing runs, stderr={err:?}"
    );
}

// --- the body's escape pairs and line continuations (task #269) -------------
//
// POSIX #4.2: an expandable body is a **quoted context** ("the here-document
// is equivalent to double-quoting"): `\<char>` keeps its backslash except
// `\$`, `\\`, `` \` `` and `\<newline>`, and `$( … )` / backtick / `$name`
// still expand. fdshell substituted the body with an empty quote mask, so
// every pair folded as an unquoted escape. Every expectation below is
// measured against bash 5.3.9.

#[test]
fn heredoc_body_keeps_a_non_special_escape_pair() {
    for (body, want) in [
        ("a\\ b", "a\\ b\n"),
        ("a\\*b", "a\\*b\n"),
        ("a\\nb", "a\\nb\n"),
        ("a\\\"b", "a\\\"b\n"),
        ("a\\~b", "a\\~b\n"),
    ] {
        let (out, _err, code) = run(&format!("cat <<EOF\n{body}\nEOF"));
        assert_eq!((out.as_str(), code), (want, 0), "body {body:?} vs bash");
    }
}

#[test]
fn heredoc_body_drops_the_backslash_of_its_three_special_pairs() {
    for (body, want) in [
        ("a\\$b", "a$b\n"),   // `\$`
        ("a\\\\b", "a\\b\n"), // `\\`
        ("a\\`b", "a`b\n"),   // `` \` ``
    ] {
        let (out, _err, code) = run(&format!("cat <<EOF\n{body}\nEOF"));
        assert_eq!((out.as_str(), code), (want, 0), "body {body:?} vs bash");
    }
}

#[test]
fn heredoc_body_runs_substitutions_in_a_quoted_context() {
    // `$name`, `$( … )` and backticks expand in the body exactly as bash's
    // body does, and an escaped `\$(` is protected text.
    let (out, _err, code) = run("cat <<EOF\n`echo hi` $(echo yo)\nEOF");
    assert_eq!((out.as_str(), code), ("hi yo\n", 0));
    let (out, _err, code) = run("cat <<EOF\n\\\\\\$(echo hi)\nEOF");
    // Body `\\\$(echo hi)`: the pair, then the escaped `$` — bash prints the
    // text `\$(echo hi)`.
    assert_eq!((out.as_str(), code), ("\\$(echo hi)\n", 0));
}

#[test]
fn heredoc_body_tilde_is_literal() {
    // A body is a quoted context, so a leading `~` never expands (bash prints
    // `~` and `~/x`; fdshell expanded `$HOME` with the empty mask).
    let (out, _err, code) = run("cat <<EOF\n~\n~/x\nEOF");
    assert_eq!((out.as_str(), code), ("~\n~/x\n", 0));
}

#[test]
fn heredoc_body_line_continuation_joins_the_lines() {
    let (out, _err, code) = run("cat <<EOF\na\\\nb\nEOF");
    assert_eq!((out.as_str(), code), ("ab\n", 0));
    // Consecutive continuations collapse the same way.
    let (out, _err, code) = run("cat <<EOF\na\\\n\\\nb\nEOF");
    assert_eq!((out.as_str(), code), ("ab\n", 0));
}

#[test]
fn heredoc_body_pairs_backslashes_left_to_right() {
    // `a\\` + newline: the pair is the escaped backslash, so the newline is
    // body data and the next line stays a line (bash prints `a\` and `b`).
    let (out, _err, code) = run("cat <<EOF\na\\\\\nb\nEOF");
    assert_eq!((out.as_str(), code), ("a\\\nb\n", 0));
    // `a\\\` + newline: the first two pair, the third pairs with the newline,
    // so the join leaves `a\` + `b` (bash agrees).
    let (out, _err, code) = run("cat <<EOF\na\\\\\\\nb\nEOF");
    assert_eq!((out.as_str(), code), ("a\\b\n", 0));
    // Four backslashes: pairs only, the newline stays.
    let (out, _err, code) = run("cat <<EOF\na\\\\\\\\\nb\nEOF");
    assert_eq!((out.as_str(), code), ("a\\\\\nb\n", 0));
}

#[test]
fn heredoc_quoted_delimiter_body_keeps_pairs_and_continuations() {
    // A quoted body is verbatim bytes: no pair folds and no continuation joins.
    let (out, _err, code) = run("cat <<'EOF'\na\\ b\nEOF");
    assert_eq!((out.as_str(), code), ("a\\ b\n", 0));
    let (out, _err, code) = run("cat <<'EOF'\na\\\nb\nEOF");
    assert_eq!((out.as_str(), code), ("a\\\nb\n", 0));
}

/// Accepted divergence (task #269, measured): a `<<-` body joins its
/// continuation **after** stripping the leading tabs of each physical line, so
/// the joined line's leading tab is gone. bash strips tabs from the joined
/// line, keeping it (`a<TAB>b`). rc is 0 on both sides.
#[test]
fn heredoc_dash_continuation_drops_the_joined_line_tab() {
    let (out, _err, code) = run("cat <<-EOF\n\ta\\\n\tb\nEOF");
    assert_eq!(
        (out.as_str(), code),
        ("ab\n", 0),
        "bash prints \"a\\tb\\n\""
    );
    let (out, _err, code) = run("cat <<-EOF\na\\\n\tb\nEOF");
    assert_eq!(
        (out.as_str(), code),
        ("ab\n", 0),
        "bash prints \"a\\tb\\n\""
    );
}

/// Accepted divergence (task #269, measured): a body whose last line ends with
/// `\<newline>` and whose delimiter line follows joins into the delimiter, so
/// fdshell ends the body at the delimiter line and prints the joined text
/// (`a`). bash eats the delimiter line, warns `heredoc delimited by
/// end-of-file` and prints `aEOF` — rc 0 on both sides.
#[test]
fn heredoc_body_continuation_into_the_delimiter_line_ends_the_body() {
    // The body is `a\` + newline: the continuation pair (both bytes) is the
    // body's last thing, so what is left is `a` with no newline at all.
    let (out, _err, code) = run("cat <<EOF\na\\\nEOF\n");
    assert_eq!(
        (out.as_str(), code),
        ("a", 0),
        "bash prints \"aEOF\\n\" + warning"
    );
    let (out, _err, code) = run("cat <<EOF\nab\\\nEOF\n");
    assert_eq!(
        (out.as_str(), code),
        ("ab", 0),
        "bash prints \"abEOF\\n\" + warning"
    );
}

/// A body that ends with a trailing `\<newline>` and has **no** delimiter line
/// runs at rc 0 with the end-of-file warning — the family of task **#364**,
/// bash 5.3.9 measured 2026-10-29. The stdout stays a pinned divergence
/// (pre-existing, the test above this one): fdshell's byte layer consumed the
/// continuation pair, so its body is `ab` with no newline where bash keeps the
/// literal `ab\`.
#[test]
fn heredoc_unterminated_body_with_continuation_warns_and_runs() {
    let (out, err, code) = run("cat <<EOF\nab\\\n");
    assert_eq!(
        (code, out.as_str()),
        (0, "ab"),
        "bash prints \"ab\\\" at rc 0"
    );
    assert!(err.contains("here-doc"), "stderr={err:?}");
    assert!(err.contains("delimited by end-of-file"), "stderr={err:?}");
}

/// Task #288: a here-doc body is the substituted text and is never split, so
/// the `$@` arm runs in the wrapper's `Join::Text` mode and **space-joins**
/// the positionals into it (bash 5.3.20). A quoted delimiter is literal, so
/// `$@` there expands to nothing in both shells.
#[test]
fn quoted_dollar_at_in_a_heredoc_body_space_joins() {
    let (out, err, code) = run("set -- \"a b\" c; cat <<EOF\n$@\nEOF");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "a b c\n");
    // Guard: a quoted delimiter expands nothing — both print the text `$@`.
    let (out, _err, code) = run("set -- \"a b\" c; cat <<'EOF'\n$@\nEOF");
    assert_eq!(code, 0);
    assert_eq!(out, "$@\n");
}

/// Task #743: a here-doc body reaches the `Join::Text` arm through the braced
/// `${@}`/`${*}` spellings too, so a non-default `IFS` no longer changes the
/// join (bash 5.3.20: `IFS=:; cat <<EOF` / `${@}` / `EOF` → `a b`).
#[test]
fn braced_dollar_at_in_a_heredoc_body_matches_bash() {
    let (out, err, code) = run("IFS=:; set -- a b; cat <<EOF\n${@}\nEOF");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "a b\n");
    let (out, err, code) = run("IFS=:; set -- a b; cat <<EOF\n${*}\nEOF");
    assert_eq!(code, 0, "stderr={err:?}");
    assert_eq!(out, "a:b\n");
}

/// Task #232: a here-doc in the body of a **mid-run** block (a block that
/// opens after `&&` / `||`) claims its body region through the multi-line
/// run: `cat` prints the body, the loop continues, and a `&&` written in
/// the body line never splits the part (measured against bash).
///
/// Task #295 adds the row the bug was filed with (no `echo mid` behind the
/// `cat`) and its `||` twin: the multi-line run is flushed on its own
/// physical line, so it is a single-line run for `flush_line` and claims the
/// line's whole region stream. Measured green since #232's own commit
/// `43ff10e` — at its parent the shape is not even parsed (`expected 'done'`).
#[test]
fn midrun_block_body_heredoc_is_region_scanned() {
    let (out, err, code) = run("true && while :; do cat <<T; echo mid; break; done\nbody\nT");
    assert_eq!((out.as_str(), code), ("body\nmid\n", 0), "stderr={err}");
    // Task #295's exact shape, and its short-circuit twin (no output, rc 0).
    let (out, err, code) = run("true && while :; do cat <<T; break; done\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("bodyT\n", 0), "stderr={err}");
    let (out, err, code) = run("true || while :; do cat <<T; break; done\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
    let (out, err, code) = run("cat <<X && echo b\nq && r\nX");
    assert_eq!((out.as_str(), code), ("q && r\nb\n", 0), "stderr={err}");
}

/// Task #295: the whole mid-run `<<` family is bash-equal. Every row is a
/// `(script, want_out)` pair measured against **bash 5.3.9** and
/// `target/debug/fdshell` on `master` (stdin `/dev/null`): the block is a cond
/// part, so its bytes stay inside the run and the run spans several physical
/// lines, yet the flush happens on the run's own line — the run claims that
/// line's region stream in operator order (`flush_line`, task #232's
/// mechanism). The `&&`-tail, the operator in the block's **condition**, two
/// `<<` in one body, the nested block, every keyword, the `|` stage (task
/// #292), the io-number form (task #276) and a here-string all travel with the
/// run; so does a `#` written behind the run, whose flush is on the run's own
/// line and never deferred.
///
/// The members that stay divergent are named by owner, never fixed here: a
/// **multi-line** mid-run construct whose region swallows its closer is rc 1
/// where bash is rc 2 (pinned in `tests/cond_blocks.rs`
/// `multi_line_mid_run_constructs_with_a_body_heredoc_stay_measured`, same
/// family as `block_body_heredoc_delimiter_line_operator_is_region_data`).
/// The other named members have reached parity: the group / function **body**
/// here-doc (tasks **#315** / **#305**, pinned below), the delimiter line that
/// never arrives (task **#364**), and the `&`-deferred flush (task **#468**,
/// alongside the `#`-terminated twin task **#333** closed, pinned by
/// `a_comment_terminated_line_owns_its_body_stream`).
#[test]
fn mid_run_heredoc_parity_family() {
    for (script, want) in [
        // The task's headline rows.
        (
            "true && while :; do cat <<T; break; done\nbodyT\nT",
            "bodyT\n",
        ),
        (
            "true && while :; do cat <<T; break; done && echo tail\nbodyT\nT",
            "bodyT\ntail\n",
        ),
        // The operator written in the block's own condition.
        ("true && while cat <<T; do break; done\nbodyT\nT", "bodyT\n"),
        // Two operators in one body: the line's stream is handed out in
        // operator order, and the second gets what is left of it.
        (
            "true && while :; do cat <<T; cat <<U; break; done\nbT\nbU\nT\nU",
            "bT\nbU\n",
        ),
        // A here-doc mid-run with no block at all, and one after the block.
        ("true && cat <<T; echo e\nbT\nT", "bT\ne\n"),
        ("true && while :; do break; done && cat <<T\nbT\nT", "bT\n"),
        // A block nested inside a mid-run block's body.
        (
            "true && while :; do if true; then cat <<T; fi; break; done\nbT\nT",
            "bT\n",
        ),
        // Every keyword opener, and the `if` with a `&&` behind the block.
        (
            "true && if true; then cat <<T; fi && echo y\nbT\nT",
            "bT\ny\n",
        ),
        ("true && case x in x) cat <<T;; esac\nbT\nT", "bT\n"),
        ("true && for i in 1; do cat <<T; done\nbT\nT", "bT\n"),
        // `until :` never enters its body, so nothing prints (rc 0).
        ("true && until :; do cat <<T; break; done\nbT\nT", ""),
        // The block as a pipeline stage (task #292).
        (
            "true | while :; do cat <<T; break; done\nbodyT\nT",
            "bodyT\n",
        ),
        // The delimiter forms.
        ("true && while :; do cat <<'T'; break; done\n$X\nT", "$X\n"),
        (
            "true && while :; do cat <<-T; break; done\n\tbT\n\tT",
            "bT\n",
        ),
        // The io-number body goes to fd 3, so stdin prints nothing (task #276).
        ("true && while :; do cat 3<<T; break; done\nbT\nT", ""),
        ("true && while :; do cat <<<str; break; done", "str\n"),
        // A `#` behind the run, and a comment line above it: the flush is on
        // the run's own line, so nothing is deferred (the `&`-deferred twin is
        // parity since #468).
        (
            "true && while :; do cat <<T; break; done # c\nbodyT\nT",
            "bodyT\n",
        ),
        (
            "# c\ntrue && while :; do cat <<T; break; done\nbodyT\nT",
            "bodyT\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
}

// ── A `;`-terminated here-doc in a single-line `{ …; }` group body (task #315) ─
// The group branch claims the regions of the `<<` operators written in its own
// body text (`segment/block/claim.rs`, append mode) and the group builder
// re-attaches them to the stored body (`parse/part_text`), so the group parses
// and its body command receives the capture — the definer branch's rule
// (task #305) at the third block branch. Every expectation below was measured
// against bash 5.3.9 (`bash -c`) and `target/debug/fdshell`; rows named
// "divergence" reference their owner.

/// The headline: the group body's here-doc prints, the delimiter lines are
/// heredoc structure (never commands), the io-number form feeds fd 3 instead of
/// stdin, and a group that is a def body reaches the capture at the call.
#[test]
fn heredoc_in_a_single_line_group_body_prints_its_region() {
    for (script, want) in [
        ("{ cat <<T; }\nbodyT\nT", "bodyT\n"),
        ("{ cat 3<<T; }\nbodyT\nT", ""),
        ("f() { { cat <<T; }; }; f\nbodyT\nT", "bodyT\n"),
        ("{ cat <<T; }\nbodyT\nT\necho tail", "bodyT\ntail\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
}

/// A region's **lines are data**, and the delimiter word is a command only after
/// the region consumed its body: `}`, a keyword word, an opener, a `;`, a
/// cond-operator line all print verbatim. The body region's words are blanked by
/// the tokenizer (task #266), so none of them reaches the parser as a word.
#[test]
fn region_lines_of_a_group_body_heredoc_are_data() {
    for (script, want) in [
        ("{ cat <<T; }\n}\nT", "}\n"),
        ("{ cat <<T; }\ndone\nT", "done\n"),
        ("{ cat <<T; }\n{\nT", "{\n"),
        ("{ cat <<T; }\n;\nT", ";\n"),
        ("{ cat <<T; }\nb && y\nT", "b && y\n"),
        ("{ cat <<T; }\nf() { h; }\nT", "f() { h; }\n"),
        ("{ cat <<T; }\n\nT", "\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
    // An empty body: the delimiter line is the first line, so nothing prints and
    // the **next** line runs as a command. bash: rc 127, `T: command not found`;
    // fdshell reports a command-not-found as rc 1 (the #305 twin's rule), so the
    // row pins the empty output and the empty body, not bash's code.
    let (out, _err, code) = run("{ cat <<T; }\nT\nT");
    assert_eq!((out.as_str(), code), ("", 1), "bash prints nothing, rc 127");
}

/// The delimiter forms ride along unchanged: quoted, space-bearing, `<<-`, and
/// the chevron-shaped delimiter of task #266.
#[test]
fn group_body_heredoc_delimiter_forms() {
    for (script, want) in [
        ("{ cat <<'T'; }\n$HOME\nT", "$HOME\n"),
        ("{ cat <<\"a b\"; }\nbody\na b", "body\n"),
        ("{ cat <<'a b'; }\nbody\na b", "body\n"),
        ("{ cat <<-T; }\n\tbody\n\tT", "body\n"),
        ("{ cat <<'a <<b'; }\nbody\na <<b", "body\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
}

/// The here-doc does not swallow the statements around the group, and every
/// operator of the line takes **its own** region of the line's stream in
/// operator order (`parse/cond_bodies.rs`'s skip, the rule task #240 pins at the
/// scan level). The mid-run group (`true && { … }`) is a cond part, so it rides
/// the run's bodies through the same cond/parse chain.
///
/// The last eight rows are the shape task **#332** fixed: a here-doc statement
/// **before** the group, and a statement (or a second group, or a keyword block)
/// after the group's own `;` on the same physical line. Each operator takes its
/// own region of the line's stream, the group keeps its own resume, so the
/// trailing text runs (the `> /dev/null` row shows the redirect swallowing
/// `echo a`, exactly as bash does).
#[test]
fn group_body_heredoc_keeps_the_operators_around_the_group() {
    for (script, want) in [
        ("{ cat <<T; }; echo t\nbody\nT", "body\nt\n"),
        ("{ cat <<T; }; cat <<U\nbT\nT\nbU\nU", "bT\nbU\n"),
        ("cat <<T; { cat <<U; }\nbT\nT\nbU\nU", "bT\nbU\n"),
        ("{ cat <<T; }; { cat <<U; }\nbT\nT\nbU\nU", "bT\nbU\n"),
        ("{ cat <<T; } && echo b\nbody\nT", "body\nb\n"),
        ("{ cat <<T; } || echo b\nbody\nT", "body\n"),
        ("{ cat <<T && echo b; }\nbody\nT", "body\nb\n"),
        ("true && { cat <<T; }\nbodyT\nT", "bodyT\n"),
        ("{ :; } && { cat <<T; }\nbody\nT", "body\n"),
        ("{ cat <<T; } && { cat <<U; }\nbT\nT\nbU\nU", "bT\nbU\n"),
        ("{ cat <<T; } > /dev/null && echo t\nbody\nT", "t\n"),
        ("{ cat <<T; }\nbody\nT\necho tail", "body\ntail\n"),
        (
            "cat <<X; { echo a; }; cat <<B\nbodyX\nX\nbodyB\nB",
            "bodyX\na\nbodyB\n",
        ),
        (
            "cat <<X; { echo a; }; cat <<B; echo t\nbodyX\nX\nbodyB\nB",
            "bodyX\na\nbodyB\nt\n",
        ),
        (
            "cat <<X; { echo a; }; { echo b; }; cat <<B\nbodyX\nX\nbodyB\nB",
            "bodyX\na\nb\nbodyB\n",
        ),
        (
            "cat <<X; { cat <<T; }; cat <<U\nbodyX\nX\nbodyT\nT\nbodyU\nU",
            "bodyX\nbodyT\nbodyU\n",
        ),
        (
            "cat <<X; { echo a; }; if :; then cat <<B; fi\nbodyX\nX\nbodyB\nB",
            "bodyX\na\nbodyB\n",
        ),
        (
            "cat <<X; { echo a; } > /dev/null; echo t\nbodyX\nX",
            "bodyX\nt\n",
        ),
        (
            "cat <<X; time { echo a; }; cat <<B\nbodyX\nX\nbodyB\nB",
            "bodyX\na\nbodyB\n",
        ),
        (
            "cat <<X; { echo a; }; cat <<-B\nbodyX\nX\n\tbodyB\n\tB",
            "bodyX\na\nbodyB\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
}

/// The same shape with an assignment prefix in front of the `{ … }`: the middle
/// statement's brace is **word data** (bash's rule — the assignment prefix owns
/// the first-word slot), so the `}` closes no open group and task #467's
/// stray-closer preflight refuses the whole input — nothing prints, house rc 1,
/// where bash 5.3.9 exits 2 with its syntax error (measured 2026-11-07). The
/// scan/region machinery of task #332 is not what moves here — only the report;
/// the real-group sibling above (`{ echo a; }` with no prefix) keeps running its
/// bodies unchanged.
#[test]
fn assignment_prefix_before_a_group_makes_the_closer_stray() {
    let (out, err, code) = run("cat <<X; A=1 { echo a; }; cat <<B\nbodyX\nX\nbodyB\nB");
    assert_eq!((out.as_str(), code), ("", 1), "bash rc 2: stderr={err}");
    assert!(err.contains("stray '}' — it closes no open block"), "{err}");
}

/// The statement-level twin of the group-body shape: a here-doc statement
/// **before** the group on the same line, and a statement after the group's own
/// `;`. The group's span ends its statement, and the line's body stream is
/// allocated in operator order, so every operator takes its own region and the
/// trailing statement runs. Master dropped it (the group's resume was floored
/// with the pre-block region end, landing the scan inside the region); task
/// **#332** fixed it — the bash value `bodyX`, `bodyT`, `t` rc 0, measured.
#[test]
fn group_body_heredoc_behind_a_statement_keeps_the_trailing_statement() {
    let (out, _err, code) = run("cat <<X; { cat <<T; }; echo t\nbodyX\nX\nbodyT\nT");
    assert_eq!(
        (out.as_str(), code),
        ("bodyX\nbodyT\nt\n", 0),
        "bash prints bodyX, bodyT and t at rc 0 (task #332)"
    );
}

/// Measured divergences of the group-body shape that stay with their owners:
///
/// * the **tail** `{ …; } <<EOF` is parity now (task **#187**): the tail's here-doc arm
///   takes the operator, and its line's claim reaches it through the reconstructed text,
///   so `{ cat <<T; } <<EOF` prints the body its **inner** operator claimed (`body` for
///   `T`) at rc 0, as bash does; the global per-line order is what makes the two claims
///   provably distinct. The matrix is `tests/group.rs`.
/// * the **EOF-starved** stream is parity now (task **#364**): the delimiter
///   line never arrives, the claim covers the body, and both shells print it at
///   rc 0 with the end-of-file warning (fdshell's wording).
/// * the delimiter word shaped like a brace (`{ cat <<}; }`): bash parity since
///   task **#432** — a delimiter word is here-doc structure, so the shared closer
///   walk does not score it and the group's `}` is its real closer; the delimiter
///   line never arrives, so the end-of-file warning row's wording rule applies
///   (fdshell's own wording). The family's matrix is
///   `a_brace_shaped_delimiter_word_of_a_group_body_is_structure`.
/// * the **multi-line** group with a `;`-terminated inner heredoc: bash rejects
///   the syntax at rc 2, fdshell reports the group missing its closing brace at
///   rc 1 (the rc-1-vs-2 family — the `}` sits inside the claimed region).
/// * the group as a **pipeline stage** is parity now (task **#186**): the group runs
///   in the stage's fork and its body's here-doc feeds it, so `cat <<T; } | cat`
///   prints `body` at rc 0 as bash does. The family's pipeline pins are
///   `tests/group.rs::the_group_runs_as_a_pipeline_stage`.
/// * the **subshell** behind the group is parity now (task **#316**): its body's
///   `<<B` claims the line's **second** region, so
///   `cat <<X; { echo a; }; ( cat <<B )` prints `bodyX`, `a`, `bodyB` at rc 0
///   as bash does.
///
/// The **`#`-terminated trailing statement** of the group's line, which this
/// test's earlier revision pinned as **#333**'s, is parity now: a `#` ends the
/// physical line, so the line's runs are flushed **on** it with its own body
/// regions. `cat <<X; { echo a; }; cat <<B # note` prints `bodyX`, `a`, `bodyB`
/// and `cat <<X; { echo a; }; echo t # note` prints `bodyX`, `a`, `t`, both at
/// rc 0 as bash does; both are pinned in
/// `a_comment_terminated_line_owns_its_body_stream`.
#[test]
fn group_body_heredoc_divergences_keep_their_owners() {
    // The starved-stream row is parity now (task #364): bash prints `body`
    // with its end-of-file warning at rc 0, fdshell matches (measured
    // 2026-10-29).
    let (out, err, code) = run("{ cat <<T; }\nbody");
    assert_eq!((out.as_str(), code), ("body\n", 0), "bash agrees");
    assert!(err.contains("delimited by end-of-file"), "stderr={err:?}");
    // The brace-shaped delimiter word is parity since task #432: bash prints `x`
    // with its end-of-file warning at rc 0, fdshell matches (fdshell's wording).
    let (out, err, code) = run("{ cat <<}; }\nx");
    assert_eq!((out.as_str(), code), ("x\n", 0), "bash agrees");
    assert!(err.contains("delimited by end-of-file"), "stderr={err:?}");
    // The group as a pipeline stage is parity since task #186: the group runs in the
    // stage's fork, and the here-doc its own text claimed feeds it — bash's `body`
    // at rc 0 (measured 2026-12-08).
    let (out, _err, code) = run("{ cat <<T; } | cat\nbody\nT");
    assert_eq!((out.as_str(), code), ("body\n", 0), "bash agrees");
    // The tail shape is parity since task #187: bash prints `body` at rc 0 (measured
    // 2026-12-08) — the body its inner `<<T` claimed, because the tail's own operator
    // takes the line's **second** region.
    let (out, _err, code) = run("{ cat <<T; } <<EOF\nbody\nT\nEOF");
    assert_eq!((out.as_str(), code), ("body\n", 0), "bash agrees");
    // The subshell in the statement list is parity since task #316: its body's
    // `<<B` claims the line's **second** region, so the three bodies print in
    // order at rc 0 (bash measured 2026-12-12).
    let (out, _err, code) = run("cat <<X; { echo a; }; ( cat <<B )\nbodyX\nX\nbodyB\nB");
    assert_eq!(
        (out.as_str(), code),
        ("bodyX\na\nbodyB\n", 0),
        "bash agrees"
    );
    let (_out, err, code) = run("{ echo a\ncat <<T;\n}\nbody\nT");
    assert_eq!(code, 1, "stderr={err}");
    assert!(
        err.contains("group is missing a closing brace"),
        "stderr={err}"
    );
}

// ── A brace-shaped delimiter word, at both granularities (task #432) ─────────
//
// The group matrix sits at the end of the group family above, the definer's matrix
// inside the `;`-terminated family below: both builders whose closer is a brace word
// read the same rule (LESSONS: "A brace-shaped here-doc delimiter word is
// structure").

/// The group's half of the rule that a here-doc **delimiter word** is here-doc
/// structure, not brace syntax: a `}`-shaped operand does not close the group and a
/// `{`-shaped one does not open it, at both spellings — glued (`<<}`, `<<{`) and
/// bare (`<< }`, `<< {`) — so the group runs with its real closer and every row is
/// bash parity (measured 2026-11-06). The rows whose delimiter line never arrives
/// (the `;`-terminated ones) print the body through the end-of-file claim with
/// fdshell's own wording (task #364). The definer's matrix is
/// `a_brace_shaped_delimiter_word_of_a_function_body_is_structure`, the byte-scan
/// pins are in `brace/tests.rs`, and the walk gate — the shared one the rule belongs
/// in — is `parse/semi/closing/tests.rs::a_heredoc_structure_word_never_scores`
/// (LESSONS: "A brace-shaped here-doc delimiter word is structure").
///
/// The **control** is an ordinary brace **argument** word, which stays brace syntax:
/// braces are ungated by the place rule (LESSONS: "One clause rule, three scorers"),
/// the gate covers structure positions only, so the group still closes at an argument
/// `}` and the closer rule answers for it — the accepted divergence
/// `tests/group.rs::malformed_groups_are_parse_errors` pins that message.
#[test]
fn a_brace_shaped_delimiter_word_of_a_group_body_is_structure() {
    for (script, want, warns) in [
        ("{ cat <<}\nx\n}\n}\necho tail", "x\ntail\n", false),
        ("{ cat <<}; }\nx\necho tail", "x\necho tail\n", true),
        ("{ cat <<{\nx\n{\n}\necho tail", "x\ntail\n", false),
        ("{ cat << }; }\nx\necho tail", "x\necho tail\n", true),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
        if warns {
            assert!(
                err.contains("delimited by end-of-file"),
                "{script}: stderr={err}"
            );
        } else {
            assert_eq!(err.as_str(), "", "{script}");
        }
    }
    // The control protects the parity pinned by
    // `tests/group.rs::literal_brace_argument_in_a_block_body`: an ordinary brace
    // **argument** word must keep scoring, so the gate covers structure positions
    // only and the group still closes at an argument `}`. This script's own bash
    // answer is rc 2 (syntax error, no output), so fdshell's rc 1 (the
    // `expected ';' before '}'` message pinned by
    // `tests/group.rs::malformed_groups_are_parse_errors`) is what the gate must
    // leave untouched — there is no structure position here.
    let (out, _err, code) = run("{ echo }\nx\necho tail");
    assert_eq!(
        (out.as_str(), code),
        ("", 1),
        "an ordinary argument brace word keeps scoring (gate is structure positions only)"
    );
}

// ── A `;`-terminated here-doc in a function-definition body (task #305) ──────
// The definer's own operators claim their regions of the line's body stream
// (`segment/block/claim.rs`, append mode) and the stored body carries them
// (`parse/part_text`), so the definition parses and every **call** prints the
// captured content — bash reaches the same by parsing the input once. Every
// expectation below was measured against bash 5.3.9 (`bash -c`) and
// `target/debug/fdshell`; rows named "divergence" reference their owner.

/// The definer-body here-doc prints on the first call and on every later one,
/// and the definition may end the line it is written on (the call on a later
/// line sees the same capture).
#[test]
fn heredoc_of_a_terminated_function_body_line_prints_on_every_call() {
    for (script, want) in [
        ("f() { cat <<E; }; f\nbody\nE", "body\n"),
        ("f() { cat <<E; }; f; f\nbody\nE", "body\nbody\n"),
        ("f() { cat <<E; }; f; f; f\nbody\nE", "body\nbody\nbody\n"),
        ("f() { cat <<E; }\nbody\nE\nf", "body\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
}

/// The here-doc does not swallow the rest of the def body, the trailing runs of
/// the defining line, or the status of the call.
#[test]
fn heredoc_of_a_terminated_function_body_line_keeps_the_rest_of_the_body() {
    for (script, want) in [
        ("f() { cat <<E; echo z; }; f\nbody\nE", "body\nz\n"),
        (
            "f() { cat <<E; }; f; echo tail\nbody\nE\necho after",
            "body\ntail\nafter\n",
        ),
        ("f() { cat <<E; }; f; echo rc=$?\nbody\nE", "body\nrc=0\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
}

/// The `&&` twin: the definer's `{` is a group opener for the cond layer (task
/// #354), so the body's `&&` never splits the definition, and the chain runs on
/// every call.
#[test]
fn and_twin_of_a_terminated_function_body_heredoc_runs_the_chain() {
    for (script, want) in [
        ("f() { cat <<E && echo b; }; f\nbody\nE", "body\nb\n"),
        (
            "f() { cat <<E && echo b; }; f; f\nbody\nE",
            "body\nb\nbody\nb\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
}

/// Two operators in one def body take their regions in **operator order**, and
/// two definers on one line share the line's stream the same way. The
/// multi-line form of the `function` keyword stays verbatim (extension mode).
#[test]
fn two_terminated_function_body_heredocs_take_their_regions_in_operator_order() {
    for (script, want) in [
        ("f() { cat <<E; cat <<F; }; f\none\nE\ntwo\nF", "one\ntwo\n"),
        (
            "f() { cat <<E; }; f; g() { cat <<F; }; g\none\nE\ntwo\nF",
            "one\ntwo\n",
        ),
        ("function f { cat <<EOF\nhi\nEOF\n}; f", "hi\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
}

/// The definer's own region sits in the **same** line stream as a pre-block and
/// a trailing statement's regions: each operator takes its own region, in the
/// global order (the family task #240 pins at the scan level).
#[test]
fn function_body_heredoc_shares_the_line_stream_with_its_neighbours() {
    for (script, want) in [
        (
            "cat <<X; f() { cat <<E; }; f\nbodyX\nX\nbodyE\nE",
            "bodyX\nbodyE\n",
        ),
        (
            "f() { cat <<E; }; cat <<G; f\nbodyE\nE\nbodyG\nG",
            "bodyG\nbodyE\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
}

/// A region's **lines are data**, never commands: `b && y`, a closer-shaped
/// `}`, a keyword word, an opener, a `;`, a definer, a blank line, and an empty
/// body (the first line is the delimiter) all print verbatim. The body region's
/// words are blanked by the tokenizer (task #266), so none of them reaches the
/// parser as a word.
#[test]
fn region_lines_of_a_function_body_heredoc_are_data() {
    for (script, want) in [
        ("f() { cat <<E; }; f\nb && y\nE", "b && y\n"),
        ("f() { cat <<E; }; f\n}\nE", "}\n"),
        ("f() { cat <<E; }; f\ndone\nE", "done\n"),
        ("f() { cat <<E; }; f\n{\nE", "{\n"),
        ("f() { cat <<E; }; f\n;\nE", ";\n"),
        ("f() { cat <<E; }; f\ng() { h; }\nE", "g() { h; }\n"),
        ("f() { cat <<E; }; f\n\nE", "\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
    // An empty body: the delimiter line is the first line, so nothing prints and
    // the **next** line runs as a command. bash: rc 127, `E: command not found`;
    // fdshell reports a command-not-found as rc 1 (measured on master for a bare
    // `E`), so the row pins the output and the empty body, not bash's code.
    let (out, _err, code) = run("f() { cat <<E; }; f\nE\nE");
    assert_eq!(
        (out.as_str(), code),
        ("", 1),
        "empty body: bash prints nothing, rc 127"
    );
}

/// A definition written inside a keyword-block arm, a `case` clause, or behind
/// a statement on the same line: the arm text is rebuilt with its regions
/// (`parse/part_text` runs at the arm granularity too), the definition lands in
/// the shell, and the call outside the block prints the body. A trailing block
/// on the defining line must not re-scan the definition's regions (the line's
/// floor, pinned at the scan level by
/// `segment/tests.rs::scan_trailing_block_after_a_function_heredoc_keeps_the_line_floor`).
#[test]
fn function_body_heredoc_defined_inside_a_block_arm_prints_at_the_call() {
    for (script, want) in [
        ("if :; then f() { cat <<E; }; fi\nbody\nE\nf", "body\n"),
        ("case x in x) f() { cat <<E; };; esac\nbody\nE\nf", "body\n"),
        (
            "while :; do f() { cat <<E; }; break; done\nbody\nE\nf",
            "body\n",
        ),
        ("f() { cat <<E; }; case x in x) f;; esac\nbody\nE", "body\n"),
        ("f() { cat <<E; }; if :; then f; fi\nbody\nE", "body\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
}

/// A definition nested in a definition: the inner def body is text at definition
/// time, so its own region rides along to the call (task #302's def-site rule).
#[test]
fn nested_function_definitions_capture_their_body_heredoc() {
    let (out, err, code) = run("f() { g() { cat <<E; }; g; }; f\nbody\nE");
    assert_eq!((out.as_str(), code), ("body\n", 0), "stderr={err}");
}

/// A `{ …; }` group written **behind** a block whose here-doc region the line
/// carries, with a statement after the group's own `;`: the group's span ends
/// its **statement**, not the physical line, so it keeps its own resume and the
/// trailing statement runs (`Book::rewind`'s `line_ends` rule, task #305). The
/// group's **own** body claim landed with task **#315**
/// (`heredoc_in_a_single_line_group_body_prints_its_region`); the
/// pre-block-statement row below (`cat <<E; { :; }; echo t`) is the drop task
/// **#332** closed — master printed `body` alone, because the group's resume was
/// floored with the pre-block region end and the scan landed inside the region.
#[test]
fn heredoc_block_then_group_then_statement_on_one_line() {
    for (script, want) in [
        (
            "if :; then cat <<E; fi; { :; }; echo t\nbody\nE",
            "body\nt\n",
        ),
        ("f() { cat <<E; }; { :; }; echo t\nbody\nE", "t\n"),
        (
            "if :; then cat <<E; fi; { :; } && echo t\nbody\nE",
            "body\nt\n",
        ),
        ("if :; then cat <<E; fi; { :; }\nbody\nE", "body\n"),
        (
            "{ :; }; if :; then cat <<E; fi; echo t\nbody\nE",
            "body\nt\n",
        ),
        ("cat <<E; { :; }; echo t\nbody\nE", "body\nt\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
}

/// The delimiter forms ride along unchanged: quoted, space-bearing, `<<-`, and
/// the `function` keyword definer.
#[test]
fn function_body_heredoc_delimiter_forms() {
    for (script, want) in [
        ("f() { cat <<'E'; }; f\n$HOME\nE", "$HOME\n"),
        ("f() { cat <<\"a b\"; }; f\nbody\na b", "body\n"),
        ("f() { cat <<-E; }; f\n\tbody\n\tE", "body\n"),
        ("function f { cat <<E; }; f\nbody\nE", "body\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
}

/// The io-number form (task #276) in a def body: the region feeds fd 3, so
/// stdout stays empty — bash's row exactly.
#[test]
fn numbered_heredoc_in_a_function_body_feeds_the_descriptor() {
    let (out, err, code) = run("f() { cat 3<<T; }; f\nbodyT\nT");
    assert_eq!((out.as_str(), code), ("", 0), "stderr={err}");
}

/// Calls in a loop, behind a redirect, in a pipeline inside the body, and an
/// empty body: every call re-runs the **captured** text.
#[test]
fn function_body_heredoc_calls_in_a_loop_and_with_redirects() {
    for (script, want) in [
        ("f() { cat <<E; }; f > /dev/null; f\nbody\nE", "body\n"),
        ("f() { cat <<E | wc -l; }; f\na\nb\nE", "2\n"),
        ("f() { cat <<E; }; f\nE\necho tail", "tail\n"),
        ("f() { cat <<E; }; f\nbody\nE\necho tail", "body\ntail\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
}

/// Measured divergences that stay with their owners, and the loop row that is
/// **parity** now:
///
/// * the loop row is bash parity since task **#164**: the body runs twice, the
///   condition `[ $i != 2 ]` that ends the loop is only the test, and the loop
///   reports its body's last command — the `i=$((i+1))` assignment, so rc 0.
/// * the incomplete stream is parity now (task **#364**): the delimiter line
///   never arrives, the claim covers the body, and both shells print it at rc 0
///   with the end-of-file warning (fdshell's wording).
/// * the unclosed definer keeps its missing-closer message (task #277's
///   contract), and the group body row stays with **#315**.
#[test]
fn function_body_heredoc_of_an_incomplete_line_stream_is_a_divergence() {
    let (out, _err, code) =
        run("f() { cat <<E; }; i=0; while [ $i != 2 ]; do f; i=$((i+1)); done\nbody\nE");
    assert_eq!(
        (out.as_str(), code),
        ("body\nbody\n", 0),
        "bash prints the same twice at rc 0 (task #164's rule)"
    );
    // The single-call starved row is parity now (task #364): bash prints the
    // body with its end-of-file warning at rc 0, fdshell matches (measured
    // 2026-10-29).
    let (out, err, code) = run("f() { cat <<E; }; f\nbody");
    assert_eq!((out.as_str(), code), ("body\n", 0), "bash agrees");
    assert!(err.contains("delimited by end-of-file"), "stderr={err:?}");
    // The unclosed definer keeps its missing-closer message (task #277's
    // contract): fdshell rc 1; bash warns and stops at its rc 2 syntax error.
    let (_out, err, code) = run("f() { cat <<E;");
    assert_eq!(code, 1, "bash: warning + syntax error rc 2");
    assert!(err.contains("is missing its closing '}'"), "stderr={err}");
}

/// The shapes the definer claim does **not** reach, pinned with their owners so
/// the next reader does not half-fix them:
///
/// * a def-prefix redirection (`f() <<E { … }`) is **closed** by task **#433**: the
///   parse dispatch reports the operator word at rc 1 and makes no definition, so
///   the row this test used to pin as measured — `f() <<E { cat <<G; }` plus bodies,
///   the def body's own region printing at rc 0 where bash rejects the syntax at
///   rc 2 — is pinned in
///   `tests/function_keyword.rs::a_redirection_before_the_opening_brace_is_a_parse_error`
///   (#180 keeps the accepted *trailing* form).
///
/// The **brace-shaped delimiter word** (`f() { cat <<}; }; f`) — this test's
/// original divergence — is bash parity since task **#432**: a delimiter word is
/// here-doc structure, so the closer search does not score it, the definition
/// parses, and the call prints `x`; the delimiter line never arrives, so the
/// end-of-file warning row's wording rule applies (fdshell's own wording).
/// The other member of the family — a function in a pipeline stage
/// (`f() { cat <<E; }; f | cat`) — is **closed** by task **#481**: the definition
/// claims the region exactly as the plain-shape rows above do, and the stage fork
/// now runs the function, so that row is bash parity too.
#[test]
fn function_body_heredoc_shapes_that_stay_divergent() {
    // Parity since task #432 (the matrix of the whole family is
    // `a_brace_shaped_delimiter_word_of_a_function_body_is_structure`).
    let (out, err, code) = run("f() { cat <<}; }; f\nx");
    assert_eq!((out.as_str(), code), ("x\n", 0), "bash agrees");
    assert!(err.contains("delimited by end-of-file"), "stderr={err:?}");
    let (out, _err, code) = run("f() { cat <<E; }; f | cat\nbody\nE");
    assert_eq!(
        (out.as_str(), code),
        ("body\n", 0),
        "bash prints body at rc 0 — parity since task #481"
    );
}

/// A here-doc **delimiter word** is here-doc structure, so a brace-shaped one is
/// not brace syntax for the definer: a `}`-shaped operand does not close the
/// definition and a `{`-shaped one does not open it, at both spellings — glued
/// (`<<}`, `<<{`) and bare (`<< }`, `<< {`) — and the rows that differ only in the
/// operand's shape are the detector (LESSONS: "A brace-shaped here-doc delimiter
/// word is structure"). Every row is bash parity (measured 2026-11-06): the shape
/// whose delimiter line arrives prints the body line silently, the `;`-terminated
/// shape prints it with the end-of-file warning (fdshell's own wording, task #364).
/// The control is the ordinary delimiter `E`; the four keyword-block rows are the
/// boundary — their closers are gated keyword words, so a delimiter word is an
/// argument there and this rule reaches nothing. The byte-scan and walk-level pins
/// of the same rule are `brace/tests.rs::a_glued_operator_word_moves_no_brace_depth`
/// and `parse/semi/closing/tests.rs::a_heredoc_structure_word_never_scores`; the
/// group's matrix is `a_brace_shaped_delimiter_word_of_a_group_body_is_structure`.
///
/// The last row is the **definer's move to the shared walk**: inside a def span
/// whose real closer is followed by a `}`-shaped **structure** word (a here-doc
/// terminator word past the closer), "last `}` word" (the pre-move `rposition`)
/// and "first word that empties the pairing" (the walk) are *different* words, so
/// the row is the detector that the move is load-bearing — reverting it closes the
/// definition on the terminator word and the body's `}` runs as a stray command
/// (rc 1). Every other row here has the closer as its last `}` word and cannot
/// tell the two searches apart (LESSONS: "one rule at every granularity").
#[test]
fn a_brace_shaped_delimiter_word_of_a_function_body_is_structure() {
    for (script, want, warns) in [
        ("f() { cat <<}\nx\n}\n}\nf", "x\n", false),
        ("f() { cat <<}; }; f\nx", "x\n", true),
        ("f() { cat <<{\nx\n{\n}\nf", "x\n", false),
        ("f() { cat <<{; }; f\nx", "x\n", true),
        ("f() { cat << }\nx\n}\n}\nf", "x\n", false),
        ("f() { cat << }; }; f\nx", "x\n", true),
        ("f() { cat << {\nx\n{\n}\nf", "x\n", false),
        ("f() { cat << {; }; f\nx", "x\n", true),
        ("f() { cat <<E\nx\nE\n}\nf", "x\n", false),
        ("if cat <<}; then echo t; fi\n}", "t\n", false),
        ("while cat <<}; do echo t; break; done\n}", "t\n", false),
        ("case x in y) cat <<};; esac\n}", "", false),
        ("if cat << }; then echo t; fi\n}", "t\n", false),
        // The definer's move to the walk: a terminator word past the closer, so
        // "last `}` word" and "first word that empties the pairing" differ here.
        ("f() { cat <<}; echo body; }\n}\nf", "body\n", false),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
        if warns {
            assert!(
                err.contains("delimited by end-of-file"),
                "{script}: stderr={err}"
            );
        } else {
            assert_eq!(err.as_str(), "", "{script}");
        }
    }
}

/// A script file whose last delimiter line has **no trailing newline**: the
/// region bytes are byte-exact (`scan/heredoc/full.rs::region_bytes`), so the
/// body is captured and printed exactly as with `-c`.
#[test]
fn function_body_heredoc_at_end_of_input_without_a_trailing_newline() {
    // The script lives inside a guarded scratch dir, so the dir's `Drop` owns
    // the file on every path (LESSONS: "pid + counter is collision-free only
    // if").
    let dir = scratch("it-heredoc-305");
    let path = dir.join("s.sh");
    std::fs::write(&path, "f() { cat <<E; }; f\nbody\nE").unwrap();
    let output = Command::new(BIN)
        .arg(&path)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    let stdout = str::from_utf8(&output.stdout).unwrap().to_string();
    let stderr = str::from_utf8(&output.stderr).unwrap().to_string();
    assert_eq!(
        (stdout.as_str(), output.status.code().unwrap_or(-1)),
        ("body\n", 0),
        "stderr={stderr}"
    );
}

// ── The io-number form: `[N]<<word` (task #276) ──────────────────────────────
// Every expectation below was measured against bash 5.3.9 (`bash -c`) and
// `target/debug/fdshell`; the rows named "divergence" are documented in
// POSIX_COMPATIBILITY.md and reference the task that owns the gap.

#[test]
fn numbered_heredoc_delivers_body_to_the_descriptor() {
    // bash: `hello`, rc 0 — the body is fd 3's input, stdin stays untouched.
    let (out, _err, code) = run("exec 3<<T\nhello\nT\ncat <&3");
    assert_eq!(code, 0);
    assert_eq!(out, "hello\n");
}

#[test]
fn numbered_heredoc_zero_target_feeds_stdin() {
    let (out, _err, code) = run("cat 0<<T\nbody\nT");
    assert_eq!(code, 0);
    assert_eq!(out, "body\n");
}

#[test]
fn numbered_heredoc_leaves_stdin_untouched() {
    let (out, _err, code) = run("cat 3<<T\nbody\nT");
    assert_eq!(code, 0);
    assert_eq!(out, "");
}

#[test]
fn numbered_heredoc_quoted_delimiter_is_literal() {
    let (out, _err, code) = run("X=zzz; exec 3<<'Q'\n$X\nQ\ncat <&3");
    assert_eq!(code, 0);
    assert_eq!(out, "$X\n");
}

#[test]
fn numbered_heredoc_dash_form_strips_leading_tabs() {
    let (out, _err, code) = run("exec 3<<-T\n\thello\n\tT\ncat <&3");
    assert_eq!(code, 0);
    assert_eq!(out, "hello\n");
}

#[test]
fn numbered_heredoc_bare_form_takes_the_next_word() {
    // `3<< T`: the delimiter is the next word, so the body starts on the
    // following line and the operator line's tail is not its body.
    let (out, _err, code) = run("exec 3<< T\nbare\nT\ncat <&3");
    assert_eq!(code, 0);
    assert_eq!(out, "bare\n");
}

#[test]
fn numbered_heredoc_targets_are_independent() {
    let (out, _err, code) = run("exec 3<<T\nfirst\nT\nexec 4<<U\nsecond\nU\ncat <&3\ncat <&4");
    assert_eq!(code, 0);
    assert_eq!(out, "first\nsecond\n");
}

#[test]
fn numbered_heredoc_dup_of_the_target_keeps_the_body() {
    // The body's source descriptor is allocated above every export target, so
    // `3<&3` (a dup onto the target itself) cannot truncate what fd 3 holds.
    let (out, _err, code) = run("exec 3<<T\nhello\nT\nexec 3<&3\ncat <&3");
    assert_eq!(code, 0);
    assert_eq!(out, "hello\n");
}

#[test]
fn numbered_heredoc_in_a_block_targets_the_descriptor() {
    let (out, _err, code) = run("if true; then exec 3<<T; fi\nbody\nT\ncat <&3");
    assert_eq!(code, 0);
    assert_eq!(out, "body\n");
}

/// The io-number form composes with the multi-line positions the region
/// machinery of #138/#238 established: a single-line block body, a block
/// **condition**, and the `for`/`case` bodies. Each body line there is a
/// command name, so `rc == 0` is the assertion that the line's operator
/// claimed its body region and the body never ran as statements; the `exec`
/// twins show the body lands on fd 3 in the same positions. Measured against
/// bash 5.3.9 (`if` condition row: `t`; the rest: empty stdout).
#[test]
fn numbered_heredoc_composes_with_the_block_condition_and_loop_positions() {
    for (script, want) in [
        ("if true; then cat 3<<T; fi\nnotacmd\nT", ""),
        ("if cat 3<<T; then echo t; fi\nnotacmd\nT", "t\n"),
        ("for x in a; do cat 3<<T; done\nnotacmd\nT", ""),
        ("case a in a) cat 3<<T;; esac\nnotacmd\nT", ""),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            (want, 0),
            "script={script:?} err={err}"
        );
    }
    for script in [
        "for x in a; do exec 3<<T; done\nbody\nT\ncat <&3",
        "case a in a) exec 3<<T;; esac\nbody\nT\ncat <&3",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            ("body\n", 0),
            "script={script:?} err={err}"
        );
    }
}

#[test]
fn numbered_heredoc_is_not_a_path_open() {
    // The old defect opened the path `<T` (`failed to open redirection path`);
    // the `<<` operator never reaches the path rule.
    let (out, err, code) = run("echo a 3<<T\nbody\nT");
    assert_eq!(code, 0);
    assert_eq!(out, "a\n");
    assert!(!err.contains("redirection path"), "{err}");
}

#[test]
fn numbered_heredoc_word_is_not_an_argument() {
    // `3<<T` is an operator, not a word: only `x` reaches the child.
    let (out, _err, code) = run("echo x 3<<T\nbody\nT");
    assert_eq!(code, 0);
    assert_eq!(out, "x\n");
}

#[test]
fn numbered_heredoc_body_lines_are_not_executed() {
    let (out, _err, code) = run("cat 3<<T\nbody\nT\necho after");
    assert_eq!(code, 0);
    assert_eq!(out, "after\n");
}

#[test]
fn numbered_heredoc_in_a_pipeline_and_cond_list() {
    let (out, _err, code) = run("cat 3<<T | wc -c\nbody\nT");
    assert_eq!(code, 0);
    assert_eq!(out, "0\n");
    let (out, _err, code) = run("cat 3<<T && echo yes\nbody\nT");
    assert_eq!(code, 0);
    assert_eq!(out, "yes\n");
}

/// A stage's share of the body regions is `count` long and the walk advances
/// by that count, so a stage with **two** operators leaves the next stage's
/// own body: `wc -c` counts `ccc\n` = 4, bash-identical (a walk that multiplies
/// instead of adds hands stage 2 `aaaa\n` = 5; the unit twin is
/// `test_heredoc_pipeline_spec_window_advances_by_operator_count`).
#[test]
fn heredoc_pipeline_spec_window_survives_a_two_operator_stage() {
    let (out, _err, code) = run("cat <<A <<B | wc -c <<C\naaaa\nA\nbb\nB\nccc\nC");
    assert_eq!(code, 0);
    assert_eq!(out, "4\n");
}

/// The **plain** two-stage shape: each stage carries one `<<`, and each reads
/// its own body — `cat <<A | cat <<B` prints `y`, bash 5.3 identical. A spec
/// walk that does not advance by the stage's operator count hands stage 2 the
/// first body and prints `x` (the `*=`/`-=` mutants of
/// `safe/fdshell/src/parse/pipeline/stage.rs:77`). Unit twin
/// `test_heredoc_pipeline_two_stages_keep_their_own_bodies`.
#[test]
fn heredoc_pipeline_stages_each_read_their_own_body() {
    let (out, err, code) = run("cat <<A | cat <<B\nx\nA\ny\nB");
    assert_eq!(code, 0);
    assert_eq!(out, "y\n");
    assert!(err.is_empty(), "stderr: {err:?}");
}

/// A `#` comment at word-start index 1 on the run's first **line**, its
/// newline the very next byte (`i = 1`, `p = 1`): the skip lands on
/// `i + p + 1 = 3`, the first byte of the next line, and that line's operator
/// is still found — prints `b`, rc 0, bash-identical. This row pins the
/// comment skip at `i > 0, p > 0`, the shape the index-0 rows do not cover; it
/// kills no comment mutant (`p >= 1` always, so the multiplied `i * p + 1`
/// lands on the newline at 2 and the extra iteration consumes it
/// state-neutrally — LESSONS; the mutants are killed by the index-0 rows).
/// Unit twin
/// `comment_at_index_one_with_next_line_newline_resumes_the_scan`.
#[test]
fn comment_line_at_a_run_start_leaves_the_next_line_operator() {
    let (out, _err, code) = run(" #\ncat <<A\nb\nA");
    assert_eq!(code, 0);
    assert_eq!(out, "b\n");
}

/// A digit run *inside a quoted word* is word data: `cat x" 3<<T"` passes the
/// whole word to `cat` (rc 1) and the body lines run as statements. The
/// quoted span has a space at index 4 — a raw-byte word start **inside** the
/// token — and the token-level rule must reject a prefix that does not begin
/// the span, or the token count claims an operator the byte scan never sees
/// (the count-agreement rule, LESSONS).
#[test]
fn numbered_heredoc_shape_inside_a_quoted_word_is_word_data() {
    for script in [
        "cat x\" 3<<T\"\nbody\nT",
        "cat \" 3<<T\"\nbody\nT",
        "cat x' 3<<T'\nbody\nT",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "script={script:?} err={err}");
        assert_eq!(out, "", "script={script:?}");
        // The whole word reaches `cat`; no here-doc, no fd-3 operator.
        assert!(err.contains("No such file"), "script={script:?} err={err}");
        assert!(!err.contains("valid descriptor number"), "{err}");
        // The body lines are statements, not a consumed here-doc body.
        assert!(
            err.contains("\"body\" not found"),
            "script={script:?} err={err}"
        );
    }
}

/// The `N<<word` rule reads raw bytes, so a prefix that is quoted, escaped or
/// glued to a longer word is word data: the token reaches the child as one
/// argument and there is no here-doc. bash agrees the io-number must be an
/// unquoted word of digits, and the rc is the shell-wide 1 these rows assert —
/// bash's own rc depends on how *it* parses the glued word: the two quoted
/// glue rows keep it one word, so their follow-on lines run as commands and
/// report `command not found` at 127, while the rest answer `cat`'s own 1.
/// The `cat 3<<<str` row that used to sit in this list is gone: task #312 made
/// it a here-string on fd 3, and the here-string family pins that shape (and
/// its own word-data rows) in `tests/herestring.rs`.
#[test]
fn numbered_heredoc_prefixes_that_are_not_digits_are_word_data() {
    for (script, needle) in [
        ("cat x<<T\nbody\nT", "cat: 'x<<T'"),
        ("cat x3<<T\nbody\nT", "cat: 'x3<<T'"),
        ("cat -3<<T\nbody\nT", "cat: invalid option"),
        ("cat \"3\"<<T\nbody\nT", "cat: '3<<T'"),
        ("cat 3\"<<\"T\nbody\nT", "cat: '3<<T'"),
        ("cat 3'<<'T\nbody\nT", "cat: '3<<T'"),
        ("cat \\3<<T\nbody\nT", "cat: '3<<T'"),
        ("FD=3; cat $FD<<T\nbody\nT", "cat: '3<<T'"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 1, "script={script:?} err={err}");
        assert_eq!(out, "", "script={script:?}");
        // The word reaches the child as an argument: no here-doc, no path
        // open of `<T`, no descriptor-number report.
        assert!(err.contains(needle), "script={script:?} err={err}");
        assert!(!err.contains("redirection path"), "script={script:?}");
        assert!(
            !err.contains("valid descriptor number"),
            "script={script:?}"
        );
    }
}

/// A digit run that is not a descriptor number is a parse error naming the
/// prefix — fdshell's io-number rule is the `N>file` fd rule, where bash
/// treats the whole word as a command argument (`cat: 999…: No such file`).
#[test]
fn numbered_heredoc_rejects_an_io_number_that_is_not_a_descriptor() {
    let (out, err, code) = run("cat 99999999999999999999999<<T\nb\nT");
    assert_eq!(code, 1);
    assert_eq!(out, "");
    assert!(err.contains("is not a valid descriptor number"), "{err}");
}

/// The largest `i32` fd number is accepted by the rule and rejected when the
/// descriptor is opened (`cat: 2147483647: Bad file descriptor` in bash).
#[test]
fn numbered_heredoc_largest_io_number_is_reported_at_open() {
    let (out, err, code) = run("cat 2147483647<<T\nb\nT");
    assert_eq!(code, 1);
    assert_eq!(out, "");
    assert!(
        err.contains("file descriptor number is out of range"),
        "{err}"
    );
}

/// Divergences pinned as measured, each owned by the task named in its comment.
#[test]
fn numbered_heredoc_known_divergences() {
    // A `<<` at the run start is word 0 of a redirections-only statement
    // (task #345): fd 3 gets the body, no command runs, rc 0 — **parity** with
    // bash, where the row used to be fdshell's command lookup (rc 1) because
    // the operator rule demanded a preceding token.
    let (out, _err, code) = run("3<<T\nbody\nT");
    assert_eq!(code, 0);
    assert_eq!(out, "");

    // A sibling `>&N` dup reads the descriptor the `3<<T` of the **same**
    // command opened: task #178/#183's pre-command-fd gap is closed by
    // resolving a dup against the fds the preceding redirections leave (LESSONS:
    // "POSIX redirect order is observable"). `1>&3` puts the read-only here-doc
    // source on fd 1, so `cat` writes nothing and both shells are silent, rc 0.
    // Run through `run_fd3_closed`: the assertion is that fd 3 is closed *in
    // the parent*, which only holds on a deterministic fd table (an inherited
    // fd 3 — cargo-mutants' jobserver — would make `1>&3` read that fd).
    let (out, err, code) = run_fd3_closed("cat 3<<T 1>&3\nbody\nT");
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "");
    assert_eq!(err, "");

    // Task #363's reported row, the `<&N` direction of that same rule:
    // `cat 3<<T <&3` — the dup reads the descriptor the io-number here-doc of
    // the **same** command opened, so bash prints `body` at rc 0 and so does
    // fdshell (closed by #337; the unit twin is
    // `redirect/resolve/tests.rs::dup_after_a_here_doc_def_reads_that_def_s_body`).
    // `run_fd3_closed` is what makes the row a kill: fd 3 is closed in the
    // parent, so only the command's own def can answer.
    let (out, err, code) = run_fd3_closed("cat 3<<T <&3\nbody\nT");
    assert_eq!((code, out.as_str()), (0, "body\n"), "{err}");
    assert_eq!(err, "");

    // The explicit fd-0 spelling of the same row, and the `-` form whose
    // tab-indented body and terminator are stripped as usual (bash `body`, rc 0).
    for script in ["cat 3<<T 0<&3\nbody\nT", "cat 3<<-T <&3\n\tbody\n\tT"] {
        let (out, err, code) = run_fd3_closed(script);
        assert_eq!(
            (code, out.as_str()),
            (0, "body\n"),
            "script={script:?} {err}"
        );
        assert_eq!(err, "");
    }

    // Written order, now for the **source**: `cat <&3 3<<T` puts the dup first,
    // so its source is the process fd 3 — closed in the parent — and bash
    // reports `bash: line 1: 3: Bad file descriptor` at rc 1. fdshell's chain is
    // its own (STYLE §4), pinned loosely as elsewhere in this file. A resolver
    // that read the whole def set instead of the written prefix would print the
    // body at rc 0 here.
    let (out, err, code) = run_fd3_closed("cat <&3 3<<T\nbody\nT");
    assert_eq!((code, out.as_str()), (1, ""), "{err}");
    assert!(err.contains("fd 3 is not open"), "{err}");

    // An unquoted delimiter's expansion reaches the dup (bash `zzz`, rc 0).
    let (out, err, code) = run_fd3_closed("X=zzz; cat 3<<T <&3\n$X\nT");
    assert_eq!((code, out.as_str()), (0, "zzz\n"), "{err}");
    assert_eq!(err, "");

    // The same-command dup on a redirections-only statement (the #345/#303 shape
    // crossed with this family): nobody reads the body, so both shells are
    // silent at rc 0.
    let (out, err, code) = run_fd3_closed("3<<T <&3\nbody\nT");
    assert_eq!((code, out.as_str()), (0, ""), "{err}");
    assert_eq!(err, "");

    // The precedence pair, with fd 3 opened **inside** the script (the harness's
    // fd table is not deterministic, so these rows never assert the parent's
    // fd). Written order decides both ways: the command's own def wins over the
    // shell's fd when it comes first (`body`), and a dup written first sees the
    // shell's fd instead (`PARENT`) — bash-measured, rc 0. Content, never fd
    // numbers, so #184's fd floor cannot move these rows.
    let dir = scratch("heredoc-same_command_dup");
    std::fs::write(dir.join("parent"), b"PARENT\n").unwrap();
    for (script, want) in [
        ("exec 3<parent; cat 3<<T <&3\nbody\nT", "body\n"),
        ("exec 3<parent; cat <&3 3<<T\nbody\nT", "PARENT\n"),
    ] {
        let (out, err, code) = run(&format!("cd {}; {}", dir.display(), script));
        assert_eq!((code, out.as_str()), (0, want), "script={script:?} {err}");
        assert_eq!(err, "");
    }

    // `( … )` is a subshell since task #316: `cat 3<<T` runs in the forked
    // child, reads the empty stdin, and the body is consumed as the region
    // (bash agrees, rc 0 silent — measured 2026-12-12).
    let (out, err, code) = run("( cat 3<<T )\nbody\nT");
    assert_eq!((code, out.as_str()), (0, ""), "{err}");
    assert_eq!(err, "");
}

/// Task #325: the descriptor a here-document opens is **read-only**, as bash's
/// here-document source is. Its body is a memfd (read/write), so fdshell used to
/// hand the command a writable descriptor and `echo hi >&3` wrote `hi\n` over
/// the body at offset 0, leaving the shared offset at EOF: `cat <&3` printed
/// nothing, silently. Measured against bash 5.3.9 (stdin `/dev/null`, fd 3
/// closed in the start state): the body survives, the write is refused, and the
/// report is `echo: write error: Bad file descriptor` — bash prefixes it with
/// `bash: line N: ` (the documented divergence). The here-string twin is
/// `tests/herestring.rs::here_string_source_refuses_writes_and_keeps_the_body`
/// and the unit twin is
/// `redirect/resolve/tests.rs::here_doc_source_refuses_writes`.
#[test]
fn heredoc_source_refuses_writes_and_keeps_the_body() {
    let (out, err, code) = run_fd3_closed("exec 3<<T\nhi\nT\necho hi >&3; cat <&3");
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err}");
    assert!(
        err.contains("echo: write error: Bad file descriptor"),
        "{err}"
    );
}

/// The mode belongs to the open file description, not to the descriptor, so a
/// `<&N` dup of a here-document source refuses writes exactly as its source
/// does (`exec 4<&3` then `echo hi >&4`, bash-measured: `hi` + the write error).
/// The write-through twin (`> /dev/fd/3` onto this fd) is
/// `tests/redirect.rs::dev_fd_target_on_a_here_body_fd_writes_through_its_backing`.
#[test]
fn heredoc_write_dupe_refuses_writes() {
    let (out, err, code) = run_fd3_closed("exec 3<<T\nhi\nT\nexec 4<&3\necho hi >&4; cat <&4");
    assert_eq!((out.as_str(), code), ("hi\n", 0), "stderr={err}");
    assert!(
        err.contains("echo: write error: Bad file descriptor"),
        "{err}"
    );
}

// --- Task #261: the byte/token `<<`-count residuals of task #185. Four shape
// classes were left diverging by the `seen_word` → `seen_token` fix: an escaped
// or quoted `|` before the operator, an `((`-leading run, an invalid/missing
// delimiter word, and a newline-leading run. Every row below is measured
// against bash 5.3.9 (stdin `/dev/null`); the bash value is in the comment, and
// the shapes bash treats as a syntax error (rc 2) stay in fdshell's rc-1
// families. Nothing here changes the delimiter-validity errors or #185's pins.
// ---

/// An escaped `|` is one word (`x\|` is word content for the tokenizer), so the
/// `<<` behind it is an operator, not a pipeline command word: the run claims
/// its body and the command prints its word. Master counted 0/1 and reported
/// `missing terminating delimiter line 'EOF'`; bash prints the word (rc 0).
#[test]
fn heredoc_escaped_pipe_predecessor_is_a_word_not_a_stage() {
    for (script, want) in [
        ("echo x\\| <<EOF\nbody\nEOF", "x|\n"),
        ("echo \\| <<EOF\nbody\nEOF", "|\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((code, out.as_str()), (0, want), "stderr={err:?}");
        assert_eq!(err, "");
    }
}

/// The quoted twin, measured byte 1 / token 0 on master (the token layer read
/// the *text* of the preceding token, and `"|"`/`'|'` are text `|`): `is_operator`
/// and the pipeline split now read the token's raw span. bash prints the word
/// (rc 0), and so does fdshell.
#[test]
fn heredoc_quoted_pipe_predecessor_is_a_word_not_a_stage() {
    for (script, want) in [
        ("echo \"|\" <<EOF\nbody\nEOF", "|\n"),
        ("echo '|' <<EOF\nbody\nEOF", "|\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((code, out.as_str()), (0, want), "stderr={err:?}");
        assert_eq!(err, "");
    }
}

/// The pipeline twin of the quoted case: a quoted `>` never terminates a word,
/// so the `|` **is** a pipeline pipe and the shape stays in the pipeline family.
/// Task #345 made the second stage a redirections-only command (`<<EOF` is its
/// word 0), so the count is 1 at both levels (pinned in
/// `parse/heredoc/tests.rs::operator_count_pipe_predecessors_agree`), the body
/// is consumed, and the pipeline exits rc 0 — bash 5.3.9's number. The `cat`
/// report is asserted **per write** (`cat:`, `'a>'`, `No such file or
/// directory`): coreutils emits that diagnostic as separate writes, so pinning
/// its concatenation is load-dependent whenever the capture pipe gains a second
/// writer (#486; the family rule of #463 — never pin a multi-write
/// concatenation).
#[test]
fn heredoc_quoted_gt_word_keeps_the_pipeline_split() {
    let (out, err, code) = run("echo \"a>\"| <<EOF\nbody\nEOF");
    // The pipe's reader is the empty stage, whose stdin is the here-doc body,
    // so `echo`'s line goes into the pipe and nobody reads it: silent.
    assert_eq!((code, out.as_str()), (0, ""), "stderr={err:?}");
    // The body is the second stage's stdin, never a command of its own.
    assert!(!err.contains("not found"), "stderr={err:?}");
    let (out, err, code) = run("cat \"a>\"| <<EOF\nbody\nEOF");
    assert_eq!((code, out.as_str()), (0, ""), "stderr={err:?}");
    assert!(err.contains("cat:"), "stderr={err:?}");
    assert!(err.contains("'a>'"), "stderr={err:?}");
    assert!(err.contains("No such file or directory"), "stderr={err:?}");
    assert_eq!(
        err.lines().filter(|l| l.contains("not found")).count(),
        0,
        "only the `cat` report, no body leak: stderr={err:?}"
    );
}

/// The `(( … ))` region stays opaque to the byte scan (its `<<` is counted by
/// the token layer only, and `arith_cmd` intercepts the line before any heredoc
/// allocation). Every shape here is measured byte 0 / token 1 and stays the
/// arithmetic parse error, rc 1 (bash rc 2); the body lines never run.
#[test]
fn heredoc_arith_command_region_stays_opaque_to_the_byte_scan() {
    for script in [
        "(( <<EOF\nbody\nEOF",
        "(( 1 <<EOF\nbody\nEOF",
        "(( x <<EOF\nbody\nEOF",
        "(( x ; cat <<B\nbody\nB",
        "(( x ; cat <<B; fi\nbody\nB",
        "true && (( x ; cat <<B\nbody\nB",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((code, out.as_str()), (1, ""), "script={script:?}");
        assert!(
            err.contains("arithmetic command must be `((expr))` with no trailing words"),
            "stderr={err:?}"
        );
        assert!(
            !err.contains("\"body\" not found"),
            "body must not leak: {err:?}"
        );
    }
}

/// The load-bearing half of the same rule: the `$( … )` and closed `(( … ))`
/// regions are opaque, so their heredocs keep their bodies. Counting the
/// arithmetic `<<` (what `is_operator` counts) would empty the line's region
/// stream and steal `cat <<B`'s body; these are the rc-0 pins that gate it.
/// bash 5.3.9 agrees on every row except the last, where it warns about the
/// inner heredoc and exits 1.
#[test]
fn heredoc_substitution_and_closed_arith_regions_keep_their_bodies() {
    for (script, want) in [
        ("(( 1 << 2 )) && cat <<B\nbody\nB", "body\n"),
        ("(( 1 << 2 )); cat <<B\nbody\nB", "body\n"),
        ("x=$(cat <<EOF\nbody\nEOF\n); echo \"$x\"", "body\n"),
        ("echo \"$(cat <<EOF\nb\nEOF\n)\"", "b\n"),
        ("cat <<A\n$(echo x <<Q\nq\nQ)\nA", "x\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (code, out.as_str()),
            (0, want),
            "script={script:?} err={err:?}"
        );
    }
}

/// Class 3: a bare `<<` whose delimiter word starts with `<`, `>`, `&`, `%` (or
/// that has no delimiter at all) is counted at both levels and stays the
/// parse-layer syntax error. The count no longer zeroes the window, the region
/// layer keeps its `None`, and every message is what master printed (the
/// window-subset invariant is what makes the split allocation-neutral).
/// bash is rc 2 on all of them; `cat << %x` is rc 0 there (a warning only).
#[test]
fn heredoc_invalid_delimiter_keeps_the_parse_errors() {
    for script in [
        ">> << <<EOF\nbody\nEOF",
        "cat <<- <<EOF\nbody\nEOF",
        "cat << <<A && cat <<B\nbody\nA\nB",
        "cat <<- <<EOF && cat <<B\nbody\nEOF\nB",
        ">> << <<EOF && cat <<B\nbody\nB",
        "if true; then cat <<- <<X; fi\nbody\nX",
        "cat << <x\nbody\nx",
        "cat << &x\nbody\nx",
        "cat << %x\nbody\nx",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((code, out.as_str()), (1, ""), "script={script:?}");
        assert!(err.contains("invalid redirect syntax"), "stderr={err:?}");
    }
    // The multi-part line: the first operator's claim is the end-of-file shape
    // (task #364) and prints its warning, the invalid operator keeps its parse
    // error, and no body line is executed.
    let (out, err, code) = run("cat <<A ; cat <<- <<X ; cat <<B\na\nA\nX\nB");
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(
        err.contains("delimited by end-of-file (wanted 'A')"),
        "stderr={err:?}"
    );
    assert!(err.contains("invalid redirect syntax"), "stderr={err:?}");
    assert!(
        !err.contains("\"X\" not found"),
        "body must not leak: {err:?}"
    );
}

/// Class 4: the tokenizer's separator arm emits a `;` token for a newline, so a
/// newline-leading run has a preceding token, claims its body region, and
/// reports **one** error (its operator word) where master ran the body lines as
/// commands (`"<<EOF"`, `"body"`, `"EOF"`). Task #345 closed the gap it left:
/// the word-0 `<<` is an operator, so the statement is the redirections-only
/// command — **rc 0 and silent**, bash 5.3.9's number on every row. The `x` row
/// keeps its own `"x" not found` report and the rc 0 the heredoc brings.
#[test]
fn heredoc_leading_newline_is_a_redirect_only_statement() {
    let (out, err, code) = run("\n<<EOF\nbody\nEOF");
    assert_eq!((code, out.as_str()), (0, ""));
    assert!(
        !err.contains("\"body\" not found"),
        "body must not leak: {err:?}"
    );
    assert!(
        !err.contains("\"EOF\" not found"),
        "body must not leak: {err:?}"
    );
    let (out, err, code) = run("true &&\n<<B\nbody\nB");
    assert_eq!((code, out.as_str()), (0, ""));
    assert!(
        !err.contains("\"body\" not found"),
        "body must not leak: {err:?}"
    );
    let (out, err, code) = run("x\n<<EOF\nbody\nEOF");
    assert_eq!((code, out.as_str()), (0, ""), "stderr={err:?}");
    assert!(err.contains("\"x\" not found"), "stderr={err:?}");
    assert!(
        !err.contains("\"body\" not found"),
        "body must not leak: {err:?}"
    );
}

/// Task #313: the shapes behind a plain `&` that fdshell and bash still
/// disagree on, pinned **as measured** (never silently accepted) with the owner
/// named. Every row was measured against `bash -c` on 2026-10-20.
///
/// * A `#` comment behind the `&` is **parity** now (task **#333**: a `#` ends
///   the physical line, so the run behind the `&` is flushed on it and claims
///   its own region) — pinned by
///   `a_comment_behind_an_ampersand_lets_the_suffix_carry_its_body`.
/// * Glued `<<A&`: `&` is still a **word byte** for the tokenizer
///   (`scan::heredoc::lines::token_word_end` says so explicitly — word rules
///   unchanged, owner the glued-pair family) — but a glued delimiter that no
///   whole line matches is the end-of-file shape (task **#364**): the pair
///   runs, fdshell prints the prefix's body with its end-of-file warning at
///   rc 0, bash prints both bodies (the async suffix races) silently at rc 0.
/// * A redirect-only suffix (`<<B` / `<<U` with no command word): bash runs a
///   bare redirection; **fdshell does too** since task #345 — the suffix is
///   `simple_command = REDIRECT…`, its body is consumed and the statement
///   exits 0 (the rows moved from rc 1 to rc 0, i.e. to parity with bash).
#[test]
fn a_heredoc_behind_an_ampersand_known_divergences() {
    // The glued twin of the `#`-behind-`&` row: the glued word never matches a
    // line, so the suffix's operator ends in the end-of-file shape (task #364)
    // — fdshell prints the prefix's body `x` and warns; bash (its `&` is the
    // operator, so the prefix runs async) prints `x` too, with no warning
    // (delimiters match) and the suffix's `y` racing on the job's own output
    // (measured 2026-10-29).
    let script = "cat <<A& cat <<B\nx\nA\ny\nB";
    let (out, err, code) = run(script);
    assert_eq!((code, out.as_str()), (0, "x\n"), "script {script:?}");
    assert!(
        err.contains("delimited by end-of-file (wanted 'B')"),
        "script {script:?}: stderr={err}"
    );
    // The redirect-only suffix: the prefix's body prints, the suffix is a
    // redirections-only statement (bash: rc 0, no complaint). The rc is the
    // foreground status, the prefix's report goes to the job's own output.
    for (script, word) in [
        ("cat <<A & <<B\nx\nA\ny\nB", "\"<<B\""),
        ("echo hi <<T & <<U\nbody\nT\nb2\nU", "\"<<U\""),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "script {script:?}: out={out} stderr={err}");
        assert!(
            !err.contains(&format!("failed to resolve command path: {word}")),
            "script {script:?}: stderr={err}"
        );
    }
    // The prefix job's body is its own stdout: one writer, so the ordering
    // question the async pins raise (`tests/async.rs`) does not arise here.
    let (out, _err, code) = run("cat <<A & <<B\nx\nA\ny\nB");
    assert_eq!((code, out.as_str()), (0, "x\n"));
}

/// Task #313, the all-or-nothing rows of the same family. A physical line's
/// region list is computed whole: an operator whose body is missing, or whose
/// delimiter cannot be read, takes the **whole line's** list with it, so every
/// statement on that line is body-less and the parse layer reports the shape
/// (owner **#275**). bash reads to EOF with a warning and runs on.
#[test]
fn a_heredoc_behind_an_ampersand_reports_a_missing_body() {
    // The first body never arrives: both operators end in the end-of-file shape
    // and run — bash: two EOF warnings, prints `y` and `B`, rc 0; fdshell
    // matches stdout and the two warnings (its own wording), measured
    // 2026-10-29.
    let (out, err, code) = run("cat <<A & cat <<B\ny\nB");
    assert_eq!((code, out.as_str()), (0, "y\nB\n"), "bash agrees");
    assert_eq!(
        err.matches("delimited by end-of-file").count(),
        2,
        "bash counts two, stderr={err:?}"
    );
    // `cat <<A &` with no body lines at all: bash warns at EOF and exits 0;
    // fdshell matches (measured 2026-10-29).
    let (_out, err, code) = run("cat <<A &");
    assert_eq!(code, 0, "stderr={err:?}");
    assert!(err.contains("delimited by end-of-file"), "stderr={err:?}");
    // A bare `<<` behind the `&`: bash's rc 2 syntax error, fdshell's rc 1
    // `invalid redirect syntax` — the same rc family, after the fix the prefix
    // prints its body first.
    let (out, err, code) = run("cat <<A & cat <<\nx\nA");
    assert_eq!(code, 1, "out={out}");
    assert!(err.contains("invalid redirect syntax"), "stderr={err}");
    // Unterminated bodies next to the `&` — the end-of-file family of task
    // **#364**: bash warns and reads to EOF and runs (its `hi` lands on the
    // job's own output, measured 2026-10-29). The first two rows reach parity
    // at rc 0 with the warning (fdshell's wording); the `\r` row keeps the CR
    // parse family's own report (bash rc 127 with `$'\r': command not found`).
    for (script, code, needle) in [
        (
            "echo hi <<T &\nbody\n T\necho after",
            0,
            "delimited by end-of-file",
        ),
        (
            "echo hi <<T &\nbody\nT; echo after",
            0,
            "delimited by end-of-file",
        ),
        (
            "echo hi <<T &\r\nbody\r\nT\r\n",
            1,
            "delimited by end-of-file",
        ),
    ] {
        let (_out, err, got) = run(script);
        assert_eq!(got, code, "script {script:?}: stderr={err}");
        assert!(err.contains(needle), "script {script:?}: stderr={err}");
    }
}

/// Task #313, the deferral and block-behind-`&` rows (measured 2026-10-20):
///
/// * `cat <<A\n & cat <<B` — the line-deferral of task #326 (a newline whose
///   next line opens with `&`). Task **#468** flipped this row toward bash:
///   the physical line claims a body region (the delimiter line `A` arrives),
///   so the gate at the deferral decision suppresses the deferral and the line
///   ends itself with its region attached — the first heredoc prints
///   `" & cat <<B"` and `x` exactly as bash does (re-measured 2026-11-08), and
///   `y`/`B` are commands again: the reports are fdshell's own and so is the
///   rc 1 they end at (bash's are rc 127).
/// * `cat <<A & cat <<B` + a third heredoc line below: both shells produce
///   junk (the body of the third operator lands in the middle of the run).
/// * `cat <<A & if true; then cat <<B … fi` — a **block opened behind the
///   `&`**: the block's span necessarily covers the prefix's body lines, so
///   they become statements of the block body (`x`, `A` printed twice). Owners
///   **#352**/**#316** (the one-job async list family); bash prints both bodies.
#[test]
fn a_heredoc_behind_an_ampersand_deferral_and_block_rows() {
    let (out, err, code) = run("cat <<A\n & cat <<B\nx\nA\ny\nB");
    assert_eq!(code, 1, "bash rc 127: out={out} stderr={err}");
    let mut lines: Vec<&str> = out.lines().collect();
    lines.sort_unstable();
    assert_eq!(lines, [" & cat <<B", "x"], "stdout={out}");
    assert!(err.contains("\"y\" not found"), "stderr={err}");
    assert!(err.contains("\"B\" not found"), "stderr={err}");

    let (out, _err, code) = run("cat <<A & cat <<B\ncat <<C\nx\nA\ny\nB\nz\nC");
    assert_eq!(code, 1);
    // The job's output has no order, so the lines are a set (LESSONS).
    let mut lines: Vec<&str> = out.lines().collect();
    lines.sort_unstable();
    assert_eq!(lines, ["cat <<C", "x", "y"], "stdout={out}");

    let (out, _err, code) = run("cat <<A & if true; then cat <<B\nx\nA\ny\nB\nfi");
    assert_eq!(code, 0);
    // Set again: the backgrounded prefix and the block body interleave.
    let mut lines: Vec<&str> = out.lines().collect();
    lines.sort_unstable();
    assert_eq!(lines, ["A", "x", "x", "y"], "stdout={out}");
}

/// Task #313, the case-arm rows. `case x in x) echo hi <<T & ;; esac` with the
/// body **below** runs the arm's statement with its body (bash rc 0, identical
/// — the block-text `&` of task #354); with the `case` unclosed (`& ;;` and no
/// closer behind) fdshell reports the missing terminator where bash reports its
/// rc 2 EOF syntax error (the block-text `& ;;` family, #354/#355).
#[test]
fn a_heredoc_at_the_end_of_a_case_arm_with_an_ampersand() {
    let (out, err, code) = run("case x in x) echo hi <<T & ;; esac\nbody\nT");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "hi\n");

    // The unclosed `case`: the body line never arrives for the `&`-terminated
    // operator — the end-of-file shape of task #364: fdshell accepts, warns and
    // runs silently at rc 0; bash reports its rc 2 EOF syntax error after the
    // warning (measured 2026-10-29).
    let (_out, err, code) = run("case x in x) echo hi <<T & ;;\nesac");
    assert_eq!(code, 0, "bash rc 2, syntax error; stderr={err}");
    assert!(err.contains("delimited by end-of-file"), "stderr={err}");
}

// --- Task #266: a here-doc **terminator line** is heredoc structure, never
// command bytes. The delimiter word is a word (task #207), so it may contain a
// `<<`, an unbalanced quote byte, a `|`, a substitution — and the line that
// carries it, which travels inside the statement text, must stay opaque to the
// statement layers. Every row below is measured against bash 5.3.9 and was rc 1
// on `master` (the terminator's own `<<` counted as an operator at both levels,
// shifting the global per-line body allocation; its quote byte reaching the
// tokenizer's quote check; its `|` splitting a pipeline).
// ---

/// A terminator line whose delimiter word contains a chevron is data: the
/// command prints its body, rc 0. `"` twin and the trailing-statement twin of
/// the same shape.
#[test]
fn a_terminator_line_with_a_chevron_is_data() {
    for (script, want) in [
        ("cat <<'a <<b'\nbody\na <<b", "body\n"),
        ("cat <<\"a <<b\"\nbody\na <<b", "body\n"),
        ("cat - <<'a <<b'\nbody\na <<b", "body\n"),
        ("cat <<'a <<b'\nbody\na <<b\necho after", "body\nafter\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((code, out.as_str()), (0, want), "stderr={err:?}");
        assert_eq!(err, "");
    }
}

/// The escaped-quote delimiter rule (task #207) produces a terminator line with
/// an **unbalanced** quote byte; such a line must never reach the tokenizer's
/// quote check, exactly as an unbalanced body line does not.
#[test]
fn a_terminator_line_with_an_unbalanced_quote_is_data() {
    for script in [
        "cat <<a\\\"b\nbody\na\"b",
        "cat <<'a\"b'\nbody\na\"b",
        "cat <<'a$(b'\nbody\na$(b",
        "cat <<'a`b'\nbody\na`b",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((code, out.as_str()), (0, "body\n"), "stderr={err:?}");
        assert_eq!(err, "");
    }
}

/// The mask decision in `tokenize_statement` keys on the **body** regions, not
/// on the terminator list: an empty delimiter line (`<<''`) has no bytes of its
/// own, so it yields no terminator span, and its body is opaque data exactly
/// like any other body — an unbalanced quote, a pipeline, an unterminated `$(`.
#[test]
fn the_body_of_an_empty_delimiter_line_is_data() {
    for (script, want) in [
        ("cat <<''\n'\n\n", "'\n"),
        ("cat <<''\n\"x\" | cat\n\n", "\"x\" | cat\n"),
        ("cat <<''\n$(\n\n", "$(\n"),
        ("cat <<''\nbody\n\necho after", "body\nafter\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((code, out.as_str()), (0, want), "stderr={err:?}");
        assert_eq!(err, "");
    }
}

/// A `|` on the terminator line is not a pipeline pipe, and a chevron
/// delimiter in a pipeline stage keeps the stage: the terminator is the stage's
/// own data.
#[test]
fn a_terminator_line_with_a_pipe_is_not_a_pipeline() {
    for (script, want) in [
        ("cat <<'a|b'\nbody\na|b", "body\n"),
        ("cat <<'a <<b' | cat\nbody\na <<b", "body\n"),
        ("cat <<'a <<b' | wc -l\nbody\na <<b", "1\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((code, out.as_str()), (0, want), "stderr={err:?}");
        assert_eq!(err, "");
    }
}

/// Every single-line keyword-block position: the arm body, the loop body, the
/// `for`/`case` bodies. The terminator line travels inside the arm text
/// (`cond/part.rs::reconstruct`), so the arm's operator count must be blind to
/// it and the arm's own closer stays visible.
#[test]
fn a_terminator_line_in_a_single_line_block_is_data() {
    for (script, want) in [
        ("if true; then cat <<'a <<b'; fi\nbody\na <<b", "body\n"),
        (
            "while :; do cat <<'a <<b'; break; done\nbody\na <<b",
            "body\n",
        ),
        ("for x in a; do cat <<'a <<b'; done\nbody\na <<b", "body\n"),
        ("case x in x) cat <<'a <<b';; esac\nbody\na <<b", "body\n"),
        (
            "if false; then :; elif cat <<'a <<b'; then echo T; fi\nbody\na <<b",
            "body\nT\n",
        ),
        (
            "if false; then :; else cat <<'a <<b'; fi\nbody\na <<b",
            "body\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((code, out.as_str()), (0, want), "stderr={err:?}");
        assert_eq!(err, "");
    }
}

/// A `<<` in a block **condition**: the condition's own operator claims its
/// region, the terminator line is condition data, and the arm runs.
#[test]
fn a_terminator_line_of_a_block_condition_keeps_its_arm() {
    let (out, err, code) = run("if cat <<'a <<b'; then echo T; fi\nbody\na <<b");
    assert_eq!((code, out.as_str()), (0, "body\nT\n"), "stderr={err:?}");
    let (out, err, code) = run("while cat <<'a <<b'; do break; done\nbody\na <<b");
    assert_eq!((code, out.as_str()), (0, "body\n"), "stderr={err:?}");
    assert_eq!(err, "");
}

/// The statement after a terminator is a separate statement: the terminator's
/// newline keeps its `;` token, so a `&&` tail runs, the next here-doc claims
/// its own body, and two operators on one line each get theirs.
#[test]
fn a_terminator_line_after_a_block_is_a_separate_statement() {
    let (out, err, code) = run("cat <<'a <<b' && echo after\nbody\na <<b");
    assert_eq!((code, out.as_str()), (0, "body\nafter\n"), "stderr={err:?}");
    let (out, err, code) = run("cat <<'a <<b'\nbody\na <<b\ncat <<'c <<d'\nbody2\nc <<d");
    assert_eq!((code, out.as_str()), (0, "body\nbody2\n"), "stderr={err:?}");
    let (out, err, code) = run("cat <<'a <<b'\nbody\na <<b\necho x <<'e <<f'\nbody2\ne <<f");
    assert_eq!((code, out.as_str()), (0, "body\nx\n"), "stderr={err:?}");
    assert_eq!(err, "");
}

/// Two operators on one command line, one of them chevron-delimited, in both
/// orders: the second here-doc is the command's stdin, and the terminator lines
/// of both are data. `cat -` (dash form) and the tab-indented `<<-` terminator
/// of a chevron delimiter are the same rule.
#[test]
fn two_operators_of_which_one_is_a_chevron_delimiter_claim_their_bodies() {
    for (script, want) in [
        ("cat <<EOF <<'a <<b'\nbodyA\nbodyB\nEOF\na <<b", ""),
        ("cat <<'a <<b' <<EOF\nbodyA\nbodyB\na <<b\nEOF", ""),
        ("cat <<-'a <<b'\n\tbody\n\ta <<b", "body\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((code, out.as_str()), (0, want), "stderr={err:?}");
        assert_eq!(err, "");
    }
}

/// A multi-line group body, a function body, a command substitution, a
/// **single-line** group, and a **single-line subshell**: in every one of them
/// the terminator line is heredoc structure, not a statement. The single-line
/// group's row is task **#315**'s flip — the group body claims its region
/// (append mode), so the body command prints and the delimiter line `a <<b`
/// never reaches the parser as an operator — and the subshell's row is task
/// **#316**'s flip, the same claim at the subshell's granularity.
#[test]
fn a_terminator_line_in_a_group_a_function_and_a_substitution_is_data() {
    for (script, want) in [
        ("{ cat <<'a <<b'\nbody\na <<b\n}\n", "body\n"),
        ("f(){ cat <<'a <<b'\nbody\na <<b\n}\nf\n", "body\n"),
        ("echo $(cat <<'a <<b'\nbody\na <<b\n)\n", "body\n"),
        ("{ cat <<'a <<b'; }\nbody\na <<b", "body\n"),
        ("( cat <<'a <<b' )\nbody\na <<b", "body\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((code, out.as_str()), (0, want), "stderr={err:?}");
        assert_eq!(err, "");
    }
}

/// The `%` capture marker and `~` on a terminator line are already bash parity
/// (the tokenizer's `%` is a capture marker, `~` a tilde trigger: both are
/// syntax bytes blanked with the rest of the terminator's syntax). Kept as
/// regression pins for the byte set of `tokenize_statement::is_structural`.
#[test]
fn a_terminator_line_with_a_capture_marker_or_tilde_is_data() {
    for script in ["cat <<'a%b'\nbody\na%b", "cat <<'a~b'\nbody\na~b"] {
        let (out, err, code) = run(script);
        assert_eq!((code, out.as_str()), (0, "body\n"), "stderr={err:?}");
        assert_eq!(err, "");
    }
}

/// A divergence of the same family, pinned at its measured rc 1 and owned by
/// the task named in its comment: the io-number here-doc whose fd a sibling
/// `<&3` of the same command reads is **not** a divergence anymore — the second
/// row pins it against bash (task #363, closed by the written-order resolution
/// of #337).
#[test]
fn chevron_terminator_known_divergences() {
    // #349, closed by task #347: the delimiter word's byte walk consumes the
    // `\ ` pair whole, so the terminator line `a b` matches the folded word and
    // the body prints — bash parity, rc 0. Pinned here (the row that carried
    // the rc-1 divergence) and in
    // `an_escaped_delimiter_word_is_one_word_at_both_levels`.
    let (out, err, code) = run("cat <<a\\ b\nbody\na b");
    assert_eq!((code, out.as_str()), (0, "body\n"), "stderr={err:?}");
    assert_eq!(err, "");

    // #363, closed: `<&3` reads the descriptor the io-number here-doc of the
    // same command opened, so the body prints, as bash measures it. Run
    // through `run_fd3_closed` so fd 3 is closed in the parent (LESSONS: an
    // inherited fd 3 makes the assertion depend on the harness).
    let (out, err, code) = run_fd3_closed("cat 3<<'a <<b' <&3\nbody\na <<b");
    assert_eq!((code, out.as_str()), (0, "body\n"), "stderr={err:?}");
    assert_eq!(err, "");
}

/// The here-doc **delimiter word** is a quote-removal surface, never a
/// substitution surface (task #278's scope decision, measured in bash 5.3.9):
/// `cat <<$(echo EOF)` delimits on the literal `$(echo EOF)`, exactly the word
/// as written. The `<<<` word beside it **is** a substitution surface
/// (`cat <<< $(echo hi)` prints `hi`), so the two neighbouring surfaces must
/// not be "unified" — the target expansion of #278 leaves both as measured.
///
/// fdshell's terminator-line rule (#266: the terminator's syntax bytes are
/// blanked for the tokenizer) reads the line `$(echo EOF)` as the word `EOF`,
/// so the *tokenizer* never sees a terminator shaped like the delimiter word.
/// The match that decides the body is the **byte scan's** (`scan/heredoc/body.rs`
/// compares the raw line against the quote-removed word), and the byte scan owns
/// the multi-line body allocation, so both rows below run at bash's values —
/// parity, measured 2026-10-30 against bash 5.3.9 (wording aside). The
/// tokenizer's word view is the family's detector, pinned at unit level in
/// `parse/token/tests.rs`; the delimiter word it must agree with is pinned in
/// `scan/heredoc/tests.rs`.
#[test]
fn substitution_delimiter_word_is_literal() {
    // The delimiter is the literal `$(echo EOF)` in both shells and its line
    // never arrives — the end-of-file family of task **#364**: the body is
    // `body` and `EOF`, with the end-of-file warning at rc 0. Measured
    // 2026-10-29, bash 5.3.9; fdshell matches byte-for-byte (wording aside).
    let (out, err, code) = run("cat <<$(echo EOF)\nbody\nEOF\n");
    assert_eq!(
        (code, out.as_str()),
        (0, "body\nEOF\n"),
        "bash agrees; stderr={err:?}"
    );
    assert!(
        err.contains("delimited by end-of-file"),
        "the delimiter word is literal, stderr={err}"
    );
    // The literal terminator line arrives: both shells print `body` at rc 0,
    // silent — parity (the blanked-delimiter divergence of #372 is closed by
    // task #364's mechanism; measured 2026-10-29).
    let (out, err, code) = run("cat <<$(echo EOF)\nbody\n$(echo EOF)\n");
    assert_eq!((code, out.as_str()), (0, "body\n"), "bash agrees");
    assert!(err.is_empty(), "stderr={err:?}");
    // The neighbouring surface that *is* a substitution surface, unchanged.
    let (out, err, code) = run("cat <<< $(echo hi)");
    assert_eq!((code, out.as_str()), (0, "hi\n"), "stderr={err:?}");
    // A quoted delimiter keeps its body literal, region bytes included.
    let (out, err, code) = run("cat <<'$(echo EOF)'\nbody\n$(echo EOF)\n");
    assert_eq!((code, out.as_str()), (0, "body\n"), "stderr={err:?}");
}

/// The family's rule, pinned at the values **bash 5.3.9** measures (measured
/// 2026-10-30 against `target/debug/fdshell`): when the delimiter word carries an
/// unquoted `$( … )` / `$(( … ))` region, the terminator line still matches it —
/// the word walk consumes the region whole at the byte level (LESSONS "A quoted
/// region is a unit for *every* byte scanner"), the terminator line's
/// token-level word stays blanked-syntax (task #266), and a **block body's** text
/// slice owns the whole terminator line it reaches (`parse/part_text::owned_span`)
/// — so everything from the terminator's newline onward still runs.
///
/// On `master` every row below printed only its body: the tail after the
/// terminator was dropped (the terminator was matched against the truncated word
/// `$(x`), and the last five rows failed one step earlier, at the block closer
/// (`'{' is missing its closing '}'`, `'if' … 'fi'`, `'case' … 'esac'`).
#[test]
fn a_delimiter_word_with_a_substitution_region_keeps_the_tail() {
    for (script, want) in [
        // The task's headline rows: the word is a bare region, part of a longer
        // word, region-shaped, an arithmetic region, and the `<<-` twin.
        ("cat <<$(x)\nbody\n$(x)\necho after", "body\nafter\n"),
        ("cat <<a$(x)b\nbody\na$(x)b\necho after", "body\nafter\n"),
        ("cat <<x$(x)\nbody\nx$(x)\necho after", "body\nafter\n"),
        (
            "cat <<a$((b))c\nbody\na$((b))c\necho after",
            "body\nafter\n",
        ),
        ("cat <<-$(x)\nbody\n$(x)\necho after", "body\nafter\n"),
        // The io-number form (its own descriptor, read back through `<&3`), the
        // pipeline twin, the `;`-separated tail, and the statement before it.
        ("cat 3<<$(x) <&3\nbody\n$(x)\necho after", "body\nafter\n"),
        ("cat <<$(x) | cat\nbody\n$(x)\necho after", "body\nafter\n"),
        (
            "cat <<$(x); echo after\nbody\n$(x)\necho tail",
            "body\nafter\ntail\n",
        ),
        (
            "echo pre\ncat <<$(x)\nbody\n$(x)\necho after",
            "pre\nbody\nafter\n",
        ),
        // A second here-doc after the terminator line, its own delimiter.
        (
            "cat <<$(x)\nbody\n$(x)\ncat <<EOF\nbody2\nEOF",
            "body\nbody2\n",
        ),
        // A body line that expands, and the async twin.
        ("x=V\ncat <<$(x)\n$x\n$(x)\necho after", "V\nafter\n"),
        ("cat <<$(x) &\nbody\n$(x)\nwait", "body\n"),
        // The block family: the group, the definer, `if`, the single-line `if`
        // (append mode), the `case` arm, and the loop bodies.
        ("{ cat <<$(x)\nbody\n$(x)\n}", "body\n"),
        ("f() { cat <<$(x)\nbody\n$(x)\n}\nf", "body\n"),
        ("if true; then\ncat <<$(x)\nbody\n$(x)\nfi", "body\n"),
        (
            "if true; then cat <<$(x); fi\nbody\n$(x)\necho after",
            "body\nafter\n",
        ),
        ("case x in\nx)\ncat <<$(x)\nbody\n$(x)\n;;\nesac", "body\n"),
        (
            "while true; do\ncat <<$(x)\nbody\n$(x)\nbreak\ndone",
            "body\n",
        ),
        ("for i in 1; do\ncat <<$(x)\nbody\n$(x)\ndone", "body\n"),
        (
            "if false; then\ncat <<$(x)\nbody\n$(x)\nelse\ncat <<$(y)\nbody2\n$(y)\nfi",
            "body2\n",
        ),
        // A statement after the closer: the block's text ends with the terminator
        // line and the tail still runs.
        ("{ cat <<$(x)\nbody\n$(x)\n}; echo after", "body\nafter\n"),
        (
            "if true; then\ncat <<$(x)\nbody\n$(x)\nfi\necho after",
            "body\nafter\n",
        ),
        // Nothing after the terminator line at all: the body is all bash prints.
        ("cat <<$(x)\nbody\n$(x)", "body\n"),
        ("cat <<a$(x)b\nbody\na$(x)b", "body\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (code, out.as_str()),
            (0, want),
            "stderr={err:?}  script={script:?}"
        );
        assert_eq!(err, "", "script={script:?}");
    }
}

/// The parity controls of the same family, pinned at bash's values so the fix
/// cannot drift: the **quoted** word (the discriminator pair's other half — it
/// was always one word for the byte walk, which is what made the unquoted rows
/// diverge), the backtick word, the escape-pair word, a plain `$var` word, and
/// the bare form (the word is on the same line for both shells — bash prints the
/// body, silently).
#[test]
fn the_substitution_word_family_keeps_its_parity_controls() {
    for (script, want) in [
        ("cat <<'$(x)'\nbody\n$(x)\necho after", "body\nafter\n"),
        ("cat <<`x`\nbody\n`x`\necho after", "body\nafter\n"),
        ("cat <<\\$x\nbody\n$x\necho after", "body\nafter\n"),
        ("cat <<a$b\nbody\na$b\necho after", "body\nafter\n"),
        ("cat << $(echo EOF)\nbody\n$(echo EOF)", "body\n"),
        ("cat <<\"EOF\"\nbody\nEOF", "body\n"),
        // The quoted word inside the block shapes, the same rule one level up.
        ("if true; then\ncat <<'$(x)'\nbody\n$(x)\nfi", "body\n"),
        ("f() { cat <<'$(x)'\nbody\n$(x)\n}\nf", "body\n"),
        (
            "case x in\nx)\ncat <<'$(x)'\nbody\n$(x)\n;;\nesac",
            "body\n",
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (code, out.as_str()),
            (0, want),
            "stderr={err:?}  script={script:?}"
        );
        assert_eq!(err, "", "script={script:?}");
    }
}

// ── A `#`-terminated line owns its body stream (task #333) ───────────────────
// A `#` comment **ends the physical line**, exactly like its newline does: the
// line's buffered runs are flushed on it, with **that line's** here-document
// regions, and the scan resumes past every region the line claimed (never
// inside one). bash reads a here-document body after the **logical** line,
// comment included, so a `#`-terminated operator line owns a body stream —
// `cat <<X # note` + body + `X` feeds the body to `cat` and the comment's own
// newline is where the body starts.
//
// Every expectation below was measured against **bash 5.3.9** (`bash -c`) and
// `target/debug/fdshell`. On `master` the same rows split into two failures: the
// body lines came back as commands (`"bodyX" not found`), or the flush was
// deferred to a later line and the statement was emitted body-less
// (`here-doc: missing terminating delimiter line`).

/// The parity family: a `#`-terminated line flushes its own runs with its own
/// regions, so the region lines stay data and every run of the line keeps its
/// place. The definer twin is the task's headline; the group, keyword-block,
/// `case` arm, cond, pipeline and mid-run twins are the same rule at the other
/// branch that opens a block on the line; the trailing-comment rows with no
/// operator on their line are the flush's own half.
#[test]
fn a_comment_terminated_line_owns_its_body_stream() {
    for (script, want) in [
        // The task's headline: the definer's `;`-terminated line, comment last.
        ("cat <<X; f() { echo hi; }; # note\nbodyX\nX", "bodyX\n"),
        (
            "cat <<X; f() { echo hi; }; f # note\nbodyX\nX",
            "bodyX\nhi\n",
        ),
        // The comment's newline is where the body starts, so the next line's
        // command is body data (bash prints `echo after` from the body).
        (
            "cat <<X # note\necho after\nbodyX\nX",
            "echo after\nbodyX\n",
        ),
        // A comment line with no operator: its runs are its own commands, and
        // the **next** line claims its own region.
        ("echo a # note\ncat <<B\nbodyB\nB", "a\nbodyB\n"),
        // Trailing runs of a line that carries a block: every operator of the
        // line takes its own region of the line's stream (task #332's rule),
        // and the comment closes the line.
        (
            "cat <<X; { echo a; }; cat <<B # note\nbodyX\nX\nbodyB\nB",
            "bodyX\na\nbodyB\n",
        ),
        (
            "cat <<X; { echo a; }; echo t # note\nbodyX\nX",
            "bodyX\na\nt\n",
        ),
        ("cat <<X; echo t # note\nbodyX\nX", "bodyX\nt\n"),
        // Two operators on one comment-terminated line: operator order.
        (
            "cat <<X; cat <<Y # note\nbodyX\nX\nbodyY\nY",
            "bodyX\nbodyY\n",
        ),
        ("cat <<A # c\nbodyA\nA\ncat <<B\nbodyB\nB", "bodyA\nbodyB\n"),
        // The comment runs to the newline: `; echo after` is comment data, so
        // the line's single operator is `<<X`.
        ("cat <<X # note; echo after\nbodyX\nX", "bodyX\n"),
        // A comment line that opens the input, and the keyword-block twins.
        ("# note\ncat <<B\nbodyB\nB", "bodyB\n"),
        (
            "cat <<X; if true; then echo y; fi # note\nbodyX\nX",
            "bodyX\ny\n",
        ),
        ("cat <<X && echo b # note\nbodyX\nX", "bodyX\nb\n"),
        ("true && cat <<X # note\nbodyX\nX", "bodyX\n"),
        ("cat <<X | cat # note\nbodyX\nX", "bodyX\n"),
        // A `#`-terminated here-doc line **inside** a block body: the block's
        // own scan sees the same line-end rule.
        ("if true; then\ncat <<X # c\nbody\nX\nfi", "body\n"),
        ("{\ncat <<X # c\nbody\nX\n}", "body\n"),
        ("while :; do\ncat <<X # c\nbody\nX\nbreak\ndone", "body\n"),
        ("case x in\nx)\ncat <<X # c\nbody\nX\n;;\nesac", "body\n"),
        // A block whose own line ends in a comment, and the statement below it.
        ("f() { echo hi; } # note\necho after", "after\n"),
        ("if true; then echo y; fi # note\necho after", "y\nafter\n"),
        // A `#` **inside** a region is body data, never a comment.
        ("cat <<X\nbody # note\nX", "body # note\n"),
        // The rows task #304 pinned as the statement-level divergence of a `#`
        // behind a here-doc delimiter word (owners #429 / #333): parity now.
        ("cat <<Q # c\nq && y\nQ", "q && y\n"),
        ("if :; then cat <<Q # c\nq && y\nQ\nfi", "q && y\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err}");
    }
}

/// The plain-`&` twin of the same shape: the comment behind the `&` ends the
/// physical line, and the suffix run behind the `&` is flushed **on** that line,
/// so it claims the region its own operator owns (region 1 of the line's
/// stream). The prefix is a background job, so the pair's output has no order
/// (the `tests/async.rs` convention).
#[test]
fn a_comment_behind_an_ampersand_lets_the_suffix_carry_its_body() {
    let (out, err, code) = run("cat <<A & cat <<B # note\nx\nA\ny\nB");
    assert_eq!(code, 0, "out={out} stderr={err}");
    let mut lines: Vec<&str> = out.lines().collect();
    lines.sort_unstable();
    assert_eq!(lines, ["x", "y"], "stdout={out}");
}

/// The starved-stream rows reach **parity** with bash (task **#364**: the
/// delimiter line never arrives, the claim covers the remaining lines, the run
/// carries the end-of-file warning; measured 2026-10-29). The line-opening `&`
/// members reached parity too, in task **#468**: the gate at the deferral
/// decisions asks the one definition of an opaque body for the physical line,
/// a line that claims a region ends itself with the region attached, and the
/// `&` line below is region data — never re-scanned as a statement. The only
/// member that stays divergent is pinned **as measured** with its behavior
/// named (never silently accepted):
///
/// * `echo a # note` + a line-opening `&`: the accepted line-deferral family
///   (bash's rc 2 syntax error, fdshell runs both) — the line claims nothing,
///   so the gate leaves the deferral alone.
#[test]
fn a_comment_terminated_line_starved_rows_reach_parity_and_deferred_rows_keep_their_owners() {
    // #275's all-or-nothing rule is gone; the #429/#364 family is parity (bash
    // prints `body` at rc 0, the lone line prints nothing).
    for (script, want_out) in [("cat <<X # note\nbody", "body\n"), ("cat <<X # note", "")] {
        let (out, err, code) = run(script);
        assert_eq!(
            (code, out.as_str()),
            (0, want_out),
            "script {script:?}: bash agrees"
        );
        assert!(
            err.contains("delimited by end-of-file"),
            "script {script:?}: stderr={err}"
        );
    }
    // Task **#468**'s pair: the whole block is heredoc body, so bash's values
    // are the answers (re-measured 2026-11-08 on this branch) — the title
    // shape through the newline arm's gate, the comment twin through
    // `end_comment`'s. The `& echo b` and `body` lines print in order (one
    // foreground statement), rc 0, no stderr.
    for script in [
        "cat <<X\n& echo b\nbody\nX",
        "cat <<X # note\n& echo b\nbody\nX",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (code, out.as_str()),
            (0, "& echo b\nbody\n"),
            "script {script:?}: bash agrees: out={out}"
        );
        assert!(
            err.is_empty(),
            "script {script:?}: bash is silent: stderr={err:?}"
        );
    }
    // The accepted line-deferral family: bash stops at the line-opening `&`
    // with rc 2, fdshell runs both statements. The `& echo b` is a background
    // job, so its output has no order (the `tests/async.rs` convention).
    let (out, _err, code) = run("echo a # note\n& echo b");
    assert_eq!(code, 0, "stdout={out}");
    let mut lines: Vec<&str> = out.lines().collect();
    lines.sort_unstable();
    assert_eq!(lines, ["a", "b"], "stdout={out}");
}

/// Task #336: a **quote-protected separator word** is a delimiter word like any
/// other. The bare-operand guard's `;` and `|` arms are gated on the word's **quote
/// mask** — the same predicate as its operator-byte arm (task #530 / bug #474; the
/// mask is exact for a word that has bytes, and the span flag
/// `parse::word_quoted::span_word` makes the same call for a one-byte word) — so
/// `cat << ";"` takes `;` as its delimiter and reads the body up to the line that is
/// just `;` — where the **unquoted** `cat << ;` stays the missing operand. The
/// **path** families read the same arm, so the quoted word is their file name too
/// (the row at the end of this test). Expectations are bash 5.3.9's.
#[test]
fn a_quoted_delimiter_may_be_a_separator_word() {
    for (script, want) in [
        ("cat << \";\"\nbody\n;\n", "body\n"),
        ("cat << ';'\nbody\n;\n", "body\n"),
        ("cat << \"|\"\nbody\n|\n", "body\n"),
        ("cat << \"&\"\nbody\n&\n", "body\n"),
        // The delimiter word is data for the scan, so the real `;` behind the
        // operator is a statement separator and the region still claims its body.
        ("cat << \";\" ; echo after\nbody\n;\n", "body\nafter\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err:?}");
    }
    // The unquoted twins are the missing operand (task #330's arm, ungated): bash
    // rc 2, fdshell rc 1.
    for script in ["cat << ;\nbody\n;\n", "cat << |\nbody\n|\n"] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 1), "{script}: stderr={err:?}");
        assert!(err.contains("invalid redirect syntax"), "stderr={err:?}");
    }
    // A quoted separator delimiter with no delimiter line is the end-of-file
    // shape of task **#364**: bash warns and exits 0, the family
    // `a_bare_quoted_empty_delimiter_delimits_on_the_empty_line` pins; fdshell
    // matches (measured 2026-10-29).
    let (out, err, code) = run("cat << \";\"");
    assert_eq!((out.as_str(), code), ("", 0), "bash agrees");
    assert!(err.contains("delimited by end-of-file"), "stderr={err:?}");
    // Task #530 (bug #474): the **path** families of the same guard answer it the
    // way bash does — the quoted word is the file name, and bash writes the file `;`
    // (rc 0). The whole table (`> ";"`, `> ';'`, `>> ";"`, `<> ";"`, `&> ";"`,
    // `< ";"`, `> "|"`, `> \;`, `> "|z"`, `> %v`, `> ""`) is pinned in
    // `tests/redirect.rs::a_quoted_separator_operand_is_the_file_name`.
    let dir = scratch("heredoc-qsep_path");
    let (out, err, code) = run(&format!("cd {}; echo x > \";\"", dir.display()));
    assert_eq!(
        (out.as_str(), code),
        ("", 0),
        "bash writes the file `;`: stderr={err:?}"
    );
    assert!(
        std::fs::read(dir.join(";")).is_ok_and(|b| b == b"x\n"),
        "the redirect wrote `x` into the file `;`: {}",
        dir.display()
    );
}

/// Task #347: a **quoted separator word as the whole here-doc delimiter**, in
/// the empty-body shape (task #336 pinned the with-body shape). The
/// `;`/`|` arms of `scan/heredoc::op::invalid_delimiter` are gated on the word's
/// raw span, which for a one-byte word is the quote-mask decision (span longer
/// than the text ⇔ a quote byte), so the quoted `|` is a word byte, not a pipe:
/// the delimiter is `|`, `|x`, `|EOF`, `;` and the statement is a here-doc with
/// an empty body. Every row is rc 0 and silent, bash 5.3.9's number (the task's
/// report measured rc 1 — `failed to resolve command path: "x"` — on `60a2ebd`,
/// before #336's span gate).
#[test]
fn a_quoted_separator_delimiter_with_an_empty_body_is_parity() {
    for script in [
        "cat <<\"|\"\n|",
        "cat <<'|'\n|",
        "cat <<\"|x\"\n|x",
        "cat <<\"|EOF\"\n|EOF",
        "cat <<\";\"\n;",
        "cat << \";\"\n;",
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), ("", 0), "{script}: stderr={err:?}");
    }
}

/// Task #347: the delimiter word's **byte walk consumes `\X` pairs whole**,
/// because the tokenizer keeps the pair inside the word
/// (`parse/token/escape.rs`). A walk that stepped over the `\` alone ended the
/// word at the separator byte **behind** it (`token_word_end`'s set: ` `, tab,
/// `;`, `|`, `)`), so the region layer delimiting on the truncated word answered
/// the false `missing terminating delimiter line` while bash read the whole
/// folded word (the rows #349 measured: rc 1 vs bash rc 0). The pair is also a
/// POSIX quote operator, so the body of a `\ `-delimited here-doc is literal
/// (task #263's rule, visible in the `$X` row). Every row is bash-equal.
#[test]
fn an_escaped_delimiter_word_is_one_word_at_both_levels() {
    for (script, want) in [
        // A separator behind the `\` is the word's own byte: `;`, `|`.
        ("cat <<\\;\n;", ""),
        ("cat << \\;\n;", ""),
        ("cat <<\\|\n|", ""),
        ("cat << \\|\n|", ""),
        // An escaped whitespace byte keeps the word together: `a b`, `a<TAB>b`,
        // ` b` (the `#349` row list).
        ("cat <<a\\ b\na b", ""),
        ("cat <<a\\ b\nbody\na b", "body\n"),
        ("cat <<a\\ b\nX=zzz\na b", "X=zzz\n"),
        ("X=v; cat <<a\\ b\n$X\na b", "$X\n"),
        ("cat <<-a\\ b\n\ta b", ""),
        ("cat <<-a\\ b\n\tbody\n\ta b", "body\n"),
        ("cat <<a\\\tb\na\tb", ""),
        ("cat <<\\ b\n b", ""),
        // `;`, `|` and `)` glued behind a plain byte: one word, no split.
        ("cat <<a\\;b\na;b", ""),
        ("cat <<a\\;b\nbody\na;b", "body\n"),
        ("cat <<a\\|b\na|b", ""),
        ("cat <<a\\)\na)", ""),
        // The io-number form and the two-operator line keep their own words.
        ("cat 3<<\\;\n;", ""),
        ("cat <<\\; <<\\|\n;\n|", ""),
        // A non-separator pair was already parity (the pair rule is not a
        // separator rule): the delimiter is the folded `aa`.
        ("cat <<a\\a\naa", ""),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, 0), "{script}: stderr={err:?}");
    }
}

/// Task #347, the members of the escaped-delimiter family whose word-final `\`
/// opens the tokenizer's line-continuation join — the delimiter word swallows
/// the next line. The join landed in the folding machine with task **#555**
/// (`bytes/fold/raw.rs::fold_impl` and `bytes/fold.rs::fold_mask` drop a
/// `\`+newline pair whole; decision: LESSONS "A delimiter word is a word:
/// quote removal strips every quote byte"), so the rows whose word the join
/// decides are pinned at **bash's value**; what stays measured-as-divergent is
/// what the fold cannot decide: bash's word for `cat <<a\` with a following
/// `a\` is `aa\` (the pinned script's last line has no newline, so bash's
/// trailing lone `\` keeps its backslash; give that line a newline and the
/// pair joins and the word is `aa`) where fdshell's is `aa`, and on the
/// `cat <<a\ ` row bash is **silent** because its word is `a ` while
/// fdshell's escaped trailing space is gone from the word text before the
/// fold (owner: the pass that drops a trailing space before a newline, not
/// the fold). A delimiter line that never arrives is the end-of-file family
/// of task **#364** (both shells read to EOF, warn and run at rc 0 — parity
/// measured 2026-10-29); the word text the message names, and whether it
/// names it at all, is what stays with **#489** — pinned as measured, with
/// the owner named (never silently accepted).
#[test]
fn an_escaped_delimiter_word_at_the_line_end_keeps_its_owners() {
    // The **word-glued continuation family** (task **#489**, arm landed in
    // task **#555**): every row asserts the value both shells now agree on;
    // the four rows whose joined word matches a line are **silent** in both,
    // and the warning rows' `want_err` names the **joined** word the message
    // carries (the message format — bash's `line N:` prefix and its escaping
    // — is task **#364**'s; what is pinned is the word text and whether a
    // warning is printed at all). Measured 2026-11-13 on this branch:
    // bash 5.3.9 against fdshell, stdin /dev/null, script text (the
    // interactive/REPL path is not measured here).
    for (script, want_out, code, want_err) in [
        // Both warn the joined word `ab`, stdout `a b`, rc 0 — word-text
        // parity since #555.
        ("cat <<a\\\nb\na b\n", "a b\n", 0, "wanted 'ab'"),
        // The joined word `ab` MATCHES line 3, so both shells are **silent**
        // and line 3 prints nothing.
        ("cat <<a\\\nb\nab\n", "", 0, ""),
        // `<<-` twin of the matching row: both silent, no stdout.
        ("cat <<-a\\\nb\nab\n", "", 0, ""),
        // io-number twin of the matching row: both silent, nothing on stdout
        // (both bodies are fd 3).
        ("cat 3<<a\\\nb\nab\n", "", 0, ""),
        // Both warn the joined word `ab`, no stdout, rc 0.
        ("cat 3<<a\\\nb\na b\n", "", 0, "wanted 'ab'"),
        // Both warn the joined word `ab`, stdout `a b`, rc 0.
        ("cat <<-a\\\nb\na b\n", "a b\n", 0, "wanted 'ab'"),
        // Both warn the joined word `ab`, stdout `b`, rc 0.
        ("cat <<a\\\nb\nb\n", "b\n", 0, "wanted 'ab'"),
        // The join puts the tab *inside* the line, so the word is `a` and
        // `<TAB>b` is a `cat` argument (`cat: b: No such file or directory`,
        // rc 1, warn word `a`) — bash's value, and fdshell's since #555.
        ("cat <<-a\\\n\tb\nab\n", "", 1, "wanted 'a'"),
        // A double-quoted word: the arm runs inside `"…"` too
        // (`parse/quotes.rs`), so the joined word `ab` matches line 3 and
        // **both shells are silent**.
        ("cat <<\"a\\\nb\"\nab\n", "", 0, ""),
        // A single-quoted word: POSIX gives no escape pair inside `'…'`, so the
        // newline is data and **both shells read the same word** — `a\` +
        // newline + `b` — warn, and print `ab`. The control row: the rule is
        // about the pair, not about quoting (the kill test for the arm's
        // `!single` gate).
        ("cat <<'a\\\nb'\nab\n", "ab\n", 0, "wanted 'a\\\nb'"),
    ] {
        let (out, err, got) = run(script);
        assert_eq!(
            (got, out.as_str()),
            (code, want_out),
            "script {script:?}: stderr={err:?}"
        );
        match want_err {
            // Silent rows: bash prints no warning, and fdshell now matches —
            // the joined word answers the delimiter line.
            "" => assert!(err.is_empty(), "script {script:?}: stderr={err:?}"),
            word => assert!(err.contains(word), "script {script:?}: stderr={err:?}"),
        }
    }
    // #489's rows, pinned as measured 2026-10-29, re-measured 2026-11-11 and
    // re-pinned when #555's fold arm landed: the trailing `\` joins the word
    // with the next line in **both** shells now — fdshell's word is `aa`, `aa`
    // and `Ezzz` — but the rows stay measured-as-divergent where the fold does
    // not decide alone. The first row: bash's word is `a ` and **bash is
    // silent** (line 2 is the terminator) because fdshell's escaped trailing
    // space is gone from the word text **before** the fold (owner: the pass
    // that drops a trailing space before a newline, not the fold — #555's plan
    // says to pin the measured value, not to force the row by touching the
    // walk), so fdshell's joined word is `aa`, the delimiter line never
    // matches and fdshell's run carries the end-of-file warning (task #364).
    // The second row: bash's word is `aa\` (the pinned script's last line has
    // no newline, so bash's trailing lone `\` escapes nothing; give that line
    // a newline and the pair joins and the word is `aa` — which is what
    // fdshell answers, its word text ending in the pair the arm drops). The
    // third row is full parity bar the message format: both shells warn the
    // joined word `Ezzz`, stdout `EOF\n`, rc 0. All rows run at rc 0.
    for (script, want_out) in [
        ("cat <<a\\ \na ", ""),
        ("cat <<a\\\na\\", ""),
        ("cat <<E\\\nzzz\nEOF", "EOF\n"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (code, out.as_str()),
            (0, want_out),
            "script {script:?}: out={out}"
        );
        assert!(
            err.contains("delimited by end-of-file"),
            "script {script:?}: stderr={err:?}"
        );
    }
    // The EOF family of task **#364**, parity on the first row (bash prints
    // the body with its end-of-file warning). The second row keeps a pinned
    // divergence: bash's word ends at the escaped space (`a `) and `b` is a
    // cat argument (`cat: b: No such file`, rc 1), while fdshell's word span
    // takes the whole `a\tb` (owner #347's pair rule) and runs at rc 0 printing
    // the claimed body (measured 2026-10-29).
    for (script, want_out, code) in [
        ("cat <<a\\ b\nX=zzz\nNOPE", "X=zzz\nNOPE\n", 0),
        ("cat <<a\\\tb\n\tbody\n\ta\tb", "\tbody\n\ta\tb\n", 0),
    ] {
        let (out, err, got) = run(script);
        assert_eq!(
            (got, out.as_str()),
            (code, want_out),
            "script {script:?}: stderr={err:?}"
        );
        assert!(
            err.contains("delimited by end-of-file"),
            "script {script:?}: stderr={err:?}"
        );
    }
}

/// Task #347, the `&`-deferred members of the delimiter-word family: the
/// line-opening-`&` **deferral** (`segment/bg.rs::async_ahead`, the #326/#333
/// family) read the next physical line's raw bytes **before** the flush
/// computed that line's region claims, so when the next line was a here-doc's
/// first body line or its delimiter line the deferral swallowed region data.
/// Task **#468** landed the gate at the deferral decisions — the decision asks
/// the one definition of an opaque body (`scan::heredoc::skip` for the physical
/// line) and the deferral survives only when it answers `None` — so every row
/// here is pinned at **bash's value** (re-measured 2026-11-08 on this branch):
/// a line that claims a region ends itself with the region attached, the
/// delimiter line below is region data, and it runs no command. The deferral
/// still owns the rows that claim nothing (`echo a # note` + a line-opening
/// `&`, pinned in
/// `a_comment_terminated_line_starved_rows_reach_parity_and_deferred_rows_keep_their_owners`).
/// The gate's two answers are pinned at segment granularity in
/// `segment/bg/tests.rs::a_line_opening_with_ampersand_defers_the_flush_above_it`.
#[test]
fn a_heredoc_delimiter_word_below_a_line_opening_ampersand_keeps_its_owner_468() {
    // The delimiter line IS the `&` line: with the gate landed (task **#468**)
    // the deferral is suppressed, line 1's own flush claims the region, the
    // delimiter line is structure and no command runs on it — bash's shape (rc
    // 0, silent, the delimiter is `&x`; measured 2026-11-08). The old
    // as-measured half-report (`"&x" not found`) is gone.
    for script in [
        "cat <<\"&x\"\n&x",
        "cat <<'&x'\n&x",
        "cat <<\\&x\n&x",
        "cat << \"&x\"\n&x",
        "cat <<-\"&x\"\n\t&x",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(
            (out.as_str(), code),
            ("", 0),
            "bash agrees: {script:?}: out={out}"
        );
        assert!(err.is_empty(), "bash is silent: {script:?}: stderr={err:?}");
    }
    // The `&&` twin: the delimiter line is the `&`-pair word. It was parity
    // before the gate too (the deferral then ran no command on it), and it
    // stays there (rc 0, **silent**, measured 2026-11-08) — now by the gate:
    // the line claims its region and the `&&` line below is region data.
    let (out, err, code) = run("cat <<\"&&\"\n&&");
    assert_eq!((out.as_str(), code), ("", 0), "bash agrees: out={out}");
    assert!(err.is_empty(), "bash is silent: stderr={err:?}");
    // A `&` word with a space behind it: the delimiter line is region data, so
    // `x` no longer stands as a command word (bash: rc 0, silent; measured
    // 2026-11-08).
    let (out, err, code) = run("cat <<\"& x\"\n& x");
    assert_eq!((out.as_str(), code), ("", 0), "bash agrees: out={out}");
    assert!(err.is_empty(), "bash is silent: stderr={err:?}");
    // The `&` line is a **body** line: the operator's region arrives
    // unbroken — `cat` prints `&x` and `wc -c` says 3, exactly bash's measured
    // output (2026-11-08). The deferral no longer runs the `&` line as a
    // command: the gate suppresses it, so the run ends at rc 0, silent.
    let (out, err, code) = run("cat <<EOF\n&x\nEOF");
    assert_eq!((out.as_str(), code), ("&x\n", 0), "bash agrees: out={out}");
    assert!(err.is_empty(), "bash is silent: stderr={err:?}");
    let (out, err, code) = run("wc -c <<EOF\n&x\nEOF");
    assert_eq!(code, 0, "bash agrees: stderr={err:?}");
    assert!(
        out.starts_with("3"),
        "the body is no longer lost: stdout={out:?}"
    );
    assert!(err.is_empty(), "bash is silent: stderr={err:?}");
}

/// The join × region rows of task #492 (POSIX #2.9), next to
/// `heredoc_leading_newline_is_a_redirect_only_statement` and
/// `a_heredoc_only_statement_is_a_redirect_only_statement`, whose parity rows stay
/// green. A run that wrote a `<<` and ends on the operator keeps its own segment,
/// body included; the region that starts inside the joined run stays inline
/// (extension mode), and the concatenation of the physical lines the operator
/// continues onto happens in the runner (`script/merge.rs`). Measured 2026-10-30
/// against bash 5.3.9 and this build.
#[test]
fn a_line_ending_on_a_cond_operator_joins_across_a_region() {
    for (script, want, rc) in [
        ("true && cat <<B\nbody\nB", "body\n", 0),
        ("false && cat <<B\nbody\nB", "", 1),
        ("false <<B &&\nbody\nB\necho b", "", 1),
        ("echo a <<B &&\nbody\nB\necho b", "a\nb\n", 0),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, rc), "{script}: {err}");
    }
}

/// The **multi-run** half of task #492's family: a `;` on the physical line means
/// the join decision is made for the run whose own text ends on the terminator —
/// the flush's last run — and each `;`-separated run keeps the `(text, bodies)`
/// pair the line's operator order gives it. The join never reaches back over a
/// `;`, and a body never rides onto a run that does not own its operator. Measured
/// 2026-10-30 against bash 5.3.9 (`bash -c`, stdin `/dev/null`, and with the
/// harness's inherited stdin — no row here reads stdin); every row is bash's value,
/// and the same-line spelling of each shape (the plan's acceptance criterion) is
/// pinned beside it.
#[test]
fn a_semicolon_split_line_joining_on_an_operator_keeps_each_runs_body() {
    for (script, want, rc) in [
        (
            "echo a ; cat <<B &&\nbody\nB\necho tail",
            "a\nbody\ntail\n",
            0,
        ),
        (
            "cat <<B ; echo a &&\nbody\nB\necho tail",
            "body\na\ntail\n",
            0,
        ),
        ("false ; cat <<B &&\nbody\nB\necho tail", "body\ntail\n", 0),
        (
            "cat <<B ; cat <<C &&\nb1\nB\nb2\nC\necho tail",
            "b1\nb2\ntail\n",
            0,
        ),
        (
            "echo a ; echo b &&\ncat <<B &&\nbody\nB\necho tail",
            "a\nb\nbody\ntail\n",
            0,
        ),
        // The same-line spellings: what the joined shapes above must produce.
        (
            "echo a ; cat <<B && echo tail\nbody\nB",
            "a\nbody\ntail\n",
            0,
        ),
        (
            "cat <<B ; echo a && echo tail\nbody\nB",
            "body\na\ntail\n",
            0,
        ),
        // A `;`-split line with no line-ending operator, at parity.
        ("echo a ; cat <<B\nbody\nB", "a\nbody\n", 0),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, rc), "{script}: {err}");
    }
}

/// A merge chain with **more than one** operator (task #492): the runner writes the
/// chain as the same-line spelling — one line, space separated — because the parse
/// layer reads a newline as a `;` token (LESSONS: "A `;` token is a newline in
/// disguise") and an operator left at the end of a synthesized line is no operator
/// token for it; a newline separator splits the chain back into statements and loses
/// every operator but the first. Every joined spelling is pinned beside its same-line
/// spelling, at bash 5.3.9's value (measured 2026-10-30 against bash 5.3.9 with stdin
/// `/dev/null` **and** with the harness's inherited stdin — no row here reads stdin).
/// A comment tail of the operator survives the join, and a quoted newline inside a
/// link stays a newline. The last row is the intersection with the end of input — an
/// operator with nothing behind it, where bash reports rc 2 and task #367's rule
/// reports at fdshell's rc 1, and a statement that already ran stays run.
#[test]
fn a_merge_chain_with_two_operators_is_one_statement() {
    for (script, want, rc) in [
        (
            "cat <<B &&\nbody\nB\necho x &&\necho tail",
            "body\nx\ntail\n",
            0,
        ),
        (
            "cat <<B &&\nbody\nB\ncat <<C &&\nc1\nC\necho tail",
            "body\nc1\ntail\n",
            0,
        ),
        (
            "echo a ; cat <<B &&\nbody\nB\necho x &&\necho tail",
            "a\nbody\nx\ntail\n",
            0,
        ),
        (
            "cat <<B &&\nbody\nB\necho x && echo tail && echo more",
            "body\nx\ntail\nmore\n",
            0,
        ),
        (
            "cat <<B &&\nbody\nB\ncat <<C &&\nc1\nC\ncat <<D &&\nd1\nD\necho tail",
            "body\nc1\nd1\ntail\n",
            0,
        ),
        // The same-line spellings: what the joined rows above must produce.
        (
            "cat <<B && echo x && echo tail\nbody\nB",
            "body\nx\ntail\n",
            0,
        ),
        (
            "cat <<B && cat <<C && echo tail\nbody\nB\nc1\nC",
            "body\nc1\ntail\n",
            0,
        ),
        (
            "echo a ; cat <<B && echo x && echo tail\nbody\nB",
            "a\nbody\nx\ntail\n",
            0,
        ),
        (
            "cat <<B && cat <<C && cat <<D && echo tail\nb1\nB\nc1\nC\nd1\nD",
            "b1\nc1\nd1\ntail\n",
            0,
        ),
        (
            "cat <<B && echo x && echo tail && echo more\nbody\nB",
            "body\nx\ntail\nmore\n",
            0,
        ),
        // The comment tail of the operator: bash's lexer discards it, and the join
        // reaches the line behind it.
        ("cat <<B && #c\nbody\nB\necho tail", "body\ntail\n", 0),
        (
            "cat <<B &&\nbody\nB\necho x && #c\necho tail",
            "body\nx\ntail\n",
            0,
        ),
        // A quoted newline inside a link stays a newline of that link's own word.
        ("cat <<B &&\nbody\nB\necho \"x\ny\"", "body\nx\ny\n", 0),
        // The end-of-input side: nothing behind the operator, so bash stops at rc 2
        // and task **#367**'s report fires — at fdshell's rc 1, and only for the
        // list it sees: the `echo a` before the `;` already ran and stays run.
        ("echo a ; cat <<B &&\nbody\nB", "a\n", 1),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, rc), "{script}: {err}");
    }
}

/// The family pin's next step (task #492): a chain whose non-region link is itself a
/// **scan-joined run** of three or more physical lines. Such a run carries the newlines
/// the scan stepped over as the operator's terminator inside its own text, and the chain
/// writes every one of them as a space (`script/merge/chain.rs`, the offsets ride on
/// `Segment::Statement::joins`). Left as newlines they are `;` tokens for the parse layer
/// (LESSONS: "A `;` token is a newline in disguise"), the operator at the end of the run's
/// second line stops being an operator token, and the chain splits back into statements and
/// loses every operator but the first. Measured 2026-10-30 against bash 5.3.9, the `master`
/// build before the fix and this build (`bash -c`, stdin `/dev/null` **and** the harness's
/// inherited stdin — no row here reads stdin): every joined spelling sits at bash's value
/// **and** at its same-line spelling's — which is where the 3-, 4- and 5-line rows sat on
/// `master` and did **not** sit before this step (they printed `body/c1/c2 &&`). The
/// comment row is the documented exception: a comment's terminating newline is **data**
/// (the parse layer reads comment text only up to it, so a space would let the comment
/// swallow the links behind it), the chain still splits there, and the row keeps its
/// measured value — not bash's `body/c1/c2/last`, 0. Closing that row needs the parse layer
/// to discard comment text, a rule its owner layer holds; the decision is the user's.
#[test]
fn a_scan_joined_run_of_three_lines_is_written_on_one_line() {
    for (script, want, rc) in [
        (
            "cat <<B &&\nbody\nB\necho c1 &&\necho c2 &&\necho last",
            "body\nc1\nc2\nlast\n",
            0,
        ),
        (
            "cat <<B && echo c1 && echo c2 && echo last\nbody\nB",
            "body\nc1\nc2\nlast\n",
            0,
        ),
        (
            "cat <<B &&\nbody\nB\necho c1 &&\nfalse &&\necho last",
            "body\nc1\n",
            1,
        ),
        (
            "cat <<B && echo c1 && false && echo last\nbody\nB",
            "body\nc1\n",
            1,
        ),
        ("echo c1 &&\necho c2 &&\necho last", "c1\nc2\nlast\n", 0),
        ("echo c1 && echo c2 && echo last", "c1\nc2\nlast\n", 0),
        (
            "cat <<B &&\nbody\nB\necho c1 &&\necho c2 &&\necho c3 &&\necho last",
            "body\nc1\nc2\nc3\nlast\n",
            0,
        ),
        (
            "cat <<B && echo c1 && echo c2 && echo c3 && echo last\nbody\nB",
            "body\nc1\nc2\nc3\nlast\n",
            0,
        ),
        (
            "cat <<B &&\nbody\nB\necho c1 &&\necho c2 &&\necho c3 &&\necho c4 &&\necho last",
            "body\nc1\nc2\nc3\nc4\nlast\n",
            0,
        ),
        (
            "cat <<B &&\nbody\nB\necho x &&\necho tail && echo end",
            "body\nx\ntail\nend\n",
            0,
        ),
        (
            "cat <<B && echo x && echo tail && echo end\nbody\nB",
            "body\nx\ntail\nend\n",
            0,
        ),
        (
            "cat <<B &&\nbody\nB\necho c1 &&\necho c2 &&\necho last #c",
            "body\nc1\nc2\nlast\n",
            0,
        ),
        (
            "cat <<B &&\nbody\nB\necho c1 && #c\necho c2 &&\necho last",
            "body\nc1\nc2 && echo last\n",
            0,
        ),
    ] {
        let (out, err, code) = run(script);
        assert_eq!((out.as_str(), code), (want, rc), "{script}: {err}");
    }
}
