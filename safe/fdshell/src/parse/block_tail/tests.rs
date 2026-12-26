#![allow(clippy::unwrap_used)]
use super::*;
use crate::mask::MaskBit;
use crate::parse::token::tokenize_statement;
use crate::redirect::{RedirectDef, RedirectDirection, RedirectSource};
use alloc::format;
use alloc::string::String;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;
use sys::{Origin, Position, ShortCStr};

/// The block line `b` tokenized, then read as a tail: the tokens from its
/// closing keyword `kw` on, through [`redirects`]. The closer is located by the
/// token rule ([`is_closer`]), so the glued `done>f` form is reachable here
/// exactly as the byte scan hands it over once `keywords` scores the glue. The
/// text is `b` itself: these rows are single-physical-line blocks, so the
/// reconstructed text a builder is handed and its bytes coincide.
fn run(b: &[u8], kw: &[u8]) -> Result<Vec<RedirectDef>, Report<ParseError>> {
    let text = ScriptText::new(
        ShortCStr::from_vec(b.to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    );
    let tokens = tokenize_statement(b).unwrap();
    let at = (0..tokens.len())
        .rfind(|&i| tokens.get(i).is_some_and(|t| is_closer(t, kw)))
        .unwrap();
    redirects(kw, tokens.get(at..).unwrap_or(&[]), &text)
}

fn tail(b: &[u8]) -> Vec<RedirectDef> {
    run(b, b"done").unwrap()
}

fn tail_kw(b: &[u8], kw: &[u8]) -> Vec<RedirectDef> {
    run(b, kw).unwrap()
}

fn tail_err(b: &[u8]) -> String {
    tail_err_kw(b, b"done")
}

fn tail_err_kw(b: &[u8], kw: &[u8]) -> String {
    match run(b, kw) {
        Ok(_) => panic!("expected a parse error for {b:?}"),
        Err(e) => e.current_context().to_string(),
    }
}

/// `(fd, direction, target)` of each redirect, ignoring the tokenizer's quote
/// mask (which is not the tail's business).
fn shape(redirects: &[RedirectDef]) -> Vec<(i32, RedirectDirection, Vec<u8>)> {
    redirects
        .iter()
        .map(|r| {
            let target = match &r.source {
                RedirectSource::Path { path, .. }
                | RedirectSource::Var(path)
                | RedirectSource::HereString { word: path, .. } => {
                    path.as_bytes().unwrap_or(&[]).to_vec()
                }
                RedirectSource::Dup(from) => format!("dup{from}").into_bytes(),
                RedirectSource::DupWord { word, .. } => word.as_bytes().unwrap_or(&[]).to_vec(),
                RedirectSource::Close => Vec::from(b"close".as_slice()),
                RedirectSource::HereDoc { .. } => Vec::from(b"heredoc".as_slice()),
            };
            (r.export_to, r.direction, target)
        })
        .collect()
}

/// The single path target of a one-redirect tail, as its full quadruple: text,
/// quote mask, zero-byte quote spans, `quoted`. The target's word expansion
/// reads the mask and the spans (the tilde rule, the `$(…)` regions — tasks
/// #321/#278), so a tail test that reads only the text cannot see them.
fn path_of(b: &[u8], kw: &[u8]) -> (Vec<u8>, Vec<MaskBit>, Vec<usize>, bool) {
    match &run(b, kw).unwrap().first().unwrap().source {
        RedirectSource::Path {
            path,
            mask,
            spans,
            quoted,
        } => (
            path.as_bytes().unwrap().to_vec(),
            mask.clone(),
            spans.clone(),
            *quoted,
        ),
        other => panic!("expected a path target, got {other:?}"),
    }
}

/// Every operator shape the tail reads, in source order, asserted as the exact
/// redirect list (the cheap kill for a tail that swallows a token).
#[test]
fn redirect_shapes_after_the_closer() {
    assert_eq!(
        shape(&tail(b"while :; do :; done > f")),
        vec![(1, RedirectDirection::Write, b"f".to_vec())]
    );
    assert_eq!(
        shape(&tail(b"while :; do :; done >>f")),
        vec![(1, RedirectDirection::Append, b"f".to_vec())]
    );
    assert_eq!(
        shape(&tail(b"while :; do :; done 3> f")),
        vec![(3, RedirectDirection::Write, b"f".to_vec())]
    );
    assert_eq!(
        shape(&tail(b"while :; do :; done < g")),
        vec![(0, RedirectDirection::Read, b"g".to_vec())]
    );
    assert_eq!(
        shape(&tail(b"while :; do :; done <> g")),
        vec![(0, RedirectDirection::Rw, b"g".to_vec())]
    );
    assert_eq!(
        shape(&tail(b"while :; do :; done >| f")),
        vec![(1, RedirectDirection::Clobber, b"f".to_vec())]
    );
    assert_eq!(
        shape(&tail(b"while :; do :; done >&2")),
        vec![(1, RedirectDirection::Read, b"dup2".to_vec())]
    );
    assert_eq!(
        shape(&tail(b"while :; do :; done 2>&1")),
        vec![(2, RedirectDirection::Read, b"dup1".to_vec())]
    );
    assert_eq!(
        shape(&tail(b"while :; do :; done >&-")),
        vec![(1, RedirectDirection::Read, b"close".to_vec())]
    );
    // The here-doc and here-string arms (task #408): single-line rows, so the
    // here-doc bodies are the end-of-file shape and their target text is the
    // claim they cover; the detail of each arm is `heredoc::tests`.
    assert_eq!(
        shape(&tail(b"while :; do :; done <<T")),
        vec![(0, RedirectDirection::Read, b"heredoc".to_vec())]
    );
    assert_eq!(
        shape(&tail(b"while :; do :; done 3<<T")),
        vec![(3, RedirectDirection::Read, b"heredoc".to_vec())]
    );
    assert_eq!(
        shape(&tail(b"while :; do :; done <<<hi")),
        vec![(0, RedirectDirection::Read, b"hi".to_vec())]
    );
}

/// `>%var` and `/dev/fd/N` are the same rules the group's tail gives: the magic
/// path is a path def in the operator's direction (task #337).
#[test]
fn var_and_fd_path_targets() {
    assert_eq!(
        shape(&tail(b"while :; do :; done >%v")),
        vec![(1, RedirectDirection::Write, b"v".to_vec())]
    );
    assert_eq!(
        shape(&tail(b"while :; do :; done > /dev/fd/1")),
        vec![(1, RedirectDirection::Write, b"/dev/fd/1".to_vec())]
    );
}

/// Several redirections keep their source order: `Scope::open` sorts them
/// stably per fd, so the last one to a fd wins while each entry still
/// opens/truncates its target (bash's `done > f > g` measurement).
#[test]
fn several_redirects_stay_in_source_order() {
    assert_eq!(
        shape(&tail(b"while :; do :; done > f > g")),
        vec![
            (1, RedirectDirection::Write, b"f".to_vec()),
            (1, RedirectDirection::Write, b"g".to_vec())
        ]
    );
    assert_eq!(
        shape(&tail(b"while :; do :; done > f 2> g")),
        vec![
            (1, RedirectDirection::Write, b"f".to_vec()),
            (2, RedirectDirection::Write, b"g".to_vec())
        ]
    );
    assert_eq!(
        shape(&tail(b"while :; do :; done >&2 3> f")),
        vec![
            (1, RedirectDirection::Read, b"dup2".to_vec()),
            (3, RedirectDirection::Write, b"f".to_vec())
        ]
    );
}

/// The operand is the raw word: a command substitution is not expanded by the
/// tail (the run layer substitutes it), and a quoted operand keeps its text.
#[test]
fn the_operand_stays_raw() {
    assert_eq!(
        shape(&tail(b"while :; do :; done > $(echo f)")),
        vec![(1, RedirectDirection::Write, b"$(echo f)".to_vec())]
    );
    assert_eq!(
        shape(&tail(b"while :; do :; done > \"f\"")),
        vec![(1, RedirectDirection::Write, b"f".to_vec())]
    );
}

/// The glued closer: `done>f` splits at the keyword, so the operator is the
/// block's redirection. The mask and span shifts are pinned as exact values by
/// [`the_glued_tail_word_shifts_its_spans_by_the_keyword`].
#[test]
fn glued_closer_splits_at_the_keyword() {
    assert_eq!(
        shape(&tail(b"while :; do :; done>f")),
        vec![(1, RedirectDirection::Write, b"f".to_vec())]
    );
    assert_eq!(
        shape(&tail(b"while :; do :; done>>f")),
        vec![(1, RedirectDirection::Append, b"f".to_vec())]
    );
    assert_eq!(
        shape(&tail_kw(b"case x in y) :;; esac>f", b"esac")),
        vec![(1, RedirectDirection::Write, b"f".to_vec())]
    );
    assert_eq!(
        shape(&tail_kw(b"if :; then :; fi>\"f\"", b"fi")),
        vec![(1, RedirectDirection::Write, b"f".to_vec())]
    );
    assert_eq!(
        shape(&tail(b"while :; do :; done>\"f\"")),
        vec![(1, RedirectDirection::Write, b"f".to_vec())]
    );
}

/// The glued closer's word **data**: the tail word's quote mask, zero-byte quote
/// spans and `quoted` flag must come out exactly as the spaced spelling's, since
/// the target's word expansion reads them (the tilde rule, the `$(…)` regions —
/// tasks #321/#278). The whole [`RedirectDef`] is compared, not the target text:
/// the text is driven by the mask alone, so an emptied or unshifted span list
/// passes a text-only check. The statement level shows the same rule now that the
/// gate reads a glued keyword's own bytes (task #413) — pinned end to end in
/// `tests/block_redirect.rs::a_glued_closer_takes_its_redirection` — so these
/// module pins stay as the mask/span detail the e2e run cannot see.
#[test]
fn the_glued_tail_word_is_the_spaced_word() {
    for (kw, glued, spaced) in [
        (
            b"done".as_slice(),
            b"while :; do :; done>a\"\"b".as_slice(),
            b"while :; do :; done > a\"\"b".as_slice(),
        ),
        (
            b"done".as_slice(),
            b"while :; do :; done>\"\"a".as_slice(),
            b"while :; do :; done > \"\"a".as_slice(),
        ),
        (
            b"done".as_slice(),
            b"while :; do :; done>\"a b\"".as_slice(),
            b"while :; do :; done > \"a b\"".as_slice(),
        ),
        (
            b"done".as_slice(),
            b"while :; do :; done>a\"b\"".as_slice(),
            b"while :; do :; done > a\"b\"".as_slice(),
        ),
        (
            b"done".as_slice(),
            b"while :; do :; done>>\"f\"".as_slice(),
            b"while :; do :; done >> \"f\"".as_slice(),
        ),
        (
            b"done".as_slice(),
            b"while :; do :; done>f".as_slice(),
            b"while :; do :; done > f".as_slice(),
        ),
        (
            b"fi".as_slice(),
            b"if :; then :; fi>a\"\"b".as_slice(),
            b"if :; then :; fi > a\"\"b".as_slice(),
        ),
        (
            b"esac".as_slice(),
            b"case x in y) :;; esac>a\"\"b".as_slice(),
            b"case x in y) :;; esac > a\"\"b".as_slice(),
        ),
    ] {
        assert_eq!(
            run(glued, kw).unwrap(),
            run(spaced, kw).unwrap(),
            "{glued:?} must carry the quoting of {spaced:?}"
        );
    }
}

/// The **exact** shifted span list, so the equality above cannot be satisfied by
/// a shared off-by-one. A zero-byte quote pair is recorded at the index it opens
/// at in the **word's own** text (task #321), so glued it sits `kw.len()` bytes
/// into the closer word and [`close::shift_spans`] moves it back by exactly that; the
/// operator byte is stepped past once more by the redirect parser, which is
/// shared by both spellings.
#[test]
fn the_glued_tail_word_shifts_its_spans_by_the_keyword() {
    // The `""` between `a` and `b` is target index 1, glued (`done`, `fi`,
    // `esac` — keyword lengths 4, 2, 4) or spaced.
    let ab = (
        b"ab".to_vec(),
        vec![MaskBit::Unquoted, MaskBit::Unquoted],
        vec![1],
        true,
    );
    assert_eq!(path_of(b"while :; do :; done>a\"\"b", b"done"), ab);
    assert_eq!(path_of(b"if :; then :; fi>a\"\"b", b"fi"), ab);
    assert_eq!(path_of(b"case x in y) :;; esac>a\"\"b", b"esac"), ab);
    assert_eq!(path_of(b"while :; do :; done > a\"\"b", b"done"), ab);
    // A zero-byte pair at the very start of the target is span 0.
    assert_eq!(
        path_of(b"while :; do :; done>\"\"a", b"done"),
        (b"a".to_vec(), vec![MaskBit::Unquoted], vec![0], true)
    );
    // A bare tail word: no spans, an all-unquoted mask, not quoted.
    assert_eq!(
        path_of(b"while :; do :; done>ab", b"done"),
        (
            b"ab".to_vec(),
            vec![MaskBit::Unquoted, MaskBit::Unquoted],
            Vec::new(),
            false
        )
    );
    // A region with bytes is the mask's business, not the spans': `QuotedStart`
    // at the region's own target index, no span.
    assert_eq!(
        path_of(b"while :; do :; done>a\"b\"", b"done"),
        (
            b"ab".to_vec(),
            vec![MaskBit::Unquoted, MaskBit::QuotedStart],
            Vec::new(),
            true
        )
    );
}

/// The leniency boundary: the walk takes its own four arms (path, here-doc,
/// here-string — the rows above — and the `&>` family), and **stops** without
/// judging the shapes
/// [`word`] names; a block with no tail has no redirections at all. An ordinary
/// word is the report (task #405), so a redirect collected before it is gone —
/// the parse dies, and the test reads the message.
#[test]
fn the_walk_stops_at_the_exemption_shapes_and_reports_a_word() {
    assert!(shape(&tail(b"while :; do :; done")).is_empty());
    // The exemption arms, one row each, so none of them is dead code.
    // The bare `&` separator stays the #352 owner's. The `&>` family is an arm
    // since #409 — the row is here so the boundary it used to be on stays visible,
    // and it is the family's basic spelling; `bg::tests` pins the def with
    // `extra_to` named (this file's `shape()` cannot see that field).
    assert_eq!(
        shape(&tail(b"while :; do :; done &> f")),
        vec![(1, RedirectDirection::Write, b"f".to_vec())]
    );
    assert!(shape(&tail(b"while :; do :; done &")).is_empty());
    // A comment word at a word start is task #296's; the tokenizer's own comment
    // rule is what keeps its text out of the walk today, so this row is the
    // boundary pin the LESSONS entry names, not a reachable arm.
    assert!(shape(&tail(b"while :; do :; done # c")).is_empty());
    // A separator/word-break shape is the #316/#396 family (bash rc 2 there).
    assert!(shape(&tail(b"while :; do :; done (x)")).is_empty());
    assert_eq!(
        tail_err(b"while :; do :; done x"),
        word_err(b"done"),
        "the word is the report"
    );
    assert_eq!(tail_err(b"while :; do :; done \"c\""), word_err(b"done"));
    // A quoted operator is word data, so it is the report, not a redirect.
    assert_eq!(tail_err(b"while :; do :; done \">\" f"), word_err(b"done"));
    // A redirect is collected up to the first word, and the word kills it.
    assert_eq!(tail_err(b"while :; do :; done > f x"), word_err(b"done"));
}

/// The report, one row per builder closer (task #405): every word shape — bare,
/// quoted, a substitution, an assignment, glued behind an operator — is the
/// message naming its closer. Bash answers each with rc 2; rc 1 is the house
/// parse-error convention, the same pair `group_block::tail` gives for `}`.
#[test]
fn a_word_after_the_closer_is_the_report_in_every_builder() {
    for (kw, line) in [
        (b"done".as_slice(), b"while :; do :; done x".as_slice()),
        (b"fi".as_slice(), b"if :; then :; fi x".as_slice()),
        (b"esac".as_slice(), b"case x in x) :;; esac x".as_slice()),
        (
            b"done".as_slice(),
            b"for x in a; do :; done \"c\"".as_slice(),
        ),
        (
            b"done".as_slice(),
            b"for ((i=0;i<1;i++)); do :; done $(true)".as_slice(),
        ),
        (b"fi".as_slice(), b"if :; then :; fi x=y".as_slice()),
        (b"esac".as_slice(), b"case x in x) :;; esac x#y".as_slice()),
        (b"done".as_slice(), b"while :; do :; done>f x".as_slice()),
        (b"fi".as_slice(), b"if :; then :; fi>\"f\" x".as_slice()),
    ] {
        assert_eq!(tail_err_kw(line, kw), word_err(kw), "{line:?}");
    }
}

/// The `wait` block is fdshell-only (bash has no `wait` block twin), so the rule
/// landing there is a decision of this task, recorded in the plan: the shared
/// module judges its closer's tail exactly as it judges the others.
#[test]
fn the_wait_block_closer_judges_its_word_too() {
    assert!(shape(&tail_kw(b"wait\n readable %rd) echo hi ;;\ndone", b"done")).is_empty());
    assert_eq!(
        tail_err_kw(
            b"wait\n readable %rd) echo hi ;;\ndone x",
            b"done".as_slice()
        ),
        word_err(b"done")
    );
}

/// The measured message, spelled once so every row above pins the wording.
fn word_err(closer: &[u8]) -> String {
    format!(
        "'{}' must be followed by a separator (';', a newline, '&', '|') — unexpected word",
        core::str::from_utf8(closer).unwrap()
    )
}

/// A redirect operator with no operand is the house parse error (bash: rc 2),
/// and the tail propagates it in the bare and fd-qualified forms.
#[test]
fn an_operator_with_no_operand_is_the_redirect_error() {
    assert_eq!(
        tail_err(b"while :; do :; done >"),
        "invalid redirect syntax"
    );
    assert_eq!(
        tail_err(b"while :; do :; done 2>"),
        "invalid redirect syntax"
    );
    assert_eq!(
        tail_err(b"while :; do :; done >|"),
        "invalid redirect syntax"
    );
}

/// [`is_closer`]: the bare keyword, and the keyword glued to an operator byte.
/// A longer word (`donec`, `donef`) and the other keywords are not it.
#[test]
fn is_closer_reads_the_bare_and_glued_keyword() {
    let flags: Vec<bool> = [
        b"done".as_slice(),
        b"done>f".as_slice(),
        b"done>>f".as_slice(),
        b"done<g".as_slice(),
        b"donec".as_slice(),
        b"donef".as_slice(),
        b"fi".as_slice(),
        b"esac".as_slice(),
    ]
    .iter()
    .map(|word| {
        let mut t = tokenize_statement(word).unwrap();
        is_closer(t.first_mut().unwrap(), b"done")
    })
    .collect();
    assert_eq!(
        flags,
        vec![true, true, true, true, false, false, false, false]
    );
}

/// Direct pins for [`close::split_close`]'s own filter: glue on **either**
/// operator byte splits, so the `||` is measured, not bypassed — the end-to-end
/// glued rows above are satisfied by tokenizer-split spellings and cannot see it.
#[test]
fn a_truly_glued_word_splits_on_either_operator_byte() {
    let glued = Token {
        word: ShortCStr::from_vec(b"done>f".to_vec()).unwrap(),
        start: 10,
        end: 16,
        fully_quoted: false,
        mask: vec![MaskBit::Unquoted; 6],
        spans: Vec::new(),
    };
    let split = |word: &[u8]| Token {
        word: ShortCStr::from_vec(word.to_vec()).unwrap(),
        start: 14,
        end: 16,
        fully_quoted: false,
        mask: vec![MaskBit::Unquoted; 2],
        spans: Vec::new(),
    };
    assert_eq!(
        close::split_close(b"done", core::slice::from_ref(&glued)),
        vec![split(b">f")]
    );
    let glued_lt = Token {
        word: ShortCStr::from_vec(b"done<f".to_vec()).unwrap(),
        ..glued
    };
    assert_eq!(close::split_close(b"done", &[glued_lt]), vec![split(b"<f")]);
}

/// Direct pins for [`close::shift_spans`]: a span **below** the offset drops and
/// a span **at** it shifts to exactly `0`, so the filter and the shift are both
/// measured. The end-to-end span pins above answer through the tokenizer's own
/// record and never call this function with a non-empty list.
#[test]
fn shift_spans_moves_every_span_at_or_past_the_offset() {
    assert_eq!(close::shift_spans(&[2, 5], 4), vec![1]);
    assert_eq!(close::shift_spans(&[1, 6], 3), vec![3]);
}

/// The token-side twin of the recognition table's fold (tasks #573/#765): bash
/// removed every `\<newline>` pair before tokenizing, so a closer written with a
/// pair **anywhere** is the closer — at an edge, in the bare arm and in the glued
/// one, and mid-word (`d\<newline>one` **is** `done`, `done\<newline>>f` the glued
/// closer). What stays rejected is bash's rc-2 class: an escaped backslash leaves
/// one where the glue byte must be.
#[test]
fn a_closer_with_a_continuation_pair_is_the_closer() {
    let flags: Vec<bool> = [
        b"done\\\n".as_slice(),
        b"\\\ndone".as_slice(),
        b"done\\\n\\\n".as_slice(),
        b"done>f\\\n".as_slice(),
        b"done\\\n>f".as_slice(),
        b"d\\\none".as_slice(),
        b"done\\\\\n".as_slice(),
        b"done".as_slice(),
        b"done>f".as_slice(),
    ]
    .iter()
    .map(|word| {
        let mut t = tokenize_statement(word).unwrap();
        is_closer(t.first_mut().unwrap(), b"done")
    })
    .collect();
    assert_eq!(
        flags,
        vec![true, true, true, true, true, true, false, true, true]
    );
}

#[test]
fn is_closer_folds_a_trailing_backslash_pair() {
    let tok = |word: &[u8]| Token {
        word: ShortCStr::from_vec(word.to_vec()).unwrap(),
        start: 0,
        end: word.len(),
        fully_quoted: false,
        mask: vec![MaskBit::Unquoted; word.len()],
        spans: Vec::new(),
    };
    // A trailing `\` is the head of a pair whose line break sits just
    // outside the token span; an interior pair folds the same way.
    assert!(is_closer(&tok(b"done\\"), b"done"));
    assert!(is_closer(&tok(b"d\\\none"), b"done"));
    assert!(!is_closer(&tok(b"done\\x"), b"done"));
    // The glue check reads from the front: a keyword at the end of a
    // longer word is not a closer.
    assert!(!is_closer(&tok(b"f>done"), b"done"));
    assert!(!is_closer(&tok(b"xdone"), b"done"));
}

#[test]
fn closer_index_finds_a_closer_at_the_first_token() {
    let tokens = tokenize_statement(b"done > f").unwrap();
    assert_eq!(closer_index(&tokens, b"done"), Some(0));
    let tokens = tokenize_statement(b"echo done").unwrap();
    assert_eq!(closer_index(&tokens, b"done"), Some(1));
}

#[test]
fn here_string_then_redirect_keeps_both() {
    assert_eq!(
        shape(&tail(b"while :; do :; done <<<hi > f")),
        vec![
            (0, RedirectDirection::Read, b"hi".to_vec()),
            (1, RedirectDirection::Write, b"f".to_vec())
        ]
    );
}
