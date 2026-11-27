#![allow(clippy::unwrap_used)]

//! The rule table of [`super`], row by row, in-process — the two pure halves take
//! their data as parameters, so every measured row has a pin here (LESSONS:
//! "Integration tests contribute **no** coverage — the fdshell child exits without
//! flushing gcov data"). Every expected number is a bash 5.3.9 measurement on this
//! box (2026-11-27), and the rows where bash answers something else are named. The
//! rows that need a real process — the seed through a real fd's `getcwd`, the child
//! environment, the nested shell — are `safe/fdshell/tests/envvars.rs`.

use super::*;
use alloc::string::String;
use alloc::string::ToString;
use alloc::vec;

use sys::fcntl::O_DIRECTORY;

fn name(text: &str) -> ShortCStr {
    ShortCStr::from_vec(text.as_bytes().to_vec()).unwrap()
}

fn stored(state: &ShellState, name: &ShortCStr) -> Option<String> {
    state
        .strings
        .get(name)
        .map(|v| String::from_utf8_lossy(v.value.as_bytes().unwrap()).into_owned())
}

fn exported(state: &ShellState, name: &ShortCStr) -> Option<String> {
    state
        .exports
        .get(name)
        .map(|v| String::from_utf8_lossy(v.value.as_bytes().unwrap()).into_owned())
}

/// The startup snapshot with exactly one row in it — the only table the seed reads
/// for `SHLVL`, so a row here is an inherited row and nothing else.
fn inherited_row(state: &mut ShellState, value: &str) {
    state.environ = vec![(name("SHLVL"), name(value))];
}

/// The answer `getcwd` gives for the process running the test — the value the seed
/// and the refresh must write, byte for byte.
fn cwd() -> String {
    std::env::current_dir()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

// `SHLVL`: the parse table, bash's numbers.

#[test]
fn the_level_is_the_parsed_number_plus_one() {
    // Every row bash 5.3.9 measures the same on this box.
    let rows = [
        (None, "1"),
        (Some("1"), "2"),
        (Some("5"), "6"),
        (Some("99"), "100"),
        (Some("0"), "1"),
        (Some("010"), "11"),
        (Some("abc"), "1"),
        (Some("3abc"), "1"),
        (Some("0x10"), "1"),
        (Some(""), "1"),
    ];
    for (inherited, own) in rows {
        let value = inherited.map(name);
        let level = level(value.as_ref());
        assert_eq!(level.to_string(), own, "row {inherited:?} -> {own}");
    }
}

#[test]
fn a_negative_row_answers_one() {
    // Pinned divergence, bash 5.3.9 measured: a negative row answers `0`. fdshell's
    // parse is strict base-10 digits, so a sign is not a digit and the rule answers
    // its `0 + 1`.
    for row in ["-1", "-2", "-5"] {
        assert_eq!(level(Some(&name(row))).to_string(), "1", "row {row}");
    }
}

#[test]
fn whitespace_and_a_plus_sign_answer_one() {
    // Pinned divergence, measured: bash tolerates surrounding whitespace and a `+`
    // and answers `4` for all three rows. The parse is the whole value, matching the
    // `PROMPT_DIRTRIM` precedent, which also refuses surrounding whitespace.
    for row in [" 3", "3 ", "+3"] {
        assert_eq!(level(Some(&name(row))).to_string(), "1", "row {row:?}");
    }
}

#[test]
fn the_int_max_row_answers_the_next_number() {
    // Pinned divergence, measured: bash answers `0` at `INT_MAX` and nothing below
    // it moves; fdshell's parse is a `u64`, so the number simply counts on.
    assert_eq!(level(Some(&name("2147483647"))).to_string(), "2147483648");
}

// The two stores, both names, both writers.

#[test]
fn the_seed_writes_both_names_to_both_stores() {
    let mut state = ShellState::new();
    inherited_row(&mut state, "5");
    seed(&mut state);
    assert_eq!(stored(&state, &name("SHLVL")).as_deref(), Some("6"));
    assert_eq!(exported(&state, &name("SHLVL")).as_deref(), Some("6"));
    assert_eq!(
        stored(&state, &name("PWD")).as_deref(),
        Some(cwd().as_str())
    );
    assert_eq!(
        exported(&state, &name("PWD")).as_deref(),
        Some(cwd().as_str()),
        "the export row is what ships the name to a child"
    );
}

#[test]
fn a_failing_getcwd_writes_nothing() {
    // The syscall's answer in, the value out: no answer is the "no news" answer, and
    // a real one is copied verbatim (`getcwd` is the shell's only source for the
    // cwd's path — LESSONS: "The cwd's printable path is `getcwd`, not its `Origin`").
    assert_eq!(printable(Err(SyscallError::Never)), None);
    assert_eq!(
        printable(Ok(vec![b'/', b't', b'm', b'p'])),
        Some(name("/tmp")),
        "the bytes go through untouched, no utf-8 round trip (STYLE §6.7)"
    );
}

#[test]
fn unset_pwd_then_the_refresh_writes_both_rows_again() {
    // `unset` takes the name away from both stores and the snapshot, and the next
    // `cd` writes the pair back — the shape of the `winsize.rs` pair. bash revalues
    // the name there and stops exporting it (measured); the divergence is pinned in
    // the integration file, and `unset SHLVL` is the half where the two agree.
    let mut state = ShellState::new();
    inherited_row(&mut state, "5");
    seed(&mut state);
    state.unset_var(&name("PWD"));
    assert_eq!(stored(&state, &name("PWD")), None);
    assert_eq!(exported(&state, &name("PWD")), None);
    refresh_pwd(&mut state);
    assert_eq!(
        stored(&state, &name("PWD")).as_deref(),
        Some(cwd().as_str())
    );
    assert_eq!(
        exported(&state, &name("PWD")).as_deref(),
        Some(cwd().as_str())
    );
    state.unset_var(&name("SHLVL"));
    assert_eq!(stored(&state, &name("SHLVL")), None);
    assert_eq!(exported(&state, &name("SHLVL")), None);
}

#[test]
fn insert_cwd_seeds_both_names() {
    // The one startup site (task #656): the seed rides the fd `main.rs` already
    // pins, and `getcwd` answers the process's own cwd.
    let mut state = ShellState::new();
    state.environ.clear();
    let fd = sys::openat2::open(c"/tmp", O_DIRECTORY).unwrap();
    state.insert_cwd(fd);
    assert_eq!(
        stored(&state, &name("PWD")).as_deref(),
        Some(cwd().as_str())
    );
    assert_eq!(
        exported(&state, &name("PWD")).as_deref(),
        Some(cwd().as_str())
    );
    assert_eq!(stored(&state, &name("SHLVL")).as_deref(), Some("1"));
    assert_eq!(exported(&state, &name("SHLVL")).as_deref(), Some("1"));
}
