#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::in_region;

#[test]
fn in_region_empty_region_list_is_always_false() {
    assert!(!in_region(&[], 0));
    assert!(!in_region(&[], 42));
}

#[test]
fn in_region_boundaries_and_gaps() {
    let regions = [(10, 20), (30, 40)];
    assert!(!in_region(&regions, 0), "before the first region");
    assert!(!in_region(&regions, 9), "just before the first region");
    assert!(in_region(&regions, 10), "at == from is inside");
    assert!(in_region(&regions, 19));
    assert!(!in_region(&regions, 20), "at == to is outside");
    assert!(!in_region(&regions, 25), "between two regions");
    assert!(in_region(&regions, 30), "start of the second region");
    assert!(!in_region(&regions, 40), "at == to of the last region");
    assert!(!in_region(&regions, 100), "after the last region");
}
