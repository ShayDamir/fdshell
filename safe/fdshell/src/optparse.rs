// mutants: -C --lib -C --test -C command -C --test -C type_cmd -- -E 'test(/^optparse::/) | binary(command) | binary(type_cmd)'

//! The option-word grammar, stated once (task #694). It reads the leading words
//! of a list and answers which of them are options — one word of accepted
//! letters, a cluster read letter by letter — where `--` ends the options and is
//! consumed, a lone `-` is data, the first non-option word starts the operand
//! list, and an unknown letter rejects the word it sits in.
//!
//! What is data here is what each surface *accepts* (bash's optstring), the name
//! its message carries and the usage line bash renders from that optstring, plus
//! the word list the surface reads. What stays with each surface is what a letter
//! *means*, its wording and its status — the shape of
//!
//! LESSONS: "The shared lookup chain takes its arm set as data; each surface keeps its own wording, status rule and divergences"
//!
//! and the reason the list, not the layer, is an argument: the two spelling layers
//! of
//!
//! LESSONS: "A name rule has two layers: the parse keywords judge the word as written, the runtime builtins judge the operand"
//!
//! hand in different lists, so the grammar cannot own one.
//!
//! The letters layer is where the surfaces legitimately differ: `getopts` reports
//! an unknown option and **continues** (`intercept/getopts/scan.rs`, task #590),
//! while an answering builtin stops at it with bash's usage pair. The word
//! boundary — data, terminator, option word — is the half said once, and both
//! scanners ask [`word_class`] for it.

use alloc::vec::Vec;

/// What one surface accepts: the letters of its bash optstring, the name bash
/// puts in front of both of its lines, and bash's usage line — which bash renders
/// from that same optstring, so the table and the message cannot drift.
pub(crate) struct Spec {
    pub(crate) letters: &'static [u8],
    pub(crate) name: &'static [u8],
    pub(crate) usage: &'static [u8],
    /// The long-documentation body after the first line, already indented,
    /// for a `--help` word at a word start; `None` keeps the pair answer.
    pub(crate) help: Option<&'static [u8]>,
}

/// Which side of the option boundary a word sits on, in the spelling the caller
/// hands in — the as-written word for a parse-level surface, the expanded operand
/// for a runtime one.
#[derive(Debug, PartialEq)]
pub(crate) enum Boundary {
    /// Not an option word, so an operand; the lone `-` is here too (bash keeps
    /// it as data: `command - echo` runs a command named `-`).
    Data,
    /// `--`: it ends the options, and it is consumed — the operands start after
    /// it, never with it.
    Terminator,
    /// An option word: its letters are the surface's own to judge.
    OptionWord,
}

/// The one decision every option-word scan makes before it looks at a letter.
pub(crate) fn word_class(bytes: &[u8]) -> Boundary {
    if bytes.first() != Some(&b'-') || bytes.len() < 2 {
        return Boundary::Data;
    }
    if bytes == b"--" {
        return Boundary::Terminator;
    }
    Boundary::OptionWord
}

/// The scan's answer: the letters it accepted, in the order it read them, and
/// where the operands begin; a rejection names the letter, not the word — bash's
/// message for `-px` says `-x` (measured).
#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    Accepted {
        letters: Vec<u8>,
        operands_from: usize,
    },
    Rejected {
        letter: u8,
    },
    /// A `--help` word at a word start on a surface whose spec carries a
    /// long-documentation body.
    Help,
}

/// Scan `words` against `spec`. Only the leading words are options: the first
/// word that is not stops the scan and everything from it on is operands.
pub(crate) fn scan(words: &[&[u8]], spec: &Spec) -> Outcome {
    let mut letters: Vec<u8> = Vec::new();
    for (index, word) in words.iter().enumerate() {
        match word_class(word) {
            Boundary::Data => return accepted(letters, index),
            Boundary::Terminator => return accepted(letters, index + 1),
            Boundary::OptionWord => {
                if spec.help.is_some() && *word == b"--help" as &[u8] {
                    return Outcome::Help;
                }
                for byte in word.iter().skip(1) {
                    if !spec.letters.contains(byte) {
                        return Outcome::Rejected { letter: *byte };
                    }
                    letters.push(*byte);
                }
            }
        }
    }
    accepted(letters, words.len())
}

/// The two answers of an accepted scan share one constructor so the two index
/// rules stay honest next to each other.
fn accepted(letters: Vec<u8>, operands_from: usize) -> Outcome {
    Outcome::Accepted {
        letters,
        operands_from,
    }
}

/// bash's pair of lines for a letter the optstring does not hold, assembled from
/// the spec's own name and usage line, with no `line N:` field (the house
/// runtime-report rule). Each surface writes the message with its own writer and
/// keeps bash's status 2.
pub(crate) fn rejected_message(spec: &Spec, letter: u8) -> Vec<u8> {
    pair(spec, letter, b": invalid option\n")
}

/// The same loop's other complaint: a value letter with no operand left, which
/// shares the pair's skeleton and its status.
pub(crate) fn missing_operand_message(spec: &Spec, letter: u8) -> Vec<u8> {
    pair(spec, letter, b": option requires an argument\n")
}

/// bash's long documentation for `--help`, assembled from the spec's own name
/// and usage line so the first line cannot drift from the pair's usage line,
/// then the body; `None` when the surface carries no help arm.
pub(crate) fn help_message(spec: &Spec) -> Option<Vec<u8>> {
    let body = spec.help?;
    Some([spec.name, b": ", spec.usage, b"\n", body].concat())
}

/// The two lines both complaints share: `<name>: -<letter>: <complaint>`, then
/// `<name>: usage: <usage>`.
fn pair(spec: &Spec, letter: u8, complaint: &[u8]) -> Vec<u8> {
    [
        spec.name,
        b": -",
        &[letter],
        complaint,
        spec.name,
        b": usage: ",
        spec.usage,
        b"\n",
    ]
    .concat()
}

#[cfg(test)]
mod tests;
