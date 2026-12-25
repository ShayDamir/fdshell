// mutants: -C --lib -C --test -C umask -- -E 'test(/^parse::umask_mode::/) | binary(umask)'

//! The `-S` line (task #554): how bash prints a mask — one letter per allowed
//! bit. The AST and its evaluation stay in `symbolic`.

use alloc::vec::Vec;

/// The body of a `-S` line, bash's `print_symbolic_umask`: a letter per allowed bit.
pub(crate) fn symbolic_text(mask: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, (label, class)) in [("u=", 0o700), ("g=", 0o070), ("o=", 0o007)]
        .iter()
        .enumerate()
    {
        if i != 0 {
            out.push(b',');
        }
        out.extend_from_slice(label.as_bytes());
        write_class(mask, *class, &mut out);
    }
    out
}

/// One class of that line: `r`, `w`, `x` for every bit the mask leaves clear.
fn write_class(mask: u32, class: u32, out: &mut Vec<u8>) {
    for (bit, letter) in [(0o444, b'r'), (0o222, b'w'), (0o111, b'x')] {
        if mask & (bit & class) == 0 {
            out.push(letter);
        }
    }
}
