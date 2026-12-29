use super::*;

#[test]
fn read_uses_rdonly() {
    assert_eq!(RedirectDirection::Read.open_flags(), O_RDONLY);
}

#[test]
fn write_uses_wronly_creat_trunc() {
    assert_eq!(
        RedirectDirection::Write.open_flags(),
        O_WRONLY + O_CREAT + O_TRUNC
    );
}

#[test]
fn append_uses_wronly_creat_append() {
    assert_eq!(
        RedirectDirection::Append.open_flags(),
        O_WRONLY + O_CREAT + O_APPEND
    );
}

#[test]
fn rw_uses_rdwr_creat_without_trunc() {
    assert_eq!(RedirectDirection::Rw.open_flags(), O_RDWR + O_CREAT);
}

// POSIX #2.2 `>|` opens exactly like `>`: the noclobber bypass is the open.rs
// gate, which keys on `Write` alone, so the flags carry no bypass. The test is
// what makes the shared `Write | Clobber` arm observable — a `Write`→`Clobber`
// mutant is only distinguishable with `noclobber` set (the shopt integration
// tests kill it).
/// The `noclobber` second attempt masks `O_EXCL`, `O_TRUNC` and `O_CREAT`
/// off every direction: a `Write` keeps only `O_WRONLY`, `Append` keeps its
/// `O_APPEND`, `Rw` keeps `O_RDWR`, `Read` keeps `O_RDONLY` — no create and
/// no truncation survives the mask (task #846).
#[test]
fn noclobber_existing_flags_mask_the_create_trunc_and_excl_bits() {
    assert_eq!(
        RedirectDirection::Write.noclobber_existing_flags(),
        O_WRONLY
    );
    assert_eq!(
        RedirectDirection::Clobber.noclobber_existing_flags(),
        O_WRONLY
    );
    assert_eq!(
        RedirectDirection::Append.noclobber_existing_flags(),
        O_WRONLY + O_APPEND
    );
    assert_eq!(RedirectDirection::Rw.noclobber_existing_flags(), O_RDWR);
    assert_eq!(RedirectDirection::Read.noclobber_existing_flags(), O_RDONLY);
}

#[test]
fn clobber_uses_the_same_flags_as_write() {
    assert_eq!(
        RedirectDirection::Clobber.open_flags(),
        O_WRONLY + O_CREAT + O_TRUNC
    );
}
