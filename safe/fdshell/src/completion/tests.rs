#![allow(clippy::unwrap_used)]

//! The seam's own rows, in-process and tty-free: what the provider is handed, the break
//! rule as data, the three arms of the policy asserted as data (so the mutant on each arm
//! is killable), and the list layout — the padding, the row fill, and the two shapes the
//! measurement pins (one row, and the wrap).

use alloc::{vec, vec::Vec};
use core::cell::RefCell;

use crate::completion::list::bytes;
use crate::completion::word::is_break;
use crate::completion::{Decision, Provider, WordList, decide};

/// The width bash lays a list out on when the terminal answers `0` — the editor's own
/// screen module pins that answer, and these rows use it as data.
const COLS: usize = 80;

/// What one Tab asked the seam: the buffer's bytes, the cursor's unit index, and the word
/// bytes — the three the daemon epics must fit.
type Asked = (Vec<u8>, usize, Vec<u8>);

/// The stub that records what the seam was asked, so a row can pin that signature.
#[derive(Default)]
struct Recorder {
    asked: RefCell<Vec<Asked>>,
}

impl Provider for Recorder {
    fn candidates(&self, buffer: &[u8], cursor: usize, word: &[u8]) -> Vec<Vec<u8>> {
        self.asked
            .borrow_mut()
            .push((buffer.to_vec(), cursor, word.to_vec()));
        vec![b"alpha".to_vec()]
    }
}

/// The word-list provider, on bash's `complete -W` shape.
fn word_list(words: &[&[u8]]) -> WordList {
    WordList::new(words.iter().map(|w| w.to_vec()).collect())
}

/// The answer `decide` gives for `word` in `buffer` at `cursor`, with the previous Tab
/// having asked about `previous` (`None` is "no Tab yet").
fn decision(
    provider: &dyn Provider,
    buffer: &[u8],
    cursor: usize,
    word: &[u8],
    previous: Option<&[u8]>,
) -> Decision {
    decide(provider, buffer, cursor, word, previous, COLS)
}

/// The block as bytes, for a row to state.
fn block(entries: &[Vec<u8>]) -> Vec<u8> {
    bytes(entries, COLS)
}

fn list(items: &[&[u8]]) -> Vec<Vec<u8>> {
    items.iter().map(|i| i.to_vec()).collect()
}

// The seam: exactly three things, in the shape the engine must fit.

#[test]
fn the_seam_gets_the_buffer_the_cursor_unit_and_the_word() {
    // The buffer's bytes, the cursor as the editor's **unit** index (epic decision 2 — the
    // é is what separates a unit count from a byte count), and the word bytes.
    let recorder = Recorder::default();
    let answer = decision(&recorder, "\u{e9} bb".as_bytes(), 4, b"bb", None);
    let asked = recorder.asked.borrow();
    let (buffer, cursor, word) = asked.first().unwrap();
    assert_eq!(buffer, "\u{e9} bb".as_bytes());
    assert_eq!(*cursor, 4);
    assert_eq!(word, b"bb");
    assert!(matches!(answer, Decision::Insert(_)));
}

#[test]
fn the_provider_gets_a_nul_byte_inside_the_word_untruncated() {
    // The buffer is byte-honest, so the word reaches the provider with its NUL in the
    // middle — nothing truncates it, and nothing stops the scan (a NUL is not a break byte).
    let recorder = Recorder::default();
    decision(&recorder, b"f a\0b", 6, b"a\0b", None);
    let asked = recorder.asked.borrow();
    let (_, _, word) = asked.first().unwrap();
    assert_eq!(word, b"a\0b");
}

// The break rule, as data: every member a row can produce, and the members it cannot.

#[test]
fn every_break_byte_the_buffer_can_hold_breaks_a_word() {
    // The typed, printable members — the ones with a producer. `\t` and `\n` have none (the
    // decoder names them: the completion key and accept-line), so the set keeps them as data.
    for byte in b" \"'><=;|&(:" {
        assert!(is_break(&[*byte]), "{byte:?} is readline's break set");
    }
}

#[test]
fn a_byte_outside_the_set_and_a_multi_byte_unit_stay_in_the_word() {
    for byte in b"abz09_-$" {
        assert!(!is_break(&[*byte]), "{byte:?} is not in the set");
    }
    assert!(!is_break("\u{e9}".as_bytes()));
    assert!(!is_break(&[]), "a unit with no bytes ends nothing");
}

// The three arms, asserted as data.

#[test]
fn one_candidate_is_inserted_verbatim_append_character_and_all() {
    // The provider's answer carries its own trailing space (bash's append character is the
    // programmable completion's), and the arm passes it through untouched.
    let list = word_list(&[b"alpha "]);
    assert!(matches!(
        decision(&list, b"f al", 5, b"al", None),
        Decision::Insert(t) if t == b"alpha "
    ));
}

#[test]
fn no_candidate_is_bashs_measured_no_op() {
    let list = word_list(&[b"alpha", b"beta"]);
    assert!(matches!(
        decision(&list, b"f zzz", 6, b"zzz", None),
        Decision::Nothing
    ));
    assert!(matches!(
        decision(&list, b"f zzz", 6, b"zzz", Some(b"zzz")),
        Decision::Nothing
    ));
}

#[test]
fn several_candidates_list_only_on_the_repeat() {
    // The first Tab on a word adds nothing (measured) — here the LCP of the two
    // candidates is `&[]`, so nothing extends the empty word; the repeat on the
    // same word lists.
    let list = word_list(&[b"alpha", b"beta"]);
    assert!(matches!(
        decision(&list, b"f ", 2, b"", None),
        Decision::Nothing
    ));
    let Decision::List(once) = decision(&list, b"f ", 2, b"", Some(b"")) else {
        panic!("the repeat lists");
    };
    assert_eq!(once, block(&list.candidates(b"", 0, b"")));
}

#[test]
fn the_first_tab_inserts_the_longest_common_prefix() {
    // Several candidates sharing a prefix longer than the word: the first Tab
    // inserts the prefix (append characters stay provider-side, so the prefix
    // is taken over the rendered answers), and the repeat on the *new* word
    // lists instead of inserting again.
    let list = word_list(&[b"alpha ", b"alpine "]);
    assert!(matches!(
        decision(&list, b"f al", 5, b"al", None),
        Decision::Insert(t) if t == b"alp"
    ));
    let Decision::List(once) = decision(&list, b"f alp", 6, b"alp", Some(b"alp")) else {
        panic!("the repeat lists");
    };
    assert_eq!(once, block(&list.candidates(b"", 0, b"")));
}

#[test]
fn a_first_tab_whose_prefix_is_the_word_adds_nothing() {
    // The LCP is exactly the word: inserting it would change no byte, so the
    // first Tab stays the measured no-op and only the repeat lists.
    let list = word_list(&[b"git", b"gits"]);
    assert!(matches!(
        decision(&list, b"f git", 6, b"git", None),
        Decision::Nothing
    ));
    assert!(matches!(
        decision(&list, b"f git", 6, b"git", Some(b"git")),
        Decision::List(_)
    ));
}

#[test]
fn a_first_tab_on_a_case_folded_set_adds_nothing() {
    // The byte-LCP of a case-folded match set is `&[]`, and inserting a prefix
    // whose bytes differ from the typed word would corrupt the buffer.
    let list = word_list(&[b"Alpha", b"alpha"]);
    assert!(matches!(
        decision(&list, b"f ", 2, b"", None),
        Decision::Nothing
    ));
}

// The list layout: the padding, one row, the wrap, and the guard that keeps a row at one.

#[test]
fn one_row_is_each_entry_padded_to_the_longest_plus_two() {
    // Measured: `alpha` pad→col 7, `beta` pad→col 14, `gamma` pad→col 21, then the row end.
    assert_eq!(
        block(&list(&[b"alpha", b"beta", b"gamma"])),
        b"alpha  beta   gamma  \r\n"
    );
}

#[test]
fn a_list_that_wraps_is_read_down_each_column_measured() {
    // Measured on this box (2026-11-24) at the 80-column fallback: two rows of six, the
    // sorted list read down each column before the next begins, every entry padded.
    assert_eq!(
        block(&list(&[
            b"aa10",
            b"aa11",
            b"aaa1",
            b"aaa2",
            b"aaa3",
            b"aaa4",
            b"aaa5",
            b"aaa6",
            b"aaa7",
            b"aaa8",
            b"aaa9",
            b"longword",
        ])),
        b"aa10      aaa1      aaa3      aaa5      aaa7      aaa9      \r\n\
           aa11      aaa2      aaa4      aaa6      aaa8      longword  \r\n"
    );
}

#[test]
fn a_column_wider_than_the_screen_still_holds_one_entry() {
    // The guard's row: five columns of screen, seven of entry, so the division would answer
    // no columns at all and one entry to a row is the answer.
    assert_eq!(
        bytes(&list(&[b"alpha", b"beta"]), 5),
        b"alpha  \r\nbeta   \r\n"
    );
}
