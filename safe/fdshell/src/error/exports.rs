//! export/unset errors (exports.rs).

/// [ExportError] Export errors
#[derive(displaydoc::Display, Debug)]
pub(crate) enum ExportError {
    /// internal inconsistency in export data
    InternalInconsistency,
    /// impossible — internal state is valid
    // Truly never: no site in the tree produces it, so no script can print it — the
    // proof is a repo-wide grep, and AGENTS.md's `dead_code` allowance keeps it.
    // Its live variant (`Io`) is the domain answer. `NulByte` left with task #667:
    // its sole producer was the `set_export` frame, and a declaration's value now
    // arrives as the `ImportedStr` the substitution pass already built, so no
    // site produces that context any more (STYLE §4.16 — vestigial).
    // Chore #529: excluded from later respawns.
    Never,
    /// I/O error
    Io,
}

impl core::error::Error for ExportError {}
