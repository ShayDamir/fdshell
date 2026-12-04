// mutants: -C --lib -C --test -C read -C --test -C trap -- -E 'test(/^intercept::read::tests::/) | binary(read) | binary(trap)'

//! The IFS-driven byte scan behind [`super::field_ranges`] (task #158). One
//! rule, two call sites: `crate::substitute::split::split_word` documents the
//! rules for expanded words and its pins mirror this scanner's; keep the pins
//! mirrored, neither file paraphrases the other. Where bash's measurement of
//! the two call sites disagrees — here a whitespace run merges with an
//! adjacent delimiter into one boundary (`IFS=' :'` answers two fields for
//! `a : b`, measured on bash 5.3.20), while `split_word`'s pins keep the
//! non-merge for the run **before** the delimiter — bash wins, and the
//! cross-check pins tie the two implementations on the shapes they share: no
//! whitespace in `IFS`.

use alloc::vec::Vec;
use core::cmp::Ordering;

use super::is_ifs_ws;

/// The `(start, end)` range of each field of `line`, delimited by `ifs` bytes.
/// `line` arrives edge-trimmed (`super::trim_edges`); the final flush is
/// conditional, so a delimiter at the very end produces no trailing empty
/// field. An empty `ifs` delimits nothing: the whole text is one field.
pub(crate) fn field_ranges(line: &[u8], ifs: &[u8]) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while let Some(&b) = line.get(i) {
        if !ifs.contains(&b) {
            i += 1;
            continue;
        }
        let end = zone_end(line, i, ifs);
        scan_zone(line, i, end, ifs, start, &mut ranges);
        start = end;
        i = end;
    }
    if matches!(start.cmp(&line.len()), Ordering::Less) {
        ranges.push((start, line.len()));
    }

    ranges
}

/// The exclusive end of the delimiter zone opening at `start`.
fn zone_end(line: &[u8], start: usize, ifs: &[u8]) -> usize {
    let mut end = start;
    while matches!(line.get(end), Some(&b) if ifs.contains(&b)) {
        end += 1;
    }

    end
}

/// Emit the fields the delimiter zone `[zone_start, zone_end)` closes, given
/// the open field `(open, zone_start)`; the caller resumes the open field at
/// the zone's end. Each non-whitespace `ifs` byte is its own boundary, so a
/// zone holding one yields a field per boundary — the zero-length fields
/// between adjacent boundaries included — and a whitespace run merges with an
/// adjacent delimiter into that delimiter's boundary. A zone of pure
/// whitespace is one boundary that closes a field only if that field is
/// non-empty: the edge trims and the collapsed runs live in that rule.
fn scan_zone(
    line: &[u8],
    zone_start: usize,
    zone_end: usize,
    ifs: &[u8],
    open: usize,
    ranges: &mut Vec<(usize, usize)>,
) {
    let mut prev_end = open;
    let mut run_start = Option::<usize>::None;
    let mut i = zone_start;
    while i < zone_end {
        let Some(&b) = line.get(i) else { break };
        if is_ifs_ws(b, ifs) {
            run_start = run_start.or(Some(i));
            i += 1;
            continue;
        }
        let merged = run_start.take().unwrap_or(i);
        ranges.push((prev_end, merged));
        prev_end = i + 1;
        i += 1;
    }

    if run_start.is_some() && matches!(prev_end.cmp(&zone_start), Ordering::Less) {
        // The zone ends inside a whitespace run; it had no delimiter byte, so
        // the run is the zone's one boundary — non-empty fields only.
        ranges.push((prev_end, zone_start));
    }
}
