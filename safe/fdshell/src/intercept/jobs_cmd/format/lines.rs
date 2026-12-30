use crate::state::jobs::list::JobRow;
use alloc::vec::Vec;

/// The whole line of the `-p` shape. The pid is numeric, so these bytes are all
/// there is to it.
///
/// Stays free: `intercept/jobs_cmd.rs` is its only caller, so the census's
/// multi-file criterion is not met (LESSONS: "A predicate whose only data is the
/// domain type's state is a method").
pub(crate) fn pid_line(row: &JobRow) -> Vec<u8> {
    let mut out = Vec::new();
    push_pid(&mut out, row.pid);
    out.push(b'\n');
    out
}

/// The `[<job-number>] <pid>\n` line an interactive shell writes to **stderr** when an
/// asynchronous list becomes a background job (POSIX 2.9.3.1, the text Austin Group
/// #1254's resolution added; task #695). The bracketed token is the **job number** the
/// launch stamp answers — `fg %1` names that job — not the listing's slot, which stays
/// [`JobRow::head`]'s rule; a named job carries a number too, and bash has no named job to
/// compare against, so the uniform shape is fdshell's own.
///
/// Stays free: it takes no receiver (a launch stamp and a pid, neither a `JobRow`), and
/// `job_control/notify.rs` is its only caller, so neither census criterion is met
/// (LESSONS: "A predicate whose only data is the domain type's state is a method").
pub(crate) fn launch_line(launch_seq: u64, pid: sys::Pid) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(b'[');
    push_decimal(&mut out, launch_seq + 1);
    out.extend_from_slice(b"] ");
    push_pid(&mut out, pid);
    out.push(b'\n');
    out
}

/// The pid as bytes, appended to `out`: the slot of a nameless job, the `-l`
/// column, the `-p` line and the launch line all print it.
pub(super) fn push_pid(out: &mut Vec<u8>, pid: sys::Pid) {
    let raw = i64::from(pid.as_raw());
    if raw < 0 {
        out.push(b'-');
    }
    push_decimal(out, raw.unsigned_abs());
}

/// The decimal digits of `value` (most significant first), pushed directly.
pub(super) fn push_decimal(out: &mut Vec<u8>, mut value: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        if let Some(slot) = buf.get_mut(i) {
            *slot = b'0' + (value % 10) as u8;
        }
        value /= 10;
        if value == 0 {
            break;
        }
    }
    out.extend_from_slice(buf.get(i..).unwrap_or(&[]));
}
