#![allow(clippy::unwrap_used)]

use alloc::vec::Vec;

use sys::ImportedStr;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::repl::prompt::decode::Markers;
use crate::repl::prompt::decode::decode;
use crate::repl::prompt::render::PromptVars;
use crate::repl::prompt::segment::{Segment, ValueEscape};
use crate::repl::prompt::value::{NoValues, Values};
use crate::state::ShellState;

/// A provider answering for exactly one escape: the seam's substitution arm,
/// with every other placeholder keeping its literal text.
struct Shout;

impl Values for Shout {
    fn value(&self, esc: ValueEscape, out: &mut Vec<u8>) -> bool {
        if esc == ValueEscape::Username {
            out.extend_from_slice(b"me");
            return true;
        }
        false
    }
}

/// A provider whose answer carries the bytes an expansion stage acts on: a `$`
/// naming a set variable and a `~` with a `HOME` set.
struct Dollarish;

impl Values for Dollarish {
    fn value(&self, esc: ValueEscape, out: &mut Vec<u8>) -> bool {
        if esc == ValueEscape::Username {
            out.extend_from_slice(b"me$hello~");
            return true;
        }
        false
    }
}

/// A state with the variable a run can name (`hello`), and `HOME` so a `~` would
/// move if the bytes of a provider answer were scanned (they are not).
fn cell() -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    for (name, value) in [(c"hello", c"V"), (c"HOME", c"/h/o/m/e")] {
        cell.borrow_mut()
            .unwrap()
            .strings
            .insert(ShortCStr::from(name), ImportedStr::shell(value.into()));
    }
    cell
}

/// Render `record` into one buffer, returning `(bytes, width)`.
fn rendered(
    record: &[Segment],
    values: &dyn Values,
    policy: PromptVars,
    cell: &ForkCell<ShellState>,
) -> (Vec<u8>, usize) {
    let mut out = Vec::new();
    let width = super::render_into(record, values, policy, cell, &mut out);
    (out, width)
}

/// The bytes `resolve` draws from a record.
fn drawn(
    record: &[Segment],
    values: &dyn Values,
    policy: PromptVars,
    cell: &ForkCell<ShellState>,
) -> Vec<u8> {
    rendered(record, values, policy, cell).0
}

/// Decode and render one prompt, the way `resolve` does.
fn run(input: &[u8], values: &dyn Values, policy: PromptVars) -> Vec<u8> {
    drawn(&decode(input, Markers::Bytes), values, policy, &cell())
}

#[test]
fn the_renderer_concatenates_every_run_as_bash_draws_it() {
    // The bash-measured byte stream for `a\[…\]C` (task #616): the region is
    // drawn and the toggling markers consumed.
    assert_eq!(
        run(br"a\[\033[31mB\033[0m\]C", &NoValues, PromptVars::On),
        b"a\x1b[31mB\x1b[0mC",
    );
}

#[test]
fn a_provider_substitutes_its_value_and_the_rest_stays_literal() {
    assert_eq!(run(br"\u\v", &Shout, PromptVars::On), b"me\\v");
}

#[test]
fn no_values_renders_the_default_prompt_byte_identically() {
    // Decision D2: the default `PS1` is all value escapes and the no-values
    // provider answers `None` — which is what keeps the verbatim pins green.
    assert_eq!(run(br"\s-\v\$ ", &NoValues, PromptVars::On), br"\s-\v\$ ",);
}

#[test]
fn a_provider_answer_is_data_and_never_a_trigger() {
    // D-620-2: a provider's bytes are pasted verbatim, never scanned — the rule
    // that reproduces bash's measured `\$v` row. Scanned, this answer would draw
    // `meworld/h/o/m/e`.
    assert_eq!(run(br"\u", &Dollarish, PromptVars::On), b"me$hello~");
}

#[test]
fn promptvars_off_skips_the_expansion_only() {
    // Measured (`shopt -u promptvars` + `a"b$v"c ` → verbatim): the decoder has
    // already run — task #616's `\a` pins stay put — and quote removal is part of
    // the skipped expansion.
    assert_eq!(
        run(br#"a\"b$hello\"c"#, &NoValues, PromptVars::Off),
        br#"a\"b$hello\"c"#
    );
    assert_eq!(
        run(br#"a\"b$hello\"c"#, &NoValues, PromptVars::On),
        b"a\"bV\"c"
    );
}

#[test]
fn the_rendered_bytes_and_width_keep_the_kinds_rule() {
    // D-620-1: with `promptvars` on, the `NonPrinting` run's bytes are the
    // expanded ones (`a$hello` → `aV`) but contribute 0 width; the two visible
    // runs contribute one column each.
    let (bytes, width) = rendered(
        &decode(br"a\[a$hello\]C", Markers::Bytes),
        &NoValues,
        PromptVars::On,
        &cell(),
    );
    assert_eq!(bytes, b"aaVC");
    assert_eq!(width, 2);
}
