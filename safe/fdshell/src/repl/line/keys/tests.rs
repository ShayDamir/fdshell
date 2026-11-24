#![allow(clippy::unwrap_used)]

use alloc::vec;
use alloc::vec::Vec;

use super::{Decoder, Key};
use crate::repl::line::reader::shared::{put_back_shared, take_shared};
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

/// Feed everything at once, then report that nothing more is coming: one row per
/// rule, exact keys. The rows are the decoder's only callers until #642 wires the
/// read loop, so every arm and every band edge needs one.
fn decode(bytes: &[u8]) -> Vec<Key> {
    let mut decoder = Decoder::new();
    let mut out = Vec::new();
    decoder.push(bytes, &mut out);
    decoder.finish(&mut out);
    out
}

fn cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

#[test]
fn an_ascii_character_is_one_key() {
    assert_eq!(decode(b"a"), vec![Key::Char('a')]);
}

#[test]
fn the_printable_band_edges_are_characters() {
    assert_eq!(decode(b" "), vec![Key::Char(' ')]);
    assert_eq!(decode(b"~"), vec![Key::Char('~')]);
}

#[test]
fn the_c0_band_is_byte_named() {
    assert_eq!(decode(b"\x01"), vec![Key::Control(1)]);
    assert_eq!(decode(b"\x1f"), vec![Key::Control(0x1f)]);
}

#[test]
fn del_is_byte_named_and_the_byte_below_it_is_not() {
    assert_eq!(decode(b"\x7f"), vec![Key::Control(0x7f)]);
    assert_eq!(decode(b"\x7e"), vec![Key::Char('~')]);
}

#[test]
fn nul_is_a_control_byte() {
    // Ctrl+@, and the row that pins the band's lower edge.
    assert_eq!(decode(b"\0"), vec![Key::Control(0)]);
}

#[test]
fn tab_and_carriage_return_keep_their_byte_values() {
    // The aliases: Tab is Ctrl+I, Enter is Ctrl+M — the decoder cannot tell which
    // key the user pressed, so it reports the value and policy binds it.
    assert_eq!(decode(b"\t"), vec![Key::Control(9)]);
    assert_eq!(decode(b"\r"), vec![Key::Control(0x0d)]);
}

#[test]
fn a_two_byte_codepoint_is_one_key() {
    assert_eq!(decode(b"\xc3\xa9"), vec![Key::Char('é')]);
    // The mask's width only shows on a lead above `0xC7`: `0xD0 & 0x1F` is `0x10`, a
    // bit the `_` arm's `0x07` mask would drop, and this pair answers `U+0430`.
    assert_eq!(decode(b"\xd0\xb0"), vec![Key::Char('а')]);
}

#[test]
fn a_three_byte_codepoint_is_one_key() {
    assert_eq!(decode(b"\xe6\x97\xa5"), vec![Key::Char('日')]);
}

#[test]
fn a_four_byte_codepoint_is_one_key() {
    assert_eq!(decode(b"\xf0\x9f\x98\x80"), vec![Key::Char('😀')]);
    // The lead band's top edge, `U+10FFFF`.
    assert_eq!(decode(b"\xf4\x8f\xbf\xbf"), vec![Key::Char(char::MAX)]);
}

#[test]
fn a_lead_byte_past_the_last_range_is_its_own_key() {
    // The byte-fallback rule, and the row that pins `0xF0..=0xF4`'s upper edge.
    assert_eq!(decode(b"\xf5"), vec![Key::Byte(0xf5)]);
}

#[test]
fn an_overlong_lead_is_not_a_sequence() {
    // `0xC0` is out of the lead table (`0xC2` is its lower bound), and a lone
    // continuation byte is not a sequence either: two byte keys.
    assert_eq!(decode(b"\xc0\x80"), vec![Key::Byte(0xc0), Key::Byte(0x80)]);
}

#[test]
fn a_continuation_byte_that_is_not_one_breaks_the_sequence() {
    // Kills the tail test's widening: the lead answers itself, and `(` is printable.
    assert_eq!(decode(b"\xc3\x28"), vec![Key::Byte(0xc3), Key::Char('(')]);
}

#[test]
fn a_decoded_surrogate_is_not_a_character() {
    // The `char::from_u32` bail. The width layer answers one column for these
    // bytes; the two layers differ at purpose (LESSONS: "The two escape decoders
    // have different grammars, and the record keeps the boundary (task #616)").
    assert_eq!(
        decode(b"\xed\xa0\x80"),
        vec![Key::Byte(0xed), Key::Byte(0xa0), Key::Byte(0x80)]
    );
}

#[test]
fn the_lead_table_edges_are_sequences() {
    // Every band edge of the UTF-8 lead table, the same table #640 pins for the
    // width math: a row per edge, because a range with no boundary row is a mutant
    // source.
    assert_eq!(decode(b"\xc2\xa0"), vec![Key::Char('\u{a0}')]);
    assert_eq!(decode(b"\xe0\xa0\x80"), vec![Key::Char('\u{800}')]);
    assert_eq!(decode(b"\xef\xbf\xbf"), vec![Key::Char('\u{ffff}')]);
    assert_eq!(decode(b"\xf0\x90\x80\x80"), vec![Key::Char('\u{10000}')]);
}

#[test]
fn a_truncated_sequence_waits_for_the_next_read() {
    let mut decoder = Decoder::new();
    let mut out = Vec::new();
    decoder.push(b"a\xc3", &mut out);
    assert_eq!(out, vec![Key::Char('a')]);
}

#[test]
fn a_truncated_sequence_at_the_end_answers_the_byte_rule() {
    let mut decoder = Decoder::new();
    let mut out = Vec::new();
    decoder.push(b"a\xc3", &mut out);
    decoder.finish(&mut out);
    assert_eq!(out, vec![Key::Char('a'), Key::Byte(0xc3)]);
}

#[test]
fn the_four_arrows_are_named() {
    assert_eq!(decode(b"\x1b[A"), vec![Key::Up]);
    assert_eq!(decode(b"\x1b[B"), vec![Key::Down]);
    assert_eq!(decode(b"\x1b[C"), vec![Key::Right]);
    assert_eq!(decode(b"\x1b[D"), vec![Key::Left]);
}

#[test]
fn home_has_both_spellings() {
    assert_eq!(decode(b"\x1b[H"), vec![Key::Home]);
    assert_eq!(decode(b"\x1b[1~"), vec![Key::Home]);
}

#[test]
fn end_has_both_spellings() {
    assert_eq!(decode(b"\x1b[F"), vec![Key::End]);
    assert_eq!(decode(b"\x1b[4~"), vec![Key::End]);
}

#[test]
fn delete_is_the_third_tilde() {
    assert_eq!(decode(b"\x1b[3~"), vec![Key::Delete]);
}

#[test]
fn pageup_and_pagedown_are_the_fifth_and_sixth() {
    assert_eq!(decode(b"\x1b[5~"), vec![Key::PageUp]);
    assert_eq!(decode(b"\x1b[6~"), vec![Key::PageDown]);
}

#[test]
fn a_lone_escape_is_decided_at_the_end() {
    let mut decoder = Decoder::new();
    let mut out = Vec::new();
    decoder.push(b"\x1b", &mut out);
    assert_eq!(out, Vec::new());
    decoder.finish(&mut out);
    assert_eq!(out, vec![Key::Escape]);
}

#[test]
fn an_escape_split_across_two_reads_completes_the_key() {
    let mut decoder = Decoder::new();
    let mut out = Vec::new();
    decoder.push(b"\x1b[", &mut out);
    assert_eq!(out, Vec::new());
    decoder.push(b"3~", &mut out);
    assert_eq!(out, vec![Key::Delete]);
}

#[test]
fn an_unlisted_sequence_passes_through_as_literal_bytes() {
    // The documented rule, each byte decoded by the single-byte rules. Measured
    // against bash 5.3.9 on 2026-11-24: bash *drops* this sequence
    // (`echo a<ESC>[Eb` runs as `echo ab`) because its own keymap binds the CSI
    // prefix — readline's manual documents the stray-character default, which is
    // the rule fdshell follows. Nothing is bound here yet, so this row pins
    // fdshell's contract, not bash's bindings.
    assert_eq!(
        decode(b"\x1b[E"),
        vec![Key::Control(0x1b), Key::Char('['), Key::Char('E')]
    );
}

#[test]
fn an_unlisted_numbered_sequence_passes_through() {
    // Insert: bash 5.3.9 binds `\e[2~` to quoted-insert (measured 2026-11-24), so
    // bash's answer is its own; fdshell's named table spells only the task's keys,
    // and this row kills any final-byte shortcut.
    assert_eq!(
        decode(b"\x1b[2~"),
        vec![
            Key::Control(0x1b),
            Key::Char('['),
            Key::Char('2'),
            Key::Char('~')
        ]
    );
}

#[test]
fn a_modified_csi_is_unknown_to_the_named_table() {
    // The exact-spelling decision: `;` (0x3B) is a parameter byte, and the whole
    // run is closed by `D` — bash 5.3.9 binds this to backward-word (measured
    // 2026-11-24), which is a *binding*, not a decoding.
    assert_eq!(
        decode(b"\x1b[1;5D"),
        vec![
            Key::Control(0x1b),
            Key::Char('['),
            Key::Char('1'),
            Key::Char(';'),
            Key::Char('5'),
            Key::Char('D')
        ]
    );
}

#[test]
fn a_bracketed_paste_marker_is_an_unknown_sequence() {
    // Out of v1 (epic decision 9): bash 5.3.9 binds `\e[200~` to
    // bracketed-paste-begin and displays a paste in reverse video (measured
    // 2026-11-24) — it has the payload state fdshell's v1 grammar does not. This
    // row pins the pass-through answer, not support.
    assert_eq!(
        decode(b"\x1b[200~"),
        vec![
            Key::Control(0x1b),
            Key::Char('['),
            Key::Char('2'),
            Key::Char('0'),
            Key::Char('0'),
            Key::Char('~')
        ]
    );
}

#[test]
fn a_mouse_report_ends_at_the_final_byte() {
    // `M` closes the run, so the two payload bytes are their own keys — which is
    // exactly why mouse reporting needs a payload state and stays out of v1.
    // Measured against bash 5.3.9 on 2026-11-24: bash consumes the `ESC [ M` and
    // inserts the payload characters (`echo a<ESC>[MABb` runs as `echo aABb`), so
    // the payload half agrees and the sequence half does not.
    assert_eq!(
        decode(b"\x1b[MAB"),
        vec![
            Key::Control(0x1b),
            Key::Char('['),
            Key::Char('M'),
            Key::Char('A'),
            Key::Char('B')
        ]
    );
}

#[test]
fn a_second_escape_starts_a_new_sequence() {
    // The grammar's agreement with #640: the incomplete run answers its bytes, the
    // ESC after it starts a new one, and that one is named.
    assert_eq!(
        decode(b"\x1b[1\x1b[H"),
        vec![
            Key::Control(0x1b),
            Key::Char('['),
            Key::Char('1'),
            Key::Home
        ]
    );
}

#[test]
fn the_band_edges_answer_the_grammar() {
    // The grammar's arms, not the table's: introducer `0x40` and `0x5F`, parameter
    // `0x20` and `0x3F`, each closed by a final byte, so all are unknown and all
    // pass through.
    assert_eq!(
        decode(b"\x1b@a"),
        vec![Key::Control(0x1b), Key::Char('@'), Key::Char('a')]
    );
    assert_eq!(
        decode(b"\x1b_A"),
        vec![Key::Control(0x1b), Key::Char('_'), Key::Char('A')]
    );
    assert_eq!(
        decode(b"\x1b[ a"),
        vec![
            Key::Control(0x1b),
            Key::Char('['),
            Key::Char(' '),
            Key::Char('a')
        ]
    );
    assert_eq!(
        decode(b"\x1b[?a"),
        vec![
            Key::Control(0x1b),
            Key::Char('['),
            Key::Char('?'),
            Key::Char('a')
        ]
    );
}

#[test]
fn a_long_parameter_run_stays_pending() {
    // The pending bytes have no cap (the plan's risk): a run this long is still
    // undecided, and the byte that closes it decides the whole run.
    let mut decoder = Decoder::new();
    let mut out = Vec::new();
    let mut run = b"\x1b[".to_vec();
    run.extend(core::iter::repeat_n(b'9', 4000));
    decoder.push(&run, &mut out);
    assert_eq!(out, Vec::new());
    decoder.push(b"~", &mut out);
    assert_eq!(out.len(), 4003);
    assert_eq!(out.last(), Some(&Key::Char('~')));
    assert_eq!(out.first(), Some(&Key::Control(0x1b)));
}

#[test]
fn the_shared_buffer_answers_before_any_syscall() {
    // Rule one of task #630, at this module's hook: the bytes the buffer holds are
    // the answer, no read happens, and the buffer is served **once**.
    let cell = cell();
    put_back_shared(&cell, b"a\x1b[A").unwrap();
    let bytes = take_shared(&cell).unwrap();
    assert_eq!(bytes, vec![b'a', 0x1b, b'[', b'A']);
    let mut decoder = Decoder::new();
    let mut out = Vec::new();
    decoder.push(&bytes, &mut out);
    decoder.finish(&mut out);
    assert_eq!(out, vec![Key::Char('a'), Key::Up]);
    assert!(take_shared(&cell).unwrap().is_empty(), "taken once");
}

#[test]
fn what_the_decoder_did_not_take_goes_back_to_the_buffer() {
    // Rule two of task #630, at the same hooks: the decoder keeps nothing private
    // across a yield point, so the bytes it did not take are the buffer's again —
    // the round trip the `read` builtin relies on.
    let cell = cell();
    let mut decoder = Decoder::new();
    let mut out = Vec::new();
    decoder.push(b"ab\x1b[", &mut out);
    decoder.finish(&mut out);
    assert_eq!(out, vec![Key::Char('a'), Key::Char('b')]);
    let pending = decoder.take_pending();
    assert_eq!(pending, vec![0x1b, b'[']);
    put_back_shared(&cell, &pending).unwrap();
    assert_eq!(take_shared(&cell).unwrap(), vec![0x1b, b'[']);
}

#[test]
fn nothing_rests_in_the_decoder_at_a_yield_point() {
    // A `finish()` that forgot to drain the bytes it decided would keep them here.
    let mut decoder = Decoder::new();
    let mut out = Vec::new();
    decoder.push(b"a\xc3", &mut out);
    decoder.finish(&mut out);
    assert_eq!(out, vec![Key::Char('a'), Key::Byte(0xc3)]);
    assert!(decoder.take_pending().is_empty());
}
