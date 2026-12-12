// mutants: -C --lib -- -E 'test(/^tests::/)'
#![no_std]
#![forbid(unsafe_code)]

extern crate std;

use std::format;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// A per-test scratch dir (pid + counter), removed on drop. The dir dies with
/// its process because pid + counter is collision-free only if the dir dies
/// with its process (LESSONS: "pid + counter is collision-free only if").
/// Removal is `.ok()`-tolerant: teardown never panics, and it runs on a
/// failing test's unwind, which is exactly the test that used to leak.
#[derive(Debug)]
pub struct Scratch(pub PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

impl Deref for Scratch {
    type Target = Path;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// The counter's current value; the exclusivity pins seed ahead of the
/// allocator.
pub fn counter() -> u64 {
    COUNTER.load(Ordering::Relaxed)
}

/// The next counter value (fetch-and-add), for naming resources that are not
/// dirs — an abstract socket name has no filesystem exclusivity to lean on.
pub fn unique() -> u64 {
    COUNTER.fetch_add(1, Ordering::Relaxed)
}

/// Allocate `fdshell-{prefix}-{pid}-{counter}` **exclusively**: `create_dir`
/// in a counter-bump loop — `AlreadyExists` takes the next counter (monotonic
/// per process, so every try names a fresh path and the loop terminates), any
/// other error panics naming path + errno, never a retry, never deleting a
/// failed name (LESSONS: "pid + counter is collision-free only if",
/// Corollary 2).
pub fn scratch(prefix: &str) -> Scratch {
    loop {
        let c = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("fdshell-{prefix}-{}-{}", std::process::id(), c));
        match std::fs::create_dir(&dir) {
            Ok(()) => return Scratch(dir),
            Err(e) => {
                // The name is taken (a killed run's leak, a recycled pid, a
                // pid-namespace twin): take the next counter, never inherit.
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    continue;
                }
                panic!("cannot create a private scratch dir {dir:?}: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests;
