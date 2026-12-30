// mutants: --include-test fdshell --include-test semi_semi

//! The **walk** shared by the closing-keyword search of [`super`] and the `case`
//! clause's `;;` window search (task #418): one loop over the token list, the
//! same command-position/pairing state machine the other scorers read (LESSONS
//! "One clause rule, three scorers"). The caller supplies the **stop predicate**;
//! the two differ in nothing else — the closing search stops where the pairing
//! empties, the clause walk stops at a `;;` window written **at its own level**
//! (a `;;` inside a nested block belongs to that block, so the arm it ends is
//! the nested one).
//!
//! `open` is the seed half (task #309): the closer of the block the caller is
//! already inside, so `Some` seeds the pairing and the walk starts at that depth
//! (`1`), `None` starts it at the top level (`0`) — the stray-paren walk's case,
//! which never walks this loop. `start` is the first token the walk reads, so the
//! closing search keeps skipping its opener word (token 0) while an arm walk
//! reads its own first token: it can itself be an opener (`a) case b in …`).
//! `list` seeds the **place** too (task #522): a `for` walk starts in
//! [`Place::Words`] — the seed the byte-level scan already gives the run
//! ([`crate::segment::block`]'s `list_seed`, task #306) — so every word behind
//! the opener, the **name** slot included, is list data; the other walks start
//! in command position as always.

pub(super) mod terminator_tail;

use super::Token;
use super::word::{HeredocStructure, List, glue_at, next_word, scores_at, seed_place};
use crate::bytes::continuation::continuation_free_span;
use crate::keywords::{Closer, Glue, Pairing, Place, after, pair_payload, scores, word_place};
use terminator_tail::terminator_tail;

/// Walk `tokens` from `start` and answer the first index at which `stop` accepts
/// the walk's state: `(index, depth, seed_depth, place)`. The predicate is asked
/// at every moment the pairing can have moved (a glued payload's apply, the word's
/// own apply) and once at the end of every token, so each caller's stop test
/// sees exactly the state its own rule reads — and the pairing gate of the
/// closer row is read **before** the word, as always.
///
/// `place` is the place the walk is in **before** the current token is applied —
/// the place the token's own word sits in — which is the state [`after`]'s
/// clause rows read (task #711).
///
/// `structure` is the statement's [`HeredocStructure`], built once by the
/// caller and passed in (task #837) — never rebuilt per walk. `base` is the
/// index, in the token list `structure` was built for, of `tokens[0]`, so
/// `base + i` is the absolute index of the token being walked; `0` when
/// `structure` was built for `tokens` itself, the sub-slice offset (the
/// `body_start` of a `case` clause walk) when it was built for a longer list.
/// The terminator half is byte-based and needs no base.
#[allow(clippy::too_many_arguments)]
pub(crate) fn walk_until(
    tokens: &[Token],
    line: &[u8],
    open: Option<Closer>,
    list: List,
    start: usize,
    stop: &dyn Fn(usize, usize, usize, Place) -> bool,
    structure: &HeredocStructure,
    base: usize,
) -> Option<usize> {
    let mut pairing = Pairing::new();
    let seed = match open {
        Some(closer) => {
            pairing.open(closer);
            1
        }
        None => 0,
    };
    let mut place: Place = seed_place(list);
    // The here-doc structure words (task #432): an operator's delimiter word
    // and a word of a terminator line never score — `brace_expand/protect`
    // protects the same set for the same reason (task #266). Asked per token
    // from the caller's hoisted `structure`, at `base + i`.
    for (i, tok) in tokens.iter().enumerate().skip(start) {
        let Token {
            word: t, end, mask, ..
        } = tok;
        // Defensive: the tokens were built from `line`, so their bytes are
        // always valid; an error token means a future tokenizer that hands
        // this scan a token it cannot read, and the scan skips it.
        let Some(word) = t.as_bytes().ok() else {
            continue;
        };
        // bash removed every `\<newline>` pair **before tokenizing**, so the walk
        // reads the word without them (task #573): `done\<newline>` is the closer,
        // as the bare word is. [`continuation_free_span`] is the token reader's
        // entry — the span this walk holds is cut at the closer, so a `\` at its
        // end is the pair's head with the line break just outside. **Matching
        // only**: `end` and `mask` below stay the token's own, so no offset moves.
        let word = continuation_free_span(word);
        // The tokenizer splits a glued `&&`/`||` into two operator tokens; the
        // first is the pair's head, the second its tail — the same glue the
        // byte-level scan computes from the line's bytes (task #236's S2).
        // Index 0 has no predecessor token: [`glue_at`] reads `tokens[i - 1]`,
        // so an arm walk that starts at 0 hands it `Glue::None` (the same guard
        // `parse/case_clause/stray.rs` keeps).
        let glue = if i == 0 {
            Glue::None
        } else {
            glue_at(tokens, i, word)
        };
        // A `case` clause terminator's tail re-seeds the word as a
        // pattern ([`Place::Pattern`]): the token-level twin of the byte
        // scan's terminator re-seed ([`crate::comment::scan_block`]), so a
        // second-arm opener pattern (`;; if)`, `;&if)`) never opens a
        // block and the walk reaches the real `esac`. The gate is the
        // pairing's innermost block — a `;;` inside a nested `if`/`while`
        // body re-seeds nothing — and the terminator's tail is detected on
        // glued spans, so a spaced `; ;` arms nothing. A `&word` tail is
        // the terminator's tail *and* the pattern word, so this token
        // scores in Pattern; a bare `;` tail re-seeds the **next** token
        // (the arm below). The `;;` window search stops at the
        // terminator's head, so this fires past its stop there; only the
        // closing searches read past it.
        let tail = pairing.top() == Some(Closer::Esac) && terminator_tail(tokens, i, mask);
        let amp_word = tail
            && word.len() > 1
            && word.first() == Some(&b'&')
            && !crate::mask::quoted_at(mask, 0);
        let score_place = if amp_word { Place::Pattern } else { place };
        // A here-doc structure word scores nothing (task #432): the delimiter
        // word and a word written on a terminator line are brace-shaped
        // occasionally (`cat <<}`, `cat << {`), and they are structure, not brace
        // syntax. Its place transitions still apply (LESSONS "One clause rule,
        // three scorers", point 2 — they apply to every word, scored or not).
        let scored = if structure.is_structure(base + i, tok.start) {
            false
        } else {
            scores_at(word, line, *end, score_place, list, next_word(tokens, i))
        };
        // The gate reads the pairing **before** this word is applied: the
        // closer's kind must match the block it closes, not the one the word
        // itself leaves open behind it (task #309).
        // A separator-shaped **word** leaves the place an ordinary word leaves
        // ([`word_place`]: an argument, a `for` list stays a list), never the
        // command restart the separator earns (task #336).
        let here = place;
        place = if tok.separator_data() {
            word_place(place)
        } else {
            after(word, line, *end, place, glue, pairing.top(), mask)
        };
        // A bare `;` terminator tail re-seeds the **next** token as a
        // pattern ([`Place::Pattern`]): the pattern word behind a `;;`. The
        // `esac` behind a terminator is the case's own closer, and
        // [`after`]'s closer row restarts Command from Pattern when the
        // pairing names its block, so the word behind the `esac` is a
        // command again.
        if tail && !amp_word {
            place = Place::Pattern;
        }
        // A glued cond pair *inside* a token (`a||if` is one token) hides its
        // payload from the token walk: score the payload at the place the pair
        // sets, the same payload rule the byte scans apply via [`Glue`] (task
        // #236's S2: `do echo a||if :; …; fi` nests the `if`, so its `fi`
        // closes *the if* and the walk keeps the enclosing block's closer).
        if let Some(payload) = pair_payload(word, mask)
            && scores(payload, line, *end, place)
        {
            pairing.apply(payload, line, *end);
            // The payload's answer is read **before** the word's own score is
            // applied, because one word can be both: `{&&fi` scores as the
            // group opener and its payload `fi` is the closer that empties a
            // walk seeded with the `if` (the pin
            // `closing_index_walks_the_block_depth` stops there — the scan the
            // payload rule was written for).
            if stop(i, pairing.depth(), seed, here) {
                return Some(i);
            }
        }
        if scored {
            pairing.apply(word, line, *end);
        }
        // The test runs on **every** token, not only on the scored ones: the
        // clause walk's `;;` window sits on separator words, which score
        // nothing (task #418). A scored word's answer is the same one the arm
        // above reads, so the closing search is untouched by it.
        if stop(i, pairing.depth(), seed, here) {
            return Some(i);
        }
    }
    None
}

#[cfg(test)]
mod tests;
