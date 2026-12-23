//! Rule 2's probe of `landing`: the walk's own answer at the end of the list, where the
//! observable layer cannot tell the two states apart — which is why these coordinates sat
//! in the registry. The golden rows in `editor/tests.rs` keep the buffer, the byte stream
//! and the ends of the walk; this row pins the slot the key lands on.

use alloc::boxed::Box;
use core::ffi::CStr;

use sys::ShortCStr;

use crate::completion::NoWords;
use crate::history::policy::Direction;
use crate::repl::line::editor::Editor;
use crate::repl::line::keymap::Keymap;

/// Down from an entry is the one after it, or the bottom slot when there is none. On a
/// one-entry list whose entry the buffer is showing, `Down` has nowhere forward left, so
/// the honest answer is the bottom slot; a `+` that stops adding, or a `<` that accepts
/// equality with the list's length, answers the index one past the list instead.
#[test]
fn down_from_the_only_entry_lands_on_the_bottom_slot() {
    let mut editor = editor_with(&[c"echo one"]);
    // The state the first `Up` would have left, reached directly: the buffer shows entry
    // 0 of a one-entry list.
    editor.recall.at = Some(0);
    assert_eq!(editor.landing(Direction::Down), None);
}

/// An editor on the measurement prompt, with `list` as its history data (the same data
/// the session would hand it) and the seam's null provider.
fn editor_with(list: &[&'static CStr]) -> Editor {
    Editor::new(
        b"p> ".to_vec(),
        3,
        40,
        Box::new(NoWords),
        list.iter().map(|w| ShortCStr::from(*w)).collect(),
        Keymap::Insert,
    )
}
