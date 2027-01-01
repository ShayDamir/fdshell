#![allow(clippy::unwrap_used)]

use std::process::{Command, Stdio};
use std::str;
use testutil::scratch;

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

/// Every expression is assigned to a variable, then all variables are printed
/// with `printf "[%s]"`. The assignment word is unquoted, so the pattern bytes
/// stay live (a fully quoted word makes them literal — pinned by
/// `enclosing_quotes_make_pattern_bytes_literal`), and `printf` keeps the empty
/// results visible (`echo` drops an empty unquoted word, as bash does).
/// All pinned values are the bash 5.3.9 outputs measured on this machine.
fn strips(defs: &str, exprs: &[&str]) -> String {
    let mut script = String::from(defs);
    let mut prints = Vec::new();
    for (i, e) in exprs.iter().enumerate() {
        script.push_str(&format!("; r{i}={e}"));
        prints.push(format!("\"$r{i}\""));
    }
    let (out, err, code) = run(&format!("{script}; printf \"[%s]\" {}", prints.join(" ")));
    assert_eq!(code, 0, "stderr={err}");
    out
}

// --- the anchored shortest/longest prefix and suffix ---

#[test]
fn prefix_and_suffix_strips_match_bash() {
    // bash 5.3.9 pins, measured on this machine: `#`/`##` anchor at the start,
    // `%`/`%%` at the end, shortest/longest.
    assert_eq!(
        strips(
            "v=abcabc",
            &[
                "${v#a}",
                "${v##a}",
                "${v#a*c}",
                "${v##a*c}",
                "${v%?}",
                "${v%%abc}",
                "${v#c*}",
                "${v#z}",
            ]
        ),
        "[bcabc][bcabc][abc][][abcab][abc][abcabc][abcabc]"
    );
}

#[test]
fn star_pattern_shortest_and_longest_in_both_directions() {
    assert_eq!(
        strips("s=aXbXc", &["${s#*X}", "${s##*X}", "${s%X*}", "${s%%X*}"]),
        "[bXc][c][aXb][a]"
    );
}

#[test]
fn longest_star_empties_the_whole_value() {
    // The bounds of `strip_len`: a longest candidate of the full length, and the
    // `n - k` suffix slice, both give the empty result.
    assert_eq!(
        strips(
            "v=aaaa",
            &[
                "${v##a*}", "${v%%a*}", "${v#a*}", "${v%a*}", "${v##*a}", "${v%%*a}",
            ]
        ),
        "[][][aaa][aaa][][]"
    );
    assert_eq!(strips("v=abca", &["${v##a*}", "${v%%*a}"]), "[][]");
}

#[test]
fn prefix_and_suffix_on_a_value_ending_with_the_pattern() {
    // The `#`/`%` direction pin: `v=abca` starts and ends with `a`.
    assert_eq!(
        strips("v=abca", &["${v#a}", "${v%a}", "${v##a}", "${v%%a}"]),
        "[bca][abc][bca][abc]"
    );
}

#[test]
fn path_strips() {
    assert_eq!(
        strips(
            "p=/a/b/c.txt",
            &[
                "${p##*/}", "${p%.*}", "${p%/*}", "${p%%/*}", "${p#*/}", "${p#*/*}",
            ]
        ),
        "[c.txt][/a/b/c][/a/b][][a/b/c.txt][a/b/c.txt]"
    );
}

#[test]
fn dot_is_ordinary_in_a_word_pattern() {
    // No FNM_PERIOD rule: a leading `*`/`?` may consume a leading `.`
    // (`d=.abc; ${d#*c}` strips the whole value), unlike the pathname glob.
    assert_eq!(
        strips(
            "d=.abc",
            &["${d#*c}", "${d#c*}", "${d##*}", "${d#?}", "${d#.*}"]
        ),
        "[][.abc][][abc][abc]"
    );
    assert_eq!(strips("q=a.b.c", &["${q%%.*}", "${q%.*}"]), "[a][a.b]");
}

#[test]
fn empty_pattern_and_star_strip_nothing_shortest_all_longest() {
    assert_eq!(
        strips(
            "v=abcabc",
            &[
                "${v#}", "${v##}", "${v%}", "${v%%}", "${v#*}", "${v##*}", "${v%*}", "${v%%*}",
            ]
        ),
        "[abcabc][abcabc][abcabc][abcabc][abcabc][][abcabc][]"
    );
}

#[test]
fn no_match_leaves_the_value_whole() {
    assert_eq!(
        strips(
            "v=abcabc",
            &[
                "${v#z}", "${v#a#}", "${v#a%b}", "${v#a,b}", "${v#[]}", "${v#[a}", "${v#[]a}",
            ]
        ),
        "[abcabc][abcabc][abcabc][abcabc][abcabc][abcabc][abcabc]"
    );
}

#[test]
fn bracket_ranges_negation_and_classes() {
    assert_eq!(
        strips(
            "v=abcabc",
            &[
                "${v#[ab]*}",
                "${v#[a-b]*}",
                "${v#[!b]*}",
                "${v#[a-c]bc}",
                "${v#[[:alpha:]]bc}",
                "${v#[abc]}",
                "${v#[^b]*}",
                "${v#[^a-c]bc}",
                "${v#[^^]*}",
                "${v#[^]}",
                "${v#[\"^\"]b}",
                "${v#[a^]*}",
            ]
        ),
        "[bcabc][bcabc][bcabc][abc][abc][bcabc][bcabc][abcabc][bcabc][abcabc][abcabc][bcabc]"
    );
}

#[test]
fn escaped_and_quoted_pattern_bytes_are_literal() {
    // `\X` is a literal pair and a quoted pattern byte is literal (bash, with
    // the word unquoted): the `*` matches nothing, so the value stays whole.
    let (out, err, code) = run("esc=a*c; printf \"[%s]\" ${esc#\\*} ${esc#\"*\"} ${esc#\"a\"c}");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[a*c][a*c][a*c]");
    // An escape pair that consumes the first byte strips it (bash).
    let (out, err, code) = run("esc=a*c; printf \"[%s]\" ${esc#a\\*}");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[c]");
}

#[test]
fn quoted_pattern_bytes_keep_their_mask_bit_in_the_braces() {
    // The pattern's mask is the word's mask slice, so a quoted pattern byte is
    // literal and an unquoted one is live, in any order.
    assert_eq!(
        strips(
            "v=abcabc",
            &["${v#\"a\"b}", "${v#\"ab\"}", "${v#a\"b\"}", "${v#\"a\"}",]
        ),
        "[cabc][cabc][cabc][bcabc]"
    );
    let (out, err, code) = run(
        "v=abcabc; printf \"[%s]\" ${v#\"[\"a]} ${v#\"[\"a][b]} ${v#\"a\"b} ${v#a\"b\"} ${v#\"ab\"}",
    );
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[abcabc][abcabc][cabc][cabc][cabc]");
}

#[test]
fn stripped_result_is_a_normal_word_and_globs() {
    // `a*x` stripped to `*x` is an unquoted pattern word, so it globs to the
    // scratch file `zx` — and a fully quoted word stays literal.
    let _scratch = scratch("pattern");
    std::fs::write(_scratch.join("zx"), "").unwrap();
    let dir = _scratch.to_str().unwrap().to_string();
    let (out, err, code) = run(&format!("cd {dir}; v=a*x; echo ${{v#a}}"));
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "zx\n");
    let (out, err, code) = run(&format!("cd {dir}; v=a*x; echo \"${{v#a}}\""));
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "*x\n");
}

// --- the operator scan is positional ---

#[test]
fn colon_and_pattern_operators_keep_their_positional_precedence() {
    // The first operator byte wins: `${v#a:}` is the pattern `a:` (no match),
    // `${v:-x#y}` stops at the colon so `#` stays inside the colon word, and
    // `${var:x:-w}` is the substring arm from task #175 — the `:` is the marker
    // and `x:-w` the body: offset `x` → 0, length `-w` → 0, so the empty slice
    // (bash parity; the name no longer keeps its own `:`).
    let (out, err, code) = run("v=abcabc; printf \"[%s]\" ${v#a:} ${v:-x#y} ${v#a,b}");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[abcabc][abcabc][abcabc]");
    let (out, err, code) = run("var:x=v; printf \"[%s]\" \"${var:x:-w}\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[]");
}

#[test]
fn single_char_operators_are_not_pattern_operators() {
    // The single-char spellings are the word-carrying family's, not the pattern
    // family's: `${v+a#y}` is the `+` arm with the word `a#y` and `${v=a#b}` the
    // `=` arm with `a#b`, both measured on bash 5.3.9 — and with `v` set
    // non-empty the value wins the `=` arm, so it is `[abcabc]` there. The
    // `${v:v}` row is the lone-`:` substring from task #175: offset `v` is a
    // non-numeric name, arithmetic answers 0, and the whole value is the slice
    // (bash parity).
    assert_eq!(
        strips("v=abcabc", &["${v+a#y}", "${v=a#b}", "${v:v}"]),
        "[a#y][abcabc][abcabc]"
    );
}

#[test]
fn pattern_may_contain_the_operator_bytes() {
    assert_eq!(
        strips("v=abcabc", &["${v#a#}", "${v#a%b}", "${v#}x}", "${v#a}x}"]),
        "[abcabc][abcabc][abcabcx}][bcabcx}]"
    );
    // The first `}` closes the brace; the tail is literal.
    let (out, err, code) = run("v=abcabc; echo \"${v#}x}\" \"${v#a}x}\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "abcabcx} bcabcx}\n");
}

// --- names: indirect, unset, assignment, nounset ---

#[test]
fn indirect_name_with_a_pattern() {
    assert_eq!(
        strips("ind=v; v=abcabc", &["${!ind#a}", "${!ind%bc}", "${!ind}"]),
        "[bcabc][abca][abcabc]"
    );
}

#[test]
fn unset_parameter_expands_to_empty_with_a_pattern() {
    // Task #487: an empty def makes the helper's script **open** on the `;` —
    // the scan unit's head — so this row is the line-leading separator family
    // and reports (bash rc 2, syntax error near `;` — the message names the
    // token, matching exactly). The pattern family's expansions stay pinned on
    // rows whose defs are non-empty (the row below).
    let (out, err, code) = run("; r0=${undef#q}; r1=${undef%%*}; printf \"[%s]\" \"$r0\" \"$r1\"");
    assert_eq!((out.as_str(), code), ("", 1), "bash rc 2: {err}");
    assert!(err.contains("expected command before ';'"), "{err}");
    assert_eq!(strips("empty=", &["${empty#*}"]), "[]");
}

#[test]
fn nounset_bails_an_unbound_pattern_parameter() {
    // The pattern family has no word to fall back on, so `set -u` bails it.
    for script in [
        "set -u; printf \"[%s]\" \"${undef#q}\"",
        "set -u; printf \"[%s]\" \"${undef#*}\"",
    ] {
        let (_out, err, code) = run(script);
        assert_eq!(code, 1, "stderr={err}");
        assert!(err.contains("undef: unbound variable"), "stderr={err}");
    }
    let (out, err, code) = run("set -u; v=abcabc; printf \"[%s]\" \"${v#q}\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[abcabc]");
}

#[test]
fn nounset_bails_the_indirect_with_a_pattern() {
    let (_out, err, code) = run("set -u; printf \"[%s]\" \"${!nope#a}\"");
    assert_eq!(code, 1, "stderr={err}");
    assert!(
        err.contains("nope: invalid indirect expansion"),
        "stderr={err}"
    );
    // `p` names the indirect name `n`, which is unbound: bash's message keeps
    // the `!`.
    let (_out, err, code) = run("set -u; p=n; printf \"[%s]\" \"${!p#a}\"");
    assert_eq!(code, 1, "stderr={err}");
    assert!(err.contains("!p: unbound variable"), "stderr={err}");
    let (_out, err, code) = run("set -u; ind=nope; printf \"[%s]\" \"${!ind#a}\"");
    assert_eq!(code, 1, "stderr={err}");
    assert!(err.contains("!ind: unbound variable"), "stderr={err}");
    let (out, err, code) = run("set -u; ind=v; v=abcabc; printf \"[%s]\" \"${!ind#a}\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[bcabc]");
}

#[test]
fn empty_indirect_target_value_is_a_value_under_nounset() {
    // Task #256, case 1 — parity, measured against bash 5.3.20 on 2026-12-11
    // (the task's own table was measured on bash 5.3.9 against a pre-#106
    // master and claimed rc 1 here; since #106 the pattern family answers a
    // bound-but-empty target through `param_value`'s `Some(val)` arm, so the
    // empty target value is a value and the nounset bail needs an **unbound**
    // target — the row above). Every operator spelling and the plain arm agree.
    assert_eq!(
        strips(
            "set -u; x=; v=x",
            &["${!v#q}", "${!v%q}", "${!v##q}", "${!v%%q}"]
        ),
        "[][][][]"
    );
    // The same without `set -u`: the value is empty either way.
    assert_eq!(strips("x=; v=x", &["${!v#q}", "${!v%q}"]), "[][]");
    // The plain `${!v}` arm is at parity too (LESSONS: "The nounset rule is
    // operator-family-dependent, the indirect rule is not").
    assert_eq!(strips("set -u; x=; v=x", &["${!v}"]), "[]");
    // Control row: a **non-empty** target proves the expansion runs (LESSONS:
    // an empty expansion asserts nothing without a bound non-empty probe).
    assert_eq!(strips("set -u; x=ab; v=x", &["${!v#q}"]), "[ab]");
}

#[test]
fn nounset_stays_exempt_for_the_colon_operators() {
    // The colon family supplies its own word, so `set -u` never bails it.
    let (out, err, code) =
        run("set -u; printf \"[%s]\" \"${undef:-x}\" \"${undef:+y}\" \"${undef:-x#a}\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[x][][x#a]");
}

#[test]
fn assignment_form_stores_the_stripped_value() {
    // `x=${v#a}` is the bare-assignment path, so `x` holds the stripped text.
    assert_eq!(
        strips("v=abcabc; x=${v#a}", &["${x#b}", "$x"]),
        "[cabc][bcabc]"
    );
}

#[test]
fn set_f_does_not_change_the_pattern_operators() {
    // `noglob` is a pathname-glob option; a word pattern is matched with no
    // filesystem, so `set -f` is a no-op here (bash measures the same).
    let (out, err, code) = run("set -f; v=abcabc; printf \"[%s]\" ${v#*a} ${v#?} ${v%%abc}");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[bcabc][bcabc][abc]");
}

#[test]
fn unclosed_brace_stays_literal() {
    let (out, err, code) = run("v=abcabc; printf \"[%s]\" \"${v#a\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[${v#a]");
}

#[test]
fn long_value_with_no_match_stays_whole() {
    // 10 000 chars with no match: the candidate scan is iterative, so this
    // proves a future change cannot turn it into recursion (LESSONS).
    let script = "long=$(printf a%.0s {1..10000}); printf \"%s\" ${long#zz} | cut -c1-3";
    let (out, err, code) = run(script);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "aaa\n");
    // A longest star that matches the whole value empties it (bash).
    let (out, err, code) = run("long=$(printf a%.0s {1..10000}); printf \"%s\" ${long##a*}");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "");
}

#[test]
fn pattern_word_expansion_matrix() {
    // Task #174: all four operators run a trigger-carrying word through the
    // word pipeline, so `$()`, `$name`, `$(( ))`, backtick and the mixed
    // spelling reach the matcher as pattern text. Every value is bash
    // 5.3.20's own, re-measured on this machine 2026-12-07.
    assert_eq!(
        strips(
            "v=abcabc; n=abc",
            &[
                "${v#$(printf abc)}",
                "${v##$(printf abc)}",
                "${v%$(printf abc)}",
                "${v%%$(printf abc)}",
                "${v#$n}",
                "${v#$((1+1))}",
                "${v#`printf abc`}",
                "${v##`printf abc`}",
                "${v%`printf abc`}",
                "${v%%`printf abc`}",
                "${v#$n$(printf abc)}",
            ]
        ),
        "[abc][abc][abc][abc][abc][abcabc][abc][abc][abc][abc][]"
    );
}

#[test]
fn the_matcher_sees_the_output_mask() {
    // The pair that proves the matcher reads the **pipeline's output mask**:
    // an expansion's `*` is a metacharacter (its bytes come out unquoted), a
    // quoted reference's result stays literal (bash values, re-measured).
    assert_eq!(
        strips("v=abcabc; p='a*'", &["${v#$p}", "${v#\"$p\"}"]),
        "[bcabc][abcabc]"
    );
}

#[test]
fn pattern_word_policies() {
    // Surface policy, each row bash-measured 2026-12-07: tilde arm off,
    // `%fd` arm off, the matcher consumes escape pairs, a plain `(`/`{` opens
    // no level (the deliberate difference from the gobbler/region_scan rule,
    // whose pins live in `substitute/brace/scan/tests.rs`), and a nested
    // `$( … )` span swallows the `}` inside it.
    assert_eq!(strips("HOME=/h; v=/h_zz", &["${v#~*}"]), "[/h_zz]");
    assert_eq!(strips("v=xy; x=1", &["${v#%x}"]), "[xy]");
    assert_eq!(strips("v=abcabc", &["${v#[a\\]]}"]), "[bcabc]");
    assert_eq!(
        strips("v=abcabc; p=a", &["${v#$(printf \"%s\" $p)}"]),
        "[bcabc]"
    );
    assert_eq!(strips("v='a(b}c'", &["${v#a(b}"]), "[}c]");
    assert_eq!(strips("v='a{b}c'", &["${v#a{b}"]), "[}c]");
    assert_eq!(strips("v='ab}zzz'", &["${v#$(printf '%s}' ab)}"]), "[zzz]");
    assert_eq!(strips("v=abcabc; n=v", &["${v#${n}}"]), "[abcabc]");
    // With a trigger byte the word runs the pipeline and the arm-policy gate
    // is live; each row is bash's own value, measured 2026-12-07. A pinned
    // row without a trigger byte above never reaches the gate.
    assert_eq!(
        strips("HOME=/h; p=z; v='/h/zz'", &[r"${v#~/*$p}"]),
        "[/h/zz]" // bash: [z] — bash's tilde arm fires on `~/`; this surface keeps
                  // it literal (the documented policy — the gate's live row).
    );
    assert_eq!(strips("v=xy; p=y; y=1", &[r"${v#%$p}"]), "[xy]");
    assert_eq!(strips("v=abcabc; p=a", &[r"${v#$p[a\]]}"]), "[abcabc]");
    // A quoted region inside a trigger-carrying word keeps its bytes literal
    // through the pipeline (the mask alignment of the byte-slice rule).
    assert_eq!(strips("v=abcabc; p='a*'", &[r#"${v#"$p\]x"}"#]), "[abcabc]");
    // The kept escape pair reaches the matcher through the pipeline (bash's
    // value, measured 2026-12-07): the bracket members are `a` and `]`, and
    // dropping the pair from the word text would empty the bracket.
    assert_eq!(strips("v='a]x'; p=a", &[r"${v#$p[a\]]}"]), "[x]");
    // The counter's mask boundary: the pipeline's kept pair bytes feed the
    // matcher and the quoted `*` stays literal; dropping or doubling the pair
    // changes the match (bash value re-measured 2026-12-07).
    assert_eq!(strips("v='a]*zz'; p=a", &[r#"${v#$p\]*"*"}"#]), "[zz]");
}

#[test]
fn pattern_family_join_rows() {
    // The `$@`/`$*` join for the pattern family (Join::Args, confirmed by the
    // two default-IFS rows). Every value is bash 5.3.20's own, re-measured;
    // the `$@`-under-`IFS=,` row is a named measured divergence: bash joins
    // `$@` on spaces whatever `IFS` is, fdshell joins it on `IFS`.
    assert_eq!(
        strips("set -- a b; v='a b'", &["${v#$@}", "${v#$*}"]),
        "[][]"
    );
    assert_eq!(
        strips("IFS=,; set -- a b; v='a b'", &["${v#$*}"]),
        "[a b]" // bash too: the pattern `a,b` matches nothing.
    );
    assert_eq!(
        strips("IFS=,; set -- a b; v='a b'", &["${v#$@}"]),
        "[a b]" // bash: [] — fdshell joins `$@` on IFS here.
    );
}

#[test]
fn name_arms_with_nested_regions_are_measured_divergences() {
    // The scanner reads these names whole. Task #706 closes the length arm's
    // face: `${#v$(printf x)}` is `v$(printf x)` — neither a parameter name nor
    // an identifier — so it now bails `v$(printf x): invalid variable name` at
    // rc 1, where bash says `bad substitution` rc 1 (the wording is the
    // remaining divergence). The **value** arm keeps answering `[]` rc 0 (the
    // #106/#173 shape) and `${!n}` stays rc 0 in both shells. Values re-measured
    // against bash 5.3.20 on this host.
    let (out, err, code) = run("v=abcabc; n=abc; printf \"[%s]\" \"${v$(printf x)}\"");
    assert_eq!((out.as_str(), code), ("[]", 0), "stderr={err}"); // bash: rc 1, bad substitution
    let (out, err, code) = run("v=abcabc; n=abc; printf \"[%s]\" \"${#v$(printf x)}\"");
    assert_eq!(code, 1, "stderr={err}");
    assert_eq!(out.as_str(), "");
    assert!(
        err.contains("v$(printf x): invalid variable name"),
        "stderr={err}"
    );
    let (out, err, code) = run("v=abcabc; n=abc; printf \"[%s]\" \"${!n}\"");
    assert_eq!((out.as_str(), code), ("[]", 0), "stderr={err}"); // bash parity
}

// --- accepted divergences from bash (README) ---

#[test]
fn pattern_word_is_expanded() {
    // Task #174: a pattern word with a trigger byte runs the word pipeline,
    // so `$()`/`$name`/`$(( ))`/backtick expansions reach the matcher as
    // pattern text (every value here is bash 5.3.20's own, re-measured).
    assert_eq!(
        strips("v=abcabc", &["${v#$(printf abc)}", "${v#$v}"]),
        "[abc][]"
    );
}

#[test]
fn enclosing_quotes_make_pattern_bytes_literal() {
    // fdshell's quote rule is byte-level: a quoted pattern byte is literal, and
    // a fully quoted word masks every pattern byte. bash removes the enclosing
    // quotes before matching, so it strips; the unquoted forms match bash.
    let (out, err, code) = run("v=abcabc; printf \"[%s]\" \"${v#a*c}\" \"${v#a}\" \"${v#z}\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[abcabc][bcabc][abcabc]");
    // The unquoted forms match bash; the assignment form keeps the empty
    // longest result visible (an unquoted empty word is dropped, as in bash).
    assert_eq!(strips("v=abcabc", &["${v#a*c}", "${v##a*c}"]), "[abc][]");
    // A pattern with a quoted byte inside the braces is literal in both shells.
    let (out, err, code) = run("esc=a*c; printf \"[%s]\" ${esc#\"*\"}");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[a*c]");
}

#[test]
fn assignment_value_keeps_its_quote_mask() {
    // Task #217: the bare-assignment path expands its value with the value
    // word's own mask, so a quoted `[` in the pattern stays literal here and
    // nothing strips — as in bash (which treats the quoted `[` literally too).
    // The empty mask that made fdshell strip `a` was the bug; the sibling of
    // `quoted_pattern_byte_in_an_assignment_value_stays_literal` above.
    assert_eq!(strips("v=abcabc", &["${v#\"[\"a]}"]), "[abcabc]");
}

#[test]
fn unquoted_space_inside_the_braces_is_one_word() {
    // Task #707: the tokenizer keeps an unquoted `${ … }` region whole, so the
    // space is word content and the strip runs — both unquoted spellings are
    // bash parity now (`[b]`, re-measured). The unquoted form used to end the
    // word at the space and read the trailing `}` as a command path.
    let (out, err, code) = run("sp=\"a b\"; r=${sp#* }; printf \"[%s]\" \"$r\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[b]");
    let (out, err, code) = run("sp=\"a b\"; printf \"[%s]\" ${sp#* }");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[b]");
    // The field-splitting consequence of one word: the strip's result is one
    // field, so `$#` is 1 where the split spelling made it 2 (bash 1,
    // re-measured).
    let (out, err, code) = run("sp=\"a b\"; set -- ${sp#* }; printf \"%s\\n\" \"$#\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "1\n");
    // A fully quoted word keeps the pattern literal, so its space stays content
    // and nothing strips — `[a b]` inside the `[%s]` wrapper (both shells).
    let (out, err, code) = run("sp=\"a b\"; printf \"[%s]\" \"[${sp#* }]\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[[a b]]");
}

#[test]
fn a_braced_region_keeps_a_paren_and_a_plain_brace() {
    // Task #707: the region's rule is the body scanner's sibling rule — `${`
    // opens a level and its `}` closes one, and a **plain** `{`/`(` opens
    // nothing (`substitute/brace/scan.rs`). A `)` inside the region is a word
    // byte, so it cannot end the word or emit a separator token; a plain `{`
    // opens no level, so the region still ends at its own `}`. Both rows are
    // bash parity, measured on 5.3.20.
    let (out, err, code) = run("v=abcabc; printf \"[%s]\" \"${v#)}\" ${v#)}");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[abcabc][abcabc]");
    let (out, err, code) = run("v=\"a{b}c\"; printf \"[%s]\" ${v#a{b} x}");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[}c][x}]");
}

#[test]
fn an_unterminated_region_stays_one_verbatim_word() {
    // The measured divergence of task #707: bash bails at rc 2 (`unexpected EOF
    // while looking for matching '}'`), fdshell keeps the region whole and
    // prints it verbatim at rc 0 — and the verbatim text is expansion output, so
    // its unquoted space field-splits like any unquoted expansion (`[${v#a][b]`,
    // the format reused for the second field). No new error class here.
    let (out, err, code) = run("v=abcabc; printf \"[%s]\" ${v#a b");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[${v#a][b]");
}

#[test]
fn escaped_brace_in_a_pattern_is_consumed_by_the_matcher() {
    // Task #174: the scanner skips the escape pair whole, so the pattern
    // reaches its `}` and the matcher consumes the pair — no match, the value
    // stays whole (bash's `[abcabc]`, re-measured; the unquoted spelling too).
    let (out, err, code) = run("v=abcabc; printf \"[%s]\" \"${v#a\\}b}\" ${v#a\\}b}");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[abcabc][abcabc]");
}

#[test]
fn empty_name_with_a_pattern_operator_is_a_name() {
    // A pattern operator at index 0 leaves an empty name, so the braced content
    // is read as the parameter name: the nounset message names it (master's
    // `%x: unbound variable`, STYLE §4.7) and the unset parameter expands to
    // the empty string at rc 0. bash rejects every form (`bad substitution`,
    // rc 1) — the rc-1 nounset parity is fdshell's only shape of these inputs.
    let (out, err, code) = run("printf \"[%s]\" \"${%x}\" \"${%x#y}\" \"${%}\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[][][]");
    for (script, name) in [
        ("set -u; printf \"[%s]\" \"${%x}\"", "%x"),
        ("set -u; printf \"[%s]\" \"${%x#y}\"", "%x#y"),
        ("set -u; printf \"[%s]\" \"${%}\"", "%"),
    ] {
        let (_out, err, code) = run(script);
        assert_eq!(code, 1, "stderr={err}");
        let want = format!("{name}: unbound variable");
        assert!(err.contains(&want), "stderr={err}");
    }
}

#[test]
fn literal_braced_guards_stay_green_under_nounset() {
    // The degenerate-name guard runs ahead of the operator dispatch, so `set -u`
    // keeps `${}` an accepted rc-0 literal and the length arm's `[0]` (bash
    // measures `${#}` as `[0]` rc 0 under `set -u` too). `${!}` split out of
    // this row in task #784: under `set -u` with no job it now bails
    // `!: unbound variable` (rc 1, bash parity), pinned in
    // `tests/unset_expand.rs::nounset_bang_spellings_bail_without_a_job`.
    let (out, err, code) = run("set -u; printf \"[%s]\" \"${}\" \"${#}\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[${}][0]");
    let (out, err, code) = run("printf \"[%s]\" \"${}\" \"${!}\" \"${#}\"");
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[${}][][0]");
}

#[test]
fn positional_parameter_in_braces_is_the_parameter() {
    // `${1#a}` is the positional parameter `1`, not a variable named `1`
    // (task #177): the plain, colon and pattern arms all read the parameter, and
    // an out-of-range index stays unset. Every value is the bash 5.3.9 output
    // measured on this machine; `${0}` is fdshell's program name `sh` in `-c`
    // mode (the README's `$0` divergence).
    assert_eq!(
        strips(
            "set -- a b c",
            &[
                "${1}", "${1#a}", "${1#c}", "${3%b}", "${2:-z}", "${4:-z}", "${4:+p}", "${3:?m}",
                "${10}", "${01}", "${0}",
            ],
        ),
        "[a][][a][c][b][z][][c][][a][sh]"
    );
}

#[test]
fn length_operator_with_a_pattern_body_is_a_name_the_guard_rejects() {
    // `${#v#a}` is `bad substitution` (rc 1) in bash: the body up to `}` is the
    // whole name, and `v#a` is neither a parameter name nor an identifier. Task
    // #706 makes fdshell reject it too — `v#a: invalid variable name` at rc 1,
    // bash's rc with the family's own wording (README). Task #173 pinned the
    // old `0` rc 0 answer here.
    let (out, err, code) = run("v=abcabc; printf \"[%s]\" \"${#v#a}\"");
    assert_eq!(code, 1, "stderr={err}");
    assert_eq!(out, "");
    assert!(err.contains("v#a: invalid variable name"), "stderr={err}");
}

/// A `for … in` word now runs the argument substitution pipeline (task #131),
/// so a `${zz:?}` in the list is an error: rc 1 with bash's message, and the
/// body never runs. bash's `-c` mode exits 127 (docs/lessons/ accepts the rc
/// asymmetry); fdshell's top-level bail is rc 1, as everywhere else.
#[test]
fn for_list_param_operator_error() {
    let (out, err, code) = run("for w in ${zz:?}; do echo hit; done; echo after");
    assert_eq!(code, 1, "stderr={err}");
    assert!(
        err.contains("zz: parameter null or not set"),
        "stderr={err:?}"
    );
    assert_eq!(out, "");
}

/// Accepted divergence (task #177, the pattern-op face of the `${@}`/`${*}`
/// one-string rule): the braced join is a single string, so the operator strips
/// **it**, where bash strips every positional word. `IFS=,` joins `a b c` into
/// `a,b,c`, and the shortest prefix `a,` strips from the join; bash strips `a,`
/// from each of `a`, `b`, `c` (no match) and prints `[a,b,c]` / `[a][b][c]`.
#[test]
fn pattern_operator_on_a_braced_join_strips_the_joined_string() {
    for script in [
        r#"IFS=,; set -- a b c; printf "[%s]" "${*#a,}""#,
        r#"IFS=,; set -- a b c; printf "[%s]" "${@#a,}""#,
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?} must expand, stderr={err}");
        assert_eq!(&out, "[b,c]", "{script:?}");
    }
    // No match leaves the join whole, exactly as bash leaves the words whole.
    let (out, err, code) = run(r#"IFS=,; set -- a b c; printf "[%s]" "${*%c,}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[a,b,c]", "bash: [a,b,c]");
}

/// Task #217 kills the README divergence "the bare-assignment path expands its
/// value with no quote mask": the assignment value is expanded with its **own**
/// mask, so the quoted `[` of the pattern stored in `x` stays literal and
/// nothing strips. bash prints `[a[b]`; fdshell printed `[[b]`.
#[test]
fn quoted_pattern_byte_in_an_assignment_value_stays_literal() {
    let (out, err, code) = run(r#"x="a[b"; r=${x#"["a]}; printf "[%s]" "$r""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[a[b]", "bash: [a[b]");
}

// Task #777: an unquoted `${ … }` region is opaque to the byte scanner, so a
// `;`, `|`, `&` or newline written inside it does not split the statement one
// layer before the tokenizer runs. All rows measured against bash 5.3.20:
// the pattern never matches, so the value prints whole at rc 0.
#[test]
fn unquoted_brace_region_metacharacters_do_not_split() {
    for script in [
        r#"v=abcabc; printf "[%s]" ${v#;}"#,
        r#"v=abcabc; printf "[%s]" ${v#*|x}"#,
        r#"v=abcabc; printf "[%s]" ${v#&x}"#,
        "v=abcabc; printf \"[%s]\" ${v#a\nb}",
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?}: stderr={err}");
        assert_eq!(out, "[abcabc]", "{script:?}");
    }
    // The statement after the region still runs, as one statement.
    let (out, err, code) = run(r#"v=abcabc; printf "[%s]" ${v#;}; echo done"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[abcabc]done\n");
    // An unterminated region still falls back byte-at-a-time: the `;` inside
    // it splits, exactly as before task #777.
    let (out, err, code) = run("v=abcabc; printf \"[%s]\" ${v#a;b");
    assert_eq!(code, 1, "stderr={err}");
    assert_eq!(out, "[${v#a]");
}

// Quoted controls for task #777: the quoted `${ … }` path was already opaque
// (task #130), so these rows are unchanged.
#[test]
fn quoted_brace_region_metacharacters_stay_quoted() {
    for (script, want) in [
        ("v=abcabc; printf \"[%s]\" \"${v#;}\"", "[abcabc]"),
        ("v=abcabc; printf \"[%s]\" \"${v#*|x}\"", "[abcabc]"),
        ("v=abcabc; printf \"[%s]\" \"${v/a/X;}\"", "[X;bcabc]"),
    ] {
        let (out, err, code) = run(script);
        assert_eq!(code, 0, "{script:?}: stderr={err}");
        assert_eq!(out, want, "{script:?}");
    }
}
