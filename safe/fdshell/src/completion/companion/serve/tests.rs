#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;
use alloc::vec::Vec;
use core::ffi::CStr;

use sys::LocalFd;
use sys::fcntl::O_DIRECTORY;

use super::{handle_one_frame, import_with, io, respond, run_loop, serve};
use crate::completion::cache::DirCache;

fn pinned(guard: &testutil::Scratch) -> LocalFd {
    sys::openat2::open(CString::new(guard.to_str().unwrap()).unwrap(), O_DIRECTORY).unwrap()
}

fn touch(guard: &testutil::Scratch, name: &str) {
    std::fs::write(guard.join(name), b"").unwrap();
}

/// Ask `word` over a fresh socketpair and read the one response frame.
fn round_trip(root: &LocalFd, cache: &mut DirCache, word: &[u8]) -> Vec<Vec<u8>> {
    let (server, peer) = sys::net::socketpair().unwrap();
    let request = super::super::wire::encode_request(b"", 0, word).unwrap();
    peer.write_all(&request).unwrap();
    assert!(handle_one_frame(&server, root, cache), "frame handled");
    let payload = io::read_frame(&peer).unwrap();
    super::super::wire::decode_response(&payload).unwrap()
}

#[test]
fn prefix_nested_and_hidden_match_the_path_provider() {
    let guard = testutil::scratch("serve-rules");
    for name in ["alpha", "alpine", "beta", ".hidden"] {
        touch(&guard, name);
    }
    std::fs::create_dir(guard.join("sub")).unwrap();
    touch(&guard, "sub/alpha");
    touch(&guard, "sub/beta");
    let root = pinned(&guard);
    let mut cache = DirCache::default();
    let mut found = round_trip(&root, &mut cache, b"al");
    found.sort_unstable();
    assert_eq!(found, alloc::vec![b"alpha ".to_vec(), b"alpine ".to_vec()]);
    assert_eq!(
        round_trip(&root, &mut cache, b"sub/al"),
        alloc::vec![b"sub/alpha ".to_vec()]
    );
    assert_eq!(
        round_trip(&root, &mut cache, b".h"),
        alloc::vec![b".hidden ".to_vec()]
    );
    // `h` is a subsequence of `alpha` (fuzzy, as #938's provider does)
    // but not of `beta`; a word matching nothing answers empty.
    assert_eq!(
        round_trip(&root, &mut cache, b"h"),
        alloc::vec![b"alpha ".to_vec()]
    );
    assert_eq!(round_trip(&root, &mut cache, b"zzz"), Vec::<Vec<u8>>::new());
}

#[test]
fn missing_directory_and_file_as_directory_answer_empty() {
    let guard = testutil::scratch("serve-missing");
    touch(&guard, "alpha");
    let root = pinned(&guard);
    let mut cache = DirCache::default();
    assert_eq!(
        round_trip(&root, &mut cache, b"nope/al"),
        Vec::<Vec<u8>>::new()
    );
    assert_eq!(
        round_trip(&root, &mut cache, b"alpha/al"),
        Vec::<Vec<u8>>::new()
    );
}

#[test]
fn closed_peer_ends_the_loop() {
    let guard = testutil::scratch("serve-eof");
    let root = pinned(&guard);
    let (server, peer) = sys::net::socketpair().unwrap();
    drop(peer);
    let mut cache = DirCache::default();
    assert!(!handle_one_frame(&server, &root, &mut cache));
}

#[test]
fn malformed_frame_ends_the_loop() {
    let guard = testutil::scratch("serve-malformed");
    let root = pinned(&guard);
    let (server, peer) = sys::net::socketpair().unwrap();
    // Wrong version, well-framed.
    peer.write_all(&[0, 0, 0, 5, 2, 0, 0, 0, 0]).unwrap();
    let mut cache = DirCache::default();
    assert!(!handle_one_frame(&server, &root, &mut cache));
}

#[test]
fn respond_answers_false_for_an_unencodable_answer() {
    let (server, peer) = sys::net::socketpair().unwrap();
    let huge: Vec<Vec<u8>> = (0..200).map(|_| alloc::vec![b'x'; 400]).collect();
    assert!(!respond(&server, &huge));
    drop(server);
    assert!(
        peer.read(&mut [0u8; 1]).unwrap() == 0,
        "nothing was written"
    );
}

#[test]
fn respond_writes_one_frame() {
    let (server, peer) = sys::net::socketpair().unwrap();
    assert!(respond(&server, &[b"alpha ".to_vec()]));
    let payload = io::read_frame(&peer).unwrap();
    assert_eq!(
        super::super::wire::decode_response(&payload).unwrap(),
        alloc::vec![b"alpha ".to_vec()]
    );
}

/// The exported numbers a hand-off would render, for `import_with`.
fn hand_off(sock: &LocalFd, root: &LocalFd) -> (sys::ShortCStr, sys::ShortCStr) {
    let sock = sys::format!("{}", sock.export().unwrap()).unwrap();
    let root = sys::format!("{}", root.export().unwrap()).unwrap();
    (sock, root)
}

fn get_from(
    sock: sys::ShortCStr,
    root: sys::ShortCStr,
) -> impl Fn(&CStr) -> Option<sys::ShortCStr> {
    move |name: &CStr| match name.to_bytes() {
        b"FDSHELL_COMPANION_SOCK" => Some(sock.clone()),
        b"FDSHELL_COMPANION_DIRFD" => Some(root.clone()),
        _ => None,
    }
}

#[test]
fn import_with_accepts_a_real_hand_off() {
    let guard = testutil::scratch("serve-import");
    let root = pinned(&guard);
    let (sock, peer) = sys::net::socketpair().unwrap();
    let (sock_num, root_num) = hand_off(&sock, &root);
    let get = get_from(sock_num.clone(), root_num.clone());
    let imported = import_with(&get).unwrap();
    assert!(imported.0.as_raw() >= 0 && imported.1.as_raw() >= 0);
    drop(peer);
}

#[test]
fn import_with_rejects_missing_and_malformed_hand_offs() {
    let missing = |_name: &CStr| None;
    assert!(import_with(&missing).is_none());
    let sock: sys::ShortCStr = c"not-a-number".into();
    let root: sys::ShortCStr = c"11".into();
    let get = get_from(sock.clone(), root.clone());
    assert!(import_with(&get).is_none());
    let sock: sys::ShortCStr = c"9999".into();
    let root: sys::ShortCStr = c"11".into();
    let get = get_from(sock.clone(), root.clone());
    assert!(import_with(&get).is_none());
    let sock: sys::ShortCStr = c"-1".into();
    let root: sys::ShortCStr = c"11".into();
    let get = get_from(sock.clone(), root.clone());
    assert!(import_with(&get).is_none());
}

#[test]
fn serve_answers_zero_and_serves_until_the_peer_closes() {
    let guard = testutil::scratch("serve-serve");
    touch(&guard, "alpha");
    let root = pinned(&guard);
    let (sock, peer) = sys::net::socketpair().unwrap();
    let (sock_num, root_num) = hand_off(&sock, &root);
    let request = super::super::wire::encode_request(b"", 0, b"a").unwrap();
    peer.write_all(&request).unwrap();
    // The pair is `SOCK_NONBLOCK`; the read below blocks on the reply.
    let _ = peer.set_blocking();
    // The peer is dropped after reading, so the loop sees EOF.
    let get = get_from(sock_num.clone(), root_num.clone());
    let done = std::thread::spawn(move || serve(&get));
    let payload = io::read_frame(&peer).unwrap();
    assert_eq!(
        super::super::wire::decode_response(&payload).unwrap(),
        alloc::vec![b"alpha ".to_vec()]
    );
    drop(peer);
    assert_eq!(done.join().unwrap(), 0);
}

#[test]
fn serve_without_a_hand_off_answers_2() {
    assert_eq!(serve(&|_name: &CStr| None), 2);
}

#[test]
fn run_loop_serves_then_returns_on_eof() {
    let guard = testutil::scratch("serve-loop");
    touch(&guard, "alpha");
    let root = pinned(&guard);
    let (server, peer) = sys::net::socketpair().unwrap();
    let request = super::super::wire::encode_request(b"", 0, b"a").unwrap();
    peer.write_all(&request).unwrap();
    let _ = peer.set_blocking();
    let done = std::thread::spawn(move || run_loop(&server, &root));
    let payload = io::read_frame(&peer).unwrap();
    assert_eq!(
        super::super::wire::decode_response(&payload).unwrap(),
        alloc::vec![b"alpha ".to_vec()]
    );
    drop(peer);
    done.join().unwrap();
}
