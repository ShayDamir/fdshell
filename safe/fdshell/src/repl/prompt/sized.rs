// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The sized resolver: the rendered **record**, its bytes, and the display width
//! the read path needs (task #643). Only the record can answer the width — a
//! `NonPrinting` run contributes 0 there and its bytes on the wire (`decode.rs`'s
//! contract, `width.rs`'s sum) — so the bytes-only view `prompt.rs`'s `resolve`
//! gives its drawers cannot be the whole plumbing: this file owns the pipeline
//! body, and the byte-only callers (`resolve`, `resolve_ps4`, `ps0`) go through it.
//!
//! The gate and the `promptvars` policy are the prompt drawer's own, read before
//! the expansion so no borrow of the state is held across it (LESSONS: "Never hold
//! a ForkCell borrow across a recursive call that re-borrows"); `PS1`/`PS2` want
//! the tty gate, `PS4` and `PS0` do not (bash draws `PS4` off-terminal, and `PS0`
//! shares the two prompts' gate), so each caller states its policy and this
//! pipeline obeys it.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::app::AppError;
use crate::options::PROMPTVARS;
use crate::state::ShellState;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::decode::{Markers, decode};
use super::render::{PromptVars, render};
use super::segment::Segment;
use super::value::clock::ClockValues;
use super::value::composite::Providers;
use super::value::cwd::CwdValues;
use super::value::shell::ShellValues;
use super::width::display_width;

/// The prompt to draw before one read: its bytes and the display width they occupy.
#[derive(Debug, PartialEq)]
pub(crate) struct Prompt {
    /// The bytes to write, record order, markers included (the drawer's own rule).
    pub(crate) bytes: Vec<u8>,
    /// The columns they occupy: [`display_width`]'s answer for the record, so the
    /// editor's cursor geometry and the prompt agree by construction (task #640).
    pub(crate) width: usize,
}

/// The `PS1`/`PS2` prompt for one read, with its width, through the pipeline under
/// the two rules those drawers own: nothing off-terminal (bash draws nothing there
/// either), and the `promptvars` shopt gating the expansion, on by default. bash
/// re-reads the variable for every prompt, so both are read per call.
pub(crate) fn resolve(
    cell: &ForkCell<ShellState>,
    name: &ShortCStr,
    default: &[u8],
) -> Result<Prompt, Report<AppError>> {
    let policy = {
        let state = cell.borrow().change_context(AppError::Borrow)?;
        if !state.interactive {
            return Ok(off_terminal());
        }
        if state.option_on(PROMPTVARS) {
            PromptVars::On
        } else {
            PromptVars::Off
        }
    };
    let record = resolve_record(cell, name, default, policy, Markers::Bytes)?;
    Ok(Prompt {
        bytes: flatten(&record),
        width: display_width(&record),
    })
}

/// The answer off-terminal: no bytes, so no columns — the width is the same
/// nothing, and the canonical read path never asks it.
fn off_terminal() -> Prompt {
    Prompt {
        bytes: Vec::new(),
        width: 0,
    }
}

/// The pipeline every drawer shares: read `name`'s bytes — the bash `default` when
/// the variable is **unset** (a read-time fallback, not a seeded `strings` row:
/// seeding would erase the unset-vs-empty distinction), its value otherwise, a
/// set-empty value answering nothing — then decode and render them through the
/// composite of the value providers (`value.rs`'s seam): every family now answers
/// real values — `\u \h \H \l \$ \s \v \V \j \! \#` (task #617), `\d \t \T \@ \A`
/// (task #618) and `\w \W` from the `%CWD` fd's provenance (task #619) — and an
/// escape whose provider has no value for it renders as its literal text
/// (decision D2). The bytes are owned and the borrow ends inside the block, before
/// any syscall (LESSONS: never hold a `Ref` across a syscall).
pub(super) fn resolve_record(
    cell: &ForkCell<ShellState>,
    name: &ShortCStr,
    default: &[u8],
    policy: PromptVars,
    markers: Markers,
) -> Result<Vec<Segment>, Report<AppError>> {
    let drawn = {
        let state = cell.borrow().change_context(AppError::Borrow)?;
        match state.var_value(name) {
            None => default.to_vec(),
            Some(value) => value.as_bytes().change_context(AppError::Never)?.to_vec(),
        }
    };
    let shell = ShellValues::new(cell);
    let clock = ClockValues::new();
    let cwd = CwdValues::new(cell);
    Ok(render(
        &decode(&drawn, markers),
        &Providers::new(&shell, &clock, &cwd),
        policy,
        cell,
    ))
}

/// The record's bytes — what the wire gets. The width excludes what this includes
/// (`Markers::Bytes` drawers print the marker byte, `Markers::Dropped` ones do not),
/// which is exactly why the two answers are computed apart.
pub(super) fn flatten(record: &[Segment]) -> Vec<u8> {
    record
        .iter()
        .flat_map(|run| run.bytes.iter())
        .copied()
        .collect()
}
