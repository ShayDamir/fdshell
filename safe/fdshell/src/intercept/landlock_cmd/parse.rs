// mutants: --include-test fdshell --include-test landlock

use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};

use crate::error::cmd::landlock::LandlockError;
use sys::ShortCStr;
use sys::landlock::{
    ACCESS_FS_ALL, ACCESS_FS_EXECUTE, ACCESS_FS_READ_DIR, ACCESS_FS_READ_FILE, ACCESS_FS_TRUNCATE,
};

/// Parsed `landlock`: the rules in order, each a `%var` word with its rights,
/// and whether `--restrict` was given.
#[cfg_attr(test, derive(Debug))]
pub(super) struct Parsed {
    pub(super) rules: Vec<(ShortCStr, u64)>,
    pub(super) restrict: bool,
}

/// `--allow-ro` rights: read files and list directories.
const RO: u64 = ACCESS_FS_READ_FILE + ACCESS_FS_READ_DIR;
/// `--allow-rw` rights: a read/write tree — every right but execution.
const RW: u64 = ACCESS_FS_ALL - ACCESS_FS_EXECUTE;

/// Parses `landlock --allow-ro %var [--allow-rw %var ...] [--restrict]`.
pub(super) fn parse(args: &[ShortCStr]) -> Result<Parsed, Report<LandlockError>> {
    let mut rules = Vec::new();
    let mut restrict = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args.get(i).ok_or(LandlockError::Never)?;
        let bytes = arg.as_bytes().change_context(LandlockError::Never)?;
        match bytes {
            b"--allow-ro" | b"--allow-rw" | b"--allow-exec" => {
                let rights = match bytes {
                    b"--allow-ro" => RO,
                    b"--allow-rw" => RW,
                    _ => ACCESS_FS_EXECUTE,
                };
                let var = args
                    .get(i + 1)
                    .ok_or(LandlockError::LandlockBadFlag { value: arg.clone() })?;
                if !var.starts_with(b"%") {
                    bail!(LandlockError::LandlockNoVar);
                }
                rules.push((var.clone(), rights));
                i += 2;
            }
            b"--restrict" => {
                if restrict {
                    bail!(LandlockError::LandlockBadFlag { value: arg.clone() });
                }
                restrict = true;
                i += 1;
            }
            _ => bail!(LandlockError::LandlockBadFlag { value: arg.clone() }),
        }
    }
    if rules.is_empty() {
        bail!(LandlockError::LandlockNoRule);
    }
    if !restrict {
        bail!(LandlockError::LandlockNoRestrict);
    }
    Ok(Parsed { rules, restrict })
}

/// The `handled_access_fs` for a ruleset on the probed ABI: every known
/// right (`TRUNCATE` drops out below ABI 3, where `--allow-rw` is gated).
pub(super) fn handled_access(abi: u32) -> u64 {
    if abi < 3 {
        ACCESS_FS_ALL & !ACCESS_FS_TRUNCATE
    } else {
        ACCESS_FS_ALL
    }
}

/// `TRUNCATE` needs Landlock ABI version 3; reject `--allow-rw` on older
/// kernels before any syscall. Pure, so it is unit-testable.
pub(super) fn check_version(abi: u32, rights: &[u64]) -> Result<(), Report<LandlockError>> {
    if abi < 3 && rights.iter().any(|r| r & ACCESS_FS_TRUNCATE != 0) {
        bail!(LandlockError::LandlockVersion);
    }
    Ok(())
}
