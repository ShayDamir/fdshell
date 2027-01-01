#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use sys::SyscallError;
use sys::errno::EINTR;

use crate::completion::budget::MAX_FRAME_BYTES;

use super::{read_exact_with, read_frame_with};

struct Scripted {
    answers: VecDeque<Result<usize, SyscallError>>,
    data: Vec<u8>,
    consumed: usize,
    calls: usize,
}

impl Scripted {
    fn new(data: &[u8], answers: Vec<Result<usize, SyscallError>>) -> Self {
        Self {
            answers: VecDeque::from(answers),
            data: data.to_vec(),
            consumed: 0,
            calls: 0,
        }
    }

    fn read_one(&mut self, buf: &mut [u8]) -> Result<usize, SyscallError> {
        self.calls += 1;
        let Some(answer) = self.answers.pop_front() else {
            return Ok(0);
        };
        let Ok(n) = answer else {
            return answer;
        };
        if n > buf.len() {
            return Ok(n);
        }
        buf[..n].copy_from_slice(&self.data[self.consumed..self.consumed + n]);
        self.consumed += n;
        Ok(n)
    }
}

fn exact(script: &mut Scripted, buf: &mut [u8]) -> bool {
    read_exact_with(&mut |b| script.read_one(b), buf)
}

fn frame(script: &mut Scripted) -> Option<Vec<u8>> {
    read_frame_with(&mut |b| script.read_one(b))
}

fn eintr() -> SyscallError {
    SyscallError::Other {
        errno: EINTR,
        syscall: "read",
    }
}

#[test]
fn exact_fill_in_one_read() {
    let mut script = Scripted::new(b"abcde", vec![Ok(5)]);
    let mut buf = [0u8; 5];
    assert!(exact(&mut script, &mut buf));
    assert_eq!(&buf, b"abcde");
}

#[test]
fn exact_fill_in_short_reads() {
    let mut script = Scripted::new(b"abcde", vec![Ok(2), Ok(3)]);
    let mut buf = [0u8; 5];
    assert!(exact(&mut script, &mut buf));
    assert_eq!(&buf, b"abcde");
    assert_eq!(script.calls, 2);
}

#[test]
fn eintr_then_success_resumes() {
    let mut script = Scripted::new(b"abc", vec![Err(eintr()), Ok(3)]);
    let mut buf = [0u8; 3];
    assert!(exact(&mut script, &mut buf));
    assert_eq!(&buf, b"abc");
}

#[test]
fn error_is_not_a_fill() {
    let mut script = Scripted::new(b"abc", vec![Err(SyscallError::EBADF("read"))]);
    let mut buf = [0u8; 3];
    assert!(!exact(&mut script, &mut buf));
}

#[test]
fn eof_before_full_is_not_a_fill() {
    let mut script = Scripted::new(b"abc", vec![Ok(2)]);
    let mut buf = [0u8; 3];
    assert!(!exact(&mut script, &mut buf));
}

#[test]
fn over_reported_count_is_not_a_fill() {
    let mut script = Scripted::new(b"abc", vec![Ok(99)]);
    let mut buf = [0u8; 3];
    assert!(!exact(&mut script, &mut buf));
}

#[test]
fn empty_buffer_fills_without_a_read() {
    let mut script = Scripted::new(b"", vec![]);
    let mut buf: [u8; 0] = [];
    assert!(exact(&mut script, &mut buf));
    assert_eq!(script.calls, 0);
}

#[test]
fn read_frame_assembles_header_and_payload_from_short_reads() {
    let data = [0, 0, 0, 3, b'a', b'b', b'c'];
    let mut script = Scripted::new(&data, vec![Ok(2), Ok(2), Ok(1), Ok(2)]);
    assert_eq!(frame(&mut script).unwrap(), b"abc".to_vec());
    assert_eq!(script.calls, 4);
}

#[test]
fn over_cap_header_returns_none_without_reading_payload() {
    let header = (MAX_FRAME_BYTES as u32).to_be_bytes();
    let mut script = Scripted::new(&header, vec![Ok(4)]);
    assert_eq!(frame(&mut script), None);
    assert_eq!(script.calls, 1);
}

#[test]
fn eof_in_header_is_none() {
    let mut script = Scripted::new(&[0, 0], vec![Ok(2)]);
    assert_eq!(frame(&mut script), None);
}

#[test]
fn eof_in_payload_is_none() {
    let data = [0, 0, 0, 3, b'a'];
    let mut script = Scripted::new(&data, vec![Ok(4), Ok(1)]);
    assert_eq!(frame(&mut script), None);
}

#[test]
fn payload_at_the_cap_boundary_is_read() {
    let len = MAX_FRAME_BYTES - 4;
    let mut data = (len as u32).to_be_bytes().to_vec();
    data.extend(alloc::vec![0u8; len]);
    let mut script = Scripted::new(&data, vec![Ok(4), Ok(len)]);
    assert_eq!(frame(&mut script).unwrap().len(), len);
}
