// mutants: --include-test fdshell --include-test trap

//! `trap -l`: five `N) SIGNAME` entries per row, the glibc-reserved
//! numbers 32 and 33 omitted (bash 5.3.20 measured); a short last row
//! still ends with a newline after its tab.

use alloc::format;
use alloc::vec::Vec;
use error_stack::Report;

use crate::error::cmd::CmdError;
use crate::intercept::signalfd_cmd::signals;

pub(super) fn print_signals() -> Result<(), Report<CmdError>> {
    let mut out = Vec::new();
    let mut count = 0;
    for sig in 1..=64 {
        if sig == 32 || sig == 33 {
            continue;
        }
        out.extend_from_slice(format!("{sig:>2}) ").as_bytes());
        push_signal_label(sig, &mut out);
        if (count + 1) % 5 == 0 {
            out.push(b'\n');
        } else {
            out.push(b'\t');
        }
        count += 1;
    }
    if count % 5 != 0 {
        out.push(b'\n');
    }
    super::write_out(&out)
}

fn push_signal_label(sig: i32, out: &mut Vec<u8>) {
    if let Some(bare) = signals::signal_name(sig) {
        out.extend_from_slice(b"SIG");
        out.extend_from_slice(bare);
        return;
    }
    if sig == sys::signal::SIGKILL {
        out.extend_from_slice(b"SIGKILL");
        return;
    }
    if sig == 16 {
        // SIGSTKFLT: the shared table has no row for it.
        out.extend_from_slice(b"SIGSTKFLT");
        return;
    }
    if sig == 64 {
        out.extend_from_slice(b"SIGRTMAX");
        return;
    }
    if sig == 34 {
        out.extend_from_slice(b"SIGRTMIN");
        return;
    }
    if sig < 50 {
        out.extend_from_slice(format!("SIGRTMIN+{}", sig - 34).as_bytes());
        return;
    }
    out.extend_from_slice(format!("SIGRTMAX-{}", 64 - sig).as_bytes());
}
