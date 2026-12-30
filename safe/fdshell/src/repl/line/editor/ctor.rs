// mutants: --include-test fdshell --include-test repl
//! The editor's constructor, split out of [`super`] because adding it there would have
//! crossed STYLE.md §2.2's 90-LoC ceiling. The seed it takes is the one fact #775 adds
//! to the build — the editing mode the session read from `ShellState`. It carries no
//! `// mutants:` map because `cargo mutants --list` reports no mutant for it (a pure
//! constructor: no operators, and `Editor` has no `Default`).

use alloc::boxed::Box;
use alloc::vec::Vec;

use sys::ShortCStr;

use crate::completion::Provider;
use crate::repl::line::keymap::Keymap;

use super::Editor;
use super::buffer::Buffer;
use super::kill::KillRing;
use super::recall::Recall;
use super::redraw::shown::Shown;

impl Editor {
    /// An editor that draws `prompt` — whose display width `prompt_width` is
    /// #640's answer for the rendered record — on a screen `screen_width` columns
    /// wide, which #639's `TIOCGWINSZ` answers through [`super::screen`]'s rule,
    /// and asks `provider` about the word under the cursor when Tab is pressed.
    /// The editor names only the trait; which provider answers is the seam's
    /// choice. `mode` is the editing mode the session seeded from `ShellState`
    /// (#775): the per-prompt editor resets by construction, so the mode's home
    /// is the state, and this seed is what makes a prompt start in the mode the
    /// last prompt ended in.
    pub(crate) fn new(
        prompt: Vec<u8>,
        prompt_width: usize,
        screen_width: usize,
        provider: Box<dyn Provider>,
        history: Vec<ShortCStr>,
        mode: Keymap,
    ) -> Self {
        Self {
            prompt,
            prompt_width,
            screen_width,
            buffer: Buffer::new(),
            ring: KillRing::new(),
            shown: Shown::new(prompt_width, screen_width),
            provider,
            last_word: None,
            history,
            recall: Recall::new(),
            mode,
            pending: None,
        }
    }
}
