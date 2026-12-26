// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! Task #617's provider: the values of `\u \h \H \l \$ \s \v \V \j \! \#`, asked
//! of `ShellState` and the `sys` wrappers one escape at a time, at render time —
//! a prompt that names no value escape pays no syscall, and no snapshot is
//! plumbed through the seam (decision D3's lazy shape).
//!
//! Each escape has exactly one data source — a syscall **or** a state read,
//! never both — so no borrow is ever held across a syscall (LESSONS). Nothing is
//! cached: bash caches the username and hostname at startup and `ttyname` per fd
//! and re-runs `geteuid` per expansion; a prompt is interactive-only work, so
//! fdshell just asks, and a hostname change shows on the next prompt.
//!
//! A source that fails answers `false` — decision D2's "no value", which renders
//! the placeholder's literal escape text. That is fdshell's own definition, and
//! the two places where bash answers something else are divergences for README
//! task #623 (measured against bash 5.3.9 on 2026-11-18): no terminal, where bash
//! prints `tty`, and — for `\s \v \V` — bash's own identity (`bash-5.3$ `), where
//! fdshell draws its program name and its version.

use alloc::vec::Vec;

use crate::repl::prompt::segment::ValueEscape;
use crate::repl::prompt::value::Values;
use crate::state::ShellState;
use sys::IN;
use sys::fork_cell::ForkCell;
use sys::getpwuid::getpwuid;
use sys::unistd::{geteuid, gethostname};

mod helpers;

/// The provider over the shell state's cell: the REPL's `resolve` renders through
/// it, so every value escape below answers a real value.
pub(crate) struct ShellValues<'a> {
    cell: &'a ForkCell<ShellState>,
}

impl<'a> ShellValues<'a> {
    pub(crate) fn new(cell: &'a ForkCell<ShellState>) -> Self {
        Self { cell }
    }

    /// The state-sourced answers: one borrow, released before the function
    /// returns. Appending into `out` under the borrow is safe — state arms
    /// make no syscall. A failed borrow is a source that failed, so it
    /// answers `false` like the rest.
    fn answer_from_state(
        &self,
        out: &mut Vec<u8>,
        answer: impl FnOnce(&ShellState, &mut Vec<u8>) -> bool,
    ) -> bool {
        let Ok(state) = self.cell.borrow() else {
            return false;
        };
        answer(&state, out)
    }
}

impl Values for ShellValues<'_> {
    fn value(&self, esc: ValueEscape, out: &mut Vec<u8>) -> bool {
        match esc {
            ValueEscape::Username => match getpwuid(geteuid()) {
                Some(name) => {
                    out.extend_from_slice(&name);
                    true
                }
                None => false,
            },
            ValueEscape::Hostname => match gethostname() {
                Ok(name) => {
                    helpers::cut_at_first_dot(&name, out);
                    true
                }
                Err(_) => false,
            },
            ValueEscape::FullHostname => match gethostname() {
                Ok(name) => {
                    out.extend_from_slice(&name);
                    true
                }
                Err(_) => false,
            },
            ValueEscape::TtyName => match IN.ttyname() {
                Ok(path) => {
                    helpers::basename(&path, out);
                    true
                }
                Err(_) => false,
            },
            ValueEscape::Dollars => {
                helpers::dollars(out);
                true
            }
            ValueEscape::ShellName => self.answer_from_state(out, |state, out| {
                state.program_name.as_bytes().is_ok_and(|name| {
                    out.extend_from_slice(name);
                    true
                })
            }),
            ValueEscape::Version | ValueEscape::PlusVersion => {
                helpers::version(out);
                true
            }
            ValueEscape::Jobs => self.answer_from_state(out, |state, out| {
                helpers::decimal((state.jobs.named_len() + state.jobs.anon_len()) as u64, out);
                true
            }),
            // The two counters split, measured (bash 5.3.9, this host, 2026-11-25): `\!`
            // counts the **list** — a pre-loaded `HISTFILE` moves it — and `\#` counts the
            // session's command number, so they diverge the moment the list is not empty.
            ValueEscape::History => self.answer_from_state(out, |state, out| {
                helpers::decimal(state.history.len() as u64 + 1, out);
                true
            }),
            ValueEscape::AlignedNumber => self.answer_from_state(out, |state, out| {
                helpers::decimal(state.command_number + 1, out);
                true
            }),
            // #618's clock escapes and #619's working directory: no values yet,
            // so the renderer's D2 fallback keeps drawing them literally.
            _ => false,
        }
    }
}
