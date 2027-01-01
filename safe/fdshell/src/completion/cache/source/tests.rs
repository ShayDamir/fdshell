#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;

use super::{DirSource, LocalFdSource};
use sys::fcntl::O_DIRECTORY;

fn cstr(path: &std::path::Path) -> CString {
    CString::new(path.to_str().unwrap()).unwrap()
}

fn names(mut source: LocalFdSource<'_>) -> alloc::vec::Vec<alloc::vec::Vec<u8>> {
    source.open_reader().unwrap();
    let mut found = alloc::vec![];
    while let Some(batch) = source.next_batch().unwrap() {
        for entry in batch {
            if entry.name != b"." && entry.name != b".." {
                found.push(entry.name);
            }
        }
    }
    source.close_reader();
    found.sort_unstable();
    found
}

#[test]
fn next_batch_without_a_reader_answers_no_more() {
    let guard = testutil::scratch("cache-source");
    let fd = sys::openat2::open(cstr(&guard), O_DIRECTORY).unwrap();
    let mut source = LocalFdSource::new(&fd);
    assert_eq!(source.next_batch().unwrap(), None);
}

#[test]
fn a_real_directory_lists_the_same_twice_through_a_clone() {
    let guard = testutil::scratch("cache-source");
    std::fs::write(guard.join("alpha"), b"").unwrap();
    std::fs::write(guard.join("beta"), b"").unwrap();
    let fd = sys::openat2::open(cstr(&guard), O_DIRECTORY).unwrap();
    let first = names(LocalFdSource::new(&fd));
    let second = names(LocalFdSource::new(&fd));
    assert_eq!(first, second);
    assert_eq!(first, alloc::vec![b"alpha".to_vec(), b"beta".to_vec()]);
}
