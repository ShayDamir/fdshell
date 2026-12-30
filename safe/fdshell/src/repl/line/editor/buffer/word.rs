// mutants: --include-test fdshell --include-test repl

//! The vi word motions (#864): `w`/`b` and the word regions `dw`/`db`/`yw`/
//! `yb`/`cw` delete and yank over, measured against bash 5.3.9 on a real pty
//! (2026-12-30). A word is a run of alphanumeric units or one punctuation
//! unit — `aa,bb cc` walks `cc`, `bb`, `,` (the comma is its own word) and
//! `foo/bar baz` walks `baz`, `bar`, `/` — and whitespace separates words.
//! Non-ASCII codepoints count as word units. The moves stop on the last
//! unit, like the other normal-mode moves (measured 2026-12-30). The scan
//! primitives are [`scan`]'s.

mod scan;

use super::Buffer;

use scan::is_space;

impl Buffer {
    /// `w`: to the start of the next word, skipping the word under the
    /// cursor and the whitespace after it. The cursor sits on a unit in
    /// normal mode (measured 2026-12-30), so the target clamps to the last
    /// unit: `w` from the last word's start lands on its last unit, and
    /// from the end of the line it steps back onto it.
    pub(crate) fn forward_word(&mut self) {
        let target = self.forward_word_start().min(self.len().saturating_sub(1));
        self.move_to(target);
    }

    /// `b`: to the start of the word before the cursor — the word the
    /// cursor sits in, when it is mid-word; a no-op at the start of the
    /// line.
    pub(crate) fn backward_word(&mut self) {
        self.move_to(self.backward_word_start());
    }

    /// The start of the next word from the cursor — the `dw`/`yw` region's
    /// end, and `forward_word`'s target: the word under the cursor (or the
    /// punctuation unit) and the whitespace after it are skipped, and the
    /// line's end answers when no word follows.
    pub(crate) fn forward_word_start(&self) -> usize {
        let mut index = self.cursor();
        if index < self.len() && !self.unit_at(index).is_some_and(is_space) {
            index = self.skip_run(index);
        }
        while index < self.len() && self.unit_at(index).is_some_and(is_space) {
            index += 1;
        }
        index
    }

    /// The start of the word before the cursor — the `db`/`yb` region's
    /// start, and `backward_word`'s target: back over whitespace, then to
    /// the start of the word or punctuation unit behind it.
    pub(crate) fn backward_word_start(&self) -> usize {
        let mut index = self.cursor();
        while index > 0 && self.unit_at(index - 1).is_some_and(is_space) {
            index -= 1;
        }
        if index == 0 {
            return 0;
        }
        self.run_start(index - 1)
    }

    /// The end of the word under the cursor — the `cw` region's end: the
    /// word (or punctuation unit) the cursor sits in, or, on whitespace,
    /// the next word's start.
    pub(crate) fn word_end(&self) -> usize {
        if self.cursor() < self.len() && !self.unit_at(self.cursor()).is_some_and(is_space) {
            return self.skip_run(self.cursor());
        }
        self.forward_word_start()
    }
}
