#![allow(clippy::unwrap_used)]
use crate::parse::subshell_block::SubshellBlock;
use alloc::string::ToString;
use sys::{Origin, Position, ScriptText, ShortCStr};

fn text(b: &[u8]) -> ScriptText {
    ScriptText::new(
        ShortCStr::from_vec(b.to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    )
}

fn subshell(b: &[u8]) -> SubshellBlock {
    let tokens = crate::parse::token::tokenize_statement(b).unwrap();
    crate::parse::subshell_block::tokens_to_subshell(&tokens, &text(b)).unwrap()
}

fn parse_subshell(b: &[u8]) -> crate::parse::ParsedLine {
    crate::parse::parse(&text(b)).unwrap()
}

/// The parse error's display text, as the user sees it.
fn subshell_err(b: &[u8]) -> alloc::string::String {
    match crate::parse::parse(&text(b)) {
        Ok(_) => panic!("expected a parse error for {b:?}"),
        Err(e) => e.current_context().to_string(),
    }
}

/// The **builder's** error text, on the direct call: the statement chain hands
/// `( … ) | cat` off to the pipeline before the builder runs (task #749), so
/// the builder's own pipe refusal is pinned where `tokens_to_subshell` carries
/// it.
fn builder_err(b: &[u8]) -> alloc::string::String {
    let tokens = crate::parse::token::tokenize_statement(b).unwrap();
    match crate::parse::subshell_block::tokens_to_subshell(&tokens, &text(b)) {
        Ok(_) => panic!("expected a parse error for {b:?}"),
        Err(e) => e.current_context().to_string(),
    }
}

/// The body is the text of the `compound_list` between the parens: the
/// bracketing `;`s are trimmed (the block-arm rule task #305 pins), the words
/// in between stay verbatim.
#[test]
fn body_span_is_byte_exact() {
    let s = subshell(b"( echo a )");
    assert!(s.body.data.eq_bytes(b"echo a"));
    assert!(s.redirects.is_empty());
    let s = subshell(b"  (  x=1; echo $x ;  )  ");
    assert!(s.body.data.eq_bytes(b"x=1; echo $x"));
    // Only the bracketing `;`s go: the `;` between two body statements stays.
    let s = subshell(b"( echo a; echo b )");
    assert!(s.body.data.eq_bytes(b"echo a; echo b"));
}

/// A newline before `)` is the `;` token the tokenizer emits for it, so it is
/// the bracketing terminator the trimmed body drops.
#[test]
fn newline_before_paren_is_the_semicolon() {
    let s = subshell(b"( echo a\n)");
    assert!(s.body.data.eq_bytes(b"echo a"));
}

/// The empty body is the parse error (the rc-1-vs-2 family: bash's rc 2), and
/// the missing closer is named by its own variant (task #277's family). The
/// glued `()` reads the empty body too since task #750 made `(` the operator
/// token, so both spellings are the empty body — bash's rc 2 is fdshell's rc 1
/// either way.
#[test]
fn empty_and_unclosed_are_the_two_errors() {
    assert_eq!(subshell_err(b"( )"), "subshell is empty");
    assert_eq!(subshell_err(b"()"), "subshell is empty");
    assert_eq!(
        subshell_err(b"( echo a"),
        "subshell is missing a closing ')'"
    );
}

/// The token-level closer scan counts the paren pair: a nested subshell's
/// `(`/`)` pair deepens the count, and the walk closes at the subshell's own
/// `)` — the body keeps the nested pair verbatim (task #316).
#[test]
fn closer_scan_counts_the_paren_pair() {
    let s = subshell(b"( ( echo deep ) )");
    assert!(s.body.data.eq_bytes(b"( echo deep )"));
    // The quoted `(` is word data: it deepens nothing.
    let s = subshell(b"( echo \"(a\" )");
    assert!(s.body.data.eq_bytes(b"echo \"(a\""));
}

/// An opener written inside an open keyword block is the body's own subshell,
/// and the closer scan does not count it (task #751): the walk's block-depth
/// closer gate refuses its `)` anyway, so counting the opener would leave the
/// seed's `)` a level it cannot pay back — the missing-closer report where bash
/// runs the body. Every row measured against bash 5.3.20 first (2026-12-19).
#[test]
fn an_opener_inside_a_keyword_block_is_not_counted() {
    // The `do`/`then` body's subshell: the closer is the outer `)`, and the
    // body keeps the keyword block verbatim.
    let s = subshell(b"( for j in 1; do ( echo x ); done )");
    assert!(s.body.data.eq_bytes(b"for j in 1; do ( echo x ); done"));
    let s = subshell(b"( if true; then ( echo x ); fi )");
    assert!(s.body.data.eq_bytes(b"if true; then ( echo x ); fi"));
    // The `case` arm's body subshell: the arm's glued `)` stays the clause's
    // (the block-depth gate's word data), the arm body's subshell is the
    // body's own, and the closer is the outer `)`.
    let s = subshell(b"( case x in x) ( echo x ) ;; esac )");
    assert!(s.body.data.eq_bytes(b"case x in x) ( echo x ) ;; esac"));
    // The arm's `)` alone is no closer: a case without an arm-body subshell
    // keeps its body verbatim too.
    let s = subshell(b"( case x in x) echo c ;; esac )");
    assert!(s.body.data.eq_bytes(b"case x in x) echo c ;; esac"));
    // The nested pair at the top level still deepens the count (the task
    // #316 row above) — the carve-out is the keyword block's, not every `(`.
    let s = subshell(b"( ( for j in 1; do ( echo x ); done ) )");
    assert!(s.body.data.eq_bytes(b"( for j in 1; do ( echo x ); done )"));
}

/// The `))` pair a spaced `((` word owes is the arithmetic command's own even
/// at a word boundary: the pair skip consumes it, so the subshell closes at its
/// own `)` and the body keeps the pair — a scan that reads the boundary pair as
/// the closer hands the body `(( 1` (task #316).
#[test]
fn arith_pair_at_a_boundary_is_the_arith_cmds_own() {
    let s = subshell(b"( (( 1 )) ; echo a )");
    assert!(s.body.data.eq_bytes(b"(( 1 )) ; echo a"));
}

/// The tail carries the redirections written after `)` and the background flag
/// the bare `&` sets — the group tail walk's families, at the subshell's
/// granularity (task #316).
#[test]
fn tail_takes_redirects_and_the_background_flag() {
    let s = subshell(b"( echo a ) > out");
    assert!(s.body.data.eq_bytes(b"echo a"));
    assert_eq!(s.redirects.len(), 1);
    assert!(!s.background);
    let s = subshell(b"( echo a ) &");
    assert!(s.background);
    assert!(s.redirects.is_empty());
}

/// The tail's here-family and `&>` arms — the group tail walk's dispatch order
/// (here-doc → here-string → `&>` → path), at the subshell's granularity (task
/// #316): each spelling claims its own region off the text, the `&>` family
/// names one def, and none of them is the background flag.
#[test]
fn tail_takes_the_here_family_and_the_combined_redirect() {
    // The here-doc spellings: attached, bare and io-numbered.
    let s = subshell(b"( cat; ) <<T\nbody\nT");
    assert_eq!(s.redirects.len(), 1);
    let s = subshell(b"( cat; ) << T\nbody\nT");
    assert_eq!(s.redirects.len(), 1);
    let s = subshell(b"( cat; ) 3<<T\nbody\nT");
    assert_eq!(s.redirects.len(), 1);
    // The here-string: attached and bare-word forms.
    let s = subshell(b"( cat; ) <<<hi");
    assert_eq!(s.redirects.len(), 1);
    let s = subshell(b"( cat; ) <<< hi");
    assert_eq!(s.redirects.len(), 1);
    // The `&>` family: one def (the pair's `extra_to` rides it), no background.
    let s = subshell(b"( echo a ) &> f");
    assert_eq!(s.redirects.len(), 1);
    assert!(!s.background);
}

/// A pipeline, `&&` and a trailing word behind `)` stay refusals — the cond
/// layer splits the statement before the parse layer sees an operator, so what
/// reaches the tail walk is the subshell's own business (the statement-level
/// pipe handoff is the dispatch pre-check's, task #749; this row pins the
/// builder's own rule on the direct call).
#[test]
fn tail_refuses_the_pipeline_and_word_shapes() {
    assert_eq!(builder_err(b"( echo a ) | cat"), "unexpected pipe");
    assert_eq!(
        subshell_err(b"( echo a ) echo b"),
        "subshell: unexpected word after ')'"
    );
    assert_eq!(
        subshell_err(b"( echo a ) & &"),
        "unexpected character in this context"
    );
}

/// The dispatch gate owns the opener: a quoted `"("` is a word, so the parse
/// layer never sees a subshell arm for it (the `keyword_word` span gate).
#[test]
fn quoted_paren_is_a_command_word() {
    let parsed = parse_subshell(b"\"( echo a )\"");
    match parsed {
        crate::parse::ParsedLine::Cmd(_) => {}
        _ => panic!("a quoted `(` is a command word"),
    }
}

/// The closer walk's **seed** (task #802): `closing_paren` takes the opener's
/// token index, so the definer's paren body reads its own `)` where the subshell
/// command reads token 0's. The token-0 seed is unchanged — these are the
/// subshell's own rows, the control for the definer's seeded call.
#[test]
fn the_closer_walk_reads_the_seeded_opener() {
    let at = |line: &[u8], open: usize| {
        let tokens = crate::parse::token::tokenize_statement(line).unwrap();
        crate::parse::subshell_block::closing_paren(&tokens, line, open)
    };
    // The subshell's own seed: the opener is token 0.
    assert_eq!(at(b"( echo a )", 0), Some(3));
    assert_eq!(at(b"( ( echo a ) )", 0), Some(5));
    assert_eq!(at(b"( echo a", 0), None);
    // The definer's seed: the body `(` is token 2, the definer pair (tokens 0-1)
    // is skipped, and the closer is the body's own `)`.
    assert_eq!(at(b"f() ( echo a )", 2), Some(5));
    assert_eq!(at(b"f() ( ( echo a ) )", 2), Some(7));
    assert_eq!(at(b"f() ( echo a; )", 2), Some(6));
    assert_eq!(at(b"f() ( echo a", 2), None);
    // A `;` in front of the closer is the closer's own (the subshell's rule: the
    // closer needs no terminator in front of it), and the nested row above is the
    // closer row's gate — the inner `)` is the inner subshell's, never the
    // definer body's.
}
