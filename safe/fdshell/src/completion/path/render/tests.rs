#![allow(clippy::unwrap_used)]

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use sys::fcntl::DT_DIR;

use super::super::super::cache::ListingEntry;
use super::render;

const DT_REG: u8 = 8;
const DT_LNK: u8 = 7;

fn entry(name: &[u8], d_type: u8) -> ListingEntry {
    ListingEntry {
        name: name.to_vec(),
        d_type,
    }
}

fn regular(name: &[u8]) -> ListingEntry {
    entry(name, DT_REG)
}

#[test]
fn hidden_entries_appear_only_for_a_dot_fragment() {
    let listing = vec![regular(b".hidden"), regular(b"helper")];
    assert_eq!(render(b"", b"h", &listing), vec![b"helper ".to_vec()]);
    assert_eq!(render(b"", b".h", &listing), vec![b".hidden ".to_vec()]);
    assert_eq!(render(b"", b"", &listing), vec![b"helper ".to_vec()]);
}

#[test]
fn directories_get_a_slash_everything_else_a_space() {
    let listing = vec![
        entry(b"sub", DT_DIR),
        regular(b"alpha"),
        entry(b"mystery", 0),
        entry(b"link", DT_LNK),
    ];
    assert_eq!(render(b"", b"su", &listing), vec![b"sub/".to_vec()]);
    assert_eq!(render(b"", b"al", &listing), vec![b"alpha ".to_vec()]);
    assert_eq!(render(b"", b"my", &listing), vec![b"mystery ".to_vec()]);
    assert_eq!(render(b"", b"li", &listing), vec![b"link ".to_vec()]);
}

#[test]
fn the_prefix_is_reemitted_verbatim() {
    let listing = vec![entry(b"alpha", 4)];
    assert_eq!(
        render(b"sub/", b"a", &listing),
        vec![b"sub/alpha/".to_vec()]
    );
}

#[test]
fn case_insensitive_prefix_puts_exact_case_first() {
    let listing = vec![regular(b"ALPHA"), regular(b"alpha")];
    assert_eq!(
        render(b"", b"al", &listing),
        vec![b"alpha ".to_vec(), b"ALPHA ".to_vec()]
    );
}

#[test]
fn tiers_run_prefix_then_substring_then_fuzzy() {
    // "ap" is a prefix of "apple", a substring of "grape", a subsequence
    // of "axp", and matches nothing in "zzz".
    let listing = vec![
        regular(b"axp"),
        regular(b"zzz"),
        regular(b"grape"),
        regular(b"apple"),
    ];
    assert_eq!(
        render(b"", b"ap", &listing),
        vec![b"apple ".to_vec(), b"grape ".to_vec(), b"axp ".to_vec()]
    );
}

#[test]
fn duplicates_collapse_to_the_first_occurrence() {
    let listing = vec![regular(b"alpha"), regular(b"alpha")];
    assert_eq!(render(b"", b"a", &listing), vec![b"alpha ".to_vec()]);
}

#[test]
fn the_answer_is_capped_at_max_candidates() {
    let mut listing = Vec::new();
    for i in 0..110u32 {
        listing.push(regular(format!("f{i:03}").as_bytes()));
    }
    let out = render(b"", b"f", &listing);
    assert_eq!(out.len(), 100);
    assert_eq!(out.first().map(Vec::as_slice), Some(b"f000 ".as_slice()));
    assert_eq!(out.last().map(Vec::as_slice), Some(b"f099 ".as_slice()));
}

#[test]
fn non_utf8_names_pass_through_as_bytes() {
    let listing = vec![regular(b"caf\xff")];
    assert_eq!(render(b"", b"caf", &listing), vec![b"caf\xff ".to_vec()]);
}

#[test]
fn an_empty_listing_answers_nothing() {
    assert!(render(b"sub/", b"a", &[]).is_empty());
}
