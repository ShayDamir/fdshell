#![allow(clippy::unwrap_used)]
use super::file::read_to_end;
use super::run_source;
use crate::error::cmd::CmdError;
use crate::intercept::try_intercept;
use crate::loop_control::LoopControl;
use crate::mask::MaskBit;
use crate::parse::{BuiltinPrefix, CommandLine};
use crate::state::ShellState;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

fn make_cmdline(command: &[u8], args: &[&str]) -> CommandLine {
    let args_vec: Vec<ShortCStr> = args
        .iter()
        .map(|s| ShortCStr::from_vec(s.as_bytes().to_vec()).unwrap())
        .collect();
    CommandLine {
        prefix: BuiltinPrefix::None,
        command: ShortCStr::from_vec(command.to_vec()).unwrap(),
        command_mask: vec![],
        command_span: vec![],
        command_quoted: false,
        env_assigns: vec![],
        args: args_vec,
        args_mask: vec![vec![]; args.len()],
        args_span: vec![vec![]; args.len()],
        args_quoted: vec![false; args.len()],
        captures: vec![],
        redirects: vec![],
        pidvar: None,
        bg_force: false,
    }
}

fn make_cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

fn text(bytes: &[u8]) -> sys::ScriptText {
    sys::ScriptText::new(
        ShortCStr::from_vec(bytes.to_vec()).unwrap(),
        sys::Position::new(1, 1),
        sys::Origin::Shell,
    )
}

/// A file **inside** a guarded scratch dir: the dir's `Drop` owns the file on
/// every path, panic included, so the file cannot outlive the test (LESSONS:
/// "pid + counter is collision-free only if").
struct TempFile(testutil::Scratch);

impl TempFile {
    fn new(name: &str, content: &[u8]) -> (Self, String) {
        let dir = testutil::scratch(&format!("source-{name}"));
        let path = dir.join(format!("{name}.sh"));
        std::fs::write(&path, content).unwrap();
        (Self(dir), path.to_str().unwrap().to_string())
    }
}

fn get_string(cell: &ForkCell<ShellState>, name: &ShortCStr) -> Vec<u8> {
    let state = cell.borrow().unwrap();
    state
        .strings
        .get(name)
        .unwrap()
        .value
        .as_bytes()
        .unwrap()
        .to_vec()
}

#[test]
fn run_source_missing_file_argument_fails() {
    let cell = make_cell();
    let e = run_source(
        b"source",
        &make_cmdline(b"source", &[]),
        &text(b"source"),
        &cell,
    )
    .unwrap_err();
    assert!(matches!(e.current_context(), CmdError::SourceNoFile));
}

#[test]
fn run_source_missing_file_fails() {
    let cell = make_cell();
    let cmdline = make_cmdline(b"source", &["/nonexistent-source-test-xxxxxxxx"]);
    let e = run_source(b"source f", &cmdline, &text(b"source f"), &cell).unwrap_err();
    assert!(matches!(e.current_context(), CmdError::SourceOpen));
}

#[test]
fn run_source_directory_fails_on_read() {
    let cell = make_cell();
    let cmdline = make_cmdline(b"source", &["/tmp"]);
    let e = run_source(b"source f", &cmdline, &text(b"source f"), &cell).unwrap_err();
    assert!(matches!(e.current_context(), CmdError::SourceRead));
}

#[test]
fn run_source_nul_byte_content_fails() {
    let (_tmp, path) = TempFile::new("nul", b"A=1\x00B=2\n");
    let cell = make_cell();
    let cmdline = make_cmdline(b"source", &[&path]);
    let e = run_source(b"source f", &cmdline, &text(b"source f"), &cell).unwrap_err();
    assert!(matches!(e.current_context(), CmdError::SourceNul));
}

#[test]
fn run_source_with_captures_fails() {
    let (_tmp, path) = TempFile::new("captures", b"A=1\n");
    let mut cmdline = make_cmdline(b"source", &[&path]);
    cmdline.captures = vec![crate::capture::Capture {
        var: c"fd".into(),
        tag: None,
        force: false,
        cap: None,
        set_at: sys::Position::new(1, 1),
    }];
    let cell = make_cell();
    assert!(run_source(b"source f", &cmdline, &text(b"source f"), &cell).is_err());
}

#[test]
fn run_source_with_builtin_prefix_fails() {
    let (_tmp, path) = TempFile::new("builtin", b"A=1\n");
    let mut cmdline = make_cmdline(b"source", &[&path]);
    cmdline.prefix = BuiltinPrefix::Builtin;
    let cell = make_cell();
    assert!(
        run_source(
            b"builtin source f",
            &cmdline,
            &text(b"builtin source f"),
            &cell
        )
        .is_err()
    );
}

#[test]
fn run_source_executes_in_current_shell() {
    let (_tmp, path) = TempFile::new("assign", b"A=hello\n");
    let cell = make_cell();
    let cmdline = make_cmdline(b"source", &[&path]);
    let control = run_source(b"source f", &cmdline, &text(b"source f"), &cell).unwrap();
    assert!(control.0.is_none());
    assert_eq!(get_string(&cell, &c"A".into()), b"hello".to_vec());
}

#[test]
fn run_source_extras_become_positional_parameters() {
    let (_tmp, path) = TempFile::new("pos", b"A=$1\nB=$2\n");
    let cell = make_cell();
    let cmdline = make_cmdline(b"source", &[&path, "x", "y"]);
    let control = run_source(b"source f x y", &cmdline, &text(b"source f x y"), &cell).unwrap();
    assert!(control.0.is_none());
    assert_eq!(get_string(&cell, &c"A".into()), b"x".to_vec());
    assert_eq!(get_string(&cell, &c"B".into()), b"y".to_vec());
}

#[test]
fn run_source_restores_positional_parameters() {
    let (_tmp, path) = TempFile::new("restore", b"A=1\n");
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state
            .positional
            .push_back(sys::ImportedStr::shell(c"old".into()));
    }
    let cmdline = make_cmdline(b"source", &[&path, "x"]);
    let _ = run_source(b"source f x", &cmdline, &text(b"source f x"), &cell).unwrap();
    let state = cell.borrow().unwrap();
    assert_eq!(state.positional.len(), 1);
    assert_eq!(
        state.positional.front().unwrap().value.as_bytes().unwrap(),
        b"old"
    );
}

/// bash: `source f x y` rebinds `$1..` and leaves `$0` alone; fdshell does the
/// same, so the program name survives the swap and the restore.
#[test]
fn run_source_keeps_program_name() {
    let (_tmp, path) = TempFile::new("keep", b"A=$0\n");
    let cell = make_cell();
    cell.borrow_mut()
        .unwrap()
        .set_program_name(sys::ImportedStr::shell(c"kept".into()));
    let cmdline = make_cmdline(b"source", &[&path, "x"]);
    let _ = run_source(b"source f x", &cmdline, &text(b"source f x"), &cell).unwrap();
    assert_eq!(get_string(&cell, &c"A".into()), b"kept".to_vec());
}

/// `source f` with no extras leaves `$1..` untouched (the swap is skipped).
#[test]
fn run_source_without_extras_keeps_positional_parameters() {
    let (_tmp, path) = TempFile::new("keep1", b"A=$1\n");
    let cell = make_cell();
    cell.borrow_mut()
        .unwrap()
        .positional
        .push_back(sys::ImportedStr::shell(c"kept".into()));
    let cmdline = make_cmdline(b"source", &[&path]);
    let _ = run_source(b"source f", &cmdline, &text(b"source f"), &cell).unwrap();
    assert_eq!(get_string(&cell, &c"A".into()), b"kept".to_vec());
}

#[test]
fn run_source_break_propagates_loop_control() {
    let (_tmp, path) = TempFile::new("break", b"break\n");
    let cell = make_cell();
    // One loop level so `break` is inside a loop and propagates the clamped count.
    cell.borrow_mut().unwrap().loop_depth = 1;
    let cmdline = make_cmdline(b"source", &[&path]);
    let control = run_source(b"source f", &cmdline, &text(b"source f"), &cell).unwrap();
    assert!(matches!(control.0, Some(LoopControl::Break(1))));
}

#[test]
fn run_source_substitutes_path_argument() {
    let (_tmp, path) = TempFile::new("sub", b"V=1\n");
    let cell = make_cell();
    {
        let file = ShortCStr::from_vec(path.as_bytes().to_vec()).unwrap();
        let mut state = cell.borrow_mut().unwrap();
        state
            .strings
            .insert(c"P".into(), sys::ImportedStr::shell(file));
    }
    let cmdline = make_cmdline(b"source", &[r"$P"]);
    let _ = run_source(b"source $P", &cmdline, &text(b"source $P"), &cell).unwrap();
    assert_eq!(get_string(&cell, &c"V".into()), b"1".to_vec());
}

/// The self-recursion runs 100 nesting levels deep (task #771); in a debug
/// build the frames fit only marginally in a test thread's default stack, so
/// the descent runs on a sized thread (the `regex` cap test's shape).
#[test]
fn run_source_self_recursion_over_limit_fails() {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
            let (_tmp, path) = TempFile::new("selfsrc", b"");
            std::fs::write(&path, format!("source {path}\n").as_bytes()).unwrap();
            let cell = make_cell();
            let cmdline = make_cmdline(b"source", &[&path]);
            // The depth cap's report converts at every level (task #771): the
            // outermost call runs on and the status channel carries the converted 1.
            run_source(b"source f", &cmdline, &text(b"source f"), &cell).unwrap();
            assert_eq!(cell.borrow().unwrap().last_status.exit_code(), 1);
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn try_intercept_source_returns_some() {
    let (_tmp, path) = TempFile::new("dispatch", b"A=1\n");
    let cell = make_cell();
    let cmdline = make_cmdline(b"source", &[&path]);
    assert!(
        try_intercept(&text(b"source f"), &cmdline, &cell)
            .unwrap()
            .is_some()
    );
}

#[test]
fn try_intercept_dot_returns_some() {
    let (_tmp, path) = TempFile::new("dot", b"A=1\n");
    let cell = make_cell();
    let cmdline = make_cmdline(b".", &[&path]);
    assert!(
        try_intercept(&text(b". f"), &cmdline, &cell)
            .unwrap()
            .is_some()
    );
}

/// A memfd pre-filled with `data` and seeked back to the start, so
/// `read_to_end` reads from byte 0.
fn memfd_bytes(data: &[u8]) -> sys::LocalFd {
    let fd = sys::memfd::memfd_create().unwrap();
    fd.write(data).unwrap();
    fd.lseek(0, sys::fcntl::SEEK_SET).unwrap();
    fd
}

#[test]
fn read_to_end_under_limit_returns_all() {
    let fd = memfd_bytes(b"hello");
    let out = read_to_end(&fd, 8).unwrap();
    assert_eq!(out.as_slice(), b"hello");
}

#[test]
fn read_to_end_at_limit_returns_all() {
    let fd = memfd_bytes(b"hello");
    let out = read_to_end(&fd, 5).unwrap();
    assert_eq!(out.as_slice(), b"hello");
}

#[test]
fn read_to_end_over_limit_fails() {
    let fd = memfd_bytes(b"hello");
    let e = read_to_end(&fd, 4).unwrap_err();
    assert!(matches!(e.current_context(), CmdError::SourceTooLarge));
}

/// Task #376: `source`'s word goes through the pipeline, so `$_` is the
/// **expanded** path, not the parsed word. The frame call lands after the
/// handler returns, so the sourced run (an assignment: no fork) stays inside the
/// eval-frame rule and the command's own field is the one that lands — the shape
/// bash reports too (`f=<path>; source $f; echo "$_"`).
#[test]
fn last_arg_is_the_expanded_path() {
    let (_tmp, path) = TempFile::new("lastarg", b"V=1\n");
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.strings.insert(
            c"P".into(),
            sys::ImportedStr::shell(ShortCStr::from_vec(path.as_bytes().to_vec()).unwrap()),
        );
    }
    let mut cmdline = make_cmdline(b"source", &[r"$P"]);
    // A real mask for the expansion row (LESSONS "No substitution surface takes
    // an empty mask"): two bytes, neither quoted.
    cmdline.args_mask = vec![vec![MaskBit::from_quoted(false); 2]];
    cmdline.args_quoted = vec![false];
    let text = text(b"source $P");
    try_intercept(&text, &cmdline, &cell).unwrap();
    assert_eq!(get_string(&cell, &c"_".into()), path.as_bytes());
    assert_eq!(get_string(&cell, &c"V".into()), b"1".to_vec());
}
