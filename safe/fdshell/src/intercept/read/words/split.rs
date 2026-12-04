// mutants: -C --lib -C --test -C read -C --test -C trap -- -E 'test(/^intercept::read::tests::/) | binary(read) | binary(trap)'

//! The splitter behind [`super::split_fields`]: the trim, the field ranges, and
//! the two answers — pad the missing targets, or hand the last one the tail.
//! They live here so the module that owns the `-p` operand stays inside the
//! line budget (STYLE §2.2); the docs keep the rules they came from.
//! The trim and the scan are driven by the current `IFS` (task #158); the
//! rules live in [`ifs_scan`] and mirror `crate::substitute::split::split_word`
//! for the shapes the two call sites share.

mod ifs_scan;

use alloc::vec::Vec;

pub(crate) use ifs_scan::field_ranges;

/// Whether `b` is IFS whitespace: one of space, tab, newline **and** in `ifs`.
/// CR is content, not IFS whitespace, and bash does not strip it.
pub(super) fn is_ifs_ws(b: u8, ifs: &[u8]) -> bool {
    matches!(b, b' ' | b'\t' | b'\n') && ifs.contains(&b)
}

/// Drop the leading and trailing IFS-whitespace bytes. An empty `ifs` trims
/// nothing: bash hands the first target the whole untrimmed line.
pub(super) fn trim_edges<'a>(data: &'a [u8], ifs: &[u8]) -> &'a [u8] {
    let mut core = data;
    while let Some((b, rest)) = core.split_first() {
        core = if is_ifs_ws(*b, ifs) { rest } else { break };
    }
    while let Some((b, rest)) = core.split_last() {
        core = if is_ifs_ws(*b, ifs) { rest } else { break };
    }

    core
}

/// Fewer fields than targets: every field keeps its own text, the missing
/// targets get empty values.
pub(super) fn pad(ranges: &[(usize, usize)], line: &[u8], num_targets: usize) -> Vec<Vec<u8>> {
    let mut fields = Vec::with_capacity(num_targets);
    for &(start, end) in ranges {
        if let Some(field) = line.get(start..end) {
            fields.push(field.to_vec());
        }
    }
    while fields.len() < num_targets {
        fields.push(Vec::new());
    }

    fields
}

/// The first `num_targets - 1` fields individually, then the last target takes
/// the trimmed line's tail from its first field's start — internal separators
/// included. `num_targets == 1` takes the whole trimmed line, and an exact
/// field count is this rule's degenerate case. `num_targets >= 1` is
/// guaranteed by `collect_targets`.
pub(super) fn head_and_tail(
    ranges: &[(usize, usize)],
    line: &[u8],
    num_targets: usize,
) -> Vec<Vec<u8>> {
    let mut result: Vec<Vec<u8>> = Vec::with_capacity(num_targets);
    for &(start, end) in ranges.iter().take(num_targets - 1) {
        if let Some(field) = line.get(start..end) {
            result.push(field.to_vec());
        }
    }

    if let Some(&(start, _)) = ranges.get(num_targets - 1)
        && let Some(tail) = line.get(start..)
    {
        result.push(tail.to_vec());
    }

    result
}
