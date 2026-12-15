use super::*;

#[test]
fn a_flag_set_alone_answers_true() {
    let mut state = ShellState::new();
    state.options |= options::STRICT;
    assert!(state.option_on(options::STRICT));
    assert!(state.strict());
}

#[test]
fn a_flag_off_with_another_bit_set_answers_false() {
    let mut state = ShellState::new();
    state.options |= options::NOUNSET;
    assert!(!state.option_on(options::STRICT));
    assert!(!state.strict());
}

#[test]
fn monitor_off_by_default_on_after_a_set() {
    // Off on a fresh state — bash's non-interactive `$-` has no `m` (task #684) —
    // and on after the option layer's own toggle (`options::set` is what `set -m`,
    // `set -o monitor` and `shopt` all use).
    let mut state = ShellState::new();
    assert!(!state.monitor());
    state.options = options::set(options::DEFAULTS, options::MONITOR, true);
    assert!(state.monitor());
    state.options = options::set(state.options, options::MONITOR, false);
    assert!(!state.monitor());
}

#[test]
fn posix_off_by_default_on_after_a_set() {
    // Off on a fresh state — bash's non-interactive `$-` has no byte for it
    // (task #631) — and on after the option layer's own toggle, the one
    // `set -o posix` and `shopt -s posix` both run.
    let mut state = ShellState::new();
    assert!(!state.posix());
    state.options = options::set(options::DEFAULTS, options::POSIX, true);
    assert!(state.posix());
    state.options = options::set(state.options, options::POSIX, false);
    assert!(!state.posix());
}
