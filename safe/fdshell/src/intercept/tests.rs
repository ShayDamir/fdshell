use super::*;
use crate::capture::Capture;
use crate::mask::MaskBit;
use crate::parse::{BuiltinPrefix, CommandLine};
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use sys::ShortCStr;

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

fn make_line(command: &str, args: &[&str]) -> Vec<u8> {
    if args.is_empty() {
        command.into()
    } else {
        format!("{} {}", command, args.join(" ")).into_bytes()
    }
}

fn text(bytes: &[u8]) -> sys::ScriptText {
    sys::ScriptText::new(
        ShortCStr::from_vec(bytes.to_vec()).unwrap(),
        sys::Position::new(1, 1),
        sys::Origin::Shell,
    )
}

#[test]
fn try_intercept_cd_returns_true() {
    let line = make_line("cd", &["/tmp"]);
    let cmdline = make_cmdline(b"cd", &["/tmp"]);
    let cell = make_cell();
    assert!(
        try_intercept(&text(&line), &cmdline, &cell)
            .unwrap()
            .is_some()
    );
}

#[test]
fn try_intercept_envfilter_returns_true() {
    let line = make_line("envfilter", &["--list"]);
    let cmdline = make_cmdline(b"envfilter", &["--list"]);
    let cell = make_cell();
    assert!(
        try_intercept(&text(&line), &cmdline, &cell)
            .unwrap()
            .is_some()
    );
}

#[test]
fn try_intercept_shift_returns_true() {
    let line = make_line("shift", &[]);
    let cmdline = make_cmdline(b"shift", &[]);
    let cell = make_cell();
    assert!(
        try_intercept(&text(&line), &cmdline, &cell)
            .unwrap()
            .is_some()
    );
}

#[test]
fn run_shift_removes_positional_args() {
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state
            .positional
            .push_back(sys::ImportedStr::shell(c"zero".into()));
        state
            .positional
            .push_back(sys::ImportedStr::shell(c"one".into()));
    }
    let cmdline = make_cmdline(b"shift", &["1"]);
    assert!(shift::run_shift(b"shift", &cmdline, &cell).is_ok());
    let state = cell.borrow().unwrap();
    assert_eq!(state.positional.len(), 1);
    assert_eq!(
        state.positional.front().unwrap().as_bytes().unwrap(),
        b"one"
    );
}

/// Task #574: `shift N` with `N` past the end of the list is not a shift
/// (bash: the parameters are not changed). The status convention stays
/// fdshell's (rc 0, pinned in `tests/redirect_scope.rs`); this pin is the data.
#[test]
fn run_shift_beyond_the_list_keeps_positional_args() {
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state
            .positional
            .push_back(sys::ImportedStr::shell(c"a".into()));
        state
            .positional
            .push_back(sys::ImportedStr::shell(c"b".into()));
    }
    let cmdline = make_cmdline(b"shift", &["5"]);
    assert!(shift::run_shift(b"shift", &cmdline, &cell).is_ok());
    let state = cell.borrow().unwrap();
    assert_eq!(state.positional.len(), 2);
    assert_eq!(state.positional.front().unwrap().as_bytes().unwrap(), b"a");
}

/// Task #600: `shift` parses its count through bash's `legal_number` grammar
/// (surrounding whitespace, sign and leading zeros belong to it); the shapes
/// are pinned at the scanner in `numarg/tests.rs`, this pin is the call site.
#[test]
fn run_shift_accepts_legal_number_shapes() {
    for arg in [" 1", "1 ", "+1", "007", "-0"] {
        let cell = make_cell();
        {
            let mut state = cell.borrow_mut().unwrap();
            state
                .positional
                .push_back(sys::ImportedStr::shell(c"one".into()));
            state
                .positional
                .push_back(sys::ImportedStr::shell(c"two".into()));
        }
        let cmdline = make_cmdline(b"shift", &[arg]);
        assert!(
            shift::run_shift(b"shift", &cmdline, &cell).is_ok(),
            "{arg:?}"
        );
        let state = cell.borrow().unwrap();
        // `007` and `-0` do not move the two-item list (bash measures too:
        // `007` is seven, `-0` is zero); the rest take one item.
        let kept = if arg == "007" || arg == "-0" { 2 } else { 1 };
        assert_eq!(state.positional.len(), kept, "{arg:?}");
    }
}

/// Task #600: the grammar's rejections keep the existing error path.
#[test]
fn run_shift_rejects_outside_legal_number() {
    for arg in ["1x", "-1", "0x2", "99999999999999999999"] {
        let cell = make_cell();
        let cmdline = make_cmdline(b"shift", &[arg]);
        let e = shift::run_shift(b"shift", &cmdline, &cell).unwrap_err();
        assert!(
            matches!(e.current_context(), CmdError::InvalidArgument { .. }),
            "{arg:?} must be rejected"
        );
    }
}

#[test]
fn run_set_replaces_positional_args() {
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state
            .positional
            .push_back(sys::ImportedStr::shell(c"old".into()));
    }
    let cmdline = make_cmdline(b"set", &["--", "a", "b"]);
    let line = make_line("set", &["--", "a", "b"]);
    let consumed = set_cmd::run_set(&line, &cmdline, &text(&line), &cell)
        .unwrap()
        .unwrap();
    assert_eq!(consumed.len(), 3);
    let state = cell.borrow().unwrap();
    assert_eq!(state.positional.len(), 2);
    assert_eq!(state.positional.front().unwrap().as_bytes().unwrap(), b"a");
    assert_eq!(state.positional.back().unwrap().as_bytes().unwrap(), b"b");
}

#[test]
fn run_set_dashdash_only_clears_positional() {
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state
            .positional
            .push_back(sys::ImportedStr::shell(c"old".into()));
    }
    let cmdline = make_cmdline(b"set", &["--"]);
    let consumed = set_cmd::run_set(b"set --", &cmdline, &text(b"set --"), &cell)
        .unwrap()
        .unwrap();
    assert_eq!(consumed, vec![ShortCStr::from(c"--")]);
    let state = cell.borrow().unwrap();
    assert!(state.positional.is_empty());
}

/// The operand forms hand their expanded words to the `$_` frame, so the driver
/// reports them (task #249: every `set` form is intercepted).
#[test]
fn run_set_operand_form_reports_the_expanded_words() {
    let cell = make_cell();
    let cmdline = make_cmdline(b"set", &["-e", "foo"]);
    let line = make_line("set", &["-e", "foo"]);
    let consumed = set_cmd::run_set(&line, &cmdline, &text(&line), &cell)
        .unwrap()
        .unwrap();
    assert_eq!(
        consumed,
        vec![ShortCStr::from(c"-e"), ShortCStr::from(c"foo")]
    );
    assert_eq!(
        cell.borrow().unwrap().last_status.exit_code(),
        0,
        "an operand form ends at status 0"
    );
}

/// A flag-only form runs the raw rule: no substitution pipeline, so the driver
/// reports nothing and `$_` stays the last raw word (task #249).
#[test]
fn run_set_flag_form_reports_no_field_list() {
    let cell = make_cell();
    let cmdline = make_cmdline(b"set", &["-e"]);
    let line = make_line("set", &["-e"]);
    assert!(
        set_cmd::run_set(&line, &cmdline, &text(&line), &cell)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        cell.borrow().unwrap().options & crate::options::ERREXIT,
        crate::options::ERREXIT
    );
}

#[test]
fn run_set_substitutes_variable_args() {
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state
            .strings
            .insert(c"X".into(), sys::ImportedStr::shell(c"val".into()));
    }
    let cmdline = make_cmdline(b"set", &["--", "$X"]);
    assert!(
        set_cmd::run_set(b"set -- $X", &cmdline, &text(b"set -- $X"), &cell)
            .unwrap()
            .is_some()
    );
    let state = cell.borrow().unwrap();
    assert_eq!(state.positional.len(), 1);
    assert_eq!(
        state.positional.front().unwrap().as_bytes().unwrap(),
        b"val"
    );
}

#[test]
fn run_eval_executes_assignment_in_current_state() {
    let cell = make_cell();
    let cmdline = make_cmdline(b"eval", &[r"A=1"]);
    let line = make_line("eval", &[r"A=1"]);
    assert!(
        eval_cmd::run_eval(&line, &cmdline, &text(&line), &cell)
            .unwrap()
            .0
            .is_none()
    );
    let state = cell.borrow().unwrap();
    assert_eq!(
        state
            .strings
            .get(&sys::ShortCStr::from(c"A"))
            .unwrap()
            .value
            .as_bytes()
            .unwrap(),
        b"1"
    );
}

#[test]
fn run_eval_break_propagates_loop_control() {
    let cell = make_cell();
    // One loop level so `break` is inside a loop and propagates the clamped count.
    cell.borrow_mut().unwrap().loop_depth = 1;
    let cmdline = make_cmdline(b"eval", &[r"break"]);
    let line = make_line("eval", &[r"break"]);
    let control = eval_cmd::run_eval(&line, &cmdline, &text(&line), &cell).unwrap();
    assert!(matches!(
        control.0,
        Some(crate::loop_control::LoopControl::Break(1))
    ));
}

#[test]
fn run_eval_parse_error_propagates() {
    let cell = make_cell();
    let cmdline = make_cmdline(b"eval", &[r"if"]);
    let line = make_line("eval", &[r"if"]);
    assert!(eval_cmd::run_eval(&line, &cmdline, &text(&line), &cell).is_err());
}

#[test]
fn try_intercept_eval_with_captures_returns_error() {
    let line = make_line("eval", &["%tag", "%var"]);
    let mut cmdline = make_cmdline(b"eval", &["%tag", "%var"]);
    cmdline.captures = vec![Capture {
        var: c"fd".into(),
        tag: None,
        force: false,
        cap: None,
        set_at: sys::Position::new(1, 1),
    }];
    let cell = make_cell();
    assert!(try_intercept(&text(&line), &cmdline, &cell).is_err());
}

#[test]
fn run_eval_empty_script_sets_zero_status() {
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.set_last_exit(7);
    }
    let cmdline = make_cmdline(b"eval", &[]);
    assert!(
        eval_cmd::run_eval(b"eval", &cmdline, &text(b"eval"), &cell)
            .unwrap()
            .0
            .is_none()
    );
    assert_eq!(cell.borrow().unwrap().last_status.exit_code(), 0);
}

/// Every `set` form is intercepted (task #249): the signless words become
/// operands and the lone signs are accepted, so nothing falls through to
/// external lookup any more.
#[test]
fn try_intercept_set_handles_every_form() {
    for (args, want_from) in [
        (&["a", "b"][..], Some(0usize)),
        (&["-"][..], None),
        (&["+"][..], None),
        (&["-e", "foo"][..], Some(1usize)),
    ] {
        let cmdline = make_cmdline(b"set", args);
        let line = make_line("set", args);
        let cell = make_cell();
        assert!(
            try_intercept(&text(&line), &cmdline, &cell)
                .unwrap()
                .is_some(),
            "set {args:?} must be intercepted"
        );
        let scan = set_scan::scan(&cmdline).unwrap();
        assert_eq!(scan.assign_from, want_from, "set {args:?}");
        assert_eq!(cell.borrow().unwrap().last_status.exit_code(), 0);
    }
}

#[test]
fn try_intercept_set_posix_short_flags_are_handled() {
    // Every short flag the option table carries is intercepted and lands its
    // own bit: `-C` is noclobber and `-i` ignoreeof, the two bytes the cluster
    // parser used to reject.
    for (flag, bit) in [
        ("-e", crate::options::ERREXIT),
        ("+e", crate::options::ERREXIT),
        ("-u", crate::options::NOUNSET),
        ("+u", crate::options::NOUNSET),
        ("-f", crate::options::NOGLOB),
        ("+f", crate::options::NOGLOB),
        ("-v", crate::options::VERBOSITY),
        ("+v", crate::options::VERBOSITY),
        ("-C", crate::options::NOCLOBBER),
        ("+C", crate::options::NOCLOBBER),
        ("-i", crate::options::IGNOREEOF),
        ("+i", crate::options::IGNOREEOF),
    ] {
        let args = [flag];
        let cmdline = make_cmdline(b"set", &args);
        let line = make_line("set", &args);
        let cell = make_cell();
        assert!(
            try_intercept(&text(&line), &cmdline, &cell)
                .unwrap()
                .is_some(),
            "set {flag:?} should be intercepted"
        );
        let on = flag.starts_with('-');
        assert_eq!(
            cell.borrow().unwrap().options & bit != 0,
            on,
            "set {flag:?} must {} its bit {bit}",
            if on { "set" } else { "clear" }
        );
    }
}

#[test]
fn try_intercept_set_short_flag_cluster_applies_every_flag() {
    let args = ["-eu"];
    let cmdline = make_cmdline(b"set", &args);
    let line = make_line("set", &args);
    let cell = make_cell();
    assert!(
        try_intercept(&text(&line), &cmdline, &cell)
            .unwrap()
            .is_some(),
        "set -eu must be intercepted"
    );
    let want = crate::options::ERREXIT | crate::options::NOUNSET;
    assert_eq!(cell.borrow().unwrap().options & want, want);
}

#[test]
fn try_intercept_set_cluster_keeps_the_flag_shaped_arms_first() {
    // `-F` (fd list) and `--stdout-capture-limit` are flag-shaped words that the
    // catch-all cluster parser rejects, so they must be claimed above it.
    let args = ["--stdout-capture-limit", "1"];
    let cmdline = make_cmdline(b"set", &args);
    let line = make_line("set", &args);
    let cell = make_cell();
    assert!(
        try_intercept(&text(&line), &cmdline, &cell)
            .unwrap()
            .is_some(),
        "set --stdout-capture-limit must be intercepted"
    );
    assert_eq!(cell.borrow().unwrap().capture_limit, 1);

    let args = ["-F"];
    let cmdline = make_cmdline(b"set", &args);
    let line = make_line("set", &args);
    let cell = make_cell();
    assert!(
        try_intercept(&text(&line), &cmdline, &cell)
            .unwrap()
            .is_some(),
        "set -F must be intercepted (fd list), not rejected as a flag"
    );

    // The same byte inside a cluster *is* an unknown flag: a builtin error, not
    // a fall-through.
    let args = ["-eF"];
    let cmdline = make_cmdline(b"set", &args);
    let line = make_line("set", &args);
    let cell = make_cell();
    assert!(
        try_intercept(&text(&line), &cmdline, &cell).is_err(),
        "set -eF must report the unknown flag"
    );
}

#[test]
fn try_intercept_bare_set_lists_variables() {
    let cmdline = make_cmdline(b"set", &[]);
    let line = make_line("set", &[]);
    let cell = make_cell();
    assert!(
        try_intercept(&text(&line), &cmdline, &cell)
            .unwrap()
            .is_some(),
        "bare set should list variables"
    );
}

#[test]
fn try_intercept_read_returns_true() {
    let line = make_line("read", &["var1"]);
    let cmdline = make_cmdline(b"read", &["-u", "0", "var1"]);
    let cell = make_cell();
    assert!(
        try_intercept(&text(&line), &cmdline, &cell)
            .unwrap()
            .is_some()
    );
}

#[test]
fn try_intercept_unknown_returns_false() {
    let line = make_line("unknown_xyzzy", &[]);
    let cmdline = make_cmdline(b"unknown_xyzzy", &[]);
    let cell = make_cell();
    assert!(
        try_intercept(&text(&line), &cmdline, &cell)
            .unwrap()
            .is_none()
    );
}

#[test]
fn try_intercept_export_fd_with_captures_returns_error() {
    let line = make_line("export_fd", &["%tag", "%var"]);
    let mut cmdline = make_cmdline(b"export_fd", &["%tag", "%var"]);
    cmdline.captures = vec![Capture {
        var: c"fd".into(),
        tag: None,
        force: false,
        cap: None,
        set_at: sys::Position::new(1, 1),
    }];
    let cell = make_cell();
    let result = try_intercept(&text(&line), &cmdline, &cell);
    assert!(
        result.is_err(),
        "export_fd with captures should return an error"
    );
}

#[test]
fn builtin_pos_found_at_correct_position() {
    let line = make_line("builtin envfilter", &["--allow", "PATH"]);
    let mut cmdline = make_cmdline(b"envfilter", &["--allow", "PATH"]);
    cmdline.prefix = BuiltinPrefix::Builtin;
    let cell = make_cell();
    let result = try_intercept(&text(&line), &cmdline, &cell);
    assert!(result.is_err());
    let e = result.unwrap_err();
    let pos: usize = e
        .downcast_ref::<crate::error::parse::ParsePosition>()
        .unwrap()
        .pos;
    assert_eq!(
        pos, 0,
        "builtin should be detected at position 0 (start of line)"
    );

    // Test with builtin in the middle — position should be 4
    let line2 = make_line("cmd builtin envfilter", &["--allow", "PATH"]);
    let mut cmdline2 = make_cmdline(b"envfilter", &["--allow", "PATH"]);
    cmdline2.prefix = BuiltinPrefix::Builtin;
    let result2 = try_intercept(&text(&line2), &cmdline2, &cell);
    assert!(result2.is_err());
    let e2 = result2.unwrap_err();
    let pos2: usize = e2
        .downcast_ref::<crate::error::parse::ParsePosition>()
        .unwrap()
        .pos;
    assert_eq!(
        pos2, 4,
        "builtin should be detected at position 4 (after 'cmd ')"
    );
}

#[test]
fn capture_pos_found_at_correct_position() {
    let mut cmdline = make_cmdline(b"envfilter", &["--allow", "PATH"]);
    cmdline.captures = vec![Capture {
        var: c"fd".into(),
        tag: None,
        force: false,
        cap: None,
        set_at: sys::Position::new(1, 1),
    }];
    let cell = make_cell();
    let result = try_intercept(&text(b"envfilter --allow %>fd PATH"), &cmdline, &cell);
    assert!(result.is_err());
    let e = result.unwrap_err();
    let pos: usize = e
        .downcast_ref::<crate::error::parse::ParsePosition>()
        .unwrap()
        .pos;
    assert_eq!(pos, 18, "%> should be detected at position 18");
}

#[test]
fn try_intercept_set_capture_limit_updates_state() {
    let args = ["--stdout-capture-limit", "1234"];
    let cmdline = make_cmdline(b"set", &args);
    let line = make_line("set", &args);
    let cell = make_cell();
    assert!(
        try_intercept(&text(&line), &cmdline, &cell)
            .unwrap()
            .is_some(),
        "set --stdout-capture-limit must be handled"
    );
    assert_eq!(cell.borrow().unwrap().capture_limit, 1234);
}

#[test]
fn try_intercept_set_capture_limit_rejects_bad_values() {
    for value in ["", "abc", "12x", "-5", "99999999999999999999999999"] {
        let args = ["--stdout-capture-limit", value];
        let cmdline = make_cmdline(b"set", &args);
        let line = make_line("set", &args);
        let cell = make_cell();
        assert!(
            try_intercept(&text(&line), &cmdline, &cell).is_err(),
            "{value:?} must be rejected"
        );
    }
    let cell = make_cell();
    assert_eq!(
        cell.borrow().unwrap().capture_limit,
        crate::cmd_subst::MAX_CAPTURED,
        "the default must be the 64 MiB cap"
    );
}

#[test]
fn try_intercept_set_capture_limit_accepts_zero_and_leading_zeros() {
    for (value, expected) in [("0", 0usize), ("007", 7usize)] {
        let args = ["--stdout-capture-limit", value];
        let cmdline = make_cmdline(b"set", &args);
        let line = make_line("set", &args);
        let cell = make_cell();
        assert!(
            try_intercept(&text(&line), &cmdline, &cell)
                .unwrap()
                .is_some()
        );
        assert_eq!(cell.borrow().unwrap().capture_limit, expected);
    }
}

// `hash`'s own pins (pin/clear, the 3-field usage error) live in
// `intercept/hash_cmd/tests.rs`, beside the code they pin (STYLE.md §2.8).

#[test]
fn try_intercept_wait_returns_true() {
    let line = make_line("wait", &[]);
    let cmdline = make_cmdline(b"wait", &[]);
    let cell = make_cell();
    assert!(
        try_intercept(&text(&line), &cmdline, &cell)
            .unwrap()
            .is_some()
    );
}

#[test]
fn try_intercept_times_returns_true() {
    let line = make_line("times", &[]);
    let cmdline = make_cmdline(b"times", &[]);
    let cell = make_cell();
    assert!(
        try_intercept(&text(&line), &cmdline, &cell)
            .unwrap()
            .is_some()
    );
}

#[test]
fn try_intercept_builtin_wait_accepted() {
    let line = make_line("builtin wait", &[]);
    let mut cmdline = make_cmdline(b"wait", &[]);
    cmdline.prefix = BuiltinPrefix::Builtin;
    let cell = make_cell();
    assert!(
        try_intercept(&text(&line), &cmdline, &cell)
            .unwrap()
            .is_some(),
        "`builtin wait` must be accepted (no_builtin validation)"
    );
}

#[test]
fn try_intercept_wait_capture_rejected() {
    let line = make_line("wait", &[]);
    let mut cmdline = make_cmdline(b"wait", &[]);
    cmdline.captures = vec![Capture {
        var: c"fd".into(),
        tag: None,
        force: false,
        cap: None,
        set_at: sys::Position::new(1, 1),
    }];
    let cell = make_cell();
    let report = try_intercept(&text(&line), &cmdline, &cell);
    assert!(matches!(
        report.unwrap_err().current_context(),
        CmdError::CapturesNotSupported { .. }
    ));
}

/// `run/parent.rs` decides between the parent-side handler and the forked
/// launch path with `commands::is_intercepted`, so a command added to the
/// dispatch table must be recognized here, and only the process-replacing
/// `exec`/`become` family opt out of the redirect scope restore.
#[test]
fn intercepted_commands_are_in_process_except_the_replacers() {
    for cmd in commands::INTERCEPTED_COMMANDS {
        assert!(
            commands::is_intercepted(cmd),
            "not recognized as intercepted"
        );
        assert_eq!(
            commands::is_in_process(cmd),
            cmd != b"exec" && cmd != b"become",
            "in-process set must exclude the process-replacing family",
        );
    }
    // The `quit`/`.` aliases dispatch, and `help` does not list them.
    assert!(commands::is_intercepted(b"quit") && commands::is_in_process(b"quit"));
    assert!(commands::is_intercepted(b".") && commands::is_in_process(b"."));
    // A command word the dispatch table does not handle goes to the child.
    assert!(!commands::is_intercepted(b"echo"));
    assert!(!commands::is_intercepted(b"true"));
}

/// `make_cmdline` with a **real** mask per word (`quoted[i]` is every byte's bit
/// of word `i`) — an expansion row must pass one, since an empty entry reads as
/// fully quoted (LESSONS "No substitution surface takes an empty mask").
fn make_cmdline_masked(command: &[u8], args: &[&str], quoted: &[bool]) -> CommandLine {
    let mut cmdline = make_cmdline(command, args);
    cmdline.args_mask = args
        .iter()
        .zip(quoted)
        .map(|(w, &q)| vec![MaskBit::from_quoted(q); w.len()])
        .collect();
    cmdline.args_quoted = quoted.to_vec();
    cmdline
}

/// The shell's `_` variable, as the frame left it (`None` when never set).
fn last_arg(cell: &ForkCell<ShellState>) -> Option<Vec<u8>> {
    let state = cell.borrow().unwrap();
    state
        .strings
        .get(&sys::ShortCStr::from(c"_"))
        .map(|v| v.value.as_bytes().unwrap().to_vec())
}

/// The shell variable `name` = `value`, bound before the run.
fn bind(cell: &ForkCell<ShellState>, name: &str, value: &str) {
    let name = ShortCStr::from_vec(name.as_bytes().to_vec()).unwrap();
    let value = ShortCStr::from_vec(value.as_bytes().to_vec()).unwrap();
    cell.borrow_mut()
        .unwrap()
        .set_var(name, sys::ImportedStr::shell(value));
}

/// Task #376: the expanding intercepts hand their field list to the frame, so
/// `$_` is the **expanded** field. `eval`'s value lands after the inner run,
/// which stays inside the eval-frame rule — the assignment runs without a fork,
/// so this row is observable at unit level (bash's answer, measured).
#[test]
fn eval_reports_the_expanded_field() {
    let cell = make_cell();
    bind(&cell, "V", "A=1");
    let cmdline = make_cmdline_masked(b"eval", &[r"$V"], &[false; 3]);
    assert!(
        try_intercept(&text(b"eval $V"), &cmdline, &cell)
            .unwrap()
            .is_some()
    );
    assert_eq!(last_arg(&cell).as_deref(), Some(b"A=1".as_slice()));
    assert_eq!(
        cell.borrow()
            .unwrap()
            .strings
            .get(&sys::ShortCStr::from(c"A"))
            .map(|v| v.value.as_bytes().unwrap().to_vec())
            .as_deref(),
        Some(b"1".as_slice()),
        "the inner assignment still ran"
    );
}

/// Task #376: `let` reports the **expanded** expression it evaluated (bash's
/// `V='x=1'; let "$V"; echo "$_"`).
#[test]
fn let_reports_the_expanded_expression() {
    let cell = make_cell();
    bind(&cell, "V", "x=1");
    let cmdline = make_cmdline_masked(b"let", &[r"$V"], &[false; 2]);
    assert!(
        try_intercept(&text(b"let $V"), &cmdline, &cell)
            .unwrap()
            .is_some()
    );
    assert_eq!(last_arg(&cell).as_deref(), Some(b"x=1".as_slice()));
}

/// Task #712: `export` reports the **expanded** word it consumed (bash's
/// `v=hi; export x=$v; echo "$_"` answers `x=hi`), the same rule `local` keeps.
#[test]
fn export_reports_the_consumed_word() {
    let cell = make_cell();
    bind(&cell, "V", "hi");
    let cmdline = make_cmdline_masked(b"export", &["x=$V"], &[false; 4]);
    assert!(
        try_intercept(&text(b"export x=$V"), &cmdline, &cell)
            .unwrap()
            .is_some()
    );
    assert_eq!(last_arg(&cell).as_deref(), Some(b"x=hi".as_slice()));
}

/// Task #712: `export` with no operand consumes no word, so `$_` falls back to
/// the command word — the same fallback every intercepted call keeps.
#[test]
fn export_without_operands_falls_back_to_the_command_word() {
    let cell = make_cell();
    let cmdline = make_cmdline_masked(b"export", &[], &[]);
    assert!(
        try_intercept(&text(b"export"), &cmdline, &cell)
            .unwrap()
            .is_some()
    );
    assert_eq!(last_arg(&cell).as_deref(), Some(b"export".as_slice()));
}

/// Task #376: `wait` reports the pid **expansion** it reaped; a 0-field line
/// (nothing to reap, the status unchanged) falls back to the command word, as
/// bash's does. The pid-shaped row is at integration level, where the pid is a
/// real background task.
#[test]
fn wait_falls_back_to_the_command_word_without_fields() {
    let cell = make_cell();
    let cmdline = make_cmdline_masked(b"wait", &[], &[]);
    assert!(
        try_intercept(&text(b"wait"), &cmdline, &cell)
            .unwrap()
            .is_some()
    );
    assert_eq!(last_arg(&cell).as_deref(), Some(b"wait".as_slice()));
}

/// Task #589: `getopts` is **intercepted** — its dispatch arm claims it, so
/// `run/parent.rs` never sends it down the forked launch path, where it used to fail
/// `failed to resolve command path`. The handler's own pins are in
/// `intercept/getopts/tests.rs`.
#[test]
fn try_intercept_getopts_is_handled() {
    let line = make_line("getopts", &["a", "o"]);
    let cmdline = make_cmdline(b"getopts", &["a", "o"]);
    let cell = make_cell();
    assert!(
        try_intercept(&text(&line), &cmdline, &cell)
            .unwrap()
            .is_some()
    );
}
