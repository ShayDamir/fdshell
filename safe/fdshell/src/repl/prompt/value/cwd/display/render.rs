// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The rendering side of task #619's rules (the split is STYLE §2.2's, not a
//! separate contract): the root the displayed path has, the full rendering,
//! the `PROMPT_DIRTRIM` ellipsis rendering, and the basename for `\W`. Both
//! thresholds and every rule here are measured against bash 5.3.9 on
//! 2026-11-18; the measurements live in `display.rs`'s doc and the pins in
//! `cwd/tests.rs`.

use alloc::vec::Vec;

/// Which root the displayed path has: the `~` branch, an absolute origin, or
/// a relative one (D-619-3 keeps a relative origin relative).
pub(crate) enum Root {
    Tilde,
    Absolute,
    Relative,
}

/// The full rendering: root marker then the `/`-joined components. The empty
/// roots print as bash measures them (`[/][/]` at `/`, `[~][~]` at `$HOME`);
/// a relative root prints nothing. Appends into `out`.
pub(crate) fn full(root: &Root, components: &[&[u8]], out: &mut Vec<u8>) {
    match root {
        // The `~` root is itself one component's position: it prints, and
        // every component behind it takes a separator.
        Root::Tilde => out.extend_from_slice(b"~"),
        // The root `/` glues to the first component (bash's rendering); an
        // empty component list leaves it alone, which is bash's `[/][/]`.
        Root::Absolute => out.push(b'/'),
        Root::Relative => {}
    }
    let leading = matches!(root, Root::Tilde);
    for (i, component) in components.iter().enumerate() {
        if leading || i > 0 {
            out.push(b'/');
        }
        out.extend_from_slice(component);
    }
}

/// The ellipsis rendering: `...` replaces the leading components and the last
/// `n` are kept (measured `n=1 → .../8` on the plain branch and `~/.../3`
/// after `~`). The `~` keeps its root; the plain root is one of the replaced
/// leading components (measured `.../8`, no leading `/`). Appends into `out`.
pub(crate) fn trimmed(root: &Root, n: usize, components: &[&[u8]], out: &mut Vec<u8>) {
    let kept: &[&[u8]] = components
        .get(components.len().saturating_sub(n)..)
        .unwrap_or_default();
    if matches!(root, Root::Tilde) {
        out.extend_from_slice(b"~");
        out.push(b'/');
    }
    out.extend_from_slice(b"...");
    for component in kept {
        out.push(b'/');
        out.extend_from_slice(component);
    }
}

/// `\W`: the last component, or the root itself when the path has none
/// (measured `[~][~]` at `$HOME` and `[/][/]` at `/`). Appends into `out`.
pub(crate) fn basename(root: &Root, components: &[&[u8]], out: &mut Vec<u8>) {
    match components.last() {
        Some(component) => out.extend_from_slice(component),
        None => full(root, &[], out),
    }
}
