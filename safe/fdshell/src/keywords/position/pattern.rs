// mutants: --test-lib
//! The `case` pattern list (task #917): its own [`Place::Pattern`] step,
//! the analogue of [`super::list::step`] for the `for` list.
//!
//! A pattern list is a word list too: every word of it — clause keywords,
//! `for`/`select`, ordinary words, braces, a `time`-prefixed word — is
//! pattern text, so the place is sticky across its words. It leaves only
//! at a separator (the run's end) or at a `)`-ending word (the clause's
//! close, the arm body starts), the same two exits the plain rule of
//! [`super::after`] reads. A closer is the one exception kept from the
//! `for` list: closers score in a pattern place, so a closer of the
//! pairing's own block falls through to [`super::after`]'s closer row
//! and restarts command position (`;; esac done`); a closer of another
//! kind, or with no block stack to pair against, keeps its current
//! `Place::Data` outcome (`case x in esac` aside, a stray closer in a
//! pattern list is pattern text that leaves the list as data).
//!
//! The step runs only for a bare word (`Glue::None`): a glued cond pair
//! is read by [`super::payload`] from the place the pair sets, exactly
//! as the `for` list's step keeps glued words in the list. A `|`-starting
//! word likewise falls through to [`super::payload`], whose pipeline
//! row keeps the list's `|`-alternation answer (`case x in a | while)`).

use crate::keywords::{Closer, time_prefix_len};

use super::{Place, closer_matches, list_opener, separator_shape};

/// The place after a bare word of a `case` pattern list, or `None` to
/// fall through to [`super::after`]: a matching closer with a block to
/// pair against (the closer row restarts command position) and a
/// `|`-starting word (the payload row owns its stage/pattern answer).
pub(crate) fn step(w: &[u8], line: &[u8], word_end: usize, top: Option<Closer>) -> Option<Place> {
    if separator_shape(w) || (w.ends_with(b")") && !list_opener(w)) {
        return Some(Place::Command);
    }
    if closer_matches(w, line, word_end, None) {
        return if top.is_some() && closer_matches(w, line, word_end, top) {
            None
        } else {
            Some(Place::Data)
        };
    }
    if pipe_prefixed(w) {
        return None;
    }
    Some(Place::Pattern)
}

/// Does `w` begin — behind a `time [-p]` prefix, as [`super::payload`]
/// reads it — with a pipeline `|`? The payload row owns that shape.
fn pipe_prefixed(w: &[u8]) -> bool {
    let rest = time_prefix_len(w)
        .and_then(|p| w.get(p..))
        .unwrap_or(w)
        .trim_ascii();
    rest.starts_with(b"|")
}
