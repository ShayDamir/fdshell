#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use super::super::kind::{ArgKind, Flag, FlagArg, Spec};
use super::flag::short;
use super::{Outcome, State, Walk, walk};

const VALUES: &[&[u8]] = &[b"ONE", b"TWO"];

static HELP: Flag = Flag::boolean(Some(b'h'), Some(b"--help"));

static OUT: Flag = Flag::takes(None, Some(b"--out"), ArgKind::Free, true, false);

static O: Flag = Flag::takes(Some(b'o'), None, ArgKind::File, true, false);

static OPT: Flag = Flag::takes(None, Some(b"--opt"), ArgKind::Values(VALUES), false, false);

static N: Flag = Flag::takes(Some(b'n'), None, ArgKind::Values(VALUES), false, false);

static NOFILE: Flag = Flag {
    short: None,
    long: Some(b"--nofile"),
    arg: Some(FlagArg {
        kind: ArgKind::File,
        required: true,
    }),
    single_use: false,
    no_file: true,
};

static SPEC: Spec = Spec {
    name: b"demo",
    flags: &[HELP, OUT, O, OPT, N, NOFILE],
    positional: ArgKind::File,
    no_file: false,
};

fn run<'a>(words: &[&'a str], word: &'a str) -> Walk<'a> {
    let words: Vec<&[u8]> = words.iter().map(|word| word.as_bytes()).collect();
    walk(&words, word.as_bytes(), &SPEC)
}

fn positional(seen: Vec<&'static Flag>) -> Walk<'static> {
    Walk {
        outcome: Outcome::Positional,
        seen,
    }
}

#[test]
fn a_required_long_flag_awaits_a_separate_word() {
    assert_eq!(
        run(&["--out"], "x"),
        Walk {
            outcome: Outcome::Pending {
                flag: &OUT,
                kind: ArgKind::Free
            },
            seen: alloc::vec![&OUT],
        }
    );
}

#[test]
fn a_pending_flag_consumes_a_dash_word_as_its_value() {
    assert_eq!(
        run(&["--out", "--help"], "x"),
        positional(alloc::vec![&OUT])
    );
    assert_eq!(
        run(&["--out"], "--h"),
        Walk {
            outcome: Outcome::Pending {
                flag: &OUT,
                kind: ArgKind::Free
            },
            seen: alloc::vec![&OUT],
        }
    );
}

#[test]
fn an_inline_equals_value_needs_no_pending() {
    assert_eq!(run(&["--out=val"], "x"), positional(alloc::vec![&OUT]));
    assert_eq!(run(&["--opt=ONE"], "x"), positional(alloc::vec![&OPT]));
}

#[test]
fn a_short_cluster_remainder_is_the_inline_value() {
    assert_eq!(run(&["-ofile"], "x"), positional(alloc::vec![&O]));
    // `h` is the value of `-o`, not the help flag.
    assert_eq!(run(&["-oh"], "x"), positional(alloc::vec![&O]));
}

#[test]
fn a_required_short_flag_awaits_a_separate_word() {
    assert_eq!(
        run(&["-o"], "x"),
        Walk {
            outcome: Outcome::Pending {
                flag: &O,
                kind: ArgKind::File
            },
            seen: alloc::vec![&O],
        }
    );
}

#[test]
fn a_boolean_in_a_cluster_continues_to_the_next_byte() {
    assert_eq!(
        run(&["-ho"], "x"),
        Walk {
            outcome: Outcome::Pending {
                flag: &O,
                kind: ArgKind::File
            },
            seen: alloc::vec![&HELP, &O],
        }
    );
}

#[test]
fn an_unknown_short_byte_falls_back() {
    assert_eq!(
        run(&["-z"], "x"),
        Walk {
            outcome: Outcome::Fallback,
            seen: Vec::new(),
        }
    );
    assert_eq!(
        run(&["-hz"], "x"),
        Walk {
            outcome: Outcome::Fallback,
            seen: alloc::vec![&HELP],
        }
    );
}

#[test]
fn an_unknown_long_flag_falls_back() {
    assert_eq!(
        run(&["--bogus"], "x"),
        Walk {
            outcome: Outcome::Fallback,
            seen: Vec::new(),
        }
    );
}

#[test]
fn a_boolean_carrying_equals_is_malformed() {
    assert_eq!(
        run(&["--help=x"], "x"),
        Walk {
            outcome: Outcome::Fallback,
            seen: alloc::vec![&HELP],
        }
    );
}

#[test]
fn a_non_required_flag_does_not_consume_the_next_token() {
    assert_eq!(
        run(&["--opt", "--help"], "x"),
        positional(alloc::vec![&OPT, &HELP])
    );
    assert_eq!(
        run(&["--opt"], "--h"),
        Walk {
            outcome: Outcome::FlagNames,
            seen: alloc::vec![&OPT],
        }
    );
}

#[test]
fn the_terminator_makes_every_later_token_a_positional() {
    assert_eq!(run(&["--", "--help"], "x"), positional(Vec::new()));
    assert_eq!(
        run(&["--"], "--h"),
        Walk {
            outcome: Outcome::Positional,
            seen: Vec::new(),
        }
    );
}

#[test]
fn every_encountered_flag_is_recorded_in_seen() {
    assert_eq!(
        run(&["--help", "-o", "val"], "x"),
        positional(alloc::vec![&HELP, &O])
    );
}

#[test]
fn a_lone_dash_is_a_positional() {
    assert_eq!(run(&["-"], "x"), positional(Vec::new()));
    // The short-cluster reader itself answers the same for a bare `-`.
    let mut state = State {
        pending: None,
        terminated: false,
        seen: Vec::new(),
    };
    assert_eq!(short(&mut state, b"-", &SPEC), None);
    assert!(state.seen.is_empty());
}

#[test]
fn a_dash_word_is_flag_names_when_nothing_is_pending() {
    assert_eq!(
        run(&[], "-h"),
        Walk {
            outcome: Outcome::FlagNames,
            seen: Vec::new(),
        }
    );
    assert_eq!(
        run(&[], "--"),
        Walk {
            outcome: Outcome::FlagNames,
            seen: Vec::new(),
        }
    );
}

#[test]
fn a_current_word_with_equals_is_inline_for_a_takes_argument_flag() {
    assert_eq!(
        run(&[], "--out=va"),
        Walk {
            outcome: Outcome::Inline {
                flag: &OUT,
                key: b"--out",
                kind: ArgKind::Free,
                fragment: b"va",
            },
            seen: Vec::new(),
        }
    );
}

#[test]
fn an_equals_key_that_is_not_a_takes_argument_flag_is_flag_names() {
    assert_eq!(
        run(&[], "--bogus=x"),
        Walk {
            outcome: Outcome::FlagNames,
            seen: Vec::new(),
        }
    );
    assert_eq!(
        run(&[], "--help=x"),
        Walk {
            outcome: Outcome::FlagNames,
            seen: Vec::new(),
        }
    );
}

#[test]
fn an_equals_without_dashes_is_positional() {
    assert_eq!(run(&[], "a=b"), positional(Vec::new()));
}

#[test]
fn pending_precedes_an_inline_current_word() {
    assert_eq!(
        run(&["--out"], "--opt=x"),
        Walk {
            outcome: Outcome::Pending {
                flag: &OUT,
                kind: ArgKind::Free
            },
            seen: alloc::vec![&OUT],
        }
    );
}

#[test]
fn a_non_required_short_flag_at_cluster_end_awaits_nothing() {
    assert_eq!(run(&["-n"], "x"), positional(alloc::vec![&N]));
    assert_eq!(
        run(&["-n"], "--h"),
        Walk {
            outcome: Outcome::FlagNames,
            seen: alloc::vec![&N],
        }
    );
    // The rest of the cluster is its inline value, not another flag.
    assert_eq!(run(&["-nh"], "x"), positional(alloc::vec![&N]));
}

#[test]
fn a_no_file_flag_still_awaits_its_value() {
    assert_eq!(
        run(&["--nofile"], "x"),
        Walk {
            outcome: Outcome::Pending {
                flag: &NOFILE,
                kind: ArgKind::File
            },
            seen: alloc::vec![&NOFILE],
        }
    );
}
