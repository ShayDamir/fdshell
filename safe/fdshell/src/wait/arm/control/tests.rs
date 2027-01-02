#![allow(clippy::unwrap_used)]

use crate::loop_control::LoopControl;

#[test]
fn encode_decode_round_trips_break_and_continue() {
    for control in [
        LoopControl::Break(1),
        LoopControl::Continue(3),
        LoopControl::Break(u32::MAX),
    ] {
        let frame = super::encode(&control).unwrap();
        assert_eq!(super::decode(&frame), Some(control));
    }
}

#[test]
fn encode_has_no_frame_for_return_or_exit() {
    assert_eq!(super::encode(&LoopControl::Return), None);
    assert_eq!(super::encode(&LoopControl::Exit), None);
}

#[test]
fn decode_rejects_empty_short_and_unknown_kind() {
    assert_eq!(super::decode(&[]), None);
    assert_eq!(super::decode(&[1, 1, 0]), None);
    assert_eq!(super::decode(&[9, 1, 0, 0, 0]), None);
    assert_eq!(super::decode(&[1, 1, 0, 0, 0, 0]), None);
}

#[test]
fn read_returns_none_from_an_empty_pipe() {
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    drop(wr);
    assert_eq!(super::read(&rd), None);
}

#[test]
fn read_returns_the_written_control() {
    let (rd, wr) = sys::pipe::pipe2(0).unwrap();
    super::write(&wr, &LoopControl::Continue(2));
    drop(wr);
    assert_eq!(super::read(&rd), Some(LoopControl::Continue(2)));
}
