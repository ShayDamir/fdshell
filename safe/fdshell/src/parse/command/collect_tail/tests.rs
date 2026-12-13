#![allow(clippy::unwrap_used)]
use crate::parse::command::parse_command;
use crate::parse::heredoc::{HeredocBody, layout};
use crate::parse::token::tokenize_statement;
use crate::parse::{CommandLine, Token};
use crate::redirect::RedirectSource;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use sys::Position;

/// `(tokens, heredoc specs)` of the statement, as `parse_command` receives them.
fn parts(line: &[u8]) -> (Vec<Token>, Vec<HeredocBody>) {
    let tokens = tokenize_statement(line).unwrap();
    let specs = layout(line, &tokens).unwrap();
    (tokens, specs)
}

/// The whole chain: `parse_command` drives the loop this module owns, with the
/// command slot **open** (the redirections-only family) or **closed** (a command
/// word of its own).
fn built(line: &[u8]) -> CommandLine {
    let (tokens, specs) = parts(line);
    parse_command(&tokens, line, &specs, Position::new(1, 1)).unwrap()
}

/// `(fd, target)` of each redirect — the shape, with the mask plumbing ignored:
/// the path text, `dupN`, `close`, `heredoc`, the here-string word.
fn shape(cmd: &CommandLine) -> Vec<(i32, Vec<u8>)> {
    cmd.redirects
        .iter()
        .map(|r| (r.export_to, target(&r.source)))
        .collect()
}

fn target(source: &RedirectSource) -> Vec<u8> {
    match source {
        RedirectSource::Path { path, .. }
        | RedirectSource::Var(path)
        | RedirectSource::HereString { word: path, .. } => path.as_bytes().unwrap_or(&[]).to_vec(),
        RedirectSource::Dup(from) => format!("dup{from}").into_bytes(),
        RedirectSource::DupWord { word, .. } => word.as_bytes().unwrap_or(&[]).to_vec(),
        RedirectSource::Close => Vec::from(b"close".as_slice()),
        RedirectSource::HereDoc { .. } => Vec::from(b"heredoc".as_slice()),
    }
}

/// The names of the scoped prefix, in order.
fn names(cmd: &CommandLine) -> Vec<String> {
    cmd.env_assigns
        .iter()
        .map(|a| String::from_utf8(a.name.as_bytes().unwrap_or(&[]).to_vec()).unwrap())
        .collect()
}

/// POSIX #2.9: an assignment-shaped word never takes the **open** slot — it
/// joins the scoped prefix and the slot stays open, so the statement is the
/// empty-command-word family and **both** assignments apply (bash creates the
/// file and keeps both, measured rc 0).
#[test]
fn an_assignment_word_joins_the_prefix_instead_of_the_slot() {
    let cmd = built(b"x=1 > a y=2");
    assert!(cmd.command.is_empty());
    assert_eq!(names(&cmd), vec![String::from("x"), String::from("y")]);
    assert!(cmd.args.is_empty());
    assert_eq!(shape(&cmd), vec![(1, b"a".to_vec())]);
}

/// The control: a **plain** word behind a redirect word does take the slot —
/// the command name of `>f g` is `g`, exactly as `redirect_first` documents.
#[test]
fn a_plain_word_behind_a_redirect_still_takes_the_slot() {
    let cmd = built(b"x=1 > a cat");
    assert!(cmd.command.eq_bytes(b"cat"));
    assert_eq!(names(&cmd), vec![String::from("x")]);
    assert!(cmd.args.is_empty());
    assert_eq!(shape(&cmd), vec![(1, b"a".to_vec())]);
}

/// And the closed-slot caller is untouched: with a command word of its own, the
/// assignment words before it are the prefix and its own words are arguments —
/// the rule `command_args::finish_command` has always had.
#[test]
fn the_closed_slot_caller_keeps_the_command_word_and_the_prefix() {
    let cmd = built(b"x=1 cat > a");
    assert!(cmd.command.eq_bytes(b"cat"));
    assert_eq!(names(&cmd), vec![String::from("x")]);
    assert!(cmd.args.is_empty());
    assert_eq!(shape(&cmd), vec![(1, b"a".to_vec())]);
}
