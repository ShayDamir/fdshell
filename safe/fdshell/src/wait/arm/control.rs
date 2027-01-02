// mutants: --include-test fdshell --include-test wait

use crate::loop_control::LoopControl;
use sys::LocalFd;

const BREAK: u8 = 1;
const CONTINUE: u8 = 2;

/// Fixed frame length: one kind byte plus a `u32` little-endian count.
pub(crate) const FRAME_LEN: usize = 5;

/// Encode a `break`/`continue` as a 5-byte frame; other controls have no
/// frame (only `Break`/`Continue` cross the arm-child hop).
pub(crate) fn encode(control: &LoopControl) -> Option<[u8; FRAME_LEN]> {
    let (kind, n) = match control {
        LoopControl::Break(n) => (BREAK, *n),
        LoopControl::Continue(n) => (CONTINUE, *n),
        LoopControl::Return | LoopControl::Exit => return None,
    };
    let mut frame = [0u8; FRAME_LEN];
    frame[0] = kind;
    frame[1..].copy_from_slice(&n.to_le_bytes());
    Some(frame)
}

/// Decode a frame written by [`encode`]. Anything else — an empty buffer, a
/// torn short write, an unknown kind — is no control: the arm's exit status
/// still stands.
pub(crate) fn decode(bytes: &[u8]) -> Option<LoopControl> {
    if bytes.len() != FRAME_LEN {
        return None;
    }
    let kind = *bytes.first()?;
    let count = u32::from_le_bytes(bytes.get(1..5)?.try_into().ok()?);
    match kind {
        BREAK => Some(LoopControl::Break(count)),
        CONTINUE => Some(LoopControl::Continue(count)),
        _ => None,
    }
}

/// Read the arm child's control frame from `fd`, if it wrote one. A read
/// error is no control (a child killed mid-write leaves a torn frame).
pub(crate) fn read(fd: &LocalFd) -> Option<LoopControl> {
    let mut frame = [0u8; FRAME_LEN];
    let n = fd.read_all(&mut frame).ok()?;
    decode(frame.get(..n)?)
}

/// Write `control`'s frame to `fd`, best-effort: a write failure loses only
/// the control, never the arm's exit status.
pub(crate) fn write(fd: &LocalFd, control: &LoopControl) {
    if let Some(frame) = encode(control) {
        let _ = fd.write_all(&frame);
    }
}

#[cfg(test)]
mod tests;
