#![allow(clippy::unwrap_used)]

use super::*;
use crate::parse::BuiltinPrefix;
use alloc::vec;
use alloc::vec::Vec;

fn word(text: &str) -> ShortCStr {
    ShortCStr::from_vec(Vec::from(text.as_bytes())).unwrap()
}

fn cmdline(args: &[&str]) -> CommandLine {
    CommandLine {
        prefix: BuiltinPrefix::None,
        command: word("set"),
        command_mask: vec![],
        command_span: vec![],
        command_quoted: false,
        env_assigns: vec![],
        args: args.iter().map(|s| word(s)).collect(),
        args_mask: vec![vec![]; args.len()],
        args_span: vec![vec![]; args.len()],
        args_quoted: vec![false; args.len()],
        captures: vec![],
        redirects: vec![],
        pidvar: None,
        bg_force: false,
    }
}

fn walk(args: &[&str]) -> Scan {
    scan(&cmdline(args)).unwrap()
}

fn bit(bit: u32, enable: bool) -> Action {
    Action::Bit { bit, enable }
}

/// `--` ends option parsing and skips its own word: the words behind it are the
/// operands, and a bare `set --` clears the positionals (bash measures the same).
#[test]
fn dashdash_ends_option_parsing() {
    assert_eq!(walk(&["--"]).assign_from, Some(1));
    assert!(
        walk(&["--"]).actions.is_empty(),
        "a bare `set --` assigns nothing"
    );
    assert_eq!(walk(&["--", "a", "b"]).assign_from, Some(1));
    let scan = walk(&["-e", "--", "foo"]);
    assert_eq!(scan.assign_from, Some(2), "`--` skips its own word");
    assert_eq!(scan.actions, vec![bit(crate::options::ERREXIT, true)]);
}

/// `set -` is the end of options: bash clears xtrace and verbose there
/// (measured 5.3.20), and the words behind it are operands.
#[test]
fn lone_dash_clears_xtrace_and_verbose() {
    let scan = walk(&["-"]);
    assert_eq!(
        scan.actions,
        vec![
            bit(crate::options::XTRACE, false),
            bit(crate::options::VERBOSITY, false),
        ],
        "`-` clears xtrace and verbose"
    );
    assert_eq!(scan.assign_from, None, "no operand word follows");
    assert_eq!(walk(&["-", "foo"]).assign_from, Some(1));
    assert_eq!(walk(&["-e", "-", "foo"]).actions.len(), 3);
}

/// `set +` is a pure no-op: option parsing continues behind it.
#[test]
fn lone_plus_changes_nothing() {
    let scan = walk(&["+"]);
    assert!(scan.actions.is_empty());
    assert_eq!(scan.assign_from, None);
    assert_eq!(
        walk(&["+", "-e"]).actions,
        vec![bit(crate::options::ERREXIT, true)]
    );
}

/// The first signless word ends option parsing and **is** the first operand;
/// every word behind it stays an operand (`set -e foo -x`: two operands).
#[test]
fn signless_word_is_the_first_operand() {
    assert_eq!(walk(&["foo", "bar"]).assign_from, Some(0));
    assert!(walk(&["foo", "bar"]).actions.is_empty());
    assert_eq!(walk(&["-e", "foo"]).assign_from, Some(1));
    assert_eq!(walk(&["-e", "foo", "-x"]).assign_from, Some(1));
    assert_eq!(
        walk(&[""]).assign_from,
        Some(0),
        "an empty word is an operand"
    );
}

/// Every word of a multi-word flag list is a flag word (bash: `set -eu -f`).
#[test]
fn multi_word_flag_lists_apply_every_word() {
    let scan = walk(&["-eu", "-f"]);
    assert_eq!(
        scan.actions,
        vec![
            bit(crate::options::ERREXIT, true),
            bit(crate::options::NOUNSET, true),
            bit(crate::options::NOGLOB, true),
        ]
    );
    assert_eq!(scan.assign_from, None);
    let clear = walk(&["-eu", "+f"]);
    assert_eq!(
        clear.actions.get(2),
        Some(&bit(crate::options::NOGLOB, false)),
        "a `+` word clears only the byte it names"
    );
}

/// The `-o` byte consumes the word behind it as an option name, alone and inside
/// a cluster; a sign-shaped or empty word prints the list instead and consumes
/// nothing (bash: `set -o -e` lists and then applies `-e`).
#[test]
fn o_consumes_the_next_word_as_a_name() {
    assert_eq!(
        walk(&["-eo", "errexit"]).actions,
        vec![
            bit(crate::options::ERREXIT, true),
            Action::Named {
                name: word("errexit"),
                enable: true
            },
        ]
    );
    assert_eq!(walk(&["-eo", "errexit"]).assign_from, None);
    assert_eq!(
        walk(&["+eo", "errexit"]).actions,
        vec![
            bit(crate::options::ERREXIT, false),
            Action::Named {
                name: word("errexit"),
                enable: false
            },
        ],
        "`+` clears the named option too"
    );
    assert_eq!(
        walk(&["-o", "-e"]).actions,
        vec![Action::ListOptions, bit(crate::options::ERREXIT, true)],
        "a sign-shaped word is not a name"
    );
    let scan = walk(&["-o", ""]);
    assert_eq!(scan.actions, vec![Action::ListOptions]);
    assert_eq!(
        scan.assign_from,
        Some(1),
        "the empty word becomes an operand"
    );
    assert_eq!(walk(&["-o"]).actions, vec![Action::ListOptions]);
}

/// One `-o` byte per name word: the cursor advances past every word it took.
#[test]
fn o_consumes_one_word_per_byte() {
    let scan = walk(&["-oo", "errexit", "nounset"]);
    assert_eq!(
        scan.actions,
        vec![
            Action::Named {
                name: word("errexit"),
                enable: true
            },
            Action::Named {
                name: word("nounset"),
                enable: true
            },
        ]
    );
    assert_eq!(scan.assign_from, None);
    // A name the option table does not know is the apply phase's error, not the
    // walk's: the word is still a name word.
    assert_eq!(
        walk(&["-o", "pipefail"]).actions,
        vec![Action::Named {
            name: word("pipefail"),
            enable: true
        }]
    );
}

/// fdshell's own forms are claimed only as the first word; anywhere else their
/// bytes are unknown flags (bash rejects `-eF` the same way).
#[test]
fn first_word_forms_are_claimed_only_at_word_zero() {
    assert_eq!(walk(&["-F"]).actions, vec![Action::ListFds]);
    assert_eq!(walk(&["-F"]).assign_from, None);
    assert_eq!(
        walk(&["--stdout-capture-limit", "5"]).actions,
        vec![Action::CaptureLimit { raw: word("5") }]
    );
    assert_eq!(
        walk(&["--stdout-capture-limit"]).actions,
        vec![Action::CaptureLimit { raw: word("") }],
        "a missing value word is the apply phase's error"
    );
    assert!(
        scan(&cmdline(&["-e", "-F"])).is_err(),
        "`-F` is not a flag byte"
    );
    assert!(
        scan(&cmdline(&["-e", "--stdout-capture-limit", "5"])).is_err(),
        "the long word is not a flag byte either"
    );
    assert!(scan(&cmdline(&["+F"])).is_err());
}

/// `--max-jobs` is claimed only as the first word; a missing value word is the
/// empty raw — the query form — and a word behind `-e` is an unknown flag.
#[test]
fn max_jobs_form_is_claimed_only_at_word_zero() {
    assert_eq!(
        walk(&["--max-jobs", "3"]).actions,
        vec![Action::MaxJobs { raw: word("3") }]
    );
    assert_eq!(
        walk(&["--max-jobs"]).actions,
        vec![Action::MaxJobs { raw: word("") }],
        "a missing value word is the query form"
    );
    assert!(
        scan(&cmdline(&["-e", "--max-jobs", "3"])).is_err(),
        "the long word is not a flag byte either"
    );
}

/// The walk aborts on the first bad byte, so a whole-list error applies nothing
/// (bash validates the whole word list first: `set -e -z` leaves `-e` off).
#[test]
fn unknown_byte_aborts_the_whole_walk() {
    for args in [
        &["-e", "-z"][..],
        &["-eu", "-z"][..],
        &["-eo", "errexit", "-z"][..],
        &["-e+u"][..],
    ] {
        let err = scan(&cmdline(args)).unwrap_err();
        assert!(
            matches!(
                err.current_context(),
                CmdError::ShellOptionUnknown("set", _)
            ),
            "{args:?}: {err:?}"
        );
    }
}
