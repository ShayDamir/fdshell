use crate::capture::Capture;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

use alloc::format;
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
            crate::error::cmd::fc::FcError::CapturesNotSupported { command: "fc" }
        ),
        "the capture is the command's own, named: {err:?}"
    );
}

/// The edit file's path: `$TMPDIR`'s own directory, and `/tmp` when the name is unset or
/// empty (measured: bash's `MT_USETMPDIR` falls back the same way).
#[test]
fn the_edit_file_is_named_under_tmpdir() {
    let guard = testutil::scratch("fc-name");
    let cell = ForkCell::new(ShellState::new());
    named(&cell, guard.to_str().unwrap());
    let name = super::edit::open(b"", &cell).unwrap().name;
    assert!(
        name.starts_with(guard.to_str().unwrap().as_bytes()),
        "the name is the directory plus the random tail: {name:?}"
    );
    named(&cell, "");
    let name = super::edit::open(b"", &cell).unwrap().name;
    assert!(
        name.starts_with(b"/tmp/fdshell-fc-"),
        "an empty name falls back to /tmp: {name:?}"
    );
    let _ = std::fs::remove_file(core::str::from_utf8(name.as_bytes().unwrap()).unwrap());
}

/// The edit file's name is a `mkstemp`-style random tail (task #848): two consecutive
/// opens succeed with different names (the old pid+counter name made the second `EEXIST`),
/// each `{TMPDIR}/fdshell-fc-<8 hex>` at mode 0600, and a pre-created file at a predicted
/// old-style `fdshell-fc-<pid>-<n>` name no longer blocks the create.
#[test]
fn the_edit_file_name_is_random_and_exclusive() {
    use std::os::unix::fs::MetadataExt as _;
    let guard = testutil::scratch("fc-random");
    let cell = ForkCell::new(ShellState::new());
    named(&cell, guard.to_str().unwrap());
    let dir = guard.to_str().unwrap().to_string();
    let predicted = format!("{dir}/fdshell-fc-{}-1", std::process::id());
    std::fs::write(&predicted, b"stale").unwrap();
    let first = super::edit::open(b"first\n", &cell).unwrap();
    let second = super::edit::open(b"second\n", &cell).unwrap();
    assert_ne!(first.name, second.name, "each create draws a fresh tail");
    for temp in [&first, &second] {
        let bytes = temp.name.as_bytes().unwrap();
        let path = core::str::from_utf8(bytes).unwrap();
        assert!(
            path.starts_with(&format!("{dir}/fdshell-fc-")),
            "the random name sits under $TMPDIR: {path}"
        );
        let tail = path.strip_prefix(&format!("{dir}/fdshell-fc-")).unwrap();
        assert_eq!(tail.len(), 8, "four random bytes as hex: {tail}");
        assert!(
            tail.bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()),
            "lowercase hex only: {tail}"
        );
        assert_eq!(
            std::fs::metadata(path).unwrap().mode() & 0o777,
            0o600,
            "the create mode, as bash gives it"
        );
    }
    let _ = std::fs::remove_file(core::str::from_utf8(first.name.as_bytes().unwrap()).unwrap());
    let _ = std::fs::remove_file(core::str::from_utf8(second.name.as_bytes().unwrap()).unwrap());
    let _ = std::fs::remove_file(&predicted);
}

/// The re-read after the editor (task #848): in-place edits and write-and-rename edits
/// both pass, and the content comes from the validated fd. Bash 5.3.20 follows a swapped
/// name (measured); fdshell refuses a symlink, a directory, and a missing file with
/// `TempRead`, and a freshly created own regular file at the name passes via the owner
/// arm — the same-user ceiling, pinned here so the boundary is documented, not accidental.
#[test]
fn the_re_read_validates_the_file_the_editor_left() {
    let guard = testutil::scratch("fc-reread");
    let cell = ForkCell::new(ShellState::new());
    named(&cell, guard.to_str().unwrap());
    let path = |temp: &super::edit::Temp| {
        core::str::from_utf8(temp.name.as_bytes().unwrap())
            .unwrap()
            .to_string()
    };

    // In place: the same inode, appended to.
    let temp = super::edit::open(b"echo base\n", &cell).unwrap();
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(path(&temp))
        .unwrap();
    use std::io::Write as _;
    file.write_all(b"echo more\n").unwrap();
    drop(file);
    assert_eq!(
        super::edit::read(&temp).unwrap(),
        b"echo base\necho more\n".to_vec()
    );
    super::edit::unlink(&temp);

    // Write-and-rename: a new inode owned by us.
    let temp = super::edit::open(b"echo base\n", &cell).unwrap();
    std::fs::write(format!("{}.new", path(&temp)), b"echo renamed\n").unwrap();
    std::fs::rename(format!("{}.new", path(&temp)), path(&temp)).unwrap();
    assert_eq!(
        super::edit::read(&temp).unwrap(),
        b"echo renamed\n".to_vec()
    );
    super::edit::unlink(&temp);

    // A fresh own regular file at the name (the same-user swapper's shape).
    let temp = super::edit::open(b"echo base\n", &cell).unwrap();
    std::fs::remove_file(path(&temp)).unwrap();
    std::fs::write(path(&temp), b"echo fresh\n").unwrap();
    assert_eq!(super::edit::read(&temp).unwrap(), b"echo fresh\n".to_vec());
    super::edit::unlink(&temp);

    // A symlink: refused under O_NOFOLLOW.
    let temp = super::edit::open(b"echo base\n", &cell).unwrap();
    let marker = format!("{}/marker", guard.to_str().unwrap());
    std::fs::write(&marker, b"echo PWNED\n").unwrap();
    std::fs::remove_file(path(&temp)).unwrap();
    std::os::unix::fs::symlink(&marker, path(&temp)).unwrap();
    let err = super::edit::read(&temp).unwrap_err();
    assert!(
        matches!(
            err.current_context(),
            crate::error::cmd::fc::FcError::TempRead
        ),
        "a swapped-in symlink is refused: {err:?}"
    );
    super::edit::unlink(&temp);

    // A directory: refused, not a regular file.
    let temp = super::edit::open(b"echo base\n", &cell).unwrap();
    std::fs::remove_file(path(&temp)).unwrap();
    std::fs::create_dir(path(&temp)).unwrap();
    let err = super::edit::read(&temp).unwrap_err();
    assert!(
        matches!(
            err.current_context(),
            crate::error::cmd::fc::FcError::TempRead
        ),
        "a swapped-in directory is refused: {err:?}"
    );
    let _ = std::fs::remove_dir(path(&temp));

    // A missing file (the editor deleted it): refused.
    let temp = super::edit::open(b"echo base\n", &cell).unwrap();
    std::fs::remove_file(path(&temp)).unwrap();
    let err = super::edit::read(&temp).unwrap_err();
    assert!(
        matches!(
            err.current_context(),
            crate::error::cmd::fc::FcError::TempRead
        ),
        "a deleted edit file is refused: {err:?}"
    );
}

/// The editor's resolution, each precedence one measured row: `-e NAME` is ahead of both
/// names, `FCEDIT` ahead of `EDITOR`, and an empty name is the next one's turn — `vi` last.
#[test]
fn the_editor_resolution_reads_the_names_in_order() {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().interactive = true;
    set(&cell, "FCEDIT", "fcedit");
    set(&cell, "EDITOR", "editor");
    let bare = parse::parse(&[]).unwrap();
    assert_eq!(super::editor::name(&bare, &cell).unwrap(), word("fcedit"));
    let named = parse::parse(&[word("-e"), word("ed")]).unwrap();
    assert_eq!(
        super::editor::name(&named, &cell).unwrap(),
        word("ed"),
        "`-e` is ahead of both names"
    );
    set(&cell, "FCEDIT", "");
    assert_eq!(
        super::editor::name(&bare, &cell).unwrap(),
        word("editor"),
        "an empty `FCEDIT` is the next one's turn"
    );
    set(&cell, "EDITOR", "");
    assert_eq!(
        super::editor::name(&bare, &cell)
            .unwrap()
            .as_bytes()
            .unwrap(),
        b"vi",
        "both empty answers `vi`"
    );
}

/// An edited line whose designator finds nothing prints its message and the loop goes on:
/// the line after it runs and is recorded, and the failed line reaches neither the run nor
/// the list (measured: bash printed `bash: !zzq: event not found` and ran the next line). The
/// cell carries the interactive seed, so `histexpand` is on as it is on a terminal.
#[test]
fn a_line_whose_designator_finds_nothing_reports_and_the_loop_goes_on() {
    let guard = testutil::scratch("fc-designator");
    let cell = seeded(&guard);
    let temp = super::edit::open(b"echo !zzq\nkeep\n", &cell).unwrap();
    let ran = super::run::back(&temp, &cell).unwrap();
    super::edit::unlink(&temp);
    assert!(ran, "the line after the failed one ran");
    assert_eq!(
        entries(&cell),
        vec![b"keep".to_vec()],
        "the failed line is in neither the list nor the run"
    );
}

/// A leading empty line does not end the loop: the line after it still runs (the `continue`
/// arm, not a `break` — a payload of only empty lines is the other row).
#[test]
fn a_leading_empty_line_runs_the_line_after_it() {
    let guard = testutil::scratch("fc-leading-empty");
    let cell = seeded(&guard);
    let temp = super::edit::open(b"\nkeep\n", &cell).unwrap();
    let ran = super::run::back(&temp, &cell).unwrap();
    super::edit::unlink(&temp);
    assert!(ran, "the line after the empty one ran");
    assert_eq!(entries(&cell), vec![b"keep".to_vec()]);
}

/// An edit that leaves **nothing** to run answers `false`, which is the caller's rc 0: the
/// empty line's `continue` is the path this row reaches (measured: `false` then `fc` with an
/// editor that truncates the file answers rc 0, and fdshell used to answer the stale 1).
#[test]
fn an_empty_edit_runs_no_line_and_answers_false() {
    let guard = testutil::scratch("fc-empty");
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().interactive = true;
    named(&cell, guard.to_str().unwrap());
    let temp = super::edit::open(b"\n\n", &cell).unwrap();
    let ran = super::run::back(&temp, &cell).unwrap();
    super::edit::unlink(&temp);
    assert!(!ran, "an empty edit runs nothing");
    assert!(entries(&cell).is_empty(), "and records nothing");
}

fn entries(cell: &ForkCell<ShellState>) -> Vec<Vec<u8>> {
    crate::history::snapshot(cell)
        .iter()
        .map(|entry| entry.as_bytes().unwrap().to_vec())
        .collect()
}

fn set(cell: &ForkCell<ShellState>, name: &str, value: &str) {
    cell.borrow_mut()
        .unwrap()
        .set_var(word(name), sys::ImportedStr::shell(word(value)));
}

/// A cell with the interactive seed (the `histexpand` gate and `$TMPDIR`'s scratch dir), which
/// is the shape `fc`'s own rows run in.
fn seeded(guard: &testutil::Scratch) -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().interactive = true;
    cell.borrow_mut().unwrap().options |= crate::options::HISTEXPAND;
    named(&cell, guard.to_str().unwrap());
    cell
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
