#![allow(clippy::indexing_slicing)]
use super::*;
use alloc::borrow::Cow;

// The edge-fold rule of the recognition table (task #573): bash removes every
// `\<newline>` pair before tokenizing, so a keyword word is read without the
// pairs at its **edges**. That rule is the primitive the table's **full** fold
// (task #765) builds on — the table reads `continuations_folded`, which drops
// every bare pair — so a mid-word pair is word text *here* and folded *there*.
// A `\X` pair of any other kind is the escape-pair rule's, untouched by both.
// The token reader passes `None` (its word carries the pair), the scan reader
// passes the byte after its trimmed run.

#[test]
fn a_continuation_pair_is_stripped_from_the_word_edges() {
    assert_eq!(
        continuation_free(b"\\\ndone", None),
        b"done",
        "a leading pair"
    );
    assert_eq!(
        continuation_free(b"done\\\n", None),
        b"done",
        "a trailing pair"
    );
    assert_eq!(
        continuation_free(b"\\\ndone\\\n", None),
        b"done",
        "both edges at once"
    );
    assert_eq!(
        continuation_free(b"\\\n\\\ndone\\\n\\\n", None),
        b"done",
        "a repeated pair at each edge"
    );
    assert_eq!(continuation_free(b"", None), b"", "an empty word");
    assert_eq!(
        continuation_free(b"\\\n", None),
        b"",
        "a word that is only a pair"
    );
}

#[test]
fn a_line_break_after_the_word_takes_its_dangling_backslash() {
    // The scan reader's run is trimmed, so a trailing pair's newline is gone and
    // the word ends in the pair's `\` alone: the line break behind it is what
    // makes that `\` a continuation.
    assert_eq!(
        continuation_free(b"done\\", Some(b'\n')),
        b"done",
        "the trimmed trailing pair"
    );
    assert_eq!(
        continuation_free(b"\\\ndone\\", Some(b'\n')),
        b"done",
        "both edges, the trailing one trimmed"
    );
    assert_eq!(
        continuation_free(b"done\\", None),
        b"done\\",
        "no line break behind: end of input, bash's syntax error"
    );
    assert_eq!(
        continuation_free(b"done\\", Some(b' ')),
        b"done\\",
        "an escaped space is no line continuation"
    );
    assert_eq!(
        continuation_free(b"done\\\\", Some(b'\n')),
        b"done\\",
        "an escaped backslash leaves one, which the boundary then refuses"
    );
}

#[test]
fn a_mid_word_or_other_escape_pair_stays_in_the_word() {
    assert_eq!(
        continuation_free(b"d\\\none", None),
        b"d\\\none",
        "a mid-word pair is word text (task #765)"
    );
    assert_eq!(
        continuation_free(b"\\\nd\\\none", None),
        b"d\\\none",
        "the edges go, the mid-word pair stays"
    );
    assert_eq!(
        continuation_free(b"done\\x", None),
        b"done\\x",
        "a `\\X` pair of another kind is the escape rule's"
    );
    assert_eq!(
        continuation_free(b"done\\ ", None),
        b"done\\ ",
        "an escaped space is not a line continuation"
    );
}

// The **full** fold of the recognition table's match sites (task #765): bash
// removed every bare `\<newline>` pair before tokenizing, so a mid-word pair is
// no more word content than an edge one. `d\<NL>one` is `done` and
// `done\<NL>>f` is the glued closer.

#[test]
fn the_full_fold_drops_every_bare_pair_in_the_word() {
    assert_eq!(
        continuations_folded(b"d\\\none", None).as_ref(),
        b"done",
        "a pair inside the word"
    );
    assert_eq!(
        continuations_folded(b"done\\\n>f", None).as_ref(),
        b"done>f",
        "the pair between the keyword and its glue byte"
    );
    assert_eq!(
        continuations_folded(b"\\\nd\\\none\\\n", None).as_ref(),
        b"done",
        "the edges and the middle together"
    );
    assert_eq!(
        continuations_folded(b"do\\\n\\\nne", None).as_ref(),
        b"done",
        "two pairs in one word"
    );
}

#[test]
fn the_full_fold_is_quote_aware() {
    // A plain `'…'` span has no escape pair (POSIX §2.2.3), so its pair is
    // literal; inside `"` and bare bash folds it (measured: `echo "a\<NL>b"`
    // prints `ab`, `echo 'a\<NL>b'` prints the pair).
    assert_eq!(
        continuations_folded(b"'d\\\none'", None).as_ref(),
        b"'d\\\none'",
        "a pair inside a plain span stays"
    );
    assert_eq!(
        continuations_folded(b"\"d\\\none\"", None).as_ref(),
        b"\"done\"",
        "a pair inside a double-quoted span folds"
    );
}

#[test]
fn the_full_fold_keeps_every_other_escape_and_the_dangling_rule() {
    // bash's rc-2 class: a `\` with no line break behind it, an escaped space
    // and an escaped backslash are no continuation.
    assert_eq!(
        continuations_folded(b"done\\", None).as_ref(),
        b"done\\",
        "no line break behind: end of input"
    );
    assert_eq!(
        continuations_folded(b"done\\", Some(b'\n')).as_ref(),
        b"done",
        "the line break behind takes the dangling backslash"
    );
    assert_eq!(
        continuations_folded(b"done\\ ", None).as_ref(),
        b"done\\ ",
        "an escaped space is not a line continuation"
    );
    assert_eq!(
        continuations_folded(b"done\\\\", None).as_ref(),
        b"done\\\\",
        "an escaped backslash leaves one"
    );
    assert_eq!(
        continuations_folded(b"done\\x", None).as_ref(),
        b"done\\x",
        "a `\\X` pair of another kind is word content"
    );
}

#[test]
fn the_full_fold_is_invisible_to_a_clean_word() {
    // The fast path hands a word with no `\` back **borrowed** and untouched, so
    // the fold costs a clean word one scan and is idempotent on it.
    for word in [b"" as &[u8], b"done", b"if", b"a b", b"${x}"] {
        let folded = continuations_folded(word, None);
        assert!(matches!(folded, Cow::Borrowed(_)), "{word:?}");
        assert_eq!(folded.as_ref(), word, "{word:?}");
        assert_eq!(
            continuations_folded(folded.as_ref(), None).as_ref(),
            word,
            "idempotent on {word:?}"
        );
    }
}

#[test]
fn pair_head_counts_the_pairs_at_the_runs_front() {
    assert_eq!(pair_head(b"\\\nif"), 2, "one pair");
    assert_eq!(pair_head(b"\\\n\\\nif"), 4, "two pairs");
    assert_eq!(pair_head(b"if"), 0, "no pair");
    assert_eq!(pair_head(b"\\ if"), 0, "a `\\ ` is no pair");
    assert_eq!(pair_head(b""), 0, "an empty run");
}

#[test]
fn the_token_reader_folds_the_pair_head_only() {
    // The **token** reader's word carries the pair verbatim and its span ends on
    // the pair's `\`, the line break sitting outside the span — so that `\` is the
    // pair's head and goes. A `\` with no line break behind it is no continuation,
    // which is what keeps bash's rc-2 guards syntax errors.
    assert_eq!(continuation_free_span(b"done\\"), b"done");
    assert_eq!(continuation_free_span(b"done"), b"done");
    assert_eq!(continuation_free_span(b"done\\ "), b"done\\ ");
    assert_eq!(continuation_free_span(b"\\\ndone"), b"done");
}

#[test]
fn the_run_fold_counts_the_pairs_it_dropped() {
    // The scan reader's fold hands back the offset its first byte lands on, so a
    // caller that measures an offset into the folded text — a run's tail end, a
    // definer body's base — stays true in `line`.
    let (folded, head) = continuation_free_run(b"\\\nif", 5, None);
    assert_eq!(
        (folded, head),
        (&b"if"[..], 7),
        "the pair's two bytes count"
    );
    let (folded, head) = continuation_free_run(b"if", 5, None);
    assert_eq!(
        (folded, head),
        (&b"if"[..], 5),
        "a clean run keeps its offset"
    );
    let (folded, head) = continuation_free_run(b"\\\n\\\nif", 0, None);
    assert_eq!((folded, head), (&b"if"[..], 4), "two pairs");
}

#[test]
fn the_quote_walk_keeps_a_plain_quote_out_of_a_double_span() {
    // The `double` bit is what stops a `'` inside `"…"` from opening a plain
    // span, so the pair behind it is bare and drops (bash: `echo "a'b\<NL>c"`
    // prints `a'bc`). A walk that loses the bit lets the `'` open a span and the
    // pair survives as word text.
    assert_eq!(
        continuations_folded(b"\"a'b\\\nc\"", None).as_ref(),
        b"\"a'bc\"",
        "a plain quote inside a double span is word text"
    );
    assert_eq!(
        continuations_folded(b"a\"b'c\\\nd\"", None).as_ref(),
        b"a\"b'cd\"",
        "the pair behind a span the `\"` closed drops"
    );
}
