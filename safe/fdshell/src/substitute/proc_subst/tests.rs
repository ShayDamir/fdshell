#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use alloc::{string::String, vec, vec::Vec};

use hashbrown::HashMap;
use sys::ExportedFd;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::mask::MaskBit;
use crate::mask::MaskBit::{Quoted, Unquoted};
use crate::state::ShellState;

use super::super::substitute_arg;

fn cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

/// The arm as the pipeline runs it on the argument surface: the word, its mask,
/// and the expanded text with the mask the arm produced for it.
fn expand(word: &[u8], mask: &[MaskBit], cell: &ForkCell<ShellState>) -> (ShortCStr, Vec<MaskBit>) {
    let word = ShortCStr::from_vec(word.to_vec()).unwrap();
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    substitute_arg(&word, mask, &[], &mut cache, cell).unwrap()
}

/// The bytes behind the `/dev/fd/<n>` path the arm rendered, read through the
/// magic link (bash's own mechanism: `/dev/fd` is `/proc/self/fd`).
fn text_of(path: &ShortCStr) -> String {
    String::from_utf8(path.as_bytes().unwrap().to_vec()).unwrap()
}

fn read_back(path: &ShortCStr) -> String {
    let text = text_of(path);
    String::from_utf8(std::fs::read(&text).unwrap_or_else(|e| panic!("open {text}: {e}"))).unwrap()
}

fn is_path(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("/dev/fd/") else {
        return false;
    };
    !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
}

// The read direction, end to end: the region's body runs in a forked child the
// shell never waits for, and the path names the read end of the pipe — bash's
// `cat <(echo hi)` answer is `hi`, and reading the rendered path gives the same.
#[test]
fn the_read_direction_expands_to_a_path_that_reads_back() {
    let cell = cell();
    let mask = vec![Unquoted; "<(echo hi)".len()];
    let (path, out_mask) = expand(b"<(echo hi)", &mask, &cell);
    let text = text_of(&path);
    assert!(
        is_path(&text),
        "the arm renders bash's spelling, got {text}"
    );
    assert_eq!(out_mask.len(), text.len(), "one bit per rendered byte");
    assert!(
        out_mask.iter().all(|b| !b.quoted()),
        "the rendered path is unquoted"
    );
    assert_eq!(read_back(&path), "hi\n");
    let _ = cell.borrow_mut().unwrap().procsub.drain();
}

// An in-shell expansion keeps the body's pidfd (task #841): the body is
// the shell's own child, so dropping the pidfd would leave it a zombie.
// The drain at the command boundary reaps it non-blockingly — bounded
// polling, because the body exits asynchronously.
#[test]
fn an_in_shell_expansion_keeps_a_pidfd_the_drain_reaps() {
    let cell = cell();
    let mask = vec![Unquoted; "<(echo hi)".len()];
    let (path, _) = expand(b"<(echo hi)", &mask, &cell);
    assert!(is_path(&text_of(&path)), "the arm renders the path");
    let mut reaped = Vec::new();
    for _ in 0..40 {
        reaped = cell.borrow_mut().unwrap().procsub.drain();
        if !reaped.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(reaped.len(), 1, "the drain reaped the body");
}

// The write direction: the arm renders the same spelling for `>(`, and the
// process behind the path takes what the word's user writes — bash's
// `echo x > >(cat)` prints `x`. The body's own output lands asynchronously on
// the test's stdout, so what is pinned here is the path and the write.
#[test]
fn the_write_direction_expands_to_the_same_shape() {
    let cell = cell();
    let mask = vec![Unquoted; ">(cat)".len()];
    let (path, out_mask) = expand(b">(cat)", &mask, &cell);
    let text = text_of(&path);
    assert!(is_path(&text), "got {text}");
    assert_eq!(out_mask.len(), text.len(), "one bit per rendered byte");
    assert!(
        out_mask.iter().all(|b| !b.quoted()),
        "the rendered path is unquoted"
    );
    std::fs::OpenOptions::new()
        .write(true)
        .open(&text)
        .unwrap_or_else(|e| panic!("open {text} for writing: {e}"));
    let _ = cell.borrow_mut().unwrap().procsub.drain();
}

// The trigger byte's mask bit is inherited by every byte of the rendered path
// (the arm's `quoted` argument): a quoted region is one word, so its expansion
// must be protected from splitting the same way `$( … )`'s is — in both
// directions, since each arm's guard reads the bit on its own.
#[test]
fn the_mask_of_the_rendered_path_follows_the_trigger_byte() {
    let cell = cell();
    for word in ["<(echo hi)", ">(echo hi)"] {
        let quoted = vec![Quoted; word.len()];
        let (path, out_mask) = expand(word.as_bytes(), &quoted, &cell);
        assert_eq!(
            text_of(&path),
            word,
            "a quoted pair is ordinary word data, as bash prints it"
        );
        assert_eq!(out_mask, quoted, "{word}: the word stays fully quoted");
    }
}

// A region glued inside a word is still the arm's: bash's `echo a<(echo hi)b` is
// one word, `a/dev/fd/63b`.
#[test]
fn a_region_glued_mid_word_expands_in_place() {
    let cell = cell();
    let mask = vec![Unquoted; "a<(echo hi)b".len()];
    let (text, _) = expand(b"a<(echo hi)b", &mask, &cell);
    let text = text_of(&text);
    assert!(
        text.starts_with("a/dev/fd/") && text.ends_with('b'),
        "the surrounding bytes stay, got {text}"
    );
    let _ = cell.borrow_mut().unwrap().procsub.drain();
}

// An unclosed region is the existing unclosed-paren report: the arm reads its
// body to the matching `)`, and there is none.
#[test]
fn an_unclosed_region_reports_through_the_pipeline() {
    let cell = cell();
    let word = ShortCStr::from_vec(b"<(echo hi".to_vec()).unwrap();
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    assert!(substitute_arg(&word, &[], &[], &mut cache, &cell).is_err());
}

// The fork-window branch of the fd rule (STYLE §5.11, task #503): in a process
// the `fork()` produced, the path names the `dup` that survives the `exec()`.
// The child asserts the shape; the assertion is caught so a failure reaches the
// parent through the exit status (the `wait/tests.rs` shape).
#[test]
fn in_a_forked_child_the_path_names_the_export_dup() {
    in_child(|| {
        let cell = cell();
        let mask = vec![Unquoted; "<(echo hi)".len()];
        let (path, _) = expand(b"<(echo hi)", &mask, &cell);
        assert!(is_path(&text_of(&path)), "the child renders the same shape");
    });
}

/// Run `f` in a forked child: the child exits 0 on success or a sentinel on a
/// panic — its own harness would otherwise catch the unwind and exit 0, masking
/// the failure — and the parent re-panics on any nonzero status. `sys::exit`
/// (raw `_exit`) so the child skips atexit handlers.
fn in_child(f: impl FnOnce()) {
    let (_, pidfd_opt) = sys::fork_pidfd::fork_pidfd().unwrap();
    match pidfd_opt {
        None => {
            let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_ok();
            sys::exit(if ok { 0 } else { 100 });
        }
        Some(pidfd) => {
            let status = pidfd.wait_pidfd().unwrap();
            match status {
                sys::siginfo::WaitStatus::Exited(0) => {}
                other => panic!("test child failed: {}", other.exit_code()),
            }
        }
    }
}
