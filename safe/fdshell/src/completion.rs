// mutants: --include-test fdshell --include-test repl

//! The completion seam: an object-safe provider trait, the editor's Tab asking it, and
//! the policy the editor runs on the answer. This is *tab-completion*'s provider, and
//! **not** the input-**completeness** check in [`crate::repl::complete`] — that module
//! asks whether a construct is closed, this one asks what a word stands for, and the
//! two never merge.
//!
//! The layout is this seam plus the `completion/*` engine behind it:
//! [`engine::Engine`] composes the command, history and spec providers
//! (with file completion as their fallback) into one `Provider`, and its
//! `extra` slot takes external candidate sources — captured
//! decorator/daemon answers, a socketpair companion, decorator-supplied
//! specs over the spec table — as further providers with no redesign:
//! the way [`crate::repl::prompt::value`]'s `Values` seam works for the
//! prompt, **without touching the editor**: that is the test of this
//! design. The shell is single-threaded: no background threads or
//! worker, and no per-keystroke spawning. The one exception is the
//! long-lived companion over an already-open socketpair, launched once
//! lazily and read synchronously with bounded frames, where failure is
//! "no candidates". [`NoWords`] and [`WordList`] stay as the null and
//! trivial providers the tests and null rows use. The signature is
//! exactly (buffer, cursor, word) so matching, the longest common
//! prefix, and the append character stay provider-side.
//!
//! The provider is infallible on purpose. An answer that fails *is* "no candidates",
//! and bash's measured no-op adds no byte (its default `bell-style` is `none`,
//! LESSONS: "The editor hardcodes its byte primitives because the crate has no terminfo, so bash is the layout oracle (task #642)"),
//! so STYLE §4.12's "prefer `Result` when failure changes the user's actions" does not
//! fire — the action is the same.

pub(crate) mod budget;
pub(crate) mod cache;
pub(crate) mod captured;
pub(crate) mod command;
pub(crate) mod companion;
pub(crate) mod engine;
pub(crate) mod external;
pub(crate) mod history;
pub(crate) mod lcp;
pub(crate) mod list;
pub(crate) mod matching;
pub(crate) mod path;
pub(crate) mod rank;
pub(crate) mod spec;
pub(crate) mod word;

use alloc::vec::Vec;

/// The seam: candidates for the word under the cursor; an empty answer means "no
/// completion", which is bash's measured no-op. `cursor` is the editor's **unit** index
/// (epic decision 2), so a provider never re-derives the UTF-8 rule.
pub(crate) trait Provider {
    fn candidates(&self, buffer: &[u8], cursor: usize, word: &[u8]) -> Vec<Vec<u8>>;
}

/// The seam's null provider, answering no candidates: the shape a provider that owns
/// none of the words takes, and the tests' stand-in.
pub(crate) struct NoWords;

impl Provider for NoWords {
    fn candidates(&self, _buffer: &[u8], _cursor: usize, _word: &[u8]) -> Vec<Vec<u8>> {
        Vec::new()
    }
}

/// The trivial provider kept for tests: bash's `complete -W` list, answering the words
/// that start with the word under the cursor, in the list's own order. The prefix test
/// is the list's, not the engine's — the engine is [`engine::Engine`].
pub(crate) struct WordList {
    words: Vec<Vec<u8>>,
}

impl WordList {
    pub(crate) fn new(words: Vec<Vec<u8>>) -> Self {
        Self { words }
    }
}

impl Provider for WordList {
    fn candidates(&self, _buffer: &[u8], _cursor: usize, word: &[u8]) -> Vec<Vec<u8>> {
        self.words
            .iter()
            .filter(|w| w.starts_with(word))
            .cloned()
            .collect()
    }
}

/// The policy's answer, one arm per bash shape the measurement pins (2026-11-24).
pub(crate) enum Decision {
    /// One candidate: the word region becomes it, **verbatim** — the trailing space bash
    /// adds is the provider's append character (readline's
    /// `rl_completion_append_character` is the programmable completion's), so it lives
    /// on the provider's side. The arm adds no byte of its own: the redraw already
    /// reports the change.
    Insert(Vec<u8>),
    /// Several candidates, and the previous Tab asked about this same word: the list
    /// block, then the repaint (the previous Tab's word is this arm's whole state).
    List(Vec<u8>),
    /// Nothing at all — bash's measured no-op, whose default `bell-style` is `none`.
    Nothing,
}

/// The four arms, each measured. `previous` is the word the previous Tab asked about,
/// and `None` means no Tab yet — a state, not an error, so the first Tab on the *empty*
/// word is not the repeat: with several candidates the **first** Tab inserts their
/// longest common prefix when it extends the word (and adds nothing when it does
/// not), and the **repeat** lists (measured), and with one there is nothing to repeat.
pub(crate) fn decide(
    provider: &dyn Provider,
    buffer: &[u8],
    cursor: usize,
    word: &[u8],
    previous: Option<&[u8]>,
    screen_width: usize,
) -> Decision {
    let answer = provider.candidates(buffer, cursor, word);
    match answer.as_slice() {
        [] => Decision::Nothing,
        [only] => Decision::Insert(only.clone()),
        many if previous == Some(word) => Decision::List(list::bytes(many, screen_width)),
        many => match lcp::insert_if_extends(many, word) {
            Some(prefix) => Decision::Insert(prefix),
            None => Decision::Nothing,
        },
    }
}

#[cfg(test)]
mod tests;
