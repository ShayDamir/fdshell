use crate::capture::Capture;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

use alloc::{string::String, string::ToString, vec, vec::Vec};

use sys::ShortCStr;

use super::parse::{self, Fc};
use super::select;

fn word(text: &str) -> ShortCStr {
    ShortCStr::from_vec(text.as_bytes().to_vec()).unwrap()
}

fn list(lines: &[&str]) -> Vec<ShortCStr> {
    lines.iter().map(|line| word(line)).collect()
}

/// The grammar's rows, each measured against bash 5.3.20 on this host: the flags cluster
/// (`-lnr` is one word), `-e` takes the next word, and operands beyond two are ignored.
#[test]
fn the_grammar_reads_the_flags_and_operands() {
    let bare = parse::parse(&[]).unwrap();
    assert_eq!(
        bare,
        Fc {
            editor: None,
            listing: false,
            numbering: true,
            reverse: false,
            first: None,
            last: None,
        }
    );
    let clustered = parse::parse(&[word("-lnr")]).unwrap();
    assert!(clustered.listing && !clustered.numbering && clustered.reverse);
    let named = parse::parse(&[word("-e"), word("ed")]).unwrap();
    assert_eq!(named.editor, Some(word("ed")));
    let paired = parse::parse(&[word("2"), word("1")]).unwrap();
    assert_eq!(paired.first, Some(word("2")));
    assert_eq!(paired.last, Some(word("1")));
    let extra = parse::parse(&[word("-l"), word("1"), word("2"), word("3")]).unwrap();
    assert_eq!(extra.last, Some(word("2")), "a third operand is ignored");
}

/// The two rc-2 rows: an unknown letter is the invalid option and `-e` without a name is
/// `option requires an argument`, both printing the usage line.
#[test]
fn the_failures_carry_the_measured_messages() {
    assert_eq!(
        message(&[word("-x")]),
        "fc: '-x': invalid option fc: usage: fc [-e ename] [-lnr] [first] [last] or fc -s [pat=rep] [command]"
    );
    assert_eq!(
        message(&[word("-e")]),
        "fc: '-e': option requires an argument fc: usage: fc [-e ename] [-lnr] [first] [last] or fc -s [pat=rep] [command]"
    );
    assert_eq!(message(&[word("-s")]), "fc: no command found");
}

fn message(words: &[ShortCStr]) -> String {
    parse::parse(words)
        .unwrap_err()
        .current_context()
        .to_string()
}

/// The default selection, measured: the edit takes the entry the `fc` line itself sits above
/// (`len - 2`) and the listing takes the last 16 of them.
#[test]
fn the_defaults_take_the_newest_end() {
    let entries = list(&["a", "b", "c", "d", "e", "fc"]);
    let edit = parse::parse(&[]).unwrap();
    assert_eq!(select::select(&entries, &edit).unwrap(), vec![4]);
    let many: Vec<ShortCStr> = (0..40).map(|n| word(&n.to_string())).collect();
    let listing = parse::parse(&[word("-l")]).unwrap();
    let indices = select::select(&many, &listing).unwrap();
    assert_eq!(indices.len(), 16, "the last 16, measured");
    assert_eq!(indices.first(), Some(&(40 - 2 - 15)));
    assert_eq!(indices.last(), Some(&(40 - 2)));
}

/// A reversed pair walks newest first (measured: `fc 2 1` printed entry 2 then entry 1), and
/// `-r` reverses the listing.
#[test]
fn a_reversed_pair_walks_from_the_newest_end() {
    let entries = list(&["a", "b", "c", "fc"]);
    let reversed = parse::parse(&[word("2"), word("1")]).unwrap();
    assert_eq!(select::select(&entries, &reversed).unwrap(), vec![1, 0]);
    let flag = parse::parse(&[word("-r"), word("1"), word("2")]).unwrap();
    assert_eq!(select::select(&entries, &flag).unwrap(), vec![1, 0]);
}

/// Out of range clamps the way bash clamps it (POSIX): past either end a **first** operand
/// becomes the oldest entry and a **last** one the newest, and `0` names the newest entry
/// the command would edit. Every row here was measured on bash 5.3.20.
#[test]
fn an_out_of_range_specification_clamps() {
    let entries = list(&["a", "b", "c", "fc"]);
    let past = parse::parse(&[word("9")]).unwrap();
    assert_eq!(select::select(&entries, &past).unwrap(), vec![0]);
    let zero = parse::parse(&[word("0")]).unwrap();
    assert_eq!(select::select(&entries, &zero).unwrap(), vec![2]);
    let negative = parse::parse(&[word("-1")]).unwrap();
    assert_eq!(select::select(&entries, &negative).unwrap(), vec![2]);
    let string = parse::parse(&[word("zz")]).unwrap();
    assert!(
        select::select(&entries, &string).is_err(),
        "a string spec is not read here"
    );
}

/// The edit file's payload: the selected entries, one per line, newline-terminated.
#[test]
fn the_payload_holds_the_selection_one_entry_per_line() {
    let entries = list(&["a", "b", "c"]);
    assert_eq!(select::payload(&entries, &[0, 2]), b"a\nc\n".to_vec());
    assert_eq!(select::payload(&entries, &[7]), Vec::<u8>::new());
}

/// A specification whose index sits **at** `last_hist` clamps to the oldest entry, the way
/// bash clamps it (measured: `fc 2` on a two-entry list plus its own line edits entry 1).
#[test]
fn a_specification_at_the_edge_clamps_to_the_oldest_entry() {
    let entries = list(&["a", "b", "fc"]);
    let at_edge = parse::parse(&[word("2")]).unwrap();
    assert_eq!(select::select(&entries, &at_edge).unwrap(), vec![0]);
}

/// A bare `-` is an operand, not a flag (measured), and the capture is the command's own
/// rejection.
#[test]
fn a_lone_dash_is_an_operand_and_a_capture_is_rejected() {
    let parsed = parse::parse(&[word("-")]).unwrap();
    assert_eq!(parsed.first, Some(word("-")));
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().interactive = true;
    let capture = Capture {
        var: word("OUT"),
        tag: None,
        force: false,
        cap: None,
        set_at: sys::Position::new(1, 3),
    };
    let err = super::run_fc(b"fc %>out", &cmdline(&[], vec![capture]), &cell).unwrap_err();
    assert!(
        matches!(
            err.current_context(),
            crate::error::cmd::fc::FcError::CapturesNotSupported { .. }
        ),
        "the capture is the command's own: {err:?}"
    );
}

/// The edit file's path: `$TMPDIR`'s own directory, and `/tmp` when the name is unset or
/// empty (measured: bash's `MT_USETMPDIR` falls back the same way).
#[test]
fn the_edit_file_is_named_under_tmpdir() {
    let guard = testutil::scratch("fc-name");
    let cell = ForkCell::new(ShellState::new());
    named(&cell, guard.to_str().unwrap());
    let name = super::edit::open(b"", &cell).unwrap();
    assert!(
        name.starts_with(guard.to_str().unwrap().as_bytes()),
        "the name is the directory plus the unique tail: {name:?}"
    );
    named(&cell, "");
    let name = super::edit::open(b"", &cell).unwrap();
    assert!(
        name.starts_with(b"/tmp/fdshell-fc-"),
        "an empty name falls back to /tmp: {name:?}"
    );
    let _ = std::fs::remove_file(core::str::from_utf8(name.as_bytes().unwrap()).unwrap());
}

fn named(cell: &ForkCell<ShellState>, value: &str) {
    cell.borrow_mut()
        .unwrap()
        .set_var(word("TMPDIR"), sys::ImportedStr::shell(word(value)));
}

fn cmdline(args: &[&str], captures: Vec<Capture>) -> crate::parse::CommandLine {
    crate::parse::CommandLine {
        prefix: crate::parse::BuiltinPrefix::None,
        command: word("fc"),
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
