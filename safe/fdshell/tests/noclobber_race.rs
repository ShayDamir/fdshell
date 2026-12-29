#![allow(clippy::unwrap_used)]

use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use testutil::{Scratch, scratch};

const BIN: &str = env!("CARGO_BIN_EXE_fdshell");
const SENTINEL: &[u8] = b"SENTINEL-SENTINEL-SENTINEL\n";

fn cstring(path: &str) -> std::ffi::CString {
    std::ffi::CString::new(path).unwrap()
}

fn exchange(a: &str, b: &str) {
    let _ = sys::fileat::renameat2(
        sys::AtFd::cwd(),
        &cstring(a),
        sys::AtFd::cwd(),
        &cstring(b),
        sys::fileat::RENAME_EXCHANGE,
    );
}

/// A concurrent swapper flips `target` between a sentinel regular file and a
/// FIFO by atomic `RENAME_EXCHANGE` (the path always names something), while
/// the shell runs `set -C; echo x > target` many times in one process. The
/// invariant, no wall clock anywhere: every regular file in the scratch dir
/// still holds the sentinel bytes — never `x\n`, never truncated. The drainer
/// thread opens `target` for reading in a loop so a FIFO open never blocks
/// the shell waiting for a reader it will not get.
#[test]
fn noclobber_never_truncates_a_regular_file_swapped_under_it() {
    let guard: Scratch = scratch("noclobber-race");
    let dir = guard.to_str().unwrap().to_string();
    let reg = format!("{dir}/reg");
    let fifo = format!("{dir}/fifo");
    let target = format!("{dir}/target");
    // All three paths always exist (the swapper exchanges inodes), so both
    // regular inodes start as sentinel copies: truncating either is caught.
    std::fs::write(&reg, SENTINEL).unwrap();
    std::fs::write(&target, SENTINEL).unwrap();
    sys::fileat::mkfifoat(sys::AtFd::cwd(), &cstring(&fifo), 0o666).unwrap();

    // Drainer: open `target` for reading and consume until EOF, forever.
    // A FIFO open blocks until the shell's writer arrives; a regular open
    // returns at once. Detached: the test process exits when the run ends.
    let drainer_target = target.clone();
    std::thread::spawn(move || {
        loop {
            if let Ok(mut f) = std::fs::File::open(&drainer_target) {
                let mut buf = [0u8; 64];
                loop {
                    match std::io::Read::read(&mut f, &mut buf) {
                        Ok(0) => break,
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
            }
        }
    });

    let stop = Arc::new(AtomicBool::new(false));
    let swapper = {
        let stop = Arc::clone(&stop);
        let (target, reg, fifo) = (target.clone(), reg.clone(), fifo.clone());
        std::thread::spawn(move || {
            let mut flip = false;
            while !stop.load(Ordering::Relaxed) {
                if flip {
                    exchange(&target, &reg);
                } else {
                    exchange(&target, &fifo);
                }
                flip = !flip;
            }
        })
    };

    let mut script = String::from("set -C;");
    for _ in 0..500 {
        script.push_str(&format!(" echo x > {target};"));
    }
    let _ = Command::new(BIN).args(["-c", &script]).output().unwrap();
    stop.store(true, Ordering::Relaxed);
    let _ = swapper.join();

    for path in [&target, &reg, &fifo] {
        let meta = std::fs::symlink_metadata(path).unwrap();
        if meta.file_type().is_file() {
            assert_eq!(
                std::fs::read(path).unwrap().as_slice(),
                SENTINEL,
                "{path} was truncated or overwritten under `set -C`"
            );
        }
    }
}
