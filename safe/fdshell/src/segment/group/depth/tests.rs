//! The run rules [`opens`] is built from: `run_tail`'s offset contract (the
//! pair the recognition table reads), the case clause's glued `)` row (task #801
//! — the arm-closer, the place machine's `)` row at byte granularity) and the
//! clause tail behind a cond operator (task #858).

use super::{closes, opens, run_tail};

/// The brace position of `line`'s first `{`/`}`.
fn brace_at(line: &[u8], byte: u8) -> usize {
    line.iter().position(|&b| b == byte).unwrap_or(usize::MAX)
}

/// The offset `run_tail` hands back is the byte **just past** the tail in
/// `line`: that is where `keywords/quoted.rs::span_start` locates the word a
/// closer row scores, so the pair must agree with the line's own bytes.
///
/// End-to-end output cannot observe the offset — its only consumer is
/// [`keyword_kind`](crate::keywords::keyword_kind)'s quote gate, and a word whose
/// first bytes are its keyword is unquoted by construction (the byte in front of
/// such a word is the run's own separator, which [`quoted_word`]
/// stops at) — so the pin holds the offset itself, the rule of
/// `CATCHING_MUTANTS.md` 2 ("probe the mutated state, not only the outcome").
#[test]
fn the_tail_offset_is_the_byte_just_past_the_tail() {
    // A clause keyword written behind whitespace in the run: the tail is `fi`
    // at 7..9, so the offset is 9 and `line[9]` is the byte behind it.
    let line = b"x &&   fi}";
    let (tail, end) = run_tail(line, 4, 9);
    assert_eq!(tail, b"fi");
    assert_eq!(line.get(end), Some(&b'}'));
    // An empty run: the tail is empty and its offset is the run's own trimmed
    // start, so `line[7]` is the first byte of the whitespace the run carried.
    let (tail, end) = run_tail(b"x &&   ", 4, 8);
    assert_eq!(tail, b"");
    assert_eq!(line.get(end), Some(&b' '));
}

/// The **arm-closer row** (task #801): the run's last word is a `case` clause's
/// glued `)`, so the `{` behind it starts the arm body's group. The four pattern
/// spellings are the byte readings — a quoted pattern keeps its `)` last (the
/// quote bytes sit inside the word), and the leading-paren and glob patterns end
/// on the clause's own `)`. bash accepts all four: `{ case x in (x) { echo x; }
/// ;; esac; }` prints `x` at rc 0 (measured 2026-12-21, bash 5.3.20).
#[test]
fn a_case_clause_glued_paren_opens_the_arm_body_group() {
    for line in [
        &b"case x in x) { echo a; } ;; esac;"[..],
        &b"case x in (x) { echo a; } ;; esac;"[..],
        &b"case x in *) { echo a; } ;; esac;"[..],
        &b"case x in \"x\") { echo a; } ;; esac;"[..],
    ] {
        let brace = line.iter().position(|&b| b == b'{').unwrap_or(usize::MAX);
        assert!(opens(line, 0, brace), "{line:?}");
    }
}

/// The row's **two exclusions** and the unregressed baseline: a definer's pair
/// (`echo f() {`, `f'oo'() {` — the definer rule itself answers false there, bash
/// rejects the line and fdshell keeps its reading), an arithmetic region word
/// (`echo ((1)) {` — the `))` is the region's, never a clause's) and an ordinary
/// argument position (`echo a {`) all stay closed.
#[test]
fn a_paren_ending_word_an_inner_construct_owns_does_not_open() {
    for (line, brace) in [
        (&b"echo f() { echo a; }"[..], 9),
        (&b"f'oo'() { echo a; }"[..], 8),
        (&b"echo ((1)) { echo a; }"[..], 11),
        (&b"echo a { echo b; }"[..], 7),
    ] {
        assert!(!opens(line, 0, brace), "{line:?}");
    }
}

/// The regression pins beside the new row: an arithmetic-`for` head still opens
/// through its **own** row (`super::prefix`'s `is_run_head`, task #394), so the
/// exclusion costs it nothing, and a clause keyword's brace is untouched — the
/// walk restarts the run at every `;`, so the tail there *is* the keyword and
/// [`clause_tail`](super::clause_tail) alone answers it.
#[test]
fn the_arith_for_head_and_the_clause_keyword_still_open() {
    assert!(opens(b"for ((i=0;i<2;i++)) { echo a; }", 0, 20));
    // The glued spelling is the same head (`for` ends the keyword word at the
    // `(`, task #396's boundary rule).
    assert!(opens(b"for((i=0;i<2;i++)) { echo a; }", 0, 19));
    // Run start 8 is the byte behind the `;`: the run's tail is `do` alone.
    assert!(opens(b"while :; do { echo a; } done", 8, 12));
}

/// **Task #858**: a condition opener behind the run's last cond operator puts
/// the brace in command position — the byte twin of `keywords/position.rs::after`'s
/// `&&`/`||` row. The `time [-p]` prefix is transparent on the segment too, and
/// the last operator wins on a chain (`a && b || if`).
#[test]
fn a_condition_opener_behind_a_cond_operator_opens() {
    for line in [
        &b"true && if { echo y; }; then echo z; fi;"[..],
        &b"true || if { echo y; }; then echo z; fi;"[..],
        &b"x && while { echo y; }; do echo z; done;"[..],
        &b"x || until { echo y; }; do echo z; done;"[..],
        &b"a && b || if { echo y; }; then echo z; fi;"[..],
        &b"x && time if { echo y; }; then echo z; fi;"[..],
        &b"x && time -p while { echo y; }; do echo z; done;"[..],
    ] {
        assert!(opens(line, 0, brace_at(line, b'{')), "{line:?}");
    }
    // `closes` reads the same clause tail, so the `}` behind the same shape
    // counts too — no double-count asymmetry between the two counters.
    assert!(closes(b"true && if}", 0, brace_at(b"true && if}", b'}')));
}

/// The post-operator arm's **exclusions**: the segment is read as a whole
/// (`x && echo if` is an argument, as `echo then {` is), only openers count
/// (`then`/`elif` behind an operator are not bare openers), and a quoted
/// opener is word data (the exact-byte match rejects it, as the bare-tail path
/// does).
#[test]
fn a_post_operator_segment_that_is_not_a_bare_opener_does_not_open() {
    for line in [
        &b"x && echo if { echo y; }"[..],
        &b"x && then { echo y; }"[..],
        &b"x && elif { echo y; }"[..],
        &b"x && 'if' { echo y; }"[..],
        &b"x && \"if\" { echo y; }"[..],
    ] {
        assert!(!opens(line, 0, brace_at(line, b'{')), "{line:?}");
    }
}
