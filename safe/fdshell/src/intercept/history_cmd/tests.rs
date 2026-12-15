use crate::capture::Capture;
use crate::error::cmd::history::HistoryError;
use crate::parse::{BuiltinPrefix, CommandLine};
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

use alloc::{format, string::String, string::ToString, vec, vec::Vec};

use sys::ShortCStr;

use super::display;
use super::parse::{self, Action, Kind};

fn word(text: &str) -> ShortCStr {
    ShortCStr::from_vec(text.as_bytes().to_vec()).unwrap()
}

/// The grammar's rows, each one measured against bash 5.3.20 on this host: a bare `history`
/// lists all of it, `history n` the last `n`, and each flag is its own action.
#[test]
fn the_grammar_reads_the_flags() {
    assert_eq!(parse::parse(&[]).unwrap(), Action::List(None));
    assert_eq!(parse::parse(&[word("3")]).unwrap(), Action::List(Some(3)));
    assert_eq!(parse::parse(&[word("-c")]).unwrap(), Action::Clear);
    assert_eq!(
        parse::parse(&[word("-d"), word("2")]).unwrap(),
        Action::Delete { start: 2, end: 2 }
    );
    assert_eq!(
        parse::parse(&[word("-d"), word("2-3")]).unwrap(),
        Action::Delete { start: 2, end: 3 }
    );
    assert_eq!(
        parse::parse(&[word("-d"), word("-1")]).unwrap(),
        Action::Delete { start: -1, end: -1 }
    );
    assert_eq!(
        parse::parse(&[word("-s"), word("a"), word("b")]).unwrap(),
        Action::Push(vec![word("a"), word("b")])
    );
    assert_eq!(
        parse::parse(&[word("-a"), word("f")]).unwrap(),
        Action::File {
            kind: Kind::Append,
            path: Some(word("f"))
        }
    );
    assert_eq!(
        parse::parse(&[word("-w")]).unwrap(),
        Action::File {
            kind: Kind::Write,
            path: None
        }
    );
}

/// The rows bash names, each pinned by its own message: two of `-anrw` is the exclusivity
/// error, an unknown letter is the invalid option, a missing `-d` operand is
/// `option requires an argument`, a count after a flag is `too many arguments`, and the two
/// number failures name the word as typed.
#[test]
fn the_failures_carry_the_measured_messages() {
    assert_eq!(
        message(&[word("-an")]),
        "history: cannot use more than one of -anrw"
    );
    assert_eq!(
        message(&[word("-x")]),
        "history: '-x': invalid option history: usage: history [-c] [-d offset] [n] or history -anrw [filename] or history -ps arg [arg...]"
    );
    assert_eq!(
        message(&[word("-d")]),
        "history: '-d': option requires an argument history: usage: history [-c] [-d offset] [n] or history -anrw [filename] or history -ps arg [arg...]"
    );
    assert_eq!(
        message(&[word("2"), word("-c")]),
        "history: too many arguments"
    );
    assert_eq!(
        message(&[word("abc")]),
        "history: 'abc': numeric argument required"
    );
    assert_eq!(
        message(&[word("-d"), word("abc")]),
        "history: 'abc': invalid number"
    );
}

/// The failure's own message, which is what the user reads.
fn message(words: &[ShortCStr]) -> String {
    parse::parse(words)
        .unwrap_err()
        .current_context()
        .to_string()
}

/// The line's shape, measured: `%5d` right-aligned, two spaces, the entry's bytes. A
/// non-UTF-8 entry stays byte-exact (STYLE §6.7), so the row is built from raw bytes.
#[test]
fn the_line_is_the_measured_shape() {
    let line = display::line(1, &word("echo one")).unwrap();
    assert_eq!(line, b"    1  echo one\n".to_vec());
    let wide = display::line(12345, &word("x")).unwrap();
    assert_eq!(wide, b"12345  x\n".to_vec());
    let raw = ShortCStr::from_vec(vec![b'e', b'x', 0xff]).unwrap();
    assert_eq!(display::line(1, &raw).unwrap(), b"    1  ex\xFF\n".to_vec());
}

/// `history n` prints the **last** `n` entries with their own numbers, and a count past the
/// list's length prints all of them (both measured).
#[test]
fn the_listing_takes_the_newest_end() {
    let list = [word("a"), word("b"), word("c")];
    let last_two = display::listing(&list, Some(2)).unwrap();
    assert_eq!(
        last_two,
        vec![b"    2  b\n".to_vec(), b"    3  c\n".to_vec()]
    );
    let all = display::listing(&list, Some(9)).unwrap();
    assert_eq!(all.len(), 3, "a count past the list is every entry");
    assert_eq!(display::listing(&[], None).unwrap(), Vec::<Vec<u8>>::new());
}

/// The command's own rows, driven through the handler: the capture is rejected, `-d N`
/// removes the entry with that displayed number and `-d -N` counts back from the end, and
/// `0` or a position past the end is the out-of-range message **naming the position**.
#[test]
fn the_handler_walks_the_delete_and_rejects_a_capture() {
    let cell = seeded(&["a", "b", "c"]);
    let action = parse::parse(&[word("-d"), word("2")]).unwrap();
    assert_eq!(action, Action::Delete { start: 2, end: 2 }, "the grammar");
    run(&["-d", "2"], &cell).unwrap();
    assert_eq!(entries(&cell), vec![b"a".to_vec(), b"c".to_vec()]);
    let other = seeded(&["a", "b", "c"]);
    run(&["-d", "-1"], &other).unwrap();
    assert_eq!(entries(&other), vec![b"a".to_vec(), b"b".to_vec()]);
    for (args, pos) in [(vec!["-d", "0"], "0"), (vec!["-d", "4"], "4")] {
        let failed = seeded(&["a", "b", "c"]);
        let err = run(&args, &failed).unwrap_err();
        assert_eq!(
            err.current_context().to_string(),
            format!("history: '{pos}': history position out of range")
        );
        assert_eq!(entries(&failed).len(), 3, "nothing was removed");
    }
}

/// The capture is the command's own rejection, and a bare `-` is a count word, not a flag
/// (measured: `history -` is `numeric argument required`).
#[test]
fn a_capture_is_rejected_and_a_lone_dash_is_a_word() {
    let cell = seeded(&["a"]);
    let err = run_with_capture(&cell).unwrap_err();
    assert!(
        matches!(
            err.current_context(),
            crate::error::cmd::history::HistoryError::CapturesNotSupported { .. }
        ),
        "the capture is the command's own: {err:?}"
    );
    assert_eq!(entries(&cell), vec![b"a".to_vec()], "nothing ran");
    assert!(matches!(
        parse::parse(&[word("-"), word("1")])
            .unwrap_err()
            .current_context(),
        crate::error::cmd::history::HistoryError::NotANumber { .. }
    ));
}

/// A second count word is bash's `too many arguments` (measured: `history 2 -c` reports it
/// and runs nothing).
#[test]
fn a_second_count_word_is_too_many() {
    assert_eq!(
        message(&[word("1"), word("2")]),
        "history: too many arguments"
    );
}

fn seeded(lines: &[&str]) -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().interactive = true;
    for line in lines {
        crate::history::record(&cell, &input(line));
    }
    cell
}

fn input(text: &str) -> sys::ScriptText {
    sys::ScriptText::new(word(text), sys::Position::new(1, 1), sys::Origin::Stdin)
}

fn entries(cell: &ForkCell<ShellState>) -> Vec<Vec<u8>> {
    crate::history::snapshot(cell)
        .iter()
        .map(|entry| entry.as_bytes().unwrap().to_vec())
        .collect()
}

/// The command line the handler takes: its words and, for the capture row, its capture.
fn cmdline(args: &[&str], captures: Vec<Capture>) -> CommandLine {
    CommandLine {
        prefix: BuiltinPrefix::None,
        command: word("history"),
        command_mask: vec![],
        command_span: vec![],
        command_quoted: false,
        env_assigns: vec![],
        args: args.iter().map(|arg| word(arg)).collect(),
        args_mask: vec![vec![]; args.len()],
        args_span: vec![vec![]; args.len()],
        args_quoted: vec![false; args.len()],
        captures,
        redirects: vec![],
        pidvar: None,
        bg_force: false,
    }
}

fn run(
    args: &[&str],
    cell: &ForkCell<ShellState>,
) -> Result<(), error_stack::Report<HistoryError>> {
    super::run_history(b"history", &cmdline(args, vec![]), cell).map(|_| ())
}

fn run_with_capture(cell: &ForkCell<ShellState>) -> Result<(), error_stack::Report<HistoryError>> {
    let capture = Capture {
        var: word("OUT"),
        tag: None,
        force: false,
        cap: None,
        set_at: sys::Position::new(1, 8),
    };
    super::run_history(b"history %>out", &cmdline(&[], vec![capture]), cell).map(|_| ())
}
