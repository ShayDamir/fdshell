#![allow(clippy::unwrap_used)]

use super::*;
use alloc::vec;

/// The argument words as the parser sees them, straight off a parsed command line.
fn args(words: &[&str]) -> Vec<ShortCStr> {
    words
        .iter()
        .map(|word| ShortCStr::from_vec(word.as_bytes().to_vec()).unwrap())
        .collect()
}

/// The measured matrix (bash 5.3.9, `bash -c`): the **last** flag seen picks the
/// shape, across words or inside a cluster, and no flags at all is the plain
/// report line. Consumption follows the shape — the row below for each cell is in
/// `safe/fdshell/tests/jobs.rs`.
#[test]
fn the_last_flag_seen_picks_the_shape() {
    let cases: Vec<(&[&str], Format)> = vec![
        (&[], Format::Report { pgid_column: false }),
        (&["-l"], Format::Report { pgid_column: true }),
        (&["-p"], Format::PidList),
        (&["-pl"], Format::Report { pgid_column: true }),
        (&["-lp"], Format::PidList),
        (&["-p", "-l"], Format::Report { pgid_column: true }),
        (&["-l", "-p"], Format::PidList),
    ];
    for (words, want) in cases {
        let (got, specs) = parse(&args(words), "jobs").unwrap();
        assert_eq!(got, want, "`jobs {}`", words.join(" "));
        assert!(
            specs.is_empty(),
            "`jobs {}` has no operand",
            words.join(" ")
        );
    }
}

/// Task #678's sort: a flag stays a flag and every job-ID word becomes an operand,
/// either way round and in any number. The shape still comes from the flags alone —
/// the matrix above is unchanged by a ride-along operand — and what an operand
/// picks is the resolver's rule (`state/jobs/spec.rs`), so this pin is only the
/// sorting.
#[test]
fn flags_and_job_ids_are_sorted_into_their_own_lists() {
    let cases: Vec<(&[&str], Format, usize)> = vec![
        (&["-l", "%1"], Format::Report { pgid_column: true }, 1),
        (&["%1", "-p"], Format::PidList, 1),
        (&["%2", "%1"], Format::Report { pgid_column: false }, 2),
        (&["-p", "%sleep", "%?x"], Format::PidList, 2),
        (&["%1"], Format::Report { pgid_column: false }, 1),
    ];
    for (words, want_format, want_operands) in cases {
        let (got_format, specs) = parse(&args(words), "jobs").unwrap();
        assert_eq!(got_format, want_format, "`jobs {}`", words.join(" "));
        assert_eq!(specs.len(), want_operands, "`jobs {}`", words.join(" "));
    }
}

/// The words `jobs` rejects: bash's no-ops (`-x`, `--`, the bare `-`) never reach
/// the printing here. bash itself rejects `foo` and a cluster mixing a third letter
/// in, but answers the rest — `-x` silently at rc 0, `--` and the bare `-` (with its
/// leading-`%` warning) by listing everything, and `%1` by listing that job
/// (measured, task #678); fdshell rejects them all, and README task #677 records
/// the divergence family. The arg the user typed is the §4.2 data the variant
/// carries.
#[test]
fn every_word_that_is_not_one_of_the_two_flags_is_rejected() {
    for arg in ["foo", "-x", "--", "-", "-px"] {
        let report = parse(&args(&[arg]), "jobs").unwrap_err();
        assert!(
            matches!(
                report.current_context(),
                CmdError::InvalidArgument { arg: "jobs" }
            ),
            "the arg `{arg}` must be rejected"
        );
    }
}
