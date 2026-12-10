#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use super::render;
use alloc::vec::Vec;
use sys::ShortCStr;

/// Render `bytes` at fixed timings; every successful outcome ends with the
/// newline bash appends (`fprintf(fp, "%s\n")`).
fn render_bytes(bytes: &[u8], real: u64, user: u64, sys: u64) -> Vec<u8> {
    render(
        &ShortCStr::from_vec(bytes.to_vec()).unwrap(),
        real,
        user,
        sys,
    )
    .unwrap()
}

fn rendered(bytes: &[u8]) -> Result<Vec<u8>, u8> {
    render(&ShortCStr::from_vec(bytes.to_vec()).unwrap(), 0, 0, 0)
}

#[test]
fn the_three_units_render_at_default_precision() {
    assert_eq!(render_bytes(b"%R", 104_000, 0, 0), b"0.104\n");
    assert_eq!(render_bytes(b"%U", 0, 20_000, 0), b"0.020\n");
    assert_eq!(render_bytes(b"%S", 0, 0, 10_000), b"0.010\n");
    // `%E` behaves as `%R` (bash's source, `*s == 'R' || *s == 'E'`).
    assert_eq!(render_bytes(b"%E", 104_000, 0, 0), b"0.104\n");
}

#[test]
fn precision_and_minutes_extenders_render() {
    assert_eq!(render_bytes(b"%2R", 104_000, 0, 0), b"0.10\n");
    // `%0R`: no decimal point, no fraction.
    assert_eq!(render_bytes(b"%0R", 104_000, 0, 0), b"0\n");
    // `%lR`: the minutes form, no zero padding.
    assert_eq!(render_bytes(b"%lR", 61_234_567, 0, 0), b"1m1.235s\n");
    // `%3lR` is the same form at the default precision.
    assert_eq!(render_bytes(b"%3lR", 61_234_567, 0, 0), b"1m1.235s\n");
}

#[test]
fn percent_forms_render_literally() {
    assert_eq!(render_bytes(b"a%%b", 0, 0, 0), b"a%b\n");
    // A lone `%` at the very end is copied literally (bash: `s[1] == '\0'`).
    assert_eq!(render_bytes(b"%", 0, 0, 0), b"%\n");
}

#[test]
fn percent_cpu_renders_the_integer_part_only() {
    // (user+sys) * 10000 / real = 1000 → 10.00; the fraction is always `00`.
    assert_eq!(render_bytes(b"%P", 100_000, 10_000, 0), b"10.00\n");
    // cpu = 194 → the integer part 1, the fraction `00` (bash's quirk).
    assert_eq!(render_bytes(b"%P", 100_000, 19_400, 0), b"19.00\n");
}

#[test]
fn invalid_characters_answer_the_offending_byte() {
    // bash has no `%p` (processor) and no `%L` (max RSS): both are invalid.
    assert_eq!(rendered(b"%q"), Err(b'q'));
    assert_eq!(rendered(b"%p"), Err(b'p'));
    assert_eq!(rendered(b"%L"), Err(b'L'));
    // `P` must follow `%` directly: `%100P` invalidates at the `0`.
    assert_eq!(rendered(b"%100P"), Err(b'0'));
    // A format ending in `%`+digit/`l` names NUL — bash reads `*s` (0).
    assert_eq!(rendered(b"%1"), Err(0));
    assert_eq!(rendered(b"%1l"), Err(0));
    assert_eq!(rendered(b"%l"), Err(0));
}

#[test]
fn format_bytes_copy_through_verbatim() {
    // 0xFF is not valid UTF-8 on its own; the byte channel copies it (STYLE
    // §6.7 — no conversion on the data path).
    assert_eq!(render_bytes(b"\xFF", 0, 0, 0), b"\xFF\n");
}
