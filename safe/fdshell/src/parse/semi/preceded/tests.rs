#![allow(clippy::unwrap_used)]
use super::*;
use crate::parse::semi::HeredocStructure;
use crate::parse::token::tokenize;
use alloc::string::ToString;

/// [`find_preceded_by`] with a structure built for `toks` itself (task #837).
fn find_preceded(
    toks: &[Token],
    start: usize,
    needle: &[u8],
    line: &[u8],
    term: Term,
    seed: Option<crate::keywords::Closer>,
    list: List,
) -> Option<usize> {
    find_preceded_by(
        toks,
        start,
        needle,
        line,
        term,
        seed,
        list,
        &HeredocStructure::for_tokens(line, toks),
    )
}

/// `find_preceded_by` reads `needle` through the keyword gate (`keyword_word`,
/// task #247): a quoted `then`/`done` is a command word, so the block finds no
/// keyword — the parse error is the bash-parity outcome (bash rejects the shape
/// with a syntax error).
#[test]
fn preceded_by_semi_needs_an_unquoted_keyword_word() {
    let find = |line: &[u8], start: usize, needle: &[u8]| {
        find_preceded(
            &tokenize(line).unwrap(),
            start,
            needle,
            line,
            Term::Semi,
            None,
            List::Plain,
        )
    };
    assert_eq!(find(b"if true; then echo a; fi", 1, b"then"), Some(3));
    assert_eq!(find(b"if true; 'then' echo a; fi", 1, b"then"), None);
    assert_eq!(find(b"if true; \"then\" echo a; fi", 1, b"then"), None);
    // The empty quote pair contributes no byte and no mask bit — the span
    // rule catches it (task #321's lesson, at the keyword gate).
    assert_eq!(find(b"if true; ''then echo a; fi", 1, b"then"), None);
    assert_eq!(find(b"while :; do :; done", 1, b"done"), Some(6));
    assert_eq!(find(b"while :; do :; 'done'", 1, b"done"), None);
}

/// The `Term` matrix: a plain `&` is a compound-list terminator, so the clause
/// keyword behind it is found with [`Term::SemiAmp`] (task #354, bash:
/// `if true & then :; fi` is valid). A `for` word list takes no list
/// terminator, so its `do` is searched with [`Term::Semi`] alone and
/// `for i in 1 & do :; done` stays bash's syntax error.
#[test]
fn the_amp_is_a_list_terminator_for_a_compound_list_only() {
    let find = |line: &[u8], start: usize, needle: &[u8], term: Term| {
        find_preceded(
            &tokenize(line).unwrap(),
            start,
            needle,
            line,
            term,
            None,
            List::Plain,
        )
    };
    assert_eq!(
        find(b"if true & then echo x; fi", 1, b"then", Term::SemiAmp),
        Some(3)
    );
    assert_eq!(
        find(b"if true & then echo x; fi", 1, b"then", Term::Semi),
        None
    );
    assert_eq!(
        find(b"while : & do :; break; done", 1, b"do", Term::SemiAmp),
        Some(3)
    );
    assert_eq!(
        find(
            b"if false; then :; elif true & then echo e; fi",
            6,
            b"then",
            Term::SemiAmp
        ),
        Some(9)
    );
    assert_eq!(
        find(
            b"if true; then echo a & else echo b; fi",
            3,
            b"else",
            Term::SemiAmp
        ),
        Some(7)
    );
    // The `for` word list: `;` only.
    assert_eq!(find(b"for i in 1 & do :; done", 3, b"do", Term::Semi), None);
    assert_eq!(
        find(b"for i in 1; do :; done", 3, b"do", Term::Semi),
        Some(5)
    );
}

/// The keyword word gate applies to the `&`-preceded row too: a quoted `then`
/// behind a `&` is a command word.
#[test]
fn a_quoted_clause_keyword_behind_the_amp_is_no_keyword() {
    let tokens = tokenize(b"if true & 'then' echo x; fi").unwrap();
    assert_eq!(
        find_preceded(
            &tokens,
            1,
            b"then",
            b"if true & 'then' echo x; fi",
            Term::SemiAmp,
            None,
            List::Plain,
        ),
        None
    );
}

/// `amp_semi` reads the **trailing** `;` token of each line: true only for a
/// real `;` byte glued behind the plain `&` (task #355). A newline token is
/// never glue (`do echo a &\ndone` is the bash-accepted shape), a word behind
/// the `;` is not the plain `&`, and index 0 has no predecessor.
#[test]
fn amp_semi_is_the_real_semi_byte_behind_the_amp() {
    let glued = |line: &[u8]| {
        let tokens = tokenize(line).unwrap();
        let idx = tokens
            .iter()
            .rposition(|Token { word: t, .. }| t.eq_bytes(b";"))
            .unwrap();
        amp_semi(&tokens, line, idx)
    };
    assert!(glued(b"for i in 1; do echo a & ; done"));
    assert!(!glued(b"for i in 1; do echo a &\ndone"), "a newline token");
    assert!(!glued(b"for i in 1; do echo a ; done"), "behind a word");
    assert!(!glued(b"; fi"), "index 0: no predecessor");
    assert!(!glued(b"a ; fi"), "a word behind the `;`");
    // The `;` byte behind a **glued** `&&` pair is one word, not the plain
    // `&` (the dangling-pair family, task #358): no glue.
    assert!(!glued(b"for i in 1; do echo a && ; done"));
    // Off the end: no token at `idx`.
    let tokens = tokenize(b"for i in 1; do echo a & ; done").unwrap();
    assert!(!amp_semi(
        &tokens,
        b"for i in 1; do echo a & ; done",
        tokens.len()
    ));
}

/// The `;`-before-closer predicate (task #301): a real `;` byte and the
/// newline token are the terminator, the plain `&` is one too (task #354), and
/// the closer of a compound command is a legal predecessor — bash makes the `;`
/// after a compound command optional. A glued cond pair (`&&`), a pipeline `|`,
/// an ordinary word, a **glued** closer (`}>f`, `esac>f`: bash rejects
/// `while false; do { :; }>f done` rc 2, measured) and a quoted `"fi"` word are
/// not.
#[test]
fn a_closer_predecessor_is_a_terminator_or_a_closer() {
    // `line` ends at the block's closer; the probe is the token in front of it.
    let before_closer = |line: &[u8]| {
        let tokens = tokenize(line).unwrap();
        is_closer_predecessor(&tokens, line, tokens.len() - 2)
    };
    assert!(before_closer(b"while :; do :; done"), "the `;` byte");
    assert!(
        before_closer(b"while :; do :\ndone"),
        "the newline tokenizes as a `;`"
    );
    assert!(
        before_closer(b"for i in 1; do echo a & done"),
        "the plain `&`"
    );
    for line in [
        b"while false; do if :; then :; fi done".as_slice(),
        b"if true; then { echo a; } fi".as_slice(),
        b"while false; do case x in a) echo c ;; esac done".as_slice(),
        b"if true; then ( echo a ) fi".as_slice(),
        b"if true; then while :; do break; done fi".as_slice(),
    ] {
        assert!(
            before_closer(line),
            "a compound command's closer precedes: {line:?}"
        );
    }
    for line in [
        b"if true; then echo a && fi".as_slice(),
        b"if true; then echo a || fi".as_slice(),
        b"while false; do : | done".as_slice(),
        b"while false; do echo a done".as_slice(),
        b"if true; then b fi".as_slice(),
        b"while false; do { :; }>f done".as_slice(),
        b"while false; do case x in a) ;; esac>f done".as_slice(),
        b"if true; then \"fi\" fi".as_slice(),
        b"if true; then 'done' fi".as_slice(),
    ] {
        assert!(
            !before_closer(line),
            "no terminator and no closer in front of: {line:?}"
        );
    }
    // Index 0 is the block's own opener, never a predecessor; off the list is
    // `false`.
    let line = b"if true; then fi";
    let tokens = tokenize(line).unwrap();
    assert!(!is_closer_predecessor(&tokens, line, 0));
    assert!(!is_closer_predecessor(&tokens, line, tokens.len()));
}

/// [`ensure_before_closer`] reports `err` exactly when the predicate is false,
/// and passes a form whose closer stands behind a compound command's closer
/// (the rule `for` pinned first, task #301 extends it to every block form).
#[test]
fn ensure_before_closer_reports_the_predicate_failure() {
    let check = |line: &'static [u8]| {
        let tokens = tokenize(line).unwrap();
        ensure_before_closer(
            &tokens,
            line,
            tokens.len() - 1,
            ParseError::ExpectedSemicolonBeforeFi,
        )
    };
    assert!(check(b"if true; then :; fi").is_ok());
    assert!(check(b"if true; then { echo a; } fi").is_ok());
    for line in [
        b"if true; then fi".as_slice(),
        // The glued cond pair is one `&&` token, not the plain `&` (task #358's
        // flipped rows land on this rule; bash rc 2, measured).
        b"if true; then echo a && fi".as_slice(),
        b"if true; then echo a else fi".as_slice(),
        b"if true; then echo a >f fi".as_slice(),
    ] {
        let err = check(line).err();
        assert_eq!(
            err.map(|r| r.current_context().to_string()).as_deref(),
            Some("expected ';' before 'fi'"),
            "{line:?} must report the missing `;`"
        );
    }
}

/// Every separator word of the terminator set is read through
/// [`Token::span_word`]
/// (task #336): a quoted `";"` / `"&"` word is **word data**, so it terminates
/// no compound list, precedes no clause keyword, is no `& ;` glue and is no
/// legal closer predecessor. Each row is paired with its unquoted twin, so a
/// predicate that drops the span gate is dead.
#[test]
fn a_quoted_terminator_word_terminates_no_list() {
    let find = |line: &[u8], term: Term| {
        find_preceded(
            &tokenize(line).unwrap(),
            1,
            b"then",
            line,
            term,
            None,
            List::Plain,
        )
    };
    // The real terminator finds the keyword; the quoted words do not, in either
    // term set.
    assert_eq!(find(b"if true; then :; fi", Term::Semi), Some(3));
    assert_eq!(find(b"if true \";\" then :; fi", Term::Semi), None);
    assert_eq!(find(b"if true ';' then :; fi", Term::Semi), None);
    assert_eq!(find(b"if true \";\" then :; fi", Term::SemiAmp), None);
    assert_eq!(find(b"if true \"&\" then :; fi", Term::SemiAmp), None);
    assert_eq!(find(b"if true \"&&\" then :; fi", Term::SemiAmp), None);
    assert_eq!(find(b"if true & then :; fi", Term::SemiAmp), Some(3));
    assert_eq!(
        find(b"if true \"&\" & then :; fi", Term::SemiAmp),
        Some(4),
        "the **unquoted** `&` behind the quoted word terminates the list"
    );

    // [`Token::is_list_terminator`] on the word itself: the newline and `)` tokens (the
    // tokenizer emits a `;` token for each) are terminators, the quoted words
    // are words.
    let last = |line: &[u8]| {
        let tokens = tokenize(line).unwrap();
        let n = tokens.len();
        tokens.get(n - 1).unwrap().is_list_terminator()
    };
    assert!(last(b"echo a ;"));
    assert!(last(b"echo a\n"), "the newline tokenizes as a `;`");
    assert!(
        !last(b"echo a )"),
        "the `)` word is a closer, not a terminator"
    );
    assert!(last(b"echo a &"));
    assert!(!last(b"echo a \";\""));
    assert!(!last(b"echo a ';'"));
    assert!(!last(b"echo a \"&\""));
    assert!(!last(b"echo a \\;"), "the escape pair stays in the word");

    // [`amp_semi`]: a quoted `";"` glued behind the real `&` is word data, and
    // a real `;` behind a quoted `"&"` is no glue — the `&` half is the
    // discriminating row (the `;` half's byte is a quote, so the byte arm
    // already refused it).
    let glued = |line: &[u8]| {
        let tokens = tokenize(line).unwrap();
        let idx = tokens
            .iter()
            .rposition(|Token { word: t, .. }| t.eq_bytes(b";"))
            .unwrap();
        amp_semi(&tokens, line, idx)
    };
    assert!(glued(b"for i in 1; do echo a & ; done"));
    assert!(!glued(b"for i in 1; do echo a \"&\" ; done"));
    assert!(!glued(b"for i in 1; do echo a & \";\" done"));

    // [`is_closer_predecessor`]: the quoted word leaves the closer with no legal
    // predecessor, so every block form reports its own missing `;`.
    let before_closer = |line: &[u8]| {
        let tokens = tokenize(line).unwrap();
        is_closer_predecessor(&tokens, line, tokens.len() - 2)
    };
    assert!(before_closer(b"if true; then echo a ; fi"));
    assert!(before_closer(b"if true; then echo a & fi"));
    assert!(!before_closer(b"if true; then echo a \";\" fi"));
    assert!(!before_closer(b"if true; then echo a ';' fi"));
    assert!(!before_closer(b"if true; then echo a \"&\" fi"));
}

/// A needle at token 0 has no predecessor: the `i > 0` guard answers the row
/// without reading back, and every row above starts its search past zero, so
/// this is the probe that measures the guard.
#[test]
fn a_needle_at_token_zero_has_no_predecessor() {
    let line = b"then x";
    assert_eq!(
        find_preceded(
            &tokenize(line).unwrap(),
            0,
            b"then",
            line,
            Term::Semi,
            None,
            List::Plain
        ),
        None
    );
}

/// The depth arm of the shared walk (chore #544, kills #556/#558): a `needle`
/// written **inside a nested block** belongs to that block, so the search answers
/// only the keyword at its own level. Each row set is the parse-level twin of one
/// kill — a nested `if` in an `if` condition (its `then` is the nested block's) and
/// a `for` in a loop condition (its `do` is the nested block's) — with the row whose
/// **only** needle is the nested one (the search finds nothing: the nested keyword
/// is not this builder's), and a flat control whose answer the depth arm cannot
/// move. Together the three shapes decide every direction of the depth test: the
/// kill rows are what a flat scan gets wrong (it returns the inner keyword), and
/// the flat controls are what the depth arm must leave alone. The last pair measures
/// the **seed** half of the walk's seed pair on one input: past the caller's closer
/// the walk is at the top level again, and only the builder's own seed refuses a
/// needle there.
#[test]
fn a_needle_inside_a_nested_block_belongs_to_that_block() {
    let find = |line: &[u8], start: usize, needle: &[u8], seed: Option<Closer>| {
        find_preceded(
            &tokenize(line).unwrap(),
            start,
            needle,
            line,
            Term::SemiAmp,
            seed,
            List::Plain,
        )
    };
    // #558's kill: the inner `then` is the nested `if`'s; the builder's own is the
    // answer (`if_block.rs` searches with its own closer, `Closer::Fi`).
    assert_eq!(
        find(
            b"if if true; then :; fi; then echo y; fi",
            1,
            b"then",
            Some(Closer::Fi)
        ),
        Some(9),
        "the outer `then`, not the nested `if`'s"
    );
    assert_eq!(
        find(b"if if true; then :; fi; fi", 1, b"then", Some(Closer::Fi)),
        None,
        "a search whose only needle is inside the nested block finds nothing"
    );
    assert_eq!(
        find(b"if true; then echo y; fi", 1, b"then", Some(Closer::Fi)),
        Some(3),
        "flat control: the depth arm cannot move a top-level needle"
    );
    // #556's kill: the nested `for`'s `do` is its own; the loop's is the answer.
    assert_eq!(
        find(
            b"while for x in 1; do false; done; do :; break; done",
            1,
            b"do",
            Some(Closer::Done)
        ),
        Some(11),
        "the loop's `do`, not the nested `for`'s"
    );
    assert_eq!(
        find(
            b"while for x in 1; do false; done; done",
            1,
            b"do",
            Some(Closer::Done)
        ),
        None,
        "a search whose only needle is inside the nested block finds nothing"
    );
    assert_eq!(
        find(b"while :; do :; break; done", 1, b"do", Some(Closer::Done)),
        Some(3),
        "flat control: the depth arm cannot move a top-level needle"
    );
    // The seed half of the pair, measured on one input: `for_block` searches the
    // **raw** token list (its search runs before its own `up_to_closing`), the one
    // production window that reaches tokens past this block's `done`. There the walk
    // is back at the top level, so the builder's own seed is what refuses a needle
    // written past the closer; the top-level seed answers it. Both rows read the same
    // needle, the same start and the same word-list rule — only the seed moves.
    let past_the_closer = b"for x in 1; \"do\" :; done; do echo tail; done";
    assert_eq!(
        find_preceded(
            &tokenize(past_the_closer).unwrap(),
            2,
            b"do",
            past_the_closer,
            Term::SemiAmp,
            Some(Closer::Done),
            List::Words,
        ),
        None,
        "past the closer the walk is no longer at the builder's seed"
    );
    assert_eq!(
        find_preceded(
            &tokenize(past_the_closer).unwrap(),
            2,
            b"do",
            past_the_closer,
            Term::SemiAmp,
            None,
            List::Words,
        ),
        Some(10),
        "the top-level seed answers the past-the-closer needle"
    );
}

/// [`Term::SemiOrEmpty`] (task #521): a `for` clause **with no word list** may
/// leave POSIX #2.9.1's `newline_list` empty, and bash runs `for i do …` at
/// rc 0 — so the needle keyword standing in the **first slot behind `start`**
/// needs no terminator. Both sides are pinned: the other two term sets still
/// refuse that row (the variant is load-bearing), the `;` row still works under
/// the variant, a keyword deeper than the first slot still needs its `;` (bash
/// rc 2 — the arm is scoped to the first slot), and a quoted `"do"` word behind
/// the clause word is no keyword. The needle **at** `start` is not behind the
/// clause word either: the first slot is `start + 1`.
#[test]
fn semi_or_empty_admits_the_first_slot_behind_the_clause_word() {
    let find = |line: &[u8], start: usize, needle: &[u8], term: Term| {
        find_preceded(
            &tokenize(line).unwrap(),
            start,
            needle,
            line,
            term,
            None,
            List::Plain,
        )
    };
    assert_eq!(
        find(b"for i do :; done", 1, b"do", Term::SemiOrEmpty),
        Some(2),
        "the empty newline_list"
    );
    assert_eq!(
        find(b"for i do :; done", 1, b"do", Term::Semi),
        None,
        "the variant is load-bearing"
    );
    assert_eq!(find(b"for i do :; done", 1, b"do", Term::SemiAmp), None);
    assert_eq!(
        find(b"for i 1 2; do :; done", 1, b"do", Term::SemiOrEmpty),
        Some(5),
        "the `;` row still works"
    );
    assert_eq!(
        find(b"for i in a b do :; done", 2, b"do", Term::SemiOrEmpty),
        None,
        "not the first slot -> bash rc 2"
    );
    assert_eq!(
        find(b"for i \"do\" do :; done", 1, b"do", Term::SemiOrEmpty),
        None,
        "a quoted word is no keyword"
    );
    assert_eq!(
        find(b"for do :; done", 1, b"do", Term::SemiOrEmpty),
        None,
        "the needle at `start` is not in the first slot behind it"
    );
}

/// The clause keyword behind a **compound command's closer** (task #711): bash
/// makes the list terminator before `then`/`elif`/`else`/`do` optional behind a
/// compound command, exactly as it does before a block's closing keyword
/// (task #301), so [`behind_a_compound`] admits the [`is_closer_predecessor`]
/// row at [`Term::SemiAmp`] — `if :; then { echo a; } else echo b; fi` runs
/// (bash rc 0, measured). The **place** gate is the other half of the rule: the
/// shared state machine admits a clause keyword only where it is not an
/// argument, so a `}` written as a command's word keeps the keyword behind it a
/// word too — `if :; then echo a } else echo b; fi` is one `echo` (bash rc 0,
/// prints `} else echo b`). A coarse predecessor set alone would read that
/// `else` as a clause and slice the body at the wrong place.
#[test]
fn a_clause_keyword_behind_a_compound_closer_is_found_in_clause_position() {
    let find = |line: &[u8], start: usize, needle: &[u8]| {
        find_preceded(
            &tokenize(line).unwrap(),
            start,
            needle,
            line,
            Term::SemiAmp,
            None,
            List::Plain,
        )
    };
    // The group's `}` precedes the `else`: the clause is found (token 9).
    assert_eq!(
        find(b"if :; then { echo a; } else echo b; fi", 3, b"else"),
        Some(9)
    );
    // The `}` is `echo`'s word, so the `else` behind it is a word, not a clause.
    assert_eq!(
        find(b"if :; then echo a } else echo b; fi", 3, b"else"),
        None
    );
}
