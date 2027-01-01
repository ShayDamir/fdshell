//! Hidden-file gating, ranking and the append character. Pure: the
//! listing is data, so the whole policy is pinned without a filesystem.
//! Only `d_type` decides the append (`DT_DIR` gets `/`, everything else
//! a space) — no per-entry stat, so `DT_UNKNOWN` and symlinks take the
//! space and a symlink to a directory does not get a slash.

use alloc::vec::Vec;

use sys::fcntl::DT_DIR;

use super::super::budget::{MAX_CANDIDATES, truncate_to};
use super::super::cache::ListingEntry;
use super::super::rank::{Candidate, Signals, rank};

pub(super) fn render(prefix: &[u8], fragment: &[u8], listing: &[ListingEntry]) -> Vec<Vec<u8>> {
    let visible = visible(fragment, listing);
    let candidates: Vec<Candidate<'_>> = visible
        .iter()
        .map(|entry| Candidate {
            bytes: &entry.name,
            signals: Signals::default(),
        })
        .collect();
    let mut out: Vec<Vec<u8>> = rank(fragment, &candidates)
        .iter()
        .map(|name| rendered(prefix, name, listing))
        .collect();
    truncate_to(&mut out, MAX_CANDIDATES);
    out
}

fn visible<'a>(fragment: &[u8], listing: &'a [ListingEntry]) -> Vec<&'a ListingEntry> {
    let show_hidden = fragment.first() == Some(&b'.');
    listing
        .iter()
        .filter(|entry| show_hidden || entry.name.first() != Some(&b'.'))
        .collect()
}

fn rendered(prefix: &[u8], name: &[u8], listing: &[ListingEntry]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(prefix);
    out.extend_from_slice(name);
    out.push(if is_dir(listing, name) { b'/' } else { b' ' });
    out
}

fn is_dir(listing: &[ListingEntry], name: &[u8]) -> bool {
    listing
        .iter()
        .any(|entry| entry.name == name && entry.d_type == DT_DIR)
}

#[cfg(test)]
mod tests;
