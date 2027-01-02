#![allow(clippy::unwrap_used)]

//! The prompt session's rules, decided on scripted seams (task #643): every row here
//! answers a rule of the parent module, and the answer is the **order** of the seam
//! calls — raw mode before the first key, the restore before the line is handed on, the
//! bytes a line did not take back to the shared buffer, the poll asked only at the
//! decoder's undecided moment. The byte primitives themselves belong to the editor's own
//! rows; the pty rows in `safe/fdshell/tests/repl.rs` pin the whole path against the
//! host's terminal, and pin it *after* the session, so this file is the only place the
//! order is visible. Order is asserted as one joined string, because the order *is* the
//! rule and indexing the log would only hide it.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::Cell;
use core::cell::RefCell;

use error_stack::Report;

use super::seams::{Seams, TermiosOp};
use crate::app::AppError;
use crate::completion::{NoWords, Provider};
use crate::interrupt::Decision;
use crate::repl::line::keymap::Keymap;
use sys::dup::close;
use sys::localfd::LocalFd;
use sys::pipe::pipe2;

/// The scripted answers: the shared stdin buffer and the syscall behind it (rule one of
/// task #630 lives in the seam the `LineReader` wires, so the harness models it — the
/// session's own half of the rule is the put-back, and the rows pin that), the poll's
/// answers, and the one termios call that fails. Every call is logged.
struct Script {
    shared: RefCell<Vec<u8>>,
    syscall: RefCell<VecDeque<Option<Vec<u8>>>>,
    polls: RefCell<VecDeque<usize>>,
    log: RefCell<Vec<String>>,
    written: RefCell<Vec<u8>>,
    /// The termios call that fails, counting the calls from the first, and how many have
    /// happened. The failure is reported as the variant a real one would be: the mode is
    /// the terminal's, and `AppError::TerminalMode` is its actionable wording.
    fails_at: Option<usize>,
    termios_calls: Cell<usize>,
    /// The trap table's answer, scripted: the real wiring fills it from
    /// `crate::interrupt::decision` before the prompt starts, so the rows decide it as data
    /// (task #645).
    decision: Decision,
    /// The editing mode this prompt starts in (#775): the real wiring reads it from
    /// `ShellState`, so the rows decide it as data.
    mode: Keymap,
    /// The completion provider (#942): the real wiring builds the engine
    /// from `ShellState`, so the rows decide it as data — the seam's null
    /// provider by default, taken by `run` (hence the `Option`).
    provider: RefCell<Option<Box<dyn Provider>>>,
}

/// The provider the plumbing row injects through `Seams`: one candidate,
/// append character and all, whatever is asked.
struct OneCandidate;

impl Provider for OneCandidate {
    fn candidates(&self, _buffer: &[u8], _cursor: usize, _word: &[u8]) -> Vec<Vec<u8>> {
        alloc::vec![b"alpha ".to_vec()]
    }
}

/// What one run left behind: the answer, the buffer, and the seam calls in the order
/// they happened.
struct Obs {
    result: Result<bool, Report<AppError>>,
    buf: Vec<u8>,
    order: String,
    written: Vec<u8>,
}

impl Script {
    fn new(syscall: Vec<Option<Vec<u8>>>, polls: Vec<usize>, shared: &[u8]) -> Self {
        Self::with_fails(syscall, polls, shared, None)
    }

    fn with_fails(
        syscall: Vec<Option<Vec<u8>>>,
        polls: Vec<usize>,
        shared: &[u8],
        fails_at: Option<usize>,
    ) -> Self {
        Self {
            shared: RefCell::new(shared.to_vec()),
            syscall: RefCell::new(syscall.into()),
            polls: RefCell::new(polls.into()),
            log: RefCell::new(Vec::new()),
            written: RefCell::new(Vec::new()),
            fails_at,
            termios_calls: Cell::new(0),
            decision: Decision::Struck,
            mode: Keymap::Insert,
            provider: RefCell::new(Some(Box::new(NoWords))),
        }
    }

    /// The decision this row runs on. The default is the strike bash measures with no trap
    /// registered; the silence is what `trap '' INT` measures (task #645).
    fn decided(mut self, decision: Decision) -> Self {
        self.decision = decision;
        self
    }

    /// The editing mode this prompt starts in (#775); the default is insert.
    fn starting(mut self, mode: Keymap) -> Self {
        self.mode = mode;
        self
    }

    /// The completion provider this prompt consults on Tab (#942); the
    /// default is the seam's null provider.
    fn providing(mut self, provider: Box<dyn Provider>) -> Self {
        self.provider = RefCell::new(Some(provider));
        self
    }

    /// No provider at all (#942): `run` hands the session the null
    /// provider, the shape a missing scripted provider takes.
    fn without_provider(mut self) -> Self {
        self.provider = RefCell::new(None);
        self
    }

    fn note(&self, entry: String) {
        self.log.borrow_mut().push(entry);
    }

    fn bytes(text: &[u8]) -> String {
        String::from_utf8_lossy(text).into_owned()
    }
}

/// One prompt, on the scripted world. The cap is never hit here, so every answer a row
/// reads is the session's own.
fn run(script: &Script, prompt: &[u8], prompt_width: usize, columns: u16) -> Obs {
    let mut read = || -> Result<Option<Vec<u8>>, Report<AppError>> {
        if !script.shared.borrow().is_empty() {
            script.note("read:shared".to_owned());
            return Ok(Some(core::mem::take(&mut *script.shared.borrow_mut())));
        }
        script.note("read:syscall".to_owned());
        Ok(script.syscall.borrow_mut().pop_front().unwrap_or(None))
    };
    let mut put_back = |tail: &[u8]| -> Result<(), Report<AppError>> {
        script.note(format!("put_back({})", Script::bytes(tail)));
        script.shared.borrow_mut().extend_from_slice(tail);
        Ok(())
    };
    let mut write = |bytes: &[u8]| -> Result<(), Report<AppError>> {
        script.note(format!("write({})", Script::bytes(bytes)));
        script.written.borrow_mut().extend_from_slice(bytes);
        Ok(())
    };
    let mut termios = |op: TermiosOp| -> Result<(), Report<AppError>> {
        let call = script.termios_calls.get();
        script.termios_calls.set(call + 1);
        script.note(match op {
            TermiosOp::Save => "save".to_owned(),
            TermiosOp::Enter => "enter".to_owned(),
            TermiosOp::Restore => "restore".to_owned(),
        });
        if script.fails_at == Some(call) {
            return Err(Report::new(AppError::TerminalMode));
        }
        Ok(())
    };
    let mut poll = || -> Result<usize, Report<AppError>> {
        script.note("poll".to_owned());
        Ok(script.polls.borrow_mut().pop_front().unwrap_or(0))
    };
    let mut interrupt = |decision: Decision| -> Result<(), Report<AppError>> {
        script.note(format!("policy({decision:?})"));
        Ok(())
    };
    let mut set_mode = |mode: Keymap| -> Result<(), Report<AppError>> {
        script.note(format!("mode({mode:?})"));
        Ok(())
    };
    let mut buf = Vec::new();
    let seams = Seams {
        read: &mut read,
        put_back: &mut put_back,
        write: &mut write,
        termios: &mut termios,
        poll: &mut poll,
        interrupt: &mut interrupt,
        columns,
        history: Vec::new(),
        provider: script
            .provider
            .borrow_mut()
            .take()
            .unwrap_or_else(|| Box::new(NoWords)),
        decision: script.decision,
        mode: script.mode,
        set_mode: &mut set_mode,
    };
    let result = super::read_line(prompt.to_vec(), prompt_width, &mut buf, usize::MAX, seams);
    Obs {
        result,
        buf,
        order: script.log.borrow().join(","),
        written: core::mem::take(&mut *script.written.borrow_mut()),
    }
}

/// The row the plan calls the point of the task: raw mode is the prompt's, entered before
/// the first key is read and written back before the line is handed on.
#[test]
fn raw_mode_is_entered_at_prompt_start_and_restored_on_accept() {
    let script = Script::new(vec![Some(b"a\r".to_vec())], vec![], b"");
    let obs = run(&script, b"$ ", 2, 80);
    assert_eq!(
        obs.order,
        "save,enter,write($ ),read:syscall,write(a),write(\n),restore,put_back(),put_back()"
    );
    assert_eq!(obs.buf, b"a");
    assert!(obs.result.unwrap());
}

/// The prompt is on the screen before the first key is asked for — the editor's draw for
/// an empty buffer is byte for byte what the canonical path writes, so the order is the
/// only difference, and the only one a human at the terminal would notice.
#[test]
fn the_prompt_is_drawn_before_the_first_key() {
    let script = Script::new(vec![Some(b"a\r".to_vec())], vec![], b"");
    let obs = run(&script, b"$ ", 2, 80);
    assert!(obs.order.starts_with("save,enter,write($ ),read:syscall"));
}

/// The accept newline is the **session's** byte, and it goes out while raw mode still
/// owns the screen; the terminal's `ONLCR` renders it as CRLF, which is what the kernel
/// used to produce, so the wire is unchanged. The restore follows the newline, never
/// precedes it.
#[test]
fn the_accept_newline_is_the_sessions() {
    let script = Script::new(vec![Some(b"a\r".to_vec())], vec![], b"");
    let obs = run(&script, b"$ ", 2, 80);
    assert!(obs.order.contains("write(a),write(\n),restore"));
    assert_eq!(obs.written, b"$ a\n");
}

/// Every exit writes the snapshot back: the accept, and the end of input — the only EOF
/// raw mode leaves, since the kernel no longer generates one. The degrade is the one exit
/// that does not, because it took nothing.
#[test]
fn the_restore_happens_on_every_exit() {
    let accept = Script::new(vec![Some(b"a\r".to_vec())], vec![], b"");
    assert_eq!(
        run(&accept, b"", 0, 80).order,
        "save,enter,write(),read:syscall,write(a),write(\n),restore,put_back(),put_back()"
    );
    let eof = Script::new(vec![None], vec![], b"");
    let obs = run(&eof, b"", 0, 80);
    assert_eq!(
        obs.order,
        "save,enter,write(),read:syscall,restore,put_back()"
    );
    assert!(!obs.result.unwrap());
    let degrade = Script::with_fails(vec![None], vec![], b"", Some(0));
    assert_eq!(run(&degrade, b"", 0, 80).order, "save,write(),read:syscall");
}

/// Ctrl+`D` at the **empty** prompt: the byte is a key now (raw mode took the kernel's
/// EOF away), and on an empty line the map binds it to this exit — the restore first, then
/// the answer `read_line` runs its `ignoreeof` rule on. It is the road the pty harnesses
/// take when they "close stdin": `script` delivers its own stdin EOF to the child as this
/// byte, not as a read of 0, so without this binding a tty prompt never sees end of input.
#[test]
fn ctrl_d_on_an_empty_line_is_the_sessions_eof() {
    let script = Script::new(vec![Some(vec![0x04])], vec![], b"");
    let obs = run(&script, b"$ ", 2, 80);
    // The two put-backs are the two places bytes can rest at a yield point — the decoder's
    // pending, then the chunk's remainder past the key — and both are empty here because
    // the key used the whole byte. The same pair the accept rows pin.
    assert_eq!(
        obs.order,
        "save,enter,write($ ),read:syscall,restore,put_back(),put_back()"
    );
    assert!(!obs.result.unwrap());
    assert!(
        obs.buf.is_empty(),
        "nothing was typed, so the line is nothing"
    );
}

/// Ctrl+`D` on a line **with text** stays the map's no-op until #645 binds
/// `delete-char-or-eof`: the loop keeps sourcing, and the EOF this row ends on is the
/// plain end-of-input one, in the same order the row above pins.
#[test]
fn ctrl_d_on_a_line_with_text_is_still_a_noop() {
    let script = Script::new(vec![Some(b"a\x04".to_vec()), None], vec![], b"");
    let obs = run(&script, b"$ ", 2, 80);
    assert_eq!(
        obs.order,
        "save,enter,write($ ),read:syscall,write(a),read:syscall,restore,put_back()"
    );
    assert!(!obs.result.unwrap());
    assert!(obs.buf.is_empty(), "a key that does nothing joins no line");
}

/// Rule two of task #630, across an accept in the middle of a chunk: what the line did
/// not take is back in the shared buffer, for whoever reads next.
#[test]
fn what_a_line_did_not_take_goes_back() {
    let script = Script::new(vec![Some(b"ok\rrest".to_vec())], vec![], b"");
    let obs = run(&script, b"", 0, 80);
    assert_eq!(obs.buf, b"ok");
    assert!(
        obs.order.ends_with(",put_back(rest)"),
        "the order was {order}",
        order = obs.order
    );
}

/// The feed is one byte at a time so the putback stays bytes: the accept lands before a
/// multi-byte codepoint, and what goes back is that codepoint's **bytes** — a feed that
/// took the whole chunk at once would have decoded past the accept and lost them.
#[test]
fn nothing_rests_in_the_reader_or_the_decoder_at_a_yield_point() {
    let script = Script::new(vec![Some(vec![b'a', b'\r', 0xc3, 0xa9])], vec![], b"");
    let obs = run(&script, b"", 0, 80);
    assert_eq!(obs.buf, b"a");
    assert!(obs.order.ends_with(",put_back(\u{e9})"));
}

/// Rule one, from the session's side: the shared buffer answers and no syscall is asked.
/// The rule is the `LineReader`'s (task #630) and the harness models it, so what this row
/// can pin is the session going through it.
#[test]
fn the_shared_buffer_answers_before_any_syscall() {
    let script = Script::new(vec![], vec![], b"hi\r");
    let obs = run(&script, b"", 0, 80);
    assert_eq!(
        obs.order,
        "save,enter,write(),read:shared,write(h),write(i),write(\n),restore,put_back(),put_back()"
    );
    assert_eq!(obs.buf, b"hi");
}

/// The poll is asked only at the decoder's undecided moment, and its answer decides:
/// nothing is ready, so the lone `ESC` is decided from the bytes at hand and the loop
/// moves to the next read. The `ESC` is the mode key (#775): the write-back lands
/// before the put-back, and the prompt keeps sourcing — a mode change ends nothing.
#[test]
fn a_lone_escape_is_decided_when_the_poll_says_nothing_is_ready() {
    let script = Script::new(vec![Some(vec![0x1b]), None], vec![0], b"");
    let obs = run(&script, b"", 0, 80);
    assert_eq!(
        obs.order,
        "save,enter,write(),read:syscall,poll,mode(Normal),put_back(),read:syscall,restore,put_back()"
    );
    assert!(!obs.result.unwrap());
}

/// A prompt started in normal mode (#775): letters insert nothing until `i` enters
/// insert, and the `i` write-back lands before the accept's newline.
#[test]
fn a_prompt_started_in_normal_keeps_letters_noop_until_i() {
    let script = Script::new(
        vec![Some(b"x".to_vec()), Some(b"i\r".to_vec())],
        vec![],
        b"",
    )
    .starting(Keymap::Normal);
    let obs = run(&script, b"$ ", 2, 80);
    assert_eq!(
        obs.order,
        "save,enter,write($ ),read:syscall,read:syscall,mode(Insert),write(\n),restore,put_back(),put_back()"
    );
    assert!(obs.buf.is_empty(), "no letter joined the line");
    assert!(obs.result.unwrap());
}

/// `ESC` in normal mode writes no second mode (#775): the editor reports no change,
/// so the order is the lone-`ESC` one without the write-back.
#[test]
fn escape_in_normal_writes_no_second_mode() {
    let script = Script::new(vec![Some(vec![0x1b]), None], vec![0], b"").starting(Keymap::Normal);
    let obs = run(&script, b"", 0, 80);
    assert_eq!(
        obs.order,
        "save,enter,write(),read:syscall,poll,put_back(),read:syscall,restore,put_back()"
    );
    assert!(!obs.result.unwrap());
}

/// The other answer: something is ready, so the decoder decides nothing on its own and
/// the next read is asked — and the escape split across two reads completes there.
#[test]
fn an_unterminated_escape_waits_for_the_next_read() {
    let script = Script::new(vec![Some(vec![0x1b]), Some(b"[A\r".to_vec())], vec![1], b"");
    let obs = run(&script, b"", 0, 80);
    assert_eq!(
        obs.order,
        "save,enter,write(),read:syscall,poll,read:syscall,write(\n),restore,put_back(),put_back()"
    );
    assert!(obs.result.unwrap());
    assert_eq!(obs.buf, b"");
}

/// The byte-rule half of the promise between the layers: a truncated lead byte at the end
/// of a read is undecided, the poll answers READY and the bytes stay in the machine, and
/// the next read's first byte completes the codepoint — its echo lands — and the accept
/// that follows ends the prompt (the escape half is pinned by
/// `an_unterminated_escape_waits_for_the_next_read`; LESSONS: "The prompt session feeds the
/// decoder one byte at a time, so the putback stays bytes (task #643)").
#[test]
fn a_split_codepoint_completed_after_the_poll_s_yes_ends_the_prompt() {
    let script = Script::new(
        vec![Some(vec![b'a', 0xC3]), Some(vec![0xA9, b'\r'])],
        vec![1],
        b"",
    );
    let obs = run(&script, b"", 0, 80);
    assert_eq!(
        obs.order,
        "save,enter,write(),read:syscall,write(a),poll,read:syscall,write(é),write(\n),restore,put_back(),put_back()"
    );
    assert_eq!(obs.buf, b"a\xc3\xa9");
    assert!(obs.result.unwrap());
}

/// A zero column count is the measured 80 (the editor's rule, measured against bash): the
/// same input lays out identically at 0 and at 80, and differently where the line wraps.
#[test]
fn a_zero_column_count_is_the_measured_eighty() {
    let input = vec![Some(b"abcd\x7f\r".to_vec())];
    let at_zero = run(&Script::new(input.clone(), vec![], b""), b"", 0, 0);
    let at_eighty = run(&Script::new(input.clone(), vec![], b""), b"", 0, 80);
    let at_four = run(&Script::new(input, vec![], b""), b"", 0, 4);
    assert_eq!(at_zero.written, at_eighty.written);
    assert_ne!(at_zero.written, at_four.written);
}

/// The degrade: the termios question answers a failure — stdin was re-pointed under the
/// cached interactive flag — and the canonical path is that case: no raw mode, no redraw,
/// the prompt's bytes as they are, and nothing to restore.
#[test]
fn a_termios_read_failure_degrades_to_the_canonical_path() {
    let script = Script::with_fails(vec![Some(b"ls -l\n".to_vec())], vec![], b"", Some(0));
    let obs = run(&script, b"$ ", 2, 80);
    assert_eq!(obs.order, "save,write($ ),read:syscall,put_back()");
    assert_eq!(obs.buf, b"ls -l");
    assert!(obs.result.unwrap());
}

/// A restore failure is reported, with the variant the plan asked for: the mode is the
/// terminal's and the shell cannot fix it. The line is not delivered — the report is the
/// answer.
#[test]
fn a_restore_failure_is_reported() {
    let script = Script::with_fails(vec![Some(b"a\r".to_vec())], vec![], b"", Some(2));
    let obs = run(&script, b"$ ", 2, 80);
    assert_eq!(
        obs.order,
        "save,enter,write($ ),read:syscall,write(a),write(\n),restore"
    );
    assert!(matches!(
        obs.result.unwrap_err().current_context(),
        AppError::TerminalMode
    ));
}

/// Ctrl+`C`, the decision struck (no trap registered — bash measures caret, newline and `$?` 130,
/// measured on this host 2026-11-25): the caret and the newline go out **while raw mode still owns
/// the screen** (the accept newline's shape, and the reason the editor answers only a flag), then
/// the restore, then the policy — never a trap child before the restore (LESSONS: "A prompt session
/// owns raw mode, the echo and the poll — every exit restores (task #643)"). The prompt is over and
/// the line it hands on is **empty**: the typed `a` is abandoned, so the caller prompts again
/// (bash's measured answer, and the pty rows in `safe/fdshell/tests/repl.rs` pin the whole path).
#[test]
fn ctrl_c_ends_the_prompt_when_the_policy_answers_struck() {
    let script = Script::new(vec![Some(b"a\x03".to_vec())], vec![], b"");
    let obs = run(&script, b"$ ", 2, 80);
    assert_eq!(
        obs.order,
        "save,enter,write($ ),read:syscall,write(a),write(^C\n),restore,policy(Struck),put_back()"
    );
    assert!(obs.result.unwrap(), "the caller is asked to prompt again");
    assert!(obs.buf.is_empty(), "the typed text is abandoned");
}

/// The same key with `trap '' INT` registered: bash measures **nothing at all** — no caret, no
/// newline — and the line continues (measured 2026-11-25). The key is bound, so it adds no byte, and
/// the policy is not asked; the row ends on the plain end-of-input read, in the order the row
/// `ctrl_d_on_a_line_with_text_is_still_a_noop` pins for a key that does nothing.
#[test]
fn ctrl_c_is_silent_when_the_policy_answers_silence() {
    let script =
        Script::new(vec![Some(b"a\x03".to_vec()), None], vec![], b"").decided(Decision::Silent);
    let obs = run(&script, b"$ ", 2, 80);
    assert_eq!(
        obs.order,
        "save,enter,write($ ),read:syscall,write(a),read:syscall,restore,put_back()"
    );
    assert!(!obs.result.unwrap(), "the row ends at end of input");
    assert!(
        obs.buf.is_empty(),
        "a key answered with silence joins no line"
    );
}

/// A bound key decided **behind a pending lead**: the feed pushes one byte at a time, the lone `ESC`
/// stays pending, the next byte makes the decoder decide both at once — its own default (the `ESC`
/// is the map's `Unbound`, so the byte rule's insert, and the editor's echo is that byte) and the
/// bound Ctrl+`C`. So the interrupt's flag arm is reached from a decision that is not the first key
/// of the feed, and the rule runs in its own order. The plan's §5.2 row 3 asked for the `finish()`
/// moment; that moment answers only the map's `Unbound` keys (the `ESC`'s byte-rule insert — the
/// write above is it), and those produce no bytes, so the proofs in `poll.rs` and `eof.rs` stay
/// true and this row is the pin for the arm.
#[test]
fn a_bound_key_after_a_pending_lead_ends_the_prompt() {
    let script = Script::new(vec![Some(vec![0x1b, 0x03])], vec![0], b"");
    let obs = run(&script, b"$ ", 2, 80);
    assert_eq!(
        obs.order,
        "save,enter,write($ ),read:syscall,write(\u{1b}),write(^C\n),restore,policy(Struck),put_back()"
    );
    assert!(obs.result.unwrap(), "the caller is asked to prompt again");
    assert!(
        obs.buf.is_empty(),
        "the line is abandoned, as the row above pins"
    );
}

/// Ctrl+`L` is the editor's own answer (the clear primitives and the full repaint it already knew
/// how to write), and its bytes reach the screen through the session's write seam; the restore is
/// the accept's, at the end, as always. Bash's measured layout for this key — clear, then prompt,
/// buffer and cursor, the buffer kept — is in `safe/fdshell/tests/repl.rs`; the byte streams are
/// fdshell's (the editor's rows pin them exactly).
#[test]
fn ctrl_l_bytes_reach_the_wire_through_the_write_seam() {
    let script = Script::new(vec![Some(b"a\x0c\r".to_vec())], vec![], b"");
    let obs = run(&script, b"$ ", 2, 80);
    assert!(
        obs.order
            .starts_with("save,enter,write($ ),read:syscall,write(a),write("),
        "the order was {}",
        obs.order
    );
    assert!(
        obs.order
            .ends_with(",write(\n),restore,put_back(),put_back()"),
        "the order was {}",
        obs.order
    );
    assert!(
        obs.written
            .windows(7)
            .any(|w| w == b"\x1b[H\x1b[2J".as_slice()),
        "the clear is on the wire: {:?}",
        obs.written
    );
    assert_eq!(obs.buf, b"a", "the buffer is kept, as bash measures");
    assert!(obs.result.unwrap());
}

/// The provider `Seams` carries reaches the editor (task #942): a Tab on
/// the word `al` inserts the stub's one candidate, append character
/// included, and the line the accept hands on is the completed one — the
/// session borrows no state to make it happen.
#[test]
fn a_seams_provider_inserts_its_candidate_on_tab() {
    let script =
        Script::new(vec![Some(b"a l\t\r".to_vec())], vec![], b"").providing(Box::new(OneCandidate));
    let obs = run(&script, b"$ ", 2, 80);
    assert_eq!(obs.buf, b"a alpha ");
    assert!(obs.result.unwrap());
}

/// A missing provider degrades to the null one (task #942): a Tab on
/// a word adds no byte, and the line the accept hands on is the typed one.
#[test]
fn a_missing_provider_degrades_to_the_null_one_on_tab() {
    let script = Script::new(vec![Some(b"a l\t\r".to_vec())], vec![], b"").without_provider();
    let obs = run(&script, b"$ ", 2, 80);
    assert_eq!(obs.buf, b"a l");
    assert!(obs.result.unwrap());
}

/// Move fd 0 — the fd [`super::tty::poll_now`] polls — onto a fresh pipe: closing stdin
/// frees the number, and `pipe2` hands back the lowest free fd, so the read end lands on
/// fd 0. Sound under nextest's per-process isolation (AGENTS.md: each test is its own
/// process), and the rows allocate nothing that strains the 128 MB cap.
fn stdin_pipe() -> (LocalFd, LocalFd) {
    close(sys::IN.as_raw()).unwrap();
    let (rd, wr) = pipe2(0).unwrap();
    assert_eq!(rd.as_raw(), 0, "the freed fd is the pipe's read end");
    (rd, wr)
}

/// Rule 31's probe of the wrapper's own answer — the quiet side: a quiet pipe, nothing
/// pending, the poll answers 0. The old registry entry said no row at this layer could
/// reach the wrapper; relocating fd 0 inside the test's own process is what makes the
/// wrapper's answer observable without a tty. The pipe must outlive the poll — a closed
/// fd would answer through `POLLNVAL`, not the pipe.
#[test]
fn poll_now_answers_zero_when_stdin_holds_nothing() {
    let (_rd, _wr) = stdin_pipe();
    assert_eq!(
        super::tty::poll_now().unwrap(),
        0,
        "nothing written, nothing ready"
    );
}

/// The ready side of the pair: one byte written to the write end **before** the poll, so
/// the order is deterministic — no sleeps, no tty gate. The write's byte count is asserted
/// because it is the row's precondition, and the poll's answer is its rule.
#[test]
fn poll_now_answers_one_when_a_byte_sits_on_stdin() {
    let (_rd, wr) = stdin_pipe();
    wr.write_all(b"x").unwrap(); // the whole write lands on an empty pipe
    assert_eq!(
        super::tty::poll_now().unwrap(),
        1,
        "the pipe is the one ready source"
    );
}
