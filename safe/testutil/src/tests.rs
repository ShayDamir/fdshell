#![cfg_attr(test, allow(clippy::unwrap_used))]

use super::{Scratch, counter, scratch, unique};
use std::format;
use std::path::PathBuf;
use std::vec::Vec;

/// One prefix for the pin row; the allocator names every dir
/// `fdshell-{PREFIX}-{pid}-{counter}`.
const PREFIX: &str = "testutil";

#[test]
fn unique_hands_out_distinct_values() {
    assert_ne!(unique(), unique());
}

#[test]
fn counter_tracks_the_shared_counter() {
    let a = counter();
    unique();
    let b = counter();
    assert!(b > a, "counter() must track the shared counter: {a} -> {b}");
}

#[test]
fn drop_removes_the_dir() {
    let guard = scratch("drop");
    let path: PathBuf = guard.0.clone();
    assert!(path.is_dir());
    drop(guard);
    assert!(!path.exists());
}

#[test]
fn scratch_allocates_distinct_private_dirs() {
    let a = scratch("distinct");
    let b = scratch("distinct");
    assert_ne!(a.0, b.0);
    assert!(a.0.is_dir());
    assert!(b.0.is_dir());
}

/// The generalized exclusivity pin: seed a window of the allocator's next
/// names, then prove one allocation lands past the window. Parallel consumers
/// only push the allocation further out, never into a seeded name.
#[test]
fn scratch_dir_is_exclusive() {
    const WINDOW: u64 = 32;
    let base = std::env::temp_dir();
    let pid = std::process::id();
    let start = counter();
    let mut seeds: Vec<Scratch> = Vec::new();
    for c in start..start + WINDOW {
        let dir = base.join(format!("fdshell-{PREFIX}-{pid}-{c}"));
        if std::fs::create_dir(&dir).is_err() {
            continue; // a name some other holder owns: not ours to seed
        }
        seeds.push(Scratch(dir));
    }
    let dir = scratch(PREFIX);
    assert!(
        !seeds.iter().any(|s| **s == *dir),
        "scratch() inherited a seeded dir: {}",
        dir.display()
    );
}
