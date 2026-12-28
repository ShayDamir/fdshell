#![allow(clippy::unwrap_used)]
use super::*;
use crate::parse::cond_bodies::claimed_regions;
use crate::parse::group_block::split_close;
use crate::parse::semi::{HeredocStructure, closing_keyword_index};
use crate::parse::token::tokenize_statement;
use crate::redirect::{RedirectDef, RedirectDirection, RedirectSource};
use alloc::format;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;
use sys::{Origin, Position, ScriptText, ShortCStr};

/// The group's tail tokens: everything the closing brace leaves behind, with the
/// glued form split off the brace (`split_close`, the closer's own rule).
fn tail_of(b: &[u8]) -> Vec<Token> {
    let tokens = tokenize_statement(b).unwrap();
    let close =
        closing_keyword_index(&tokens, b, &HeredocStructure::for_tokens(b, &tokens)).unwrap();
    split_close(&tokens, close).into_owned()
}

fn st(b: &[u8]) -> ScriptText {
    ScriptText::new(
        ShortCStr::from_vec(b.to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    )
}

/// The tail rule on a whole group line: the tail of `b` through [`redirects`], on
/// the text as the builder is handed it (`block_tail/heredoc/tests.rs::st` — the
/// here-doc rows need a `ScriptText`, since the claim is read from the text). A
/// row whose line carries a **region** is run through the builder's cut
/// ([`command_tail`] on the text's own regions, append mode — every row here is a
/// single-line group, so the mode is append; the extension arm is the builder's
/// own and is pinned in `parse/group_block/tests.rs`).
fn run(b: &[u8]) -> Result<(Vec<RedirectDef>, bool), Report<ParseError>> {
    let text = st(b);
    let tokens = tokenize_statement(b).unwrap();
    let regions = claimed_regions(&text, &tokens);
    redirects(&command_tail(&tail_of(b), &regions, true), &text)
}

fn tail_redirects(b: &[u8]) -> Vec<RedirectDef> {
    run(b).unwrap().0
}

/// Whether the group's **bare** `&` behind the closer sets the background flag
/// (task #188): the tail's second answer, read next to the redirections so the two
/// shapes cannot be confused.
fn tail_bg(b: &[u8]) -> bool {
    run(b).unwrap().1
}

/// The tail rule's parse error, as the user sees it.
fn tail_err(b: &[u8]) -> alloc::string::String {
    match run(b) {
        Ok(_) => panic!("expected a parse error for {b:?}"),
        Err(e) => e.current_context().to_string(),
    }
}

/// `(fd, claimed bytes)` of each here-family def: the body bytes for a here-doc,
/// the word for a here-string. The claim is what the two arms are for, so every
/// row reads it and not just the operator's shape — [`shape`] collapses every
/// here-doc to `b"heredoc"`, so it cannot pin a claim (the
/// `block_tail/heredoc/tests.rs::targets` twin at the group's granularity).
fn targets(b: &[u8]) -> Vec<(i32, Vec<u8>)> {
    run(b)
        .unwrap()
        .0
        .iter()
        .map(|d| (d.export_to, target(&d.source)))
        .collect()
}

fn target(source: &RedirectSource) -> Vec<u8> {
    match source {
        RedirectSource::HereDoc { body, .. } | RedirectSource::HereString { word: body, .. } => {
            body.as_bytes().unwrap_or(&[]).to_vec()
        }
        other => panic!("not a here-doc/here-string source: {other:?}"),
    }
}

/// Whether the body's `$`/backtick expansion runs — the delimiter's quoting decides
/// it, so the flag is the half of the def the claimed bytes cannot show.
fn expands(b: &[u8]) -> Vec<bool> {
    run(b)
        .unwrap()
        .0
        .iter()
        .map(|d| match &d.source {
            RedirectSource::HereDoc { expand: true, .. } => true,
            RedirectSource::HereDoc { .. } => false,
            RedirectSource::HereString { .. } => true,
            other => panic!("not a here-doc/here-string source: {other:?}"),
        })
        .collect()
}

/// `(fd, direction, target)` of each redirect, ignoring the tokenizer's quote
/// mask (which is not the group's business).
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

/// `(fd, extra_to, direction, target)` — the shape helper plus the field the
/// `&>` family exists for (task #409), so a combined def cannot pass for a plain
/// `>` one. Path and fd-variable targets only; see `the_family_at_the_closer_names_its_extra_to`.
fn family_shape(redirects: &[RedirectDef]) -> Vec<(i32, Option<i32>, RedirectDirection, Vec<u8>)> {
    redirects
        .iter()
        .map(|r| {
            let target = match &r.source {
                RedirectSource::Path { path, .. } => path.as_bytes().unwrap_or(&[]).to_vec(),
                RedirectSource::Var(path) => {
                    let mut t = b"var:".to_vec();
                    t.extend(path.as_bytes().unwrap_or(&[]));
                    t
                }
                other => panic!("not a path/var source: {other:?}"),
            };
            (r.export_to, r.extra_to, r.direction, target)
        })
        .collect()
}

/// The group's own trailing redirections, in source order.
#[test]
fn redirects_after_brace() {
    assert_eq!(
        shape(&tail_redirects(b"{ echo a; } > out")),
        vec![(1, RedirectDirection::Write, b"out".to_vec())]
    );
    assert_eq!(
        shape(&tail_redirects(b"{ echo a; } >> out")),
        vec![(1, RedirectDirection::Append, b"out".to_vec())]
    );
    assert_eq!(
        shape(&tail_redirects(b"{ cat; } < in")),
        vec![(0, RedirectDirection::Read, b"in".to_vec())]
    );
    assert_eq!(
        shape(&tail_redirects(b"{ echo a; } 2>&1")),
        vec![(2, RedirectDirection::Read, b"dup1".to_vec())]
    );
    assert_eq!(
        shape(&tail_redirects(b"{ echo a; } 2>%v")),
        vec![(2, RedirectDirection::Write, b"v".to_vec())]
    );
    assert_eq!(
        shape(&tail_redirects(b"{ echo a; } > /dev/fd/3")),
        vec![(1, RedirectDirection::Write, b"/dev/fd/3".to_vec())]
    );
    assert_eq!(
        shape(&tail_redirects(b"{ echo a; } > f1 2> f2")),
        vec![
            (1, RedirectDirection::Write, b"f1".to_vec()),
            (2, RedirectDirection::Write, b"f2".to_vec())
        ]
    );
}

/// A `>|` after `}` is the clobber direction, in the attached and bare forms.
#[test]
fn clobber_redirect_after_brace() {
    assert_eq!(
        shape(&tail_redirects(b"{ echo a; } >|f")),
        vec![(1, RedirectDirection::Clobber, b"f".to_vec())]
    );
}

/// The glued `}>out3` token splits at the brace, so the operator is the
/// group's redirection and not a trailing word.
#[test]
fn glued_redirect_after_brace_is_a_redirect() {
    assert_eq!(
        shape(&tail_redirects(b"{ echo a; }>out3")),
        vec![(1, RedirectDirection::Write, b"out3".to_vec())]
    );
    assert_eq!(
        shape(&tail_redirects(b"{ echo a; }2>err")),
        vec![(2, RedirectDirection::Write, b"err".to_vec())]
    );
}

/// Task #819: a pair glued to the closing brace is no word byte, so
/// `}\<newline>` leaves no tail word and `}\<newline>>out` hands the
/// tail the `>out` redirect.
#[test]
fn a_pair_glued_to_the_closing_brace_is_no_tail_word() {
    assert_eq!(
        tail_redirects(b"{ echo a; }\\\n"),
        Vec::<RedirectDef>::new()
    );
    assert_eq!(
        shape(&tail_redirects(b"{ echo a; }\\\n>out")),
        vec![(1, RedirectDirection::Write, b"out".to_vec())]
    );
    assert!(tail_bg(b"{ echo a; }\\\n &"));
    // A lone `\` at end of input is no pair and keeps its refusal.
    assert_eq!(
        tail_err(b"{ echo a; }\\"),
        "group: unexpected word after '}'"
    );
}

/// A trailing word, a pipe and a background `&` after `}` — the **builder's**
/// answers. Task
/// #186 moved only the parse entry: a top-level group with the tokenizer's pipe behind
/// its closer yields to the pipeline arm (`tests/group.rs::the_group_runs_as_a_pipeline_stage`),
/// so the builder is reached for such text only through a definer body or an
/// arithmetic-`for` body, and both keep these rows. The here-doc and here-string
/// operators left this list for task #187 (they are the tail's arms now; their
/// matrix is below), the **bare** `&` left it for task #188 (it is the group's
/// background flag now, pinned in `the_bare_ampersand_is_the_groups_background_flag`),
/// and a **glued** `<<` stays word data — the byte scan counts no
/// operator inside a word, so the group's own word report answers it (bash prints
/// the body, rc 0).
#[test]
fn trailing_operators_and_words_are_pinned_errors() {
    assert_eq!(
        tail_err(b"{ echo a; } echo b"),
        "group: unexpected word after '}'"
    );
    assert_eq!(
        tail_err(b"{ echo a; } }"),
        "group: unexpected word after '}'"
    );
    assert_eq!(tail_err(b"{ echo a; } | cat"), "unexpected pipe");
    assert!(
        tail_bg(b"{ echo a; } &"),
        "the bare `&` is the group's background flag (task #188)"
    );
    assert_eq!(tail_err(b"{ echo a; }|cat"), "unexpected pipe");
    // The glued closer: the splitter hands the walk a `<<T` word, but the byte scan
    // counts no operator on the line (a `}` is no word break), so the arm declines
    // and the word reports — the pinned house rule a `<<` glued inside a word is
    // word data, and bash's rc-0 body is the glued family's divergence.
    assert_eq!(
        tail_err(b"{ echo a; }<<T\nbody\nT"),
        "group: unexpected word after '}'"
    );
}

/// A redirect operator with no target after `}` propagates the redirect parse
/// error through the group tail, in the bare and the fd-qualified forms.
#[test]
fn redirect_syntax_error_propagates_through_the_group_tail() {
    assert_eq!(tail_err(b"{ echo a; } >"), "invalid redirect syntax");
    assert_eq!(tail_err(b"{ echo a; } 2>"), "invalid redirect syntax");
    assert_eq!(tail_err(b"{ echo a; } >|"), "invalid redirect syntax");
}

/// The tail's whole-word `|` test is [`pipe_token_span`]'s (task #261's ONE
/// pipe-token predicate, moved here by #346): only the one-`|`-byte span is the
/// tokenizer's pipe token, so a quoted `"|"` / `'|'` and an escaped `\|` are
/// trailing **words**, the same error a plain word after `}` gives, where the
/// real `|` is the pipeline operator the group cannot take. The bare `&` is gated
/// by [`Token::span_word`] since task #188 (it is the group's background flag),
/// so a quoted `"&"` and an escaped `\&` keep their own answers: the span gate
/// declines them and the prefix refusal / the word arm report.
#[test]
fn a_quoted_pipe_word_is_a_trailing_word() {
    assert_eq!(tail_err(b"{ echo a; } | cat"), "unexpected pipe");
    assert_eq!(
        tail_err(b"{ echo a; } \"|\""),
        "group: unexpected word after '}'",
        "the quoted pipe is a word"
    );
    assert_eq!(
        tail_err(b"{ echo a; } '|'"),
        "group: unexpected word after '}'"
    );
    assert_eq!(
        tail_err(b"{ echo a; } \\|"),
        "group: unexpected word after '}'"
    );
    assert_eq!(
        tail_err(b"{ echo a; } \"|\" >f"),
        "group: unexpected word after '}'"
    );
    // The word-behind-the-quoted-pipe twin of the script row
    // (`tests/group.rs::a_quoted_pipe_after_brace_is_a_trailing_word`): the
    // quoted `|` and its `out` word are both trailing words, and the first of
    // them is the error. bash 5.3.9 is a syntax error (rc 2) on the script.
    assert_eq!(
        tail_err(b"{ echo a; } \"|\" out"),
        "group: unexpected word after '}'"
    );
    // The unquoted prefix rows, unchanged.
    assert_eq!(
        tail_err(b"{ echo a; } &&"),
        "unexpected character in this context"
    );
    assert!(tail_bg(b"{ echo a; } &"));
    // The quoted and escaped spellings of the `&` are **word data**, so the span
    // gate declines them: the quoted one falls to the prefix refusal and the
    // escaped one (whose text keeps the backslash) to the word arm. bash 5.3.20
    // is rc 2 on both.
    assert_eq!(
        tail_err(b"{ echo a; } \"&\""),
        "unexpected character in this context"
    );
    assert_eq!(
        tail_err(b"{ echo a; } \\&"),
        "group: unexpected word after '}'"
    );
}

/// The `&>` family at the group's closer (task **#409**). Every row names
/// `extra_to`, because that field is what makes a combined def: the `shape()` above
/// cannot see it, so a `&>` def would pass for a plain `>` def (LESSONS "The `&>`
/// family is one operator, so one open, so one description shared by fd 1 and fd
/// 2"). The bare `&` is the group's background flag since task #188 (see
/// `the_bare_ampersand_is_the_groups_background_flag`); `&&` stays this file's
/// refusal, and the family's **pidvar** half is refused here too, in the same
/// wording: the pidvar is a simple-command position. Values measured 2026-11-03
/// against bash 5.3.9 in
/// `tests/group.rs::the_combined_redirect_family_on_the_group_closer`.
#[test]
fn the_family_at_the_closer_names_its_extra_to() {
    assert_eq!(
        family_shape(&tail_redirects(b"{ echo a; } &> f")),
        vec![(1, Some(2), RedirectDirection::Write, b"f".to_vec())]
    );
    assert_eq!(
        family_shape(&tail_redirects(b"{ echo a; } &>> f")),
        vec![(1, Some(2), RedirectDirection::Append, b"f".to_vec())]
    );
    // The glued closer `}&>f` splits at the brace, like the `}>out3` row above.
    assert_eq!(
        family_shape(&tail_redirects(b"{ echo a; }&>f")),
        vec![(1, Some(2), RedirectDirection::Write, b"f".to_vec())]
    );
    assert_eq!(
        family_shape(&tail_redirects(b"{ echo a; }&>>f")),
        vec![(1, Some(2), RedirectDirection::Append, b"f".to_vec())]
    );
    // The operand consumption in both orders (POSIX #2.5: the writes apply in the
    // order they were written, and each file still opens).
    assert_eq!(
        family_shape(&tail_redirects(b"{ echo a; } &> f 2> g")),
        vec![
            (1, Some(2), RedirectDirection::Write, b"f".to_vec()),
            (2, None, RedirectDirection::Write, b"g".to_vec())
        ]
    );
    assert_eq!(
        family_shape(&tail_redirects(b"{ echo a; } 2> g &> f")),
        vec![
            (2, None, RedirectDirection::Write, b"g".to_vec()),
            (1, Some(2), RedirectDirection::Write, b"f".to_vec())
        ]
    );
    // The `%var` target stays the fd-variable source: bash reads the file name `%v`,
    // and that divergence is the family's, documented in POSIX_COMPATIBILITY
    // (">`%var` and `&>%var` redirect to the descriptor").
    assert_eq!(
        family_shape(&tail_redirects(b"{ echo a; } &>%v")),
        vec![(1, Some(2), RedirectDirection::Write, b"var:v".to_vec())]
    );
    // The refusals at this position: the pidvar arms keep the message this file
    // already gives every `&` shape, and the family's own `|` and no-operand arms
    // keep the redirect error (bash: rc 2 for all of them).
    assert_eq!(
        tail_err(b"{ echo a; } &>&p"),
        "unexpected character in this context"
    );
    assert_eq!(
        tail_err(b"{ echo a; } &>|&p"),
        "unexpected character in this context"
    );
    assert_eq!(tail_err(b"{ echo a; } &>|f"), "invalid redirect syntax");
    assert_eq!(tail_err(b"{ echo a; } &>"), "invalid redirect syntax");
    assert_eq!(tail_err(b"{ echo a; } &>>"), "invalid redirect syntax");
}

// ── The here-family arms at the group's closer (task #187) ──────────────────
//
// One row per arm spelling, each asserting the arm's own answer — the table
// `parse/block_tail/heredoc/tests.rs` is for the keyword block, at the group's
// granularity. The arm claims the region of **its own** operator from the text the
// builder is handed (the window/rank pair of `parse/cond_bodies`, LESSONS "A heredoc
// body is a property of the logical line, not of a contiguous span"), so every row
// reads the claimed bytes: `shape()` cannot see them.

/// Each here-doc spelling claims its own region: the bare `<< word` form consumes
/// the delimiter token, the attached ones do not, and the io-number prefix lands the
/// def on that descriptor.
#[test]
fn each_heredoc_spelling_claims_its_own_region() {
    for (line, fd, body) in [
        (b"{ cat; } <<T\nbody\nT".as_slice(), 0, b"body\n".to_vec()),
        (b"{ cat; } << T\nbody\nT".as_slice(), 0, b"body\n".to_vec()),
        (
            b"{ cat; } <<-T\n\tbody\n\tT".as_slice(),
            0,
            b"body\n".to_vec(),
        ),
        (b"{ cat; } 3<<T\nbody\nT".as_slice(), 3, b"body\n".to_vec()),
    ] {
        assert_eq!(targets(line), vec![(fd, body)], "{line:?}");
    }
}

/// The here-string arm: its word sits on the group's own line, so no body region is
/// involved — the attached form keeps its word, the bare form takes the next token,
/// and the io-number prefix lands the def on that descriptor.
#[test]
fn the_here_string_arm_takes_its_word_off_the_line() {
    for (line, fd) in [
        (b"{ cat; } <<<hi".as_slice(), 0),
        (b"{ cat; } <<< hi".as_slice(), 0),
        (b"{ cat; } 0<<<hi".as_slice(), 0),
        (b"{ cat; } 3<<<hi".as_slice(), 3),
    ] {
        assert_eq!(targets(line), vec![(fd, b"hi".to_vec())], "{line:?}");
    }
}

/// The delimiter's quoting decides whether expansion runs in the body: the same rule
/// the simple-command level has, reached through the shared `body_for`.
#[test]
fn the_delimiter_quote_flag_decides_expansion() {
    assert_eq!(expands(b"{ cat; } <<T\n$(echo x)\nT"), vec![true]);
    assert_eq!(expands(b"{ cat; } <<'T'\n$(echo x)\nT"), vec![false]);
    assert_eq!(
        targets(b"{ cat; } <<'T'\n$(echo x)\nT"),
        vec![(0, b"$(echo x)\n".to_vec())]
    );
}

/// A body-position operator written **before** the closer's one on the same physical
/// line owns the first region of the line's stream; the closer's operator claims the
/// second, in global per-line operator order. A claim shifted by one hands the
/// closer `bodyA` and prints the wrong body.
#[test]
fn a_body_position_operator_before_the_closer_keeps_the_global_order() {
    assert_eq!(
        targets(b"{ cat <<A; } <<T\nbodyA\nA\nbodyT\nT"),
        vec![(0, b"bodyT\n".to_vec())]
    );
}

/// Task #364's rule at this granularity: the delimiter line never arrived, so the
/// operator claims what the stream left — nothing — and the parse accepts it (the
/// end-of-file warning is printed, never returned).
#[test]
fn an_eof_starved_operator_is_accepted_with_an_empty_body() {
    assert_eq!(targets(b"{ cat; } <<T"), vec![(0, vec![])]);
    assert_eq!(targets(b"{ cat; } << T"), vec![(0, vec![])]);
}

/// A word behind a tail operator is the group's own report (bash rc 2, the
/// rc-1-vs-2 family): the arms take their operators, the walk keeps its refusals.
#[test]
fn a_word_behind_the_operator_is_the_groups_report() {
    assert_eq!(
        tail_err(b"{ cat; } <<T x"),
        "group: unexpected word after '}'"
    );
    assert_eq!(
        tail_err(b"{ cat; } <<<x y"),
        "group: unexpected word after '}'"
    );
}

/// The parse layer owns an operator whose delimiter word never arrived: the house
/// redirect syntax error (bash rc 2), the one `def_at` gives at every granularity.
#[test]
fn an_operator_with_no_delimiter_word_is_the_redirect_error() {
    assert_eq!(tail_err(b"{ cat; } <<"), "invalid redirect syntax");
    assert_eq!(tail_err(b"{ cat; } 3<<"), "invalid redirect syntax");
}

// ── The bare `&` behind the closer (task #188) ────────────────────────────────

/// The flag matrix of the group's tail. Measured against bash 5.3.20 on
/// 2026-12-08: the bare `&` is the group's background flag and the walk **keeps
/// judging** behind it, so a redirect still attaches in either written order and
/// a second `&` or a trailing word is still this file's report.
#[test]
fn the_bare_ampersand_is_the_groups_background_flag() {
    assert!(tail_bg(b"{ echo a; } &"));
    assert!(tail_redirects(b"{ echo a; } &").is_empty());
    assert!(!tail_bg(b"{ echo a; }"), "no `&`, no flag");
    // The glued closer: `split_close` splits the `}&` token at the brace, so the
    // walk is handed a one-byte `&` and the span gate accepts it (bash parity).
    assert!(tail_bg(b"{ echo a; }&"));
    // The flag and a redirect coexist, in both written orders.
    assert!(tail_bg(b"{ echo a; } > out &"));
    assert_eq!(shape(&tail_redirects(b"{ echo a; } > out &")).len(), 1);
    assert!(tail_bg(b"{ echo a; } & > out"));
    assert_eq!(shape(&tail_redirects(b"{ echo a; } & > out")).len(), 1);
    // The refusals behind the flag, unchanged by it: a **second** bare `&` is the
    // invalid split — the same wording the group body's `& &` row gives — and a
    // trailing word is the group's own report. bash 5.3.20 is rc 2 on both.
    assert_eq!(
        tail_err(b"{ echo a; } & &"),
        "unexpected character in this context"
    );
    assert_eq!(
        tail_err(b"{ echo a; } & echo b"),
        "group: unexpected word after '}'"
    );
}
