//! The keyword **gate** of the command-position rule (task #236): which place
//! lets a keyword-shaped word score as a block opener/closer. The transitions
//! that produce the place live in [`super::after`]; the list kinds in
//! [`super::list`] and [`super::clause`].

// mutants: -C --lib -C --test -C group -C --test -C loops -C --test -C case -C --test -C function_keyword -- -E 'test(/^keywords::/) | test(/^parse::/) | test(/^segment::/) | test(/^comment::/) | binary(group) | binary(loops) | binary(case) | binary(function_keyword)'

use crate::keywords::{Closer, Keyword, keyword_delta, keyword_kind};
use crate::segment::group::definer_at_run;

use super::{Place, list};

/// The **kind** gate of `after`'s closer row (task #309): is `word` the closer
/// of the innermost open block `top`? A closer of another kind written in a
/// body is an ordinary **word**, so it neither ends the block nor restarts
/// command position — the word behind it is an argument, and a closer written
/// behind *that* scores nothing (`while :; do echo if; fi done; echo x` keeps
/// its `while` open).
///
/// With **nothing** open (`top = None`: the top level, the `gate_end` start, a
/// `case` arm's stray-pattern walk) the row fires as it always did — there is no
/// block to mismatch against. That is the pinned top-level clamp of
/// `cond/tests.rs::line_start_words_keep_the_closer_and_argument_gates`; do not
/// "fix" it here.
pub(crate) fn closer_matches(
    word: &[u8],
    line: &[u8],
    word_end: usize,
    top: Option<Closer>,
) -> bool {
    let kind = match keyword_kind(word, line, word_end) {
        Some(Keyword::Closes(kind)) => kind,
        _ => return false,
    };
    top.is_none_or(|top| kind == top)
}

/// May the keyword word be scored at `place`? An opener scores in command
/// position only; a closer in command position *or* at a `case` list — bash
/// requires a separator before a closing keyword (`done echo x` is a syntax
/// error), so a closer in argument position is word data.
///
/// At [`Place::Words`] — a `for` word list — nothing scores at all
/// ([`list::scores`]): the list's terminator is `do`, a non-closer, so bash
/// reads every word of it as a word (`for i in done` iterates over `done`,
/// `for i in esac` over `esac`; task #306).
///
/// A brace word is gated **by the same place rule** as every other keyword
/// (task #189, POSIX #1.2): `{`/`}` count only where the POSIX grammar allows a
/// clause start, so a literal brace written as an argument inside a block body
/// is word data — `if true; then echo { x; fi` prints `{ x` as bash does. The
/// one carve-out is a definition's body brace, [`definer_body_brace`]. The
/// `for` **list** gates braces too (bash runs `for i in { 1 2` and `for i in };
/// do echo x; done`), which is a list rule, not this one.
///
/// The sign test reads [`keyword_delta`]'s projection, which has **no zero
/// row** — `Opens` is `1`, `Closes` is `-1`, and a non-keyword is `None` — so
/// both arms are `if`s over the sign predicates: the rule stays, and neither an
/// operator nor a match guard is left for a mutant to fold (CATCHING_MUTANTS
/// rules 16 and 30). The invariant is pinned by
/// `keywords/tests.rs::keyword_delta_group_delimiters`.
pub(crate) fn scores(word: &[u8], line: &[u8], word_end: usize, place: Place) -> bool {
    if !list::scores(place) {
        return false;
    }
    let delta = keyword_delta(word, line, word_end);
    if delta.is_some_and(i32::is_positive) {
        return matches!(place, Place::Command) || definer_body_brace(word, line, word_end);
    }
    if delta.is_some_and(i32::is_negative) {
        return matches!(place, Place::Command | Place::Pattern);
    }
    false
}

/// The number of tail words of the brace's run the definer head is read over:
/// the last word, and the word behind it. The POSIX `f() { … }` form needs one
/// (its `)` ends the word in command position anyway); the keyword form
/// `function f { … }` needs two.
const HEAD_WORDS: usize = 2;

/// Does the brace word open a **definition's body**? `function f { … }` writes
/// the body brace at [`Place::Data`] — `function` is an ordinary word to the
/// place machine — so the opener gate above would refuse it, while the POSIX
/// `f() { … }` form's `()` ends its word in command position and needs no help.
///
/// The question goes to the one implementation of "this text is a definer head"
/// ([`segment::group::definer_at_run`]), asked over the brace's run read as its
/// **tail**. Reading the tail is load-bearing for a nested definition
/// (`function f { function g { … } }`): the inner head is `function g`, and a
/// whole-run read would only ever see the outer head, whose `{` is no definer
/// filler.
pub(crate) fn definer_body_brace(word: &[u8], line: &[u8], word_end: usize) -> bool {
    let Some(brace) = word_end.checked_sub(word.len()) else {
        return false;
    };
    // The head is the text the brace's run leaves behind it, right-trimmed, so
    // it is a prefix of `line` and its offsets are `line`'s.
    let mut rest = line.get(..brace).unwrap_or(b"").trim_ascii_end();
    for _ in 0..HEAD_WORDS {
        let Some(gap) = last_word_gap(rest) else {
            return false;
        };
        if definer_at_run(line, gap, brace) {
            return true;
        }
        rest = rest.get(..gap).unwrap_or(b"").trim_ascii_end();
    }
    false
}

/// The offset of the **last word** of `text` within it: its length minus the
/// bytes of that word. `text` is right-trimmed by the caller, so the word ends
/// at its end; an empty `text` has no word.
fn last_word_gap(text: &[u8]) -> Option<usize> {
    if text.is_empty() {
        return None;
    }
    let word = text
        .iter()
        .rev()
        .take_while(|b| !b.is_ascii_whitespace())
        .count();
    Some(text.len() - word)
}
