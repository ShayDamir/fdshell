#![allow(clippy::unwrap_used)]

//! The `${name/pat/rep}` and `${name//pat/rep}` substitution family (XCU 2.6.2,
//! task #289) and its anchored spellings `${name/#pat/rep}` /
//! `${name/%pat/rep}` (bash 5.2+, task #746). One row per line; every bash value
//! is the bash 5.3.20 output measured on this machine (2026-12-12 for the family,
//! 2026-12-17 for the anchored forms — both re-measured on this host before
//! pinning). Divergence rows pin fdshell's measured answer with the bash value in
//! the comment (the `tests/arrays.rs::pinned_as_measured` convention).

use std::process::{Command, Stdio};
use std::str;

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

/// Every expression is assigned to an **unquoted** word — the surface where a
/// pattern metacharacter stays live, the quoted assignment being the pinned
/// divergence below — then all variables are printed with `printf "[%s]"`,
/// which keeps the empty results visible (`echo` drops an empty unquoted word).
fn subst(defs: &str, exprs: &[&str]) -> String {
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

// --- the operator and the pattern/replacement split ---

#[test]
fn the_operator_and_the_split_match_bash() {
    //                 ${v/a/X}   ${v//a/X}  ${v/a/x/y}  ${v/a}  ${v/}  ${v//}
    //                 ${v///x}   ${v//aa/b} ${v//a/aa}
    assert_eq!(
        subst(
            "v=abc",
            &[
                "${v/a/X}",
                "${v//a/X}",
                "${v/a/x/y}",
                "${v/a}",
                "${v/}",
                "${v//}"
            ]
        ),
        "[Xbc][Xbc][x/ybc][bc][abc][abc]"
    );
    assert_eq!(subst("v=abc", &["${v///x}"]), "[abc]");
    // The doubled spelling resumes **after** the match in the original, so a
    // replacement is never re-scanned.
    assert_eq!(subst("v=aaa", &["${v//aa/b}"]), "[ba]");
    assert_eq!(subst("v=abc", &["${v//a/aa}"]), "[aabc]");
    assert_eq!(subst("v=aaaa", &["${v//aa/b}"]), "[bb]");
    // An empty replacement deletes every match.
    assert_eq!(subst("v=q", &["${v//q/}"]), "[]");
}

// --- the match rule: leftmost start, then the LONGEST match ---

#[test]
fn the_match_is_leftmost_then_longest() {
    //                 ${v/a*/X}  ${v/*b/X}  ${v/?c/X}  ${v//[^a]/X}
    assert_eq!(
        subst(
            "v=abc",
            &["${v/a*/X}", "${v/*b/X}", "${v/?c/X}", "${v//[^a]/X}"]
        ),
        "[X][Xc][aX][aXX]"
    );
    // No `FNM_PERIOD` rule, as `#`/`%` have: a leading `.` is not protected.
    assert_eq!(subst("v=.abc", &["${v/*/X}"]), "[X]");
    // A bracket expression is one pattern byte.
    assert_eq!(subst("v=abc", &["${v/[a]/X}"]), "[Xbc]");
}

// --- both sides are words ---

#[test]
fn both_sides_are_words() {
    //                 ${v/a/$x}       ${v/a/$(echo X)}  ${v/a/$((1+1))}
    assert_eq!(
        subst(
            "v=abc; x=Y",
            &["${v/a/$x}", "${v/a/$(echo X)}", "${v/a/$((1+1))}"]
        ),
        "[Ybc][Xbc][2bc]"
    );
    // The tilde fires in the replacement …
    assert_eq!(subst("HOME=/h; v=abc", &["${v/a/~}"]), "[/hbc]");
    // … and `\$` folds.
    assert_eq!(subst("v=abc", &[r"${v/a/\$HOME}"]), "[$HOMEbc]");
    // A quoted escape in the replacement stays unfolded: the replacement side's
    // mask offset carries the quote bits (bash `[\nbc]`).
    assert_eq!(subst("v=abc", &[r#"${v/a/"\n"}"#]), r"[\nbc]");
    // … but not in the pattern (measured: `${v/~hbc/X}` keeps the value).
    assert_eq!(subst("HOME=/h; v=/hbc", &["${v/~hbc/X}"]), "[/hbc]");
    // The pattern is expanded, then used as a pattern.
    assert_eq!(subst("x='a*'; v=abc", &["${v/$x/Z}"]), "[Z]");
    // A quoted pattern byte is literal.
    assert_eq!(subst("v=ab", &["${v/'a'/Z}"]), "[Zb]");
}

#[test]
fn a_positional_in_the_replacement_joins_as_args() {
    // `Join::Args`, the arm the shared `join_of` gives every non-colon arm.
    assert_eq!(
        subst("set -- a b; v=q", &["${v/q/$@}", "${v/q/$*}"]),
        "[a b][a b]"
    );
    assert_eq!(subst("set -- a b; v=q; IFS=,", &["${v/q/$*}"]), "[a,b]");
}

// --- `&` is the matched text ---

#[test]
fn the_ampersand_is_the_matched_text() {
    //                 ${v/a/X&Y}  ${v//a/X&Y}  ${v/a/X&Y&}
    assert_eq!(
        subst("v=abc", &["${v/a/X&Y}", "${v//a/X&Y}", "${v/a/X&Y&}"]),
        "[XaYbc][XaYbc][XaYabc]"
    );
    // Each match gets its own.
    assert_eq!(subst("v=aaa", &["${v//a/X&Y&}"]), "[XaYaXaYaXaYa]");
    // A `&` that came from a variable counts too, and the enclosing quotes do
    // not inhibit.
    assert_eq!(subst("v=abc; r='&'", &["${v/a/$r}"]), "[abc]");
    let (out, err, code) = run(r#"v=abc; printf "[%s]" "${v/a/X&Y}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[XaYbc]");
}

// --- the escaped and quoted `&` are literal (task #745) ---

#[test]
fn a_quoted_or_escaped_ampersand_is_literal() {
    // `\&` removes the backslash and emits a literal `&` (bash `X&Ybc`).
    assert_eq!(subst("v=abc", &[r"${v/a/X\&Y}"]), "[X&Ybc]");
    // A quoted `&` inside the braces inhibits the replacement, in both quote
    // spellings (bash `X&Ybc`, `&bc`).
    assert_eq!(
        subst("v=abc", &[r"${v/a/X'&'Y}", r#"${v/a/X"&"Y}"#]),
        "[X&Ybc][X&Ybc]"
    );
    assert_eq!(
        subst("v=abc", &[r#"${v/a/"&"}"#, r"${v/a/'&'}"]),
        "[&bc][&bc]"
    );
    // A `&` from a variable inside an inner quote region inherits the region's
    // bit and is inhibited (bash `X&Ybc`).
    assert_eq!(subst("v=abc; r='&'", &[r#"${v/a/X"$r"Y}"#]), "[X&Ybc]");
    // The global spelling gates every match's `&` on its own bit.
    assert_eq!(subst("v=abc", &[r"${v//a/X'&'Y}"]), "[X&Ybc]");
    // An escape inside a quoted region keeps the backslash and inhibits the
    // `&` (bash `X\&Ybc`).
    assert_eq!(subst("v=abc", &[r#"${v/a/X"\&"Y}"#]), r"[X\&Ybc]");
    // The enclosing quote does not inhibit: its region opened before the
    // braces, so the replacement reads unquoted (bash `X&Ybc`).
    let (out, err, code) = run(r#"v=abc; printf "[%s]" "${v/a/X\&Y}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[X&Ybc]");
}

/// The enclosed shapes (task #796): the inner quote region inside a
/// `"${ … }"` keeps its boundary in the mask, so its `&` is inhibited
/// exactly as in the unenclosed rows above, and the bytes after the inner
/// pair resume the enclosing region — a trailing `&` there is the matched
/// text again (bash `X&abc`).
#[test]
fn an_enclosed_inner_quote_pair_inhibits_its_ampersand() {
    let (out, err, code) =
        run(r#"v=abc; r='&'; printf "[%s]" "${v/a/X'&'Y}" "${v/a/'&'}" "${v/a/X"$r"Y}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[X&Ybc][&bc][X&Ybc]");
    // The enclosing-quote non-regressions of task #745: an unquoted `&`
    // and a `&` from a variable still splice inside the enclosing quotes.
    let (out, err, code) = run(r#"v=abc; r='&'; printf "[%s]" "${v/a/X&Y}" "${v/a/$r}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[XaYbc][abc]");
    // Trailing-byte probes: the `&` after the inner pair's close is the
    // matched text; the pair at the body's end keeps its `&` inhibited;
    // the global spelling gates every match.
    let (out, err, code) =
        run(r#"v=abc; printf "[%s]" "${v/a/X'&'&}" "${v/a/X'&'}" "${v//a/X'&'Y}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[X&abc][X&bc][X&Ybc]");
    // An inner pair in the pattern side, and a quoted `/` in the
    // replacement, keep the separator scan inside the braces.
    let (out, err, code) = run(r#"v=abc; printf "[%s]" "${v/'a'/X}" "${v/a/X'/'Y}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[Xbc][X/Ybc]");
    // Escaped inner quotes open no region: the `&` from `$r` and the
    // trailing `&` both splice (bash `X"a"abc`, measured separately).
    let (out, err, code) = run(r#"v=abc; r='&'; printf "[%s]" "${v/a/X\"$r\"&}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, r#"[X"a"abc]"#);
}

/// An enclosed `$'…'` pair decodes at push time (task #878): its `&` is
/// inhibited exactly as in the unenclosed rows, and its escapes decode —
/// the enclosed `"${ … }"` reader used to drop the `'` trigger and read
/// the `$` followed by a plain byte (bash 5.3.20, re-measured 2026-12-31).
#[test]
fn an_enclosed_ansi_c_pair_decodes_and_inhibits_its_ampersand() {
    let (out, err, code) = run(r#"v=abc; printf "[%s]" "${v/a/X$'&'Y}" "${v/a/$'&'}" "#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[X&Ybc][&bc]");
    // The escape table runs through the enclosed body: `\n` is a newline,
    // `\101` and `\x41` are `A`, a digitless `\x` stays literal.
    let (out, err, code) = run(
        "v=abc; printf \"[%s]\" \"${v/a/X$'\\n'Y}\" \"${v/a/$'\\101'}\" \"${v/a/$'\\x41'}\" \"${v/a/$'\\x'}\"",
    );
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[X\nYbc][Abc][Abc][\\xbc]");
    // The default-value operator decodes the same way, and an empty `$''`
    // contributes nothing.
    let (out, err, code) =
        run(r#"v=abc; printf "[%s]" "${undef:-$'&'}" "${v/a/$''}" "${v/a/X'&'Y}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[&][bc][X&Ybc]");
}

// --- the name, nounset and positionals ---

#[test]
fn the_name_goes_through_the_shared_lookup() {
    // An unset name pushes nothing at rc 0.
    assert_eq!(subst("v=abc", &["${undef/q/a}"]), "[]");
    // A positional is a parameter: `${1/p/P}` with `set -- p q` is `P`.
    assert_eq!(subst("set -- p q", &["${1/p/P}"]), "[P]");
    // `set -f` (noglob) does not affect the match.
    assert_eq!(subst("v=abc; set -f", &["${v/a*/X}"]), "[X]");
}

#[test]
fn nounset_bails_an_unbound_substitution_parameter() {
    // The substitution family has no word to fall back on, so `set -u` bails it
    // exactly as the pattern family's does. bash's `-c` mode exits 127 (LESSONS:
    // "Bash's `-c` mode exits 127 on an unbound-variable expansion error;
    // script mode exits 1"); fdshell's top-level bail is rc 1.
    let (out, err, code) = run(r#"set -u; printf "[%s]" "${undef/q/a}""#);
    assert_eq!(code, 1, "stderr={err}");
    assert!(err.contains("undef: unbound variable"), "stderr={err}");
    assert_eq!(out, "");
}

// --- the splitting provenance (task #222's rule) ---

#[test]
fn the_replacement_bytes_are_expansion_bytes() {
    // The replacement's own bytes carry the expansion's provenance, so an
    // unquoted `IFS=,` splits them and the quoted reference does not.
    let (out, err, code) = run(r#"IFS=,; v=q; printf "[%s]" x${v//q/a,b}y"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[xa][by]");
    let (out, err, code) = run(r#"IFS=,; v=q; printf "[%s]" "x${v//q/a,b}y""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[xa,by]");
}

// --- the anchored forms `${name/#pat/rep}` / `${name/%pat/rep}` (task #746) ---

#[test]
fn the_anchored_forms_replace_at_the_anchor() {
    //                 ${v/#a/X}  ${v/%c/X}
    assert_eq!(subst("v=abc", &["${v/#a/X}", "${v/%c/X}"]), "[Xbc][abX]");
    // An empty pattern **inserts** at the anchor, and `&` splices as the empty
    // match — the rule the unanchored family does not have (`${v//}` leaves the
    // value whole).
    assert_eq!(subst("v=abc", &["${v/#/X}", "${v/%/X}"]), "[Xabc][abcX]");
    assert_eq!(
        subst("v=abc", &["${v/#/X&Y}", "${v/%/X&Y}"]),
        "[XYabc][abcXY]"
    );
    // The insertion fires on an empty value and on an expanded-empty pattern.
    assert_eq!(subst("v=", &["${v/#/X}"]), "[X]");
    assert_eq!(subst("v=abc; x=", &["${v/#$x/X}"]), "[Xabc]");
    // An empty replacement deletes the anchored match.
    assert_eq!(subst("v=abc", &["${v/#a/}", "${v/%c/}"]), "[bc][ab]");
    // A pattern that does not match at the anchor keeps the value whole — no
    // insertion.
    assert_eq!(subst("v=abc", &["${v/#z/X}", "${v/%z/X}"]), "[abc][abc]");
    // `#` takes the longest match at the start.
    assert_eq!(subst("v=abc", &["${v/#a*/X}"]), "[X]");
    // `%` takes the earliest start whose **whole** tail matches.
    assert_eq!(subst("v=abcb", &["${v/%b*/X}"]), "[aX]");
    assert_eq!(subst("v=abc", &["${v/%a/X}"]), "[abc]");
    // `&` is the anchored match.
    assert_eq!(
        subst("v=abc", &["${v/#a/X&Y}", "${v/%c/X&Y}"]),
        "[XaYbc][abXcY]"
    );
    // The enclosing quote does not inhibit.
    let (out, err, code) = run(r#"v=abc; printf "[%s]" "${v/#a/X}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[Xbc]");
}

#[test]
fn the_anchor_is_recognized_behind_one_slash_only() {
    // `//` never anchors, so `%c` is the every-match spelling's pattern.
    assert_eq!(subst("v=abc", &["${v//%c/X}"]), "[abc]");
    // The anchor is one byte, so a second `#` is pattern content (`#a` matches
    // nothing).
    assert_eq!(subst("v=abc", &["${v/##a/X}"]), "[abc]");
    // A quoted or escaped anchor byte is word data, not syntax.
    assert_eq!(
        subst(
            "v=abc",
            &[r"${v/'#a'/X}", r"${v/\#a/X}", r##"${v/"#a"/X}"##]
        ),
        "[abc][abc][abc]"
    );
    // The anchor is syntax recognised **before** the pattern word expands, so an
    // unquoted variable holding the byte still anchors and replaces `a`.
    assert_eq!(subst("v=abc; x=a", &["${v/#$x/X}"]), "[Xbc]");
    // The strip family keeps its positional precedence: the `#` in front of the
    // slash wins, so `a/X` is the pattern and the value stays.
    assert_eq!(subst("v=abc", &["${v#a/X}", "${v%c/X}"]), "[abc][abc]");
}

#[test]
fn long_value_pattern_ops_keep_their_verdicts() {
    // Verdict-only length pin (task #833): 2000-byte values through the
    // literal fast path (`aa`, `%a`, `#pre`) and the completion DP (`a*`,
    // `a*b*c*`), asserting the bash 5.3.20 outputs measured on this host.
    let defs = "v=$(printf a%.0s {1..2000});w=a$(printf x%.0s {1..1998})bc";
    let expected = format!(
        "[{}][X][{}X][][][X][][a{}bc]",
        "X".repeat(1000),
        "a".repeat(1999),
        "x".repeat(1998)
    );
    assert_eq!(
        subst(
            defs,
            &[
                "${v//aa/X}",
                "${v//a*/X}",
                "${v/%a/X}",
                "${v##a*}",
                "${v%%a*}",
                "${w//a*b*c*/X}",
                "${w##a*}",
                "${w#pre}",
            ]
        ),
        expected
    );
}

// --- accepted divergences (pinned as measured, the bash value in the comment) ---

#[test]
fn pinned_as_measured() {
    // `${/a/b}` has no name: bash rejects it (`bad substitution`, rc 1), fdshell
    // keeps the degenerate-name reading — empty at rc 0.
    let (out, err, code) = run(r#"printf "[%s]" ${/a/b}"#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[]");
    // An enclosing quote makes a pattern metacharacter literal — the pattern
    // family's pinned byte-level rule, inherited by this family's pattern side
    // (bash `X`).
    let (out, err, code) = run(r#"v=abc; printf "[%s]" "${v/a*/X}""#);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "[abc]");
}
