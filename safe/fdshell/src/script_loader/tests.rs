#![allow(clippy::unwrap_used)]
use super::*;
use alloc::vec;
use testutil::scratch;

/// CLI level: the deque starts with the script path. `main.rs` pops that front
/// and seeds `$0` with it, so the script sees `$1..` = the words after the path.
#[test]
fn load_script_source_reads_file_and_sets_positional() {
    let dir = scratch("script-test");
    let path = dir.join("script.sh");
    std::fs::write(&path, b"builtin echo hello\n").unwrap();
    let path_str = sys::ShortCStr::from_vec(path.to_str().unwrap().as_bytes().to_vec()).unwrap();
    let parsed = CliArgs {
        dirfd: None,
        script_fd: None,
        script_origin: None,
        positional: vec![sys::ImportedStr::new(
            path_str.clone(),
            sys::Trace::boundary(sys::Origin::CliArgument(1)),
        )],
    };
    let res = load_script_source(&parsed).unwrap();
    let (content, pos, origin) = res.unwrap();
    assert_eq!(content, b"builtin echo hello\n");
    assert_eq!(pos.len(), 1);
    assert_eq!(origin, sys::Origin::File(path_str));
}
