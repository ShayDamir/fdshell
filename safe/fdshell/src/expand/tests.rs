#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::word_origin;
use sys::Origin;
use sys::ShortCStr;

#[test]
fn word_origin_leading_tilde_is_home() {
    assert_eq!(
        word_origin(b"~/src"),
        Origin::EnvVar(ShortCStr::from(c"HOME"))
    );
    assert_eq!(word_origin(b"~"), Origin::EnvVar(ShortCStr::from(c"HOME")));
}

#[test]
fn word_origin_interior_tilde_is_shell() {
    assert_eq!(word_origin(b"a~b"), Origin::Shell);
}

#[test]
fn word_origin_command_substitution_is_command_output() {
    assert_eq!(word_origin(b"$(echo hi)"), Origin::CommandOutput);
    assert_eq!(word_origin(b"a`echo hi`b"), Origin::CommandOutput);
}

#[test]
fn word_origin_literal_word_is_shell() {
    assert_eq!(word_origin(b"plain"), Origin::Shell);
    assert_eq!(word_origin(b""), Origin::Shell);
}
