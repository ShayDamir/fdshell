#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use crate::error::parse::ParseError;
use crate::mask::MaskBit::Unquoted;
use crate::parse::ParsedLine;
use crate::parse::array_literal::{ArrayAssign, ArrayWord};
use crate::parse::parse;
use crate::redirect::{RedirectDef, RedirectDirection, RedirectSource};
use alloc::vec;
use alloc::vec::Vec;
use sys::Origin;
use sys::{Position, ScriptText, ShortCStr};

fn stext(bytes: &[u8]) -> ScriptText {
    ScriptText::new(
        ShortCStr::from_vec(bytes.to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    )
}

fn s(b: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(b.to_vec()).unwrap()
}

/// A `Path` redirect def with the unquoted mask, the shape the parser produces
/// for an unquoted path word (the twin of `parse/tests.rs::path_def`).
fn path_def(export_to: i32, path: &str) -> RedirectDef {
    RedirectDef {
        export_to,
        extra_to: None,
        direction: RedirectDirection::Write,
        source: RedirectSource::path(s(path.as_bytes()), vec![Unquoted; path.len()]),
    }
}

fn owned(line: &[u8]) -> (Vec<ArrayAssign>, Vec<RedirectDef>) {
    let parsed = parse(&stext(line)).unwrap();
    let ParsedLine::AssignArray { assigns, redirects } = parsed else {
        panic!("the array arm must own this statement: {line:?}");
    };
    (assigns, redirects)
}

/// The array arm's shape of a statement: one `(name, append, element texts)`
/// row per `name=(…)` word, in the order written.
fn shape(line: &[u8]) -> Vec<(ShortCStr, bool, Vec<ShortCStr>)> {
    shape_of(&owned(line).0)
}

fn shape_of(assigns: &[ArrayAssign]) -> Vec<(ShortCStr, bool, Vec<ShortCStr>)> {
    assigns
        .iter()
        .map(|assign| {
            (
                assign.name.clone(),
                assign.append,
                assign
                    .elements
                    .iter()
                    .map(|word| word.text.clone())
                    .collect(),
            )
        })
        .collect()
}

/// The words of one region, whole: mask length, spans and the quoted flag
/// included (the parallel plumbing the runtime expands word by word).
fn words(line: &[u8]) -> Vec<ArrayWord> {
    owned(line).0.into_iter().next().unwrap().elements
}

/// The statement's redirections (POSIX #2.4, task #612).
fn redirects(line: &[u8]) -> Vec<RedirectDef> {
    owned(line).1
}

#[test]
fn one_word_region() {
    assert_eq!(shape(b"m=(1)"), vec![(s(b"m"), false, vec![s(b"1")])]);
}

#[test]
fn a_spaced_region_keeps_every_word() {
    assert_eq!(
        shape(b"a=(1 2)"),
        vec![(s(b"a"), false, vec![s(b"1"), s(b"2")])]
    );
}

#[test]
fn a_quoted_element_keeps_its_bytes() {
    // The tokenizer's word is `a=(b c` — the quote bytes are consumed, the
    // element keeps its own mask (the parallel plumbing of `parse.rs`).
    assert_eq!(
        shape(b"a=(\"b c\")"),
        vec![(s(b"a"), false, vec![s(b"b c")])]
    );
    let element = words(b"a=(\"b c\")").remove(0);
    assert_eq!(element.mask.len(), 3, "every element byte is masked");
    assert!(
        element.mask.iter().all(|m| m.quoted()),
        "the element was written inside quotes"
    );
}

#[test]
fn an_empty_region_has_no_element() {
    // bash: `m=(); echo "${#m[@]}"` → `0` — the `(`-word carried no bytes and
    // no quote material, so it contributes nothing.
    assert_eq!(shape(b"m=()"), vec![(s(b"m"), false, Vec::new())]);
    assert_eq!(shape(b"a=( )"), vec![(s(b"a"), false, Vec::new())]);
}

#[test]
fn a_quoted_empty_word_is_an_element() {
    // bash: `a=(""); echo "${#a[@]}"` → `1`. The region's first word has no
    // bytes of its own, so the zero-byte span (task #321) is its evidence.
    let elements = words(b"a=(\"\")");
    assert_eq!(elements.len(), 1);
    assert_eq!(elements[0].text, ShortCStr::new());
    assert_eq!(
        elements[0].spans,
        vec![0],
        "the `\"\"` pair closed at the start"
    );
}

#[test]
fn an_append_word_marks_the_name() {
    // `m+=(3)`: the sign is the append flag, not a name byte.
    assert_eq!(shape(b"m+=(3)"), vec![(s(b"m"), true, vec![s(b"3")])]);
}

#[test]
fn two_regions_of_one_statement_both_persist() {
    // bash: `a=(1) b=(2); echo "${a[@]}-${b[@]}"` → `1-2`.
    assert_eq!(
        shape(b"a=(1) b=(2)"),
        vec![
            (s(b"a"), false, vec![s(b"1")]),
            (s(b"b"), false, vec![s(b"2")]),
        ]
    );
}

#[test]
fn a_region_ends_at_the_separator_token() {
    // A quoted `)` is a word, never the region's end (the byte/token agreement
    // task #300 pinned); an escaped one is a word too.
    assert_eq!(shape(b"a=(\")\")"), vec![(s(b"a"), false, vec![s(b")")])]);
    assert_eq!(shape(b"a=(\\))"), vec![(s(b"a"), false, vec![s(b"\\)")])]);
}

#[test]
fn a_quoted_close_paren_is_an_element_not_the_end() {
    // Task #800 R6: the end test is the `)` bytes **plus** the mask gate, so a
    // quoted `")"` behind an element is word data — bash measures
    // `a=(1 ")"); echo "${#a[@]}"` as `2`, where the text-only test ended the
    // region there and the statement fell to the command walk.
    assert_eq!(
        shape(b"a=(1 \")\")"),
        vec![(s(b"a"), false, vec![s(b"1"), s(b")")])]
    );
}

#[test]
fn an_unclosed_region_is_the_arm_s_own_report() {
    // The region is bounded by the statement; bash rejects the shape at rc 2
    // and fdshell reports its own message at rc 1 (task #422).
    for line in [&b"a=(1"[..], &b"a=(1 2 ; echo x"[..], &b"a=(\"x\""[..]] {
        let err = parse(&stext(line)).err().unwrap();
        assert!(
            matches!(
                err.current_context(),
                ParseError::ArrayLiteralMissingCloseParen
            ),
            "{line:?}: {err}"
        );
    }
}

#[test]
fn a_redirect_word_inside_a_region_is_the_arm_s_own_report() {
    // bash 5.3.20 answers every spaced in-region redirect word with
    // `syntax error near unexpected token` at rc 1 (`a=(1 >f 2)` et al.);
    // the owners' `def_at` classifies the word, so `absorb` bails instead
    // of pushing it as an element (task #778).
    for line in [
        &b"a=(1 >f 2)"[..],
        &b"a=(1 >>f 2)"[..],
        &b"a=(1 <f 2)"[..],
        &b"a=(1 > f 2)"[..],
        &b"a=(1 &>f 2)"[..],
        &b"a=(1 <<<x 2)"[..],
        // `def_at` takes `)` as the bare operator's path operand, so this
        // is a `Some` answer — the same variant, never an element.
        &b"a=(1 >)"[..],
        // A standalone attached-dup token: `def_at` classifies it in place,
        // so it errors too — unlike the glued `1>f` control below, whose
        // operator never becomes a standalone token.
        &b"a=(1 2>&1)"[..],
    ] {
        let err = parse(&stext(line)).err().unwrap();
        assert!(
            matches!(err.current_context(), ParseError::ArrayLiteralRedirect),
            "{line:?}: {err}"
        );
    }
}

#[test]
fn a_quoted_or_glued_in_region_word_stays_an_element() {
    // The mask gate: a quoted operator word is word data in both shells
    // (bash `a=(1 '>f' 2)` → `[1 >f 2]`). The glued spellings never split
    // a word at an operator byte (POSIX_COMPATIBILITY "Operators are
    // recognized at word starts"), so `def_at` never sees a standalone
    // operator token for them — bash rejects them, fdshell keeps them.
    assert_eq!(
        shape(b"a=(1 '>f' 2)"),
        vec![(s(b"a"), false, vec![s(b"1"), s(b">f"), s(b"2")])]
    );
    assert_eq!(
        shape(b"a=(1 \">\" 2)"),
        vec![(s(b"a"), false, vec![s(b"1"), s(b">"), s(b"2")])]
    );
    assert_eq!(
        shape(b"a=(>f 2)"),
        vec![(s(b"a"), false, vec![s(b">f"), s(b"2")])]
    );
    assert_eq!(
        shape(b"a=(1>f 2)"),
        vec![(s(b"a"), false, vec![s(b"1>f"), s(b"2")])]
    );
    // `<<` is not on `def_at`'s arm list (here-doc layout is not computed
    // at detector time), so it stays an element as measured; bash is rc 1.
    assert_eq!(
        shape(b"a=(1 <<EOF 2)"),
        vec![(s(b"a"), false, vec![s(b"1"), s(b"<<EOF"), s(b"2")])]
    );
}

#[test]
fn a_trailing_redirect_is_the_arm_s_own() {
    // `a=(1) >f` is an assignment statement carrying a redirection (POSIX #2.4):
    // the owners classify the operator word, so it no longer ends the arm's claim
    // (task #612 — bash applies the array and reports the open at rc 1).
    assert_eq!(shape(b"a=(1) >f"), vec![(s(b"a"), false, vec![s(b"1")])]);
    assert_eq!(redirects(b"a=(1) >f"), vec![path_def(1, "f")]);
}

#[test]
fn a_spaced_operator_takes_its_operand() {
    // The bare operator consumes the next token, so `> f` is one redirection and
    // `f` is not a word of the statement (the walk's `1 + consumed`).
    assert_eq!(redirects(b"a=(1) > f"), vec![path_def(1, "f")]);
}

#[test]
fn a_dup_operator_keeps_its_target() {
    // `2>&1` is a redirection of the statement too: the def's target is fd 2 and
    // its source a dup of fd 1, the answer `unset`'s tail already gives.
    let defs = redirects(b"a=(1) 2>&1");
    let [def] = defs.as_slice() else {
        panic!("expected one redirection");
    };
    assert_eq!(def.export_to, 2);
    assert_eq!(def.source, RedirectSource::dup(1));
}

#[test]
fn a_quoted_operator_word_stays_word_data() {
    // `'>f'` is one quoted word, so no owner claims it and the arm's claim ends
    // here: the statement stays the command walk's, as the mask gate says.
    let parsed = parse(&stext(b"a=(1) '>f'")).unwrap();
    assert!(
        matches!(parsed, ParsedLine::Cmd(_)),
        "the command walk owns it"
    );
}

#[test]
fn a_scoped_prefix_stays_the_command_walk_s() {
    // `a=(1 2) echo hi` is a command with an assignment prefix in bash (it prints
    // `hi`), so the array arm must not claim the statement; the divergence is
    // pinned in the integration table.
    let parsed = parse(&stext(b"a=(1 2) echo hi")).unwrap();
    assert!(
        matches!(parsed, ParsedLine::Cmd(_)),
        "the command walk owns it"
    );
}

#[test]
fn a_mixed_statement_stays_the_command_walk_s() {
    // An array word mixed with a plain assignment word is not "all array words",
    // so the arm does not claim it and the ordinary walk answers — the
    // divergence pinned in the integration table (bash `a=(1) b=2` → `1-2`).
    let parsed = parse(&stext(b"a=(1) b=2")).unwrap();
    assert!(
        matches!(parsed, ParsedLine::Cmd(_)),
        "the command walk owns it"
    );
}
