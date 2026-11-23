// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The two tables the width sum looks up, here because the module that sums
//! them must stay under the §2.2 line budget. Each table is sorted and
//! non-adjacent, and it holds **exactly** the ranges its boundary rows pin —
//! a range with no boundary row is a mutant source, so nothing is bulk-added
//! beyond what `tests.rs` can pin (epic #198 decision 1: hand-rolled, no new
//! dependency). The full lists from the data files and the unlisted-territory
//! answers are README's accepted divergences.

/// Combining marks (Mn/Me) whose printed width is 0: exactly the ranges the
/// test rows pin at both edges (Unicode 16.0.0 `UnicodeData.txt`, 2026-11-20).
pub(super) const COMBINING: &[(u32, u32)] = &[
    (0x0300, 0x036F),
    (0x1AB0, 0x1ACE),
    (0x1B00, 0x1B03),
    (0x1DC0, 0x1DFF),
    (0xFE00, 0xFE0F),
];

/// East Asian Wide/Fullwidth codepoints whose printed width is 2: exactly the
/// ranges the test rows pin at both edges (Unicode 16.0.0
/// `EastAsianWidth.txt`, 2026-11-20 — the fullwidth band `FF01–FF60` is in,
/// the halfwidth seam above it is not).
pub(super) const WIDE: &[(u32, u32)] = &[
    (0x1100, 0x115F),
    (0x2E80, 0x2E99),
    (0x2E9B, 0x2EF3),
    (0x4E00, 0xA48C),
    (0xA490, 0xA4C6),
    (0xFE10, 0xFE19),
    (0xFF01, 0xFF60),
];
