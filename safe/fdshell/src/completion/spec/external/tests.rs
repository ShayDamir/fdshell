#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use super::super::kind::ArgKind;
use super::parse;

#[derive(Debug, PartialEq)]
enum KindSummary {
    Free,
    File,
    Values(Vec<Vec<u8>>),
}

#[derive(Debug, PartialEq)]
struct FlagSummary {
    short: Option<u8>,
    long: Option<Vec<u8>>,
    arg: Option<(KindSummary, bool)>,
    single_use: bool,
    no_file: bool,
}

/// The materialized spec for `name`, as owned summaries.
fn summarize(input: &[u8], name: &[u8]) -> Option<(Vec<FlagSummary>, KindSummary, bool)> {
    let parsed = parse(input);
    let found = parsed.lookup(name)?;
    let spec = found.spec();
    let flags = spec
        .flags
        .iter()
        .map(|flag| FlagSummary {
            short: flag.short,
            long: flag.long.map(<[u8]>::to_vec),
            arg: flag.arg.map(|arg| (summarize_kind(arg.kind), arg.required)),
            single_use: flag.single_use,
            no_file: flag.no_file,
        })
        .collect();
    Some((flags, summarize_kind(spec.positional), spec.no_file))
}

fn summarize_kind(kind: ArgKind) -> KindSummary {
    match kind {
        ArgKind::Free => KindSummary::Free,
        ArgKind::File => KindSummary::File,
        ArgKind::Values(values) => {
            KindSummary::Values(values.iter().map(|bytes| bytes.to_vec()).collect())
        }
    }
}

const DEMO: &[u8] = b"command=demo\npositional=file\nflag=-o|--output;arg=values:ONE,TWO;required;single_use\nflag=--data;arg=file;required;no_file\nflag=-h|--help\nno_file=false\n";

#[test]
fn a_well_formed_block_materializes() {
    assert_eq!(
        summarize(DEMO, b"demo"),
        Some((
            alloc::vec![
                FlagSummary {
                    short: Some(b'o'),
                    long: Some(b"--output".to_vec()),
                    arg: Some((
                        KindSummary::Values(alloc::vec![b"ONE".to_vec(), b"TWO".to_vec()]),
                        true
                    )),
                    single_use: true,
                    no_file: false,
                },
                FlagSummary {
                    short: None,
                    long: Some(b"--data".to_vec()),
                    arg: Some((KindSummary::File, true)),
                    single_use: false,
                    no_file: true,
                },
                FlagSummary {
                    short: Some(b'h'),
                    long: Some(b"--help".to_vec()),
                    arg: None,
                    single_use: false,
                    no_file: false,
                },
            ],
            KindSummary::File,
            false,
        ))
    );
}

#[test]
fn positional_values_and_no_file_default() {
    let input = b"command=pick\npositional=values:A,B\n";
    assert_eq!(
        summarize(input, b"pick"),
        Some((
            Vec::new(),
            KindSummary::Values(alloc::vec![b"A".to_vec(), b"B".to_vec()]),
            false
        ))
    );
    let input = b"command=pick\npositional=file\nno_file=true\n";
    assert!(summarize(input, b"pick").unwrap().2);
}

#[test]
fn crlf_and_comments_are_tolerated() {
    let input = b"# leading\r\ncommand=demo\r\npositional=file\r\n# trailing\r\n";
    assert!(summarize(input, b"demo").is_some());
}

#[test]
fn multiple_blocks_and_empty_inputs() {
    let input = b"command=one\npositional=free\n\ncommand=two\npositional=file\n";
    assert!(summarize(input, b"one").is_some());
    assert!(summarize(input, b"two").is_some());
    assert!(summarize(b"", b"one").is_none());
    assert!(summarize(b"\n\n", b"one").is_none());
    assert!(summarize(b"# only a comment\n", b"one").is_none());
}

#[test]
fn incomplete_blocks_are_rejected() {
    assert!(summarize(b"positional=file\n", b"demo").is_none());
    assert!(summarize(b"command=demo\n", b"demo").is_none());
}

#[test]
fn malformed_blocks_are_rejected() {
    let cases: [&[u8]; _] = [
        b"command=demo\npositional=file\nbogus=1\n",
        b"command=demo\ncommand=other\npositional=file\n",
        b"command=demo\npositional=file\npositional=free\n",
        b"command=demo\npositional=file\nno_file=maybe\n",
        b"command=demo\npositional=file\nno_file=true\nno_file=false\n",
        b"command=demo\npositional=glob\n",
        b"command=demo\npositional=file\nflag=--data;arg=glob\n",
        b"command=demo\npositional=file\nflag=-o;required\n",
        b"command=demo\npositional=file\nflag=-o;bogus\n",
        b"command=demo\npositional=file\nflag=-o;arg=file;arg=file\n",
        b"command=demo\npositional=file\nflag=-\n",
        b"command=demo\npositional=file\nflag=--\n",
        b"command=demo\npositional=file\nflag=-ab\n",
        b"command=demo\npositional=file\nflag=-o|--output|--extra\n",
        b"command=\npositional=file\n",
        b"command=-demo\npositional=file\n",
        b"command=de mo\npositional=file\n",
        b"command=demo\npositional=values:\n",
        b"command=demo\npositional=file\nno equals\n",
    ];
    for bad in cases {
        assert!(summarize(bad, b"demo").is_none(), "{bad:?}");
    }
}

#[test]
fn duplicate_flags_within_a_block_are_rejected() {
    assert!(
        summarize(
            b"command=demo\npositional=file\nflag=-o|--output\nflag=-o|--other\n",
            b"demo"
        )
        .is_none()
    );
    assert!(
        summarize(
            b"command=demo\npositional=file\nflag=--output\nflag=--output\n",
            b"demo"
        )
        .is_none()
    );
}

#[test]
fn a_bad_block_does_not_sink_a_sibling() {
    let input = b"command=bad\npositional=glob\n\ncommand=good\npositional=file\n";
    assert!(summarize(input, b"bad").is_none());
    assert!(summarize(input, b"good").is_some());
}

#[test]
fn the_first_valid_spec_for_a_command_wins() {
    let input = b"command=demo\npositional=free\n\ncommand=demo\npositional=file\n";
    assert_eq!(
        summarize(input, b"demo"),
        Some((Vec::new(), KindSummary::Free, false))
    );
}

fn many_specs(count: usize) -> Vec<u8> {
    let mut input = Vec::new();
    for index in 0..count {
        input.extend_from_slice(
            alloc::format!("command=cmd{index}\npositional=free\n\n").as_bytes(),
        );
    }
    input
}

#[test]
fn the_spec_cap_drops_blocks_beyond_it() {
    assert!(summarize(&many_specs(64), b"cmd63").is_some());
    assert!(summarize(&many_specs(65), b"cmd64").is_none());
}

fn many_flags(count: usize) -> Vec<u8> {
    let mut input = Vec::from(b"command=demo\npositional=file\n");
    for index in 0..count {
        input.extend_from_slice(alloc::format!("flag=--f{index}\n").as_bytes());
    }
    input
}

#[test]
fn the_flag_cap_rejects_a_block() {
    assert!(summarize(&many_flags(32), b"demo").is_some());
    assert!(summarize(&many_flags(33), b"demo").is_none());
}

fn many_values(count: usize) -> Vec<u8> {
    let mut input = Vec::from(b"command=demo\npositional=values:");
    for index in 0..count {
        if index > 0 {
            input.push(b',');
        }
        input.extend_from_slice(alloc::format!("v{index}").as_bytes());
    }
    input.push(b'\n');
    input
}

#[test]
fn the_values_cap_rejects_a_block() {
    assert!(summarize(&many_values(64), b"demo").is_some());
    assert!(summarize(&many_values(65), b"demo").is_none());
}

#[test]
fn the_byte_cap_empties_the_batch() {
    let mut input = Vec::from(DEMO);
    input.resize(crate::completion::budget::MAX_SPEC_BYTES, b'#');
    assert!(summarize(&input, b"demo").is_some());
    input.push(b'#');
    assert!(summarize(&input, b"demo").is_none());
}
