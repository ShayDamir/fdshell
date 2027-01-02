#![allow(clippy::unwrap_used)]
// mutants: --test-lib

//! The epic's byte-level golden output lives here: every row feeds a scripted key
//! sequence (or raw bytes through the decoder) and asserts the exact bytes the
//! editor hands the terminal. The expectations are **fdshell's own** — the
//! hardcoded primitives, one reprint algorithm — and each row says what bash 5.3.9
//! measured on a real pty (the recipe in the task's plan): the layout agreement is
//! the pin, and where the bytes differ it is bash's insert-char, its
//! `\r`-optimizer, or the documented divergence. The prompt is `p> ` (three
//! columns), the pty is 40 columns, and the rows that measure say so.

use alloc::{boxed::Box, string::String, vec, vec::Vec};
use core::ffi::CStr;
use sys::ShortCStr;

use crate::completion::{NoWords, Provider};
use crate::repl::line::editor::Editor;
use crate::repl::line::editor::map::{Action, action_for};
use crate::repl::line::editor::screen::usable_width;
use crate::repl::line::keymap::Keymap;
use crate::repl::line::keys::{Decoder, Key};

/// The measurement prompt: three columns, no escapes.
const PROMPT: &[u8] = b"p> ";
const WIDTH: usize = 3;
/// The pty the measurement recipe sets up: 40 columns, and the size bash was
/// measured against.
const COLS: usize = 40;
/// The size bash falls back to on a `0x0` pty, measured.
const DEFAULT_COLS: usize = 80;

/// A scripted key sequence: one space-separated token per key. A single character
/// is its own key, `_` is the space, `C-x` is the control byte (so `C-@` is Ctrl+@
/// and `C-m` is Enter), `DEL` is `0x7f`, and the rest are the decoder's named keys.
fn script(spec: &str) -> Vec<Key> {
    spec.split(' ')
        .filter(|token| !token.is_empty())
        .map(script_key)
        .collect()
}

fn script_key(token: &str) -> Key {
    let bytes = token.as_bytes();
    if bytes.len() == 3 && bytes.first() == Some(&b'C') && bytes.get(1) == Some(&b'-') {
        return Key::Control(*bytes.get(2).unwrap() & 0x1f);
    }
    match token {
        "DEL" => Key::Control(0x7f),
        "Up" => Key::Up,
        "Down" => Key::Down,
        "Left" => Key::Left,
        "Right" => Key::Right,
        "Home" => Key::Home,
        "End" => Key::End,
        "Delete" => Key::Delete,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        "Esc" => Key::Escape,
        "_" => Key::Char(' '),
        other => {
            let mut chars = other.chars();
            let c = chars.next().unwrap();
            assert!(chars.next().is_none(), "one key per token");
            Key::Char(c)
        }
    }
}

/// The bytes of one row, from the first draw on: the parts of the stream, spelled
/// out in order.
fn stream(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts {
        out.extend_from_slice(part);
    }
    out
}

/// `token` typed `n` times, as a scripted sequence.
fn typed(token: &str, n: usize) -> String {
    let mut out = String::new();
    for _ in 0..n {
        out.push_str(token);
        out.push(' ');
    }
    out
}

/// `byte` printed `n` times, as part of an expected stream.
fn bytes_of(byte: u8, n: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..n {
        out.push(byte);
    }
    out
}

/// `n` cursor-right primitives, as part of an expected stream.
fn rights(n: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..n {
        out.extend_from_slice(b"\x1b[C");
    }
    out
}

/// The é the measurement rows use, as its own bytes (the decoder's rule answers one
/// codepoint for them).
const E_ACUTE: &[u8] = "\u{e9}".as_bytes();
const CJK: &[u8] = "\u{65e5}".as_bytes();
const COMBINING_ACUTE: &[u8] = "\u{301}".as_bytes();

/// An editor on the measurement prompt, asked to consult `provider`. The rows that pin
/// the completion policy pass a stub; every other row passes the seam's null provider.
fn editor(prompt_width: usize, cols: usize, provider: Box<dyn Provider>) -> Editor {
    editor_with(prompt_width, cols, provider, Vec::new())
}

/// The same, with the history list injected as the **data** the recall walks (task #644):
/// the recall rows script `Up`/`Down` keys against a snapshot, in-process, no tty — the
/// LESSONS recipe. Every other row passes an empty list.
fn editor_with(
    prompt_width: usize,
    cols: usize,
    provider: Box<dyn Provider>,
    history: Vec<ShortCStr>,
) -> Editor {
    editor_with_mode(prompt_width, cols, provider, history, Keymap::Insert)
}

/// The same, starting in `mode` (#775): the prompt the session seeds from
/// `ShellState` when the previous prompt ended in the normal mode.
fn editor_with_mode(
    prompt_width: usize,
    cols: usize,
    provider: Box<dyn Provider>,
    history: Vec<ShortCStr>,
    mode: Keymap,
) -> Editor {
    Editor::new(PROMPT.to_vec(), prompt_width, cols, provider, history, mode)
}

/// The stub the completion rows use: it answers a fixed list, so a row pins the editor's
/// policy on the answer. The provider's own matching is the engine's task, not this one.
#[derive(Clone)]
struct Stub {
    answer: Vec<Vec<u8>>,
}

impl Provider for Stub {
    fn candidates(&self, _buffer: &[u8], _cursor: usize, _word: &[u8]) -> Vec<Vec<u8>> {
        self.answer.clone()
    }
}

/// The same bytes as `draw`, with the editor consulting `provider`.
fn draw_with(provider: Box<dyn Provider>, spec: &str) -> Vec<u8> {
    let mut editor = editor(WIDTH, COLS, provider);
    let mut out = editor.first_draw();
    for key in script(spec) {
        out.extend(editor.handle(key).bytes);
    }
    out
}

/// One key sequence on the measurement prompt: the bytes from the first draw on,
/// and what each key accepted.
fn run(spec: &str) -> (Vec<u8>, Vec<Option<Vec<u8>>>) {
    run_at(WIDTH, COLS, spec)
}

fn run_at(prompt_width: usize, cols: usize, spec: &str) -> (Vec<u8>, Vec<Option<Vec<u8>>>) {
    let mut editor = editor(prompt_width, cols, Box::new(NoWords));
    let mut bytes = editor.first_draw();
    let mut accepted = Vec::new();
    for key in script(spec) {
        let outcome = editor.handle(key);
        bytes.extend(outcome.bytes);
        accepted.push(outcome.accepted);
    }
    (bytes, accepted)
}

/// One key sequence starting in `mode` (#775): the bytes from the first draw on,
/// and the mode each key reported.
fn run_with_mode(spec: &str, mode: Keymap) -> (Vec<u8>, Vec<Option<Keymap>>) {
    let mut editor = editor_with_mode(WIDTH, COLS, Box::new(NoWords), Vec::new(), mode);
    let mut bytes = editor.first_draw();
    let mut modes = Vec::new();
    for key in script(spec) {
        let outcome = editor.handle(key);
        bytes.extend(outcome.bytes);
        modes.push(outcome.mode);
    }
    (bytes, modes)
}

/// The line `C-m` accepted for a sequence starting in `mode`, or `None` when
/// the sequence accepts nothing.
fn accepted_with_mode(spec: &str, mode: Keymap) -> Option<Vec<u8>> {
    let mut editor = editor_with_mode(WIDTH, COLS, Box::new(NoWords), Vec::new(), mode);
    let mut last = None;
    for key in script(spec) {
        last = editor.handle(key).accepted;
    }
    last
}

/// The line `C-m` accepted for a sequence starting in insert mode with the
/// recall rows' history injected (task #644's list, as data).
fn accepted_history(spec: &str) -> Option<Vec<u8>> {
    let mut editor = editor_with_mode(
        WIDTH,
        COLS,
        Box::new(NoWords),
        [c"echo one", c"echo two", c"echo three"]
            .iter()
            .map(|w| ShortCStr::from(*w))
            .collect(),
        Keymap::Insert,
    );
    let mut last = None;
    for key in script(spec) {
        last = editor.handle(key).accepted;
    }
    last
}

/// The bytes only.
fn draw(spec: &str) -> Vec<u8> {
    run(spec).0
}

fn draw_at(prompt_width: usize, cols: usize, spec: &str) -> Vec<u8> {
    run_at(prompt_width, cols, spec).0
}

/// The same, with raw bytes fed through the decoder instead of a scripted sequence:
/// the rows that pin the two layers agreeing.
fn fed(bytes: &[u8], cols: usize) -> Vec<u8> {
    let mut decoder = Decoder::new();
    let mut keys = Vec::new();
    decoder.push(bytes, &mut keys);
    decoder.finish(&mut keys);
    let mut editor = editor(WIDTH, cols, Box::new(NoWords));
    let mut out = editor.first_draw();
    for key in keys {
        out.extend(editor.handle(key).bytes);
    }
    out
}

/// The screen width moves **between** keys, through the setter the session will call
/// with #646's cached answer: `spec` is typed at `cols_before`, the width becomes
/// `cols_after`, and `key` is the one key that follows the resize.
fn resized(cols_before: usize, cols_after: u16, spec: &str, key: &str) -> Vec<u8> {
    let mut editor = editor(WIDTH, cols_before, Box::new(NoWords));
    let mut out = editor.first_draw();
    for token in script(spec) {
        out.extend(editor.handle(token).bytes);
    }
    editor.set_screen_width(cols_after);
    out.extend(editor.handle(script_key(key)).bytes);
    out
}

// The first draw, and an empty line.

#[test]
fn the_first_draw_is_the_prompt_bytes_and_the_empty_buffer() {
    assert_eq!(draw(""), b"p> ");
}

#[test]
fn an_empty_line_accepts_as_nothing() {
    let (bytes, accepted) = run("C-m");
    assert_eq!(bytes, b"p> ");
    assert_eq!(accepted, vec![Some(Vec::new())]);
}

// Printable insert.

#[test]
fn a_printable_key_at_the_end_is_echoed() {
    assert_eq!(draw("a b c"), b"p> abc");
}

#[test]
fn a_printable_key_mid_line_reprints_the_tail() {
    assert_eq!(draw("a b c C-a X"), b"p> abc\x08\x08\x08Xabc\x08\x08\x08");
}

#[test]
fn typing_after_a_move_at_the_end_of_the_line_appends() {
    // The cursor stops at the end of the line, so the typed key lands at the end: the
    // move that has nowhere to go must not leave the cursor past the last unit.
    assert_eq!(draw("a b c End Right X"), b"p> abcX");
}

// Backspace and delete: DEL and Ctrl+H are one action, Delete is its own.

#[test]
fn del_and_ctrl_h_are_the_two_spellings_of_one_action() {
    assert_eq!(draw("a b DEL C-h"), b"p> ab\x08\x1b[K\x08\x1b[K");
}

#[test]
fn rubout_at_the_start_of_the_line_does_nothing() {
    // The cursor stops at the start of the line, so there is no unit to rub out and the
    // redraw says nothing.
    assert_eq!(draw("a b c C-a DEL"), stream(&[b"p> abc", b"\x08\x08\x08"]));
}

#[test]
fn delete_char_mid_line_reprints_the_tail() {
    assert_eq!(
        draw("a b c C-a Delete"),
        b"p> abc\x08\x08\x08bc\x1b[K\x08\x08"
    );
}

#[test]
fn delete_char_at_the_end_of_the_line_does_nothing() {
    assert_eq!(draw("a b c End Delete"), b"p> abc");
}

// The move keys: movement only, no reprint (the plan's measured row).

#[test]
fn the_move_keys_emit_only_the_movement() {
    // Nothing is reprinted: no byte of the buffer changed. Rightward movement is `\r`
    // and the rights (fdshell has no cost optimizer, so it is the same shape at every
    // distance — bash's single `\x1b[C` on the measured row is its optimizer).
    assert_eq!(
        draw("a b c C-a Right Left Home End"),
        stream(&[
            b"p> abc",
            b"\x08\x08\x08",
            b"\r\x1b[C\x1b[C\x1b[C\x1b[C",
            b"\x08",
            b"\r\x1b[C\x1b[C\x1b[C\x1b[C\x1b[C\x1b[C",
        ])
    );
}

#[test]
fn a_move_to_the_same_place_emits_nothing() {
    assert_eq!(
        draw("a b c Home Home"),
        stream(&[b"p> abc", b"\x08\x08\x08"])
    );
}

#[test]
fn the_moves_stop_at_the_ends_of_the_line() {
    // Right at the end of the line and Left at its start: the cursor stops there, so
    // neither key emits a byte. The keys between put the cursor at those two ends.
    assert_eq!(
        draw("a b c Right Home Left End"),
        stream(&[
            b"p> abc",
            b"\x08\x08\x08",
            b"\r\x1b[C\x1b[C\x1b[C\x1b[C\x1b[C\x1b[C",
        ])
    );
}

// Kill, yank, the accumulation, the capacity.

#[test]
fn kill_forward_and_yank_after_a_move_measured() {
    // bash runs the line as `aabbcc` (measured): the same buffer, the same cursor;
    // its `\r` and the three rights are its optimizer, which fdshell lacks.
    assert_eq!(
        draw("a a b b c c C-a C-a C-a C-a C-k C-e C-y"),
        stream(&[
            b"p> aabbcc",
            b"\x08\x08\x08\x08\x08\x08",
            b"\x1b[K",
            b"aabbcc",
        ])
    );
}

#[test]
fn kill_backward_and_yank_measured() {
    // Byte-identical to bash except for the optimizer's `\r` and rights on the move
    // to the start of the line; the erase and the yank are the same bytes.
    assert_eq!(
        draw("a b c _ d e f C-u C-y"),
        stream(&[
            b"p> abc def",
            b"\x08\x08\x08\x08\x08\x08\x08",
            b"\x1b[K",
            b"abc def",
        ])
    );
}

#[test]
fn kill_forward_mid_line() {
    // The cursor sits on the space, and the kill takes it and `def`: the first changed
    // column is the cursor's own, so the erase happens where the cursor already is.
    assert_eq!(
        draw("a b c _ d e f C-b C-b C-b C-b C-k"),
        stream(&[b"p> abc def", b"\x08\x08\x08\x08", b"\x1b[K"])
    );
}

#[test]
fn kill_forward_at_the_end_of_the_line_does_nothing() {
    assert_eq!(draw("a b c C-k"), b"p> abc");
}

#[test]
fn kill_backward_at_the_start_of_the_line_does_nothing() {
    assert_eq!(draw("C-u"), b"p> ");
}

#[test]
fn word_rubout_the_word_measured() {
    // bash's bytes are identical, and it runs `abc` (the kept space is trimmed at
    // execution, exactly as the buffer shows it).
    assert_eq!(draw("a b c _ d e f C-w"), b"p> abc def\x08\x08\x08\x1b[K");
}

#[test]
fn word_rubout_keeps_the_whitespace_before_the_word_measured() {
    assert_eq!(draw("a a _ b b C-w"), b"p> aa bb\x08\x08\x1b[K");
}

#[test]
fn word_rubout_back_over_trailing_whitespace_measured() {
    assert_eq!(
        draw("a a _ b b _ _ C-w"),
        b"p> aa bb  \x08\x08\x08\x08\x1b[K"
    );
}

#[test]
fn word_rubout_all_the_way_to_the_start_of_the_line_measured() {
    // bash gets to the start of the line with `\r` and the rights; the buffer is
    // empty either way and nothing runs.
    assert_eq!(draw("a a _ _ _ C-w"), b"p> aa   \x08\x08\x08\x08\x08\x1b[K");
}

#[test]
fn word_rubout_with_nothing_before_the_cursor_does_nothing() {
    assert_eq!(draw("C-w"), b"p> ");
}

#[test]
fn word_rubout_on_a_three_row_line_walks_the_row_it_emptied() {
    // 3 + 80 columns at 40: the line is three rows tall and the kill empties the row
    // below, so the erase answers the row the cursor sits on and then walks the leftover
    // row whole — erase-eol answers only one row, which is why the walk is per row.
    assert_eq!(
        draw_at(
            WIDTH,
            COLS,
            &(typed("a", 66) + "_ " + &typed("b", 13) + "C-w")
        ),
        stream(&[
            b"p> ",
            &bytes_of(b'a', 66),
            b" ",
            &bytes_of(b'b', 13),
            b"\x1b[A\r",
            &rights(30),
            b"\x1b[K\r\x1b[B\x1b[K",
            b"\x1b[A\r",
            &rights(30),
        ])
    );
}

#[test]
fn consecutive_kills_accumulate_newest_first_measured() {
    // bash answers `ccbbaa` to the yank (measured): typing between the kills does not
    // end the accumulation, and each kill's text joins the front of the slot.
    assert_eq!(
        draw("a a C-u b b C-u c c C-u C-y"),
        stream(&[
            b"p> aa",
            b"\x08\x08\x1b[K",
            b"bb",
            b"\x08\x08\x1b[K",
            b"cc",
            b"\x08\x08\x1b[K",
            b"ccbbaa",
        ])
    );
}

#[test]
fn a_movement_between_kills_starts_a_new_slot_measured() {
    // bash answers `bb` to the yank (measured): the cursor move ended the chain, and
    // the yank takes the newest slot.
    assert_eq!(
        draw("a a C-u C-a b b C-u C-y"),
        stream(&[b"p> aa", b"\x08\x08\x1b[K", b"bb", b"\x08\x08\x1b[K", b"bb"])
    );
}

#[test]
fn yank_with_an_empty_ring_does_nothing() {
    assert_eq!(draw("a b c C-y"), b"p> abc");
}

#[test]
fn the_kill_ring_stores_bytes_and_the_yank_asks_the_decoder_again() {
    // The yanked codepoint comes back as ONE unit, so the cursor moves one column per
    // codepoint after it — the row that makes the choice visible.
    assert_eq!(
        draw("a \u{e9} C-u C-y C-a"),
        stream(&[
            b"p> a",
            E_ACUTE,
            b"\x08\x08\x1b[K",
            b"a",
            E_ACUTE,
            b"\x08\x08"
        ])
    );
}

#[test]
fn the_ring_holds_the_measured_ten_slots_and_drops_the_oldest() {
    // bash's build default, measured on this box (2026-11-24): 66 kills each in their
    // own slot, then one yank and 65 `M-y` walks, cycle over exactly ten entries. Here
    // each kill is its own slot because a cursor movement separates it (measured), and
    // the eleventh drops the first.
    let mut editor = editor(WIDTH, COLS, Box::new(NoWords));
    for letter in b"abcdefghijk" {
        editor.handle(Key::Char(char::from(*letter)));
        editor.handle(Key::Control(0x15));
        editor.handle(Key::Home);
    }
    assert_eq!(editor.ring.len(), 10);
    assert_eq!(editor.ring.slot(0), Some(&(*b"k")[..]));
    assert_eq!(editor.ring.slot(9), Some(&(*b"b")[..]));
}

// Wrapping, the wide and zero-width units, the screen width.

#[test]
fn an_edit_on_the_first_row_of_a_two_row_line_measured() {
    // 45 columns of `a` at 40 columns: the line is two rows, so a mid-line edit
    // reaches up a row. bash's row reaches the same layout with its own bytes.
    assert_eq!(
        draw_at(WIDTH, COLS, &(typed("a", 45) + "C-a X")),
        stream(&[
            b"p> ",
            &bytes_of(b'a', 45),
            b"\x1b[A\x08\x08\x08\x08\x08",
            b"X",
            &bytes_of(b'a', 45),
            b"\x1b[A\x08\x08\x08\x08\x08",
        ])
    );
}

#[test]
fn the_row_boundary_at_exactly_the_screen_width_is_the_pending_wrap_measured() {
    // 3 + 77 = exactly 80 columns: the cursor is already on the next row, and the
    // row moves say so.
    assert_eq!(
        draw_at(WIDTH, DEFAULT_COLS, &(typed("a", 77) + "C-a X")),
        stream(&[
            b"p> ",
            &bytes_of(b'a', 77),
            b"\x1b[A\r\x1b[C\x1b[C\x1b[C",
            b"X",
            &bytes_of(b'a', 77),
            b"\x1b[A\r\x1b[C\x1b[C\x1b[C\x1b[C",
        ])
    );
}

#[test]
fn one_column_under_the_boundary_the_cursor_is_still_on_the_first_row() {
    // 3 + 76 columns: no wrap yet, so the movement to the start of the line is one
    // long run of left-moves; inserting the `X` is what pushes the line over.
    assert_eq!(
        draw_at(WIDTH, DEFAULT_COLS, &(typed("a", 76) + "C-a X")),
        stream(&[
            b"p> ",
            &bytes_of(b'a', 76),
            &bytes_of(8, 76),
            b"X",
            &bytes_of(b'a', 76),
            b"\x1b[A\r\x1b[C\x1b[C\x1b[C\x1b[C",
        ])
    );
}

#[test]
fn a_wide_char_moves_the_cursor_two_columns() {
    assert_eq!(
        draw("\u{65e5} C-a X"),
        stream(&[b"p> ", CJK, b"\x08\x08", b"X", CJK, b"\x08\x08"])
    );
}

#[test]
fn a_combining_mark_adds_no_width_and_its_own_key_unit() {
    // Two key units, one column: the cursor index counts units, the geometry counts
    // columns, and one left-move is the whole distance.
    assert_eq!(
        draw("a \u{301} C-a"),
        stream(&[b"p> a", COMBINING_ACUTE, b"\x08"])
    );
}

#[test]
fn a_byte_fallback_unit_counts_one_column() {
    assert_eq!(fed(b"\x80\x01", COLS), stream(&[b"p> ", b"\x80", b"\x08"]));
}

#[test]
fn a_zero_width_esc_unit_is_the_agreement_between_the_two_layers() {
    // The decoder passes an unknown escape sequence through as one key per byte; the
    // ESC byte is a unit of its own that contributes nothing to the width, so moving
    // back over `[Eb` is three columns for four units.
    assert_eq!(
        fed(b"\x1b[Eb\x01", COLS),
        stream(&[b"p> ", b"\x1b[Eb", b"\x08\x08\x08"])
    );
}

#[test]
fn the_erase_walks_the_row_the_old_display_filled_measured() {
    // bash's row, measured: `\x1b[K` for the row the printing left, then `\r\n\r` and a
    // second `\x1b[K` for the row below it that the old display filled, then back to the
    // cursor. Here the first `\x1b[K` is the row the cursor sits on and the walk is
    // `\r` + the row move down — the same rows erased, without bash's optimizer.
    assert_eq!(
        draw_at(WIDTH, COLS, &(typed("a", 45) + "C-a C-k")),
        stream(&[
            b"p> ",
            &bytes_of(b'a', 45),
            b"\x1b[A",
            &bytes_of(8, 5),
            b"\x1b[K\r\x1b[B\x1b[K",
            b"\x1b[A\r\x1b[C\x1b[C\x1b[C",
        ])
    );
}

#[test]
fn a_move_across_the_wrap_boundary_uses_the_row_move_down() {
    // The buffer did not change, so the row is movement only — and the cursor crosses the
    // wrap, so the row move is `ESC[B` on the way down as surely as on the way up.
    assert_eq!(
        draw_at(WIDTH, COLS, &(typed("a", 45) + "C-a End")),
        stream(&[
            b"p> ",
            &bytes_of(b'a', 45),
            b"\x1b[A",
            &bytes_of(8, 5),
            b"\x1b[B\r\x1b[C\x1b[C\x1b[C\x1b[C\x1b[C\x1b[C\x1b[C\x1b[C",
        ])
    );
}

#[test]
fn a_zero_size_terminal_is_the_measured_eighty_columns() {
    assert_eq!(usable_width(0), DEFAULT_COLS);
    assert_eq!(usable_width(40), 40);
}

#[test]
fn the_screen_width_arrives_as_data_and_zero_is_the_fallback() {
    // The same row as the 40-column one two rows above, but the width arrives through
    // the setter #643 calls, answering the measured `0x0` pty: the layout is 80 columns
    // wide, so nothing wraps and the movements are one long run of left-moves.
    let mut editor = editor(WIDTH, COLS, Box::new(NoWords));
    editor.set_screen_width(0);
    let mut out = editor.first_draw();
    for key in script(&(typed("a", 45) + "C-a X")) {
        out.extend(editor.handle(key).bytes);
    }
    assert_eq!(
        out,
        stream(&[
            b"p> ",
            &bytes_of(b'a', 45),
            &bytes_of(8, 45),
            b"X",
            &bytes_of(b'a', 45),
            &bytes_of(8, 45),
        ])
    );
}

// The prompt width changed, and the incremental update it must not be confused with.

#[test]
fn an_unchanged_prompt_width_updates_incrementally() {
    assert_eq!(draw("a b c d"), b"p> abcd");
}

#[test]
fn a_changed_prompt_width_repaints_the_whole_line() {
    // The same key as the row above, a prompt whose display width moved: the whole
    // line is repainted, and the two streams are different — which is the pin.
    let mut editor = editor(WIDTH, COLS, Box::new(NoWords));
    let mut out = editor.first_draw();
    for key in script("a b c") {
        out.extend(editor.handle(key).bytes);
    }
    editor.set_prompt(b"*p> ".to_vec(), 4);
    out.extend(editor.handle(Key::Char('d')).bytes);
    assert_eq!(out, b"p> abc\r*p> abcd");
}

// The screen width changed (task #646) — the pair that pins the new comparison.

#[test]
fn a_narrower_screen_repaints_the_whole_line() {
    // The same edit as the row above at an unchanged width, and the same buffer laid
    // out at the measured 80 with the width becoming 40: the whole line is repainted —
    // `\r`, prompt, buffer, cursor — and that is what separates the two streams.
    assert_eq!(
        resized(DEFAULT_COLS, 40, "a b c", "d"),
        stream(&[b"p> abc", b"\r", b"p> ", b"abcd"])
    );
}

#[test]
fn a_screen_width_that_does_not_change_adds_nothing() {
    // The other half of the pair: the identical run at a width that stayed put, byte
    // for byte the row three tests back produces.
    assert_eq!(resized(DEFAULT_COLS, 80, "a b c", "d"), b"p> abcd");
}

#[test]
fn a_resize_on_an_empty_buffer_is_a_prompt_only_repaint() {
    // The first draw, then the repaint the resize warrants: prompt and `\r` and prompt,
    // with nothing of the buffer to redraw. The same key at an unchanged width is the
    // first draw alone (a move to the same place emits nothing).
    assert_eq!(
        resized(DEFAULT_COLS, 40, "", "C-a"),
        stream(&[b"p> ", b"\r", b"p> "])
    );
    assert_eq!(resized(DEFAULT_COLS, 80, "", "C-a"), b"p> ");
}

// The decoder and the editor, end to end.

#[test]
fn the_codepoint_the_decoder_hands_over_is_the_unit_the_cursor_uses() {
    assert_eq!(
        fed(b"a\xc3\xa9\x01X", COLS),
        stream(&[b"p> a", E_ACUTE, b"\x08\x08", b"Xa", E_ACUTE, b"\x08\x08",])
    );
}

// Accept-line.

#[test]
fn accept_line_returns_the_line_byte_exact() {
    let (bytes, accepted) = run("a b c C-m");
    assert_eq!(bytes, b"p> abc");
    assert_eq!(accepted, vec![None, None, None, Some(b"abc".to_vec())]);
}

#[test]
fn accept_line_on_ctrl_j_and_a_nul_byte_survives() {
    let (bytes, accepted) = run("a C-@ b C-j");
    assert_eq!(bytes, b"p> a\x00b");
    assert_eq!(accepted, vec![None, None, None, Some(b"a\x00b".to_vec())]);
}

// Tab (#647): the completion seam's three arms, each measured against bash 5.3.9 on a real
// pty (2026-11-24). The rows pin **fdshell's** stream; where bash's bytes differ it is its
// cost optimizer, never the screen. bash's trailing space is the *provider's* append
// character (`rl_completion_append_character` is the programmable completion's), so the
// stubs below answer with it baked in — the editor inserts the answer verbatim.

#[test]
fn one_candidate_replaces_the_word_region() {
    // bash's line becomes `f alpha ` (measured): the word `al` becomes the candidate whole,
    // append character and all, the cursor lands at the end of what was inserted, and the
    // redraw reports exactly the tail from the first column the two streams disagree about.
    let stub = Stub {
        answer: vec![b"alpha ".to_vec()],
    };
    assert_eq!(
        draw_with(Box::new(stub), "f _ a l C-i"),
        stream(&[b"p> f al", b"pha "])
    );
}

#[test]
fn a_word_that_is_the_whole_line_is_replaced_whole() {
    // The walk back for the word reaches column 0 and stops there: the word is the whole
    // buffer, so the region the candidate replaces starts at the start (bash measures the
    // same: a bare word at column 0 completes as the whole word, append character included).
    let stub = Stub {
        answer: vec![b"alpha ".to_vec()],
    };
    assert_eq!(
        draw_with(Box::new(stub), "a l C-i"),
        stream(&[b"p> al", b"pha "])
    );
}

#[test]
fn several_candidates_list_on_the_repeat_tab() {
    // Measured: the **first** Tab on a word adds nothing — there is nothing to insert — and
    // the **second consecutive** Tab on the same word prints the list (each entry padded to
    // the longest + 2, the list module's rule) and then redisplays prompt and line.
    let stub = Stub {
        answer: vec![b"beta".to_vec(), b"alpha".to_vec()],
    };
    assert_eq!(
        draw_with(Box::new(stub.clone()), "f _ C-i"),
        stream(&[b"p> ", b"f", b" "])
    );
    assert_eq!(
        draw_with(Box::new(stub.clone()), "f _ C-i C-i"),
        stream(&[
            b"p> ",
            b"f",
            b" ",
            b"beta   alpha  \r\n",
            b"\r",
            b"p> ",
            b"f "
        ])
    );
}

#[test]
fn the_first_tab_inserts_the_longest_common_prefix() {
    // The candidates share `alp` beyond the typed `al`, so the first Tab
    // inserts it (the append characters are provider-side and do not
    // leak into the prefix), and the redraw reports only the one byte
    // the line gained.
    let stub = Stub {
        answer: vec![b"alpha ".to_vec(), b"alpine ".to_vec()],
    };
    assert_eq!(
        draw_with(Box::new(stub), "f _ a l C-i"),
        stream(&[b"p> f al", b"p"])
    );
}

#[test]
fn the_tab_after_an_lcp_insert_lists() {
    // The first Tab's insert leaves the word `alp` under the cursor, so
    // the second consecutive Tab sees the same word twice and lists —
    // the post-insert word is re-derived, not the word the first Tab
    // asked about.
    let stub = Stub {
        answer: vec![b"alpha ".to_vec(), b"alpine ".to_vec()],
    };
    assert_eq!(
        draw_with(Box::new(stub), "f _ a l C-i C-i"),
        stream(&[
            b"p> f al",
            b"p",
            b"alpha    alpine   \r\n",
            b"\r",
            b"p> ",
            b"f alp",
        ])
    );
}

#[test]
fn a_first_tab_with_no_common_prefix_still_adds_nothing() {
    // The LCP arm adds only what the whole set shares: `beta ` and
    // `gamma ` share nothing, so the first Tab stays the measured no-op.
    let stub = Stub {
        answer: vec![b"beta ".to_vec(), b"gamma ".to_vec()],
    };
    assert_eq!(draw_with(Box::new(stub), "b C-i"), b"p> b");
}

#[test]
fn no_candidate_adds_no_byte_at_all() {
    // Measured, and measured again: bash's no-candidate answer adds no byte, because its
    // default `bell-style` is `none` (`bind -v` on this box) — so the bell is not a byte
    // the editor emits.
    let stub = Stub { answer: Vec::new() };
    assert_eq!(draw_with(Box::new(stub), "f _ a l C-i"), b"p> f al");
}

#[test]
fn a_word_after_a_break_byte_is_the_word_measured() {
    // bash completes `b`, not `a=b` — `=` is in readline's default break set — and its line
    // becomes `f a=beta ` (measured). The provider is asked about `b`, and the word region
    // alone is what the candidate replaces.
    let stub = Stub {
        answer: vec![b"beta ".to_vec()],
    };
    assert_eq!(
        draw_with(Box::new(stub), "f _ a = b C-i"),
        stream(&[b"p> f a=b", b"eta "])
    );
}

#[test]
fn the_word_ends_at_the_cursor_and_the_tail_stays_measured() {
    // bash's measured row, and the same line `f betaeta`: the word is the run **ending at
    // the cursor**, so only the `b` is replaced and the `eta` behind the cursor stays; the
    // cursor ends up right after the inserted text. The first column the two streams
    // disagree about is three columns right of where the cursor was displayed, and bash
    // gets there with its optimizer (three `ESC[C`) while fdshell — which has none — goes
    // `\r` and the rights to that column: nine of them, from the start of the row. The
    // `eta` and the three lefts at the end are the same bytes in both.
    let stub = Stub {
        answer: vec![b"beta".to_vec()],
    };
    assert_eq!(
        draw_with(Box::new(stub), "f _ b e t a C-b C-b C-b C-i"),
        stream(&[
            b"p> f beta",
            b"\x08\x08\x08",
            b"\r",
            &rights(9),
            b"eta",
            b"\x08\x08\x08",
        ])
    );
}

// The three keys task #645 binds on their byte values. bash 5.3.9 on this host
// (2026-11-25, a real pty, `PS1='p> '`, 40 columns) is the **layout** oracle: where the
// clear happens, what is repainted, where the cursor lands. The streams are fdshell's —
// its own primitives, its own reprint algorithm, no cost optimizer.

#[test]
fn ctrl_l_clears_and_repaints_the_line() {
    // bash: `p> abc` + `\E[H\E[2J` + `p> abc` — the full repaint: prompt, whole buffer, then
    // the cursor, which is already at the end of the line so the repaint ends without a
    // movement. fdshell's repaint opens with its `\r` (its `ROW_START` primitive), the one
    // byte bash's optimizer skips; the layout is the same. The buffer is kept, so the next
    // key still edits it.
    assert_eq!(
        draw("a b c C-l"),
        stream(&[b"p> abc", b"\x1b[H\x1b[2J", b"\r", b"p> ", b"abc"])
    );
}

#[test]
fn ctrl_l_with_the_cursor_mid_line_repaints_and_returns_to_it() {
    // 45 columns of `a` at 40 columns: two rows, so the cursor's own movement after the
    // repaint is a row move — the proof that the clear precedes a repaint and not just a
    // `\r`. The cursor is at the start of the line (Home), the display end is on the second
    // row, and the repaint walks one row up and five columns left (fdshell has no optimizer,
    // so it is the same shape at every distance — LESSONS: "The editor hardcodes its byte
    // primitives because the crate has no terminfo, so bash is the layout oracle
    // (task #642)").
    assert_eq!(
        draw_at(WIDTH, COLS, &(typed("a", 45) + "C-a C-l")),
        stream(&[
            b"p> ",
            &bytes_of(b'a', 45),
            b"\x1b[A\x08\x08\x08\x08\x08",
            b"\x1b[H\x1b[2J",
            b"\r",
            b"p> ",
            &bytes_of(b'a', 45),
            b"\x1b[A\x08\x08\x08\x08\x08",
        ])
    );
}

#[test]
fn ctrl_d_deletes_the_unit_under_the_cursor() {
    // bash gets there with its `\x1b[1P` (delete-char, `dch`) and its optimizer; fdshell with
    // its own reprint — the same bytes the `Delete` key's row above pins, because the map
    // routes both to the same buffer operation. The layout is identical: ` b c` is what runs
    // in bash, and the buffer here holds exactly that.
    assert_eq!(draw("a b c C-a C-d"), b"p> abc\x08\x08\x08bc\x1b[K\x08\x08");
}

#[test]
fn ctrl_c_is_the_sessions_answer_not_the_editors() {
    // The editor answers only what it can see: the flag, no bytes, no accept. The decision of
    // what an interrupt means is the trap table's, and the caret and the newline are the
    // session's bytes (raw mode took the kernel's echo) — its rows are
    // `session/tests.rs::ctrl_c_ends_the_prompt_when_the_policy_answers_struck`.
    let mut ed = editor(WIDTH, COLS, Box::new(NoWords));
    assert_eq!(ed.first_draw(), b"p> ");
    ed.handle(Key::Char('a'));
    let outcome = ed.handle(Key::Control(0x03));
    assert!(outcome.interrupted, "the flag is the editor's whole answer");
    assert!(outcome.bytes.is_empty(), "no byte of its own");
    assert_eq!(outcome.accepted, None, "the typed text is not run");
    assert!(!outcome.eof, "it is not the end of input");
}

#[test]
fn the_map_names_the_keys_its_owners_bind() {
    // The three byte values #645 binds, pinned at the map (the row below pins the keys that
    // stay `Unbound`). bash's `bind -p` lists no `"\C-c"` entry at all — readline handles the
    // interrupt key itself — which is why Ctrl+`C` is bound here on its byte value.
    for (key, action) in [
        (Key::Control(0x04), Action::DeleteCharOrEof),
        (Key::Control(0x0c), Action::ClearScreen),
        (Key::Control(0x03), Action::Interrupt),
    ] {
        assert_eq!(
            action_for(key, Keymap::Insert),
            action,
            "{key:?} is bound by its owner"
        );
    }
}

// Keys #642 does not bind: pinned as "the owner binds it", not as support.

#[test]
fn a_key_the_owner_binds_does_nothing_here() {
    // Tab is not in this list any more: #647 bound it (`C-i` is Tab — the decoder reports
    // the byte, which cannot tell the two apart), and its rows are the ones above. Up and
    // Down left for #644 — the recall rows are at the end of this file — and `C-l` left for
    // #645, whose rows are above. `C-d` stays for its own reason: the cursor is at the **end**
    // of this line, so there is no unit under it to delete, the buffer did not change, and
    // the redraw says nothing — and bash's bell is `none`, so the no-op adds no byte at all.
    let spec = "a b c C-d";
    assert_eq!(draw(spec), b"p> abc", "C-d is its owner's to bind");
}

#[test]
fn ctrl_d_on_an_empty_line_is_the_callers_eof() {
    // The half #643 binds: the editor answers the emptiness it can see, and the flag is
    // the session's EOF exit (the session's own row takes the flag through the loop). The
    // key adds no byte of its own — nothing moved — and accepts nothing.
    let mut ed = editor(WIDTH, COLS, Box::new(NoWords));
    assert_eq!(ed.first_draw(), b"p> ");
    let outcome = ed.handle(Key::Control(0x04));
    assert!(outcome.eof, "an empty line's Ctrl+D is the caller's");
    assert!(outcome.bytes.is_empty(), "the flag is the whole answer");
    assert_eq!(outcome.accepted, None, "it is not an accept");
    // The other half of the one byte value, and the reason the map's arm is a guard: with text
    // on the line the key is `delete-char-or-eof`, and here the cursor sits at the **end** of
    // the line — nothing is under it, so the delete is the buffer's own no-op and the redraw
    // says nothing. bash measures the same (its `bell-style` is `none`), and its row keeps the
    // line for Enter. The mid-line half is `ctrl_d_deletes_the_unit_under_the_cursor`.
    ed.handle(Key::Char('a'));
    let filled = ed.handle(Key::Control(0x04));
    assert!(
        !filled.eof,
        "the line has text, so it is not the end of input"
    );
    assert_eq!(filled.bytes, Vec::new());
    assert_eq!(filled.accepted, None);
}

#[test]
fn the_map_names_the_keys_the_owner_binds() {
    // The row above cannot see this arm: `Insert` is a no-op for a key with no unit of
    // its own, so both answers draw the same stream. The arm is the map's own statement
    // of who owns the key, so it is pinned at the map — as is its Ctrl binding. Ctrl+D
    // left this list for #643 and Ctrl+`L` for #645 (whose row is above); Up/Down left
    // for #644, whose rows are at the end of this file. Lone `ESC` left for #775, whose
    // rows are below; PageUp/PageDown still stay unbound in both modes.
    for key in [Key::PageUp, Key::PageDown] {
        for mode in [Keymap::Insert, Keymap::Normal] {
            assert_eq!(
                action_for(key, mode),
                Action::Unbound,
                "{key:?} in {mode:?} is its owner's to bind"
            );
        }
    }
}

// The mode keys (#775). bash 5.3.9 measured on a real pty 2026-12-23 (`set -o vi`):
// lone `ESC` emits `\x08` (cursor onto the last unit, no repaint), `i` emits
// nothing, `a`/`A` emit `\x1b[C`, `I` emits `\x08` per unit back to the start,
// and the typed letter then inserts at the cursor. The streams here are
// fdshell's — the ordinary redraw reports the cursor move, so a rightward move
// is `\r` + the rights, the established no-optimizer shape.

#[test]
fn escape_switches_to_normal_and_moves_the_cursor_onto_the_last_unit() {
    let (bytes, modes) = run_with_mode("a b Esc", Keymap::Insert);
    assert_eq!(bytes, b"p> ab\x08");
    assert_eq!(modes, vec![None, None, Some(Keymap::Normal)]);
}

#[test]
fn escape_twice_is_idempotent() {
    // The second `ESC` is already normal: no second move, no second mode report.
    let (bytes, modes) = run_with_mode("a b Esc Esc", Keymap::Insert);
    assert_eq!(bytes, b"p> ab\x08");
    assert_eq!(modes, vec![None, None, Some(Keymap::Normal), None]);
}

#[test]
fn escape_on_an_empty_line_changes_the_mode_and_moves_nothing() {
    let (bytes, modes) = run_with_mode("Esc", Keymap::Insert);
    assert_eq!(bytes, b"p> ");
    assert_eq!(modes, vec![Some(Keymap::Normal)]);
}

#[test]
fn i_enters_insert_at_the_cursor_and_the_next_letter_inserts_there() {
    // bash: `ESC` then `i` then `c` gives `cb\x08` — the letter lands before the
    // unit the cursor sits on, and the redraw reprints the tail.
    let (bytes, modes) = run_with_mode("a b Esc i c", Keymap::Insert);
    assert_eq!(bytes, b"p> ab\x08cb\x08");
    assert_eq!(
        modes,
        vec![None, None, Some(Keymap::Normal), Some(Keymap::Insert), None]
    );
}

#[test]
fn a_enters_insert_past_the_unit_under_the_cursor() {
    let (bytes, modes) = run_with_mode("a b Esc a y", Keymap::Insert);
    assert_eq!(bytes, stream(&[b"p> ab", b"\x08", b"\r", &rights(5), b"y"]));
    assert_eq!(
        modes,
        vec![None, None, Some(Keymap::Normal), Some(Keymap::Insert), None]
    );
}

#[test]
fn a_at_the_end_of_the_line_still_enters_insert() {
    // The forward move has nowhere to go (the buffer's own no-op), but the mode
    // still changes, as bash measures.
    let (bytes, modes) = run_with_mode("a", Keymap::Normal);
    assert_eq!(bytes, b"p> ");
    assert_eq!(modes, vec![Some(Keymap::Insert)]);
}

#[test]
fn capital_a_enters_insert_at_the_end_of_the_line() {
    let (bytes, modes) = run_with_mode("a b Esc A z", Keymap::Insert);
    assert_eq!(bytes, stream(&[b"p> ab", b"\x08", b"\r", &rights(5), b"z"]));
    assert_eq!(
        modes,
        vec![None, None, Some(Keymap::Normal), Some(Keymap::Insert), None]
    );
}

#[test]
fn capital_i_enters_insert_at_the_start_of_the_line() {
    let (bytes, modes) = run_with_mode("a b Esc I w", Keymap::Insert);
    assert_eq!(bytes, b"p> ab\x08\x08wab\x08\x08");
    assert_eq!(
        modes,
        vec![None, None, Some(Keymap::Normal), Some(Keymap::Insert), None]
    );
}

// The vi command set (#864). bash 5.3.9 measured on a real pty 2026-12-30
// (`set -o vi`): the cursor sits on a unit in normal mode — `l`, `$` and
// `w` stop on the last unit, `dw`/`db`/`d$` from the end act on it — and
// the pending first key `d`/`y`/`c` is cancelled by a printable or a
// control byte but not by a named key. The streams here are fdshell's.

#[test]
fn unbound_letters_in_normal_insert_nothing() {
    let (bytes, modes) = run_with_mode("z q Esc z", Keymap::Normal);
    assert_eq!(bytes, b"p> ");
    assert_eq!(modes, vec![None, None, None, None]);
}

#[test]
fn vi_keys_on_an_empty_line_do_nothing() {
    let (bytes, modes) = run_with_mode("x h j k l w b 0 $ p", Keymap::Normal);
    assert_eq!(bytes, b"p> ");
    assert_eq!(
        modes,
        vec![None, None, None, None, None, None, None, None, None, None]
    );
}

#[test]
fn h_moves_one_unit_back_and_l_stops_on_the_last_unit() {
    // `Esc` leaves the cursor on the last `b`; `h` steps back, `l` has
    // nowhere to go — the cursor never passes the end in normal mode.
    let (bytes, _) = run_with_mode("a a _ b b Esc h", Keymap::Insert);
    assert_eq!(bytes, b"p> aa bb\x08\x08");
    let (bytes, _) = run_with_mode("a a Esc l", Keymap::Insert);
    assert_eq!(bytes, b"p> aa\x08");
}

#[test]
fn zero_goes_to_the_start_and_dollar_stops_on_the_last_unit() {
    let (bytes, _) = run_with_mode("a a _ b b Esc 0", Keymap::Insert);
    assert_eq!(bytes, b"p> aa bb\x08\x08\x08\x08\x08");
    // `$` from the last unit is already there, and `x` then deletes it.
    assert_eq!(
        accepted_with_mode("a a _ b b Esc $ x C-m", Keymap::Insert),
        Some(b"aa b".to_vec())
    );
}

#[test]
fn w_goes_to_the_next_word_start_and_clamps_to_the_last_unit() {
    // From the start, `w` lands on the `bb` start (column 3 + 3).
    let (bytes, _) = run_with_mode("a a _ b b C-a Esc w", Keymap::Insert);
    assert_eq!(
        bytes,
        stream(&[b"p> aa bb", b"\x08\x08\x08\x08\x08", b"\r", &rights(6)])
    );
    // From the `bb` start, `w` lands on the last unit (column 3 + 4).
    let (bytes, _) = run_with_mode("a a _ b b Esc b w", Keymap::Insert);
    assert_eq!(
        bytes,
        stream(&[b"p> aa bb", b"\x08\x08", b"\r", &rights(7)])
    );
    // From the last unit, `w` stays put.
    let (bytes, _) = run_with_mode("a a _ b b Esc w", Keymap::Insert);
    assert_eq!(bytes, b"p> aa bb\x08");
}

#[test]
fn b_goes_to_the_word_before_the_cursor() {
    let (bytes, _) = run_with_mode("a a _ b b Esc b", Keymap::Insert);
    assert_eq!(bytes, b"p> aa bb\x08\x08");
    // At the start, `b` has nowhere to go.
    let (bytes, _) = run_with_mode("a a _ b b C-a Esc b", Keymap::Insert);
    assert_eq!(bytes, b"p> aa bb\x08\x08\x08\x08\x08");
}

#[test]
fn punctuation_is_its_own_word() {
    // `b` from the last `b` lands on the comma, and the next `b` on `aa`.
    assert_eq!(
        accepted_with_mode("a a , b b Esc b i Z C-m", Keymap::Insert),
        Some(b"aa,Zbb".to_vec())
    );
    assert_eq!(
        accepted_with_mode("a a , b b C-a Esc w i Z C-m", Keymap::Insert),
        Some(b"aaZ,bb".to_vec())
    );
    // `w` from the comma goes to the next word's start.
    assert_eq!(
        accepted_with_mode("a a , b b Esc b b w i Z C-m", Keymap::Insert),
        Some(b"aa,Zbb".to_vec())
    );
}

#[test]
fn b_walks_back_over_trailing_spaces_and_whole_words() {
    assert_eq!(
        accepted_with_mode("a a _ b b Esc b b i Z C-m", Keymap::Insert),
        Some(b"Zaa bb".to_vec())
    );
    assert_eq!(
        accepted_with_mode("a a _ _ b b Esc b b i Z C-m", Keymap::Insert),
        Some(b"Zaa  bb".to_vec())
    );
}

#[test]
fn cw_on_whitespace_deletes_to_the_next_word_and_non_ascii_is_a_word() {
    // The cursor sits on the space: `cw` deletes it and the next letter
    // inserts where the word starts.
    assert_eq!(
        accepted_with_mode("a a _ b b C-a Esc Right Right c w z C-m", Keymap::Insert),
        Some(b"aazbb".to_vec())
    );
    // `dw` from the start deletes the é and the space after it.
    assert_eq!(
        accepted_with_mode("\u{e9} _ \u{e9} C-a Esc d w C-m", Keymap::Insert),
        Some("\u{e9}".as_bytes().to_vec())
    );
}

#[test]
fn j_k_recall_history_like_up_and_down() {
    assert_eq!(accepted_history("Esc k C-m"), Some(b"echo three".to_vec()));
    assert_eq!(accepted_history("Esc k k C-m"), Some(b"echo two".to_vec()));
    // `j` from the newest entry returns to the (empty) line that was there.
    assert_eq!(accepted_history("Esc k j C-m"), Some(Vec::new()));
    // `j` from the bottom slot does nothing, as `Down` does.
    assert_eq!(accepted_history("Esc j C-m"), Some(Vec::new()));
}

#[test]
fn x_deletes_the_unit_under_the_cursor_onto_the_ring() {
    assert_eq!(
        accepted_with_mode("a a _ b b Esc x C-m", Keymap::Insert),
        Some(b"aa b".to_vec())
    );
    // The deleted unit pastes back with `p`: forward one, insert, cursor
    // on the last pasted unit.
    assert_eq!(
        accepted_with_mode("a a _ b b Esc x p C-m", Keymap::Insert),
        Some(b"aa bb".to_vec())
    );
}

#[test]
fn p_with_an_empty_ring_only_moves_forward() {
    let (bytes, _) = run_with_mode("a a _ b b Esc p", Keymap::Insert);
    assert_eq!(bytes, stream(&[b"p> aa bb", b"\x08", b"\r", &rights(8)]));
    assert_eq!(
        accepted_with_mode("a a _ b b Esc p C-m", Keymap::Insert),
        Some(b"aa bb".to_vec())
    );
}

#[test]
fn dd_deletes_the_whole_line_and_pastes_it_back() {
    let (bytes, _) = run_with_mode("a a _ b b Esc d d", Keymap::Insert);
    assert_eq!(bytes, b"p> aa bb\x08\x08\x08\x08\x08\x1b[K");
    assert_eq!(
        accepted_with_mode("a a _ b b Esc d d C-m", Keymap::Insert),
        Some(Vec::new())
    );
    assert_eq!(
        accepted_with_mode("a a _ b b Esc d d p C-m", Keymap::Insert),
        Some(b"aa bb".to_vec())
    );
    // `dd` on an empty line is a no-op.
    let (bytes, modes) = run_with_mode("Esc d d", Keymap::Insert);
    assert_eq!(bytes, b"p> ");
    assert_eq!(modes, vec![Some(Keymap::Normal), None, None]);
}

#[test]
fn yy_yanks_the_line_without_deleting_and_p_pastes_after() {
    assert_eq!(
        accepted_with_mode("a a _ b b Esc y y C-m", Keymap::Insert),
        Some(b"aa bb".to_vec())
    );
    assert_eq!(
        accepted_with_mode("a a _ b b Esc y y p C-m", Keymap::Insert),
        Some(b"aa bbaa bb".to_vec())
    );
}

#[test]
fn dw_and_db_delete_to_the_word_boundaries() {
    assert_eq!(
        accepted_with_mode("a a _ b b C-a Esc d w C-m", Keymap::Insert),
        Some(b"bb".to_vec())
    );
    assert_eq!(
        accepted_with_mode("a a _ b b Esc d w C-m", Keymap::Insert),
        Some(b"aa b".to_vec())
    );
    assert_eq!(
        accepted_with_mode("a a , b b C-a Esc d w C-m", Keymap::Insert),
        Some(b",bb".to_vec())
    );
    assert_eq!(
        accepted_with_mode("a a _ b b Esc d b C-m", Keymap::Insert),
        Some(b"aa b".to_vec())
    );
    // `db` at the start deletes nothing.
    assert_eq!(
        accepted_with_mode("a a _ b b C-a Esc d b C-m", Keymap::Insert),
        Some(b"aa bb".to_vec())
    );
    // `dw` from the end of the line (reached by `Right`) deletes the last unit.
    assert_eq!(
        accepted_with_mode("a a _ b b Esc Right d w C-m", Keymap::Insert),
        Some(b"aa b".to_vec())
    );
}

#[test]
fn dh_dl_d0_and_d_dollar_delete_their_regions() {
    assert_eq!(
        accepted_with_mode("a a _ b b Esc d h C-m", Keymap::Insert),
        Some(b"aa b".to_vec())
    );
    assert_eq!(
        accepted_with_mode("a a _ b b Esc d l C-m", Keymap::Insert),
        Some(b"aa b".to_vec())
    );
    assert_eq!(
        accepted_with_mode("a a _ b b Esc d 0 C-m", Keymap::Insert),
        Some(b"b".to_vec())
    );
    assert_eq!(
        accepted_with_mode("a a _ b b Esc d $ C-m", Keymap::Insert),
        Some(b"aa b".to_vec())
    );
}

#[test]
fn yw_and_yb_yank_their_regions_without_deleting() {
    assert_eq!(
        accepted_with_mode("a a _ b b Esc y w p C-m", Keymap::Insert),
        Some(b"aa bbb".to_vec())
    );
    assert_eq!(
        accepted_with_mode("a a _ b b Esc y b p C-m", Keymap::Insert),
        Some(b"aa bbb".to_vec())
    );
    assert_eq!(
        accepted_with_mode("a a , b b C-a Esc y w p C-m", Keymap::Insert),
        Some(b"aaaa,bb".to_vec())
    );
}

#[test]
fn cw_deletes_to_the_word_end_and_the_next_letter_inserts_there() {
    let (bytes, modes) = run_with_mode("a a _ b b Esc c w z", Keymap::Insert);
    assert_eq!(bytes, b"p> aa bb\x08\x1b[K\x08zb\x08");
    assert_eq!(
        modes,
        vec![
            None,
            None,
            None,
            None,
            None,
            Some(Keymap::Normal),
            None,
            Some(Keymap::Insert),
            None
        ]
    );
    assert_eq!(
        accepted_with_mode("a a _ b b Esc c w z C-m", Keymap::Insert),
        Some(b"aa zb".to_vec())
    );
    // The other change motions land the same way.
    assert_eq!(
        accepted_with_mode("a a _ b b Esc c h z C-m", Keymap::Insert),
        Some(b"aa zb".to_vec())
    );
    assert_eq!(
        accepted_with_mode("a a _ b b Esc c l z C-m", Keymap::Insert),
        Some(b"aa zb".to_vec())
    );
    assert_eq!(
        accepted_with_mode("a a _ b b Esc c 0 z C-m", Keymap::Insert),
        Some(b"zb".to_vec())
    );
    assert_eq!(
        accepted_with_mode("a a _ b b Esc c $ z C-m", Keymap::Insert),
        Some(b"aa zb".to_vec())
    );
}

#[test]
fn a_printable_after_a_pending_key_cancels_it_and_does_nothing() {
    // `d` then `x`: no delete. `d` then `i` then `z`: neither enters
    // insert nor inserts; both keys are consumed.
    let (bytes, _) = run_with_mode("a a _ b b Esc d x", Keymap::Insert);
    assert_eq!(bytes, b"p> aa bb\x08");
    assert_eq!(
        accepted_with_mode("a a _ b b Esc d i z C-m", Keymap::Insert),
        Some(b"aa bb".to_vec())
    );
    // The pending state is gone, so a fresh `d` re-arms.
    assert_eq!(
        accepted_with_mode("a a _ b b Esc d i d d C-m", Keymap::Insert),
        Some(Vec::new())
    );
    assert_eq!(
        accepted_with_mode("a a _ b b Esc d y d d C-m", Keymap::Insert),
        Some(Vec::new())
    );
}

#[test]
fn a_control_after_a_pending_key_cancels_it_and_does_nothing() {
    // Ctrl+A, Ctrl+K and Ctrl+Y after `d` are consumed, not acted on.
    let (bytes, _) = run_with_mode("a a _ b b Esc d C-a", Keymap::Insert);
    assert_eq!(bytes, b"p> aa bb\x08");
    assert_eq!(
        accepted_with_mode("a a _ b b Esc d C-k C-m", Keymap::Insert),
        Some(b"aa bb".to_vec())
    );
    assert_eq!(
        accepted_with_mode("a a _ b b Esc d C-y C-m", Keymap::Insert),
        Some(b"aa bb".to_vec())
    );
}

#[test]
fn a_named_key_after_a_pending_key_still_acts() {
    // From the start, `Right` after `d` moves one unit forward.
    let (bytes, _) = run_with_mode("a a _ b b C-a Esc d Right", Keymap::Insert);
    assert_eq!(
        bytes,
        stream(&[b"p> aa bb", b"\x08\x08\x08\x08\x08", b"\r", &rights(4)])
    );
    // `ESC` after `d` clears the pending state and stays normal, so the
    // following `l` is the clamped single move on the last unit.
    let (bytes, _) = run_with_mode("a a _ b b Esc d Esc l", Keymap::Insert);
    assert_eq!(bytes, b"p> aa bb\x08");
}

#[test]
fn d_and_y_in_insert_still_insert_the_letters() {
    let (bytes, modes) = run_with_mode("d y", Keymap::Insert);
    assert_eq!(bytes, b"p> dy");
    assert_eq!(modes, vec![None, None]);
}

#[test]
fn a_vi_delete_ends_the_kill_chain_and_a_yank_joins_it() {
    // `dd` after a Ctrl+K yanks only the `dd` (measured).
    assert_eq!(
        accepted_with_mode("a a Esc C-k d d C-y C-m", Keymap::Insert),
        Some(b"a".to_vec())
    );
    // A `yy` after a Ctrl+K accumulates into the same slot (measured).
    assert_eq!(
        accepted_with_mode("a a Esc C-k y y C-y C-m", Keymap::Insert),
        Some(b"aaa".to_vec())
    );
    // Two ordinary kills still accumulate, as before.
    assert_eq!(
        accepted_with_mode("a a Esc C-k C-u C-y C-m", Keymap::Insert),
        Some(b"aa".to_vec())
    );
}

#[test]
fn i_in_insert_still_inserts_the_letter() {
    let (bytes, modes) = run_with_mode("i", Keymap::Insert);
    assert_eq!(bytes, b"p> i");
    assert_eq!(modes, vec![None]);
}

#[test]
fn raw_bytes_through_the_decoder_finish_into_a_mode_change() {
    // The lone `ESC` the feed cut short: `finish()` decides it as `Key::Escape`,
    // and the editor answers the transition, not an inserted byte.
    assert_eq!(fed(b"a\x1b", COLS), b"p> a\x08");
}

#[test]
fn an_escape_cut_short_by_a_following_byte_still_inserts_the_byte() {
    // `C-[` is `Key::Control(0x1b)`: the decoder's cut-short answer, not a lone
    // `ESC`, so it keeps its insert-byte behaviour in insert mode.
    assert_eq!(draw("C-["), b"p> \x1b");
}

#[test]
fn the_map_names_the_mode_keys_in_each_mode() {
    assert_eq!(action_for(Key::Escape, Keymap::Insert), Action::ToNormal);
    assert_eq!(action_for(Key::Escape, Keymap::Normal), Action::ToNormal);
    assert_eq!(
        action_for(Key::Char('i'), Keymap::Normal),
        Action::InsertEntry
    );
    assert_eq!(action_for(Key::Char('a'), Keymap::Normal), Action::Append);
    assert_eq!(
        action_for(Key::Char('A'), Keymap::Normal),
        Action::AppendEnd
    );
    assert_eq!(
        action_for(Key::Char('I'), Keymap::Normal),
        Action::InsertAtHome
    );
    assert_eq!(
        action_for(Key::Char('x'), Keymap::Normal),
        Action::DeleteCharKill
    );
    assert_eq!(action_for(Key::Char('h'), Keymap::Normal), Action::Backward);
    assert_eq!(action_for(Key::Char('l'), Keymap::Normal), Action::Forward);
    assert_eq!(
        action_for(Key::Char('w'), Keymap::Normal),
        Action::ForwardWord
    );
    assert_eq!(
        action_for(Key::Char('b'), Keymap::Normal),
        Action::BackwardWord
    );
    assert_eq!(action_for(Key::Char('0'), Keymap::Normal), Action::Home);
    assert_eq!(action_for(Key::Char('$'), Keymap::Normal), Action::End);
    assert_eq!(action_for(Key::Char('p'), Keymap::Normal), Action::Paste);
    assert_eq!(
        action_for(Key::Char('j'), Keymap::Normal),
        Action::HistoryNext
    );
    assert_eq!(
        action_for(Key::Char('k'), Keymap::Normal),
        Action::HistoryPrevious
    );
    // The prefixes `d`/`y`/`c` arm the pending state in `vi_action`; at the
    // map level they are still unbound, and in insert they insert.
    assert_eq!(action_for(Key::Char('d'), Keymap::Normal), Action::Unbound);
    assert_eq!(action_for(Key::Char('d'), Keymap::Insert), Action::Insert);
    assert_eq!(action_for(Key::Char('i'), Keymap::Insert), Action::Insert);
    // The control and named keys keep their insert bindings in normal (plan §1's pinned
    // scope decision): only the printable keys are the mode keys. cargo-mutants deletes
    // arms and never adds one, so no mutant would catch a `Key::_ => Unbound`
    // catch-all — a row has to.
    assert_eq!(
        action_for(Key::Control(0x04), Keymap::Normal),
        Action::DeleteCharOrEof
    );
    assert_eq!(action_for(Key::Up, Keymap::Normal), Action::HistoryPrevious);
}

// The recall rows (task #644). The index rules these rows walk are pinned where they live,
// in `history::policy::tests`; what these rows pin is the **buffer** and the byte stream the
// redraw leaves, with the list injected as data — no tty, no syscall (the LESSONS recipe).
// bash 5.3.9 on this host, 2026-11-25, is the layout oracle only: the streams are fdshell's.

#[test]
fn up_from_an_empty_prompt_shows_the_newest_entry() {
    assert_eq!(
        draw_history(&[c"echo one", c"echo two", c"echo three"], "Up"),
        b"p> echo three"
    );
}

#[test]
fn each_up_walks_back_one_entry_and_past_the_top_the_key_does_nothing() {
    assert_eq!(
        draw_history(&[c"echo one", c"echo two", c"echo three"], "Up Up Up Up"),
        b"p> echo three\x08\x08\x08\x08wo\x1b[K\x08\x08\x08one"
    );
}

#[test]
fn the_line_typed_before_the_first_up_comes_back_when_down_returns_to_the_bottom() {
    assert_eq!(
        draw_history(&[c"echo one", c"echo two"], "a Up Down"),
        b"p> a\x08echo two\x08\x08\x08\x08\x08\x08\x08\x08a\x1b[K"
    );
}

#[test]
fn the_bottom_slot_includes_an_empty_line() {
    assert_eq!(
        draw_history(&[c"echo one"], "Up Down"),
        b"p> echo one\x08\x08\x08\x08\x08\x08\x08\x08\x1b[K"
    );
}

#[test]
fn a_down_from_the_bottom_does_nothing() {
    assert_eq!(draw_history(&[c"echo one", c"echo two"], "Down"), b"p> ");
}

#[test]
fn an_empty_list_answers_nothing_to_either_key() {
    assert_eq!(draw_history(&[], "Up"), b"p> ");
    assert_eq!(draw_history(&[], "Down"), b"p> ");
}

#[test]
fn one_entry_walked_up_returns_the_typed_line_on_the_way_down() {
    assert_eq!(
        draw_history(&[c"echo one"], "a Up Down"),
        b"p> a\x08echo one\x08\x08\x08\x08\x08\x08\x08\x08a\x1b[K"
    );
}

#[test]
fn down_walks_back_up_the_list_one_entry_per_key_to_the_bottom_slot() {
    assert_eq!(
        draw_history(
            &[c"echo one", c"echo two", c"echo three"],
            "a Up Up Down Down"
        ),
        b"p> a\x08echo three\x08\x08\x08\x08wo\x1b[K\x08\x08hree\
\x08\x08\x08\x08\x08\x08\x08\x08\x08\x08a\x1b[K"
    );
}

#[test]
fn a_second_down_past_the_bottom_slot_does_nothing() {
    assert_eq!(
        draw_history(&[c"echo one", c"echo two"], "a Up Down Down"),
        b"p> a\x08echo two\x08\x08\x08\x08\x08\x08\x08\x08a\x1b[K"
    );
}

/// The recall rows' harness: a scripted sequence on an editor whose list is the snapshot the
/// session would hand it.
fn draw_history(history: &[&'static CStr], spec: &str) -> Vec<u8> {
    let mut editor = editor_with(
        WIDTH,
        COLS,
        Box::new(NoWords),
        history.iter().map(|w| ShortCStr::from(*w)).collect(),
    );
    let mut out = editor.first_draw();
    for key in script(spec) {
        out.extend(editor.handle(key).bytes);
    }
    out
}

// The two-stack buffer and the incremental display state (task #834): typing a
// long line costs one tail reprint per key, wide and zero-width units keep
// their columns across stack transfers, and a recall from a mid-line cursor
// replaces only the region before it.

#[test]
fn a_ten_thousand_char_line_reprints_only_the_last_keystroke() {
    let mut editor = editor(WIDTH, 20000, Box::new(NoWords));
    let _first = editor.first_draw();
    let mut last = Vec::new();
    for _ in 0..10_000 {
        last = editor.handle(Key::Char('a')).bytes;
    }
    assert_eq!(last, b"a");
    let outcome = editor.handle(Key::Control(0x0d));
    assert_eq!(outcome.accepted, Some(vec![b'a'; 10_000]));
}

#[test]
fn a_wide_and_a_combining_unit_keep_their_columns_across_moves() {
    assert_eq!(
        draw("\u{65e5} \u{301} C-a X Right Y"),
        stream(&[
            b"p> ",
            CJK,
            COMBINING_ACUTE,
            b"\x08\x08",
            b"X",
            CJK,
            COMBINING_ACUTE,
            b"\x08\x08",
            b"\r",
            &rights(6),
            b"Y",
            COMBINING_ACUTE,
        ])
    );
}

#[test]
fn home_then_insert_and_end_then_rubout_use_the_two_stacks() {
    assert_eq!(draw("a b c Home X"), b"p> abc\x08\x08\x08Xabc\x08\x08\x08");
    assert_eq!(draw("a b c End DEL"), b"p> abc\x08\x1b[K");
}

#[test]
fn a_mid_line_kill_forward_yanked_at_home_rebuilds_the_line() {
    assert_eq!(
        draw("a b c d C-b C-b C-k C-a C-y"),
        b"p> abcd\x08\x08\x1b[K\x08\x08cdab\x08\x08"
    );
}

#[test]
fn up_from_a_mid_line_cursor_replaces_only_before_the_cursor() {
    assert_eq!(
        draw_history(&[c"echo one", c"echo two"], "a b Left Up"),
        b"p> ab\x08\x08echo twob\x08"
    );
}
