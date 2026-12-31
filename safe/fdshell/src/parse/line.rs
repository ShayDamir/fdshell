use crate::optparse::Outcome;
use crate::parse::array_literal::ArrayAssign;
use crate::parse::array_ref::Subscript;
use crate::parse::case_block::CaseBlock;
use crate::parse::for_block::ForBlock;
use crate::parse::for_block::arith::ArithForBlock;
use crate::parse::function_block::FunctionDef;
use crate::parse::group_block::GroupBlock;
use crate::parse::if_block::IfBlock;
use crate::parse::select_block::SelectBlock;
use crate::parse::subshell_block::SubshellBlock;
use crate::parse::time_block::TimeBlock;
use crate::parse::umask_mode::UmaskMode;
use crate::parse::wait_block::WaitBlock;
use crate::parse::while_block::{UntilBlock, WhileBlock};
use crate::parse::{Assign, CommandLine, Pipeline};
use crate::redirect::RedirectDef;
use alloc::boxed::Box;
use alloc::vec::Vec;
use sys::ScriptText;
use sys::ShortCStr;

pub enum ParsedLine {
    Cmd(CommandLine),
    Pipeline(Pipeline),
    /// The `((expr))` arithmetic command: the raw expression body.
    ArithCommand(ScriptText),
    /// The `[[expr]]` conditional command: the raw expression body (task #457).
    TestCommand(ScriptText),
    /// The four `%`-namespace assignment forms — `%var=%name` copy, `%var=%arr[N]`
    /// indexed read-out, `%var=[]` empty array, `%var+=%name` append — each ending
    /// in the redirections written on the statement: POSIX #2.4 applies a simple
    /// command's redirections to it (task #709), as the `Unset`/`Umask` variants
    /// state. The fields are positional — the names, then `index` where the form
    /// has one, then the redirect list.
    AssignFd(ShortCStr, ShortCStr, Vec<RedirectDef>),
    AssignFdIndex(ShortCStr, ShortCStr, usize, Vec<RedirectDef>),
    AssignArrayEmpty(ShortCStr, Vec<RedirectDef>),
    AppendFd(ShortCStr, ShortCStr, Vec<RedirectDef>),
    /// A bare `NAME=value` statement: the raw word with its value's quote mask.
    AssignStr(Assign),
    /// A bare statement of several `NAME=value` words; all persist.
    AssignStrs(Vec<Assign>),
    /// A statement of `name=(w1 w2 …)` words: each region's name (`+=` marked)
    /// and its element words, each kept as the tokenizer wrote it (task #422),
    /// plus the redirections written among them — POSIX #2.4 applies a simple
    /// command's redirections to it (task #612), as the `Unset`/`Umask` variants
    /// state.
    AssignArray {
        assigns: Vec<ArrayAssign>,
        redirects: Vec<RedirectDef>,
    },
    /// `unset [-f] [-v] [-n] [name …]`: the option scan's answer (task #510 —
    /// the run arm reads the letters and reports a rejected letter), every
    /// operand word in the order it was written (task #290), plus the
    /// redirections written among them — POSIX #2.4 applies a simple command's
    /// redirections to it.
    Unset {
        options: Outcome,
        targets: Vec<UnsetTarget>,
        redirects: Vec<RedirectDef>,
    },
    /// `umask [-p] [-S] [mode]`: `mode` is the mode operand (`None` = report the current
    /// mask), `dash_p` selects the reusable `umask MODE` form of the report and
    /// `dash_s` its symbolic form. Without an operand the current mask is printed in
    /// the form the flags ask for; with one the mode is applied, and `-S` prints the
    /// resulting mode (POSIX XCU 2.95 wants no output for a mask operand — bash prints,
    /// and fdshell follows bash). `redirects` are the redirections written among the
    /// words, applied for the statement's duration (POSIX #2.4).
    Umask {
        mode: Option<UmaskMode>,
        dash_p: bool,
        dash_s: bool,
        redirects: Vec<RedirectDef>,
    },
    /// `umask --help` at a word start (task #875): the long documentation
    /// at rc 2, with the statement's redirections applied for the print.
    UmaskHelp {
        redirects: Vec<RedirectDef>,
    },
    /// The `{ …; }` group command: the body text and the redirections written
    /// after the closing brace.
    Group(GroupBlock),
    /// The `( … )` subshell command: the body text to run in a forked child,
    /// the redirections written after the closing paren, and the background
    /// flag (task #316).
    Subshell(SubshellBlock),
    Case(CaseBlock),
    If(IfBlock),
    Wait(WaitBlock),
    For(ForBlock),
    /// `select name [in words]; do … ; done`: the numbered menu prompt that
    /// reads its choice from stdin (task #870).
    Select(SelectBlock),
    /// `for ((init ; cond ; step)); do … ; done`: the arithmetic loop, whose
    /// three clauses are the raw texts of the `(( … ))` region (`None` for a
    /// clause written empty), evaluated like the `((expr))` command.
    ArithFor(ArithForBlock),
    While(WhileBlock),
    Until(UntilBlock),
    Function(FunctionDef),
    /// `[-p] <statement>`: report the statement's real/user/sys times on
    /// stderr, with the statement's exit status.
    Time(TimeBlock),
    /// `! <statement>`: negate the inner statement's exit status (POSIX
    /// #1.1) — zero becomes one, every other status becomes zero. `negated`
    /// is the parity of the `!` run (`! ! cmd` is not negated), `inner` is
    /// the statement behind the prefix (`None` for a bare `!`, whose inner
    /// status is 0), and `inner_text` is the prefix-stripped span the inner
    /// statement was parsed from.
    Negated {
        inner: Option<Box<ParsedLine>>,
        inner_text: ScriptText,
        negated: bool,
    },
    /// `break n`: exit `n` enclosing loops, `n >= 1`, plus the redirections
    /// written among them — POSIX #2.4 applies a simple command's redirections to
    /// it (task #708), as the `Unset`/`Umask` variants state.
    Break {
        count: u32,
        redirects: Vec<RedirectDef>,
    },
    /// `continue n`: advance `n` enclosing loops, `n >= 1`, plus the redirections
    /// written among them (task #708).
    Continue {
        count: u32,
        redirects: Vec<RedirectDef>,
    },
    /// `return n`: the optional status, plus the redirections written among the
    /// statement's words (task #708).
    Return {
        code: Option<i32>,
        redirects: Vec<RedirectDef>,
    },
}

/// One `unset` operand (task #290). The `%` prefix selects fdshell's fd
/// namespace, as everywhere else (STYLE.md §5); a plain word is a shell
/// variable name, the spelling bash's `unset name…` takes.
pub enum UnsetTarget {
    /// `%name` with the `%` stripped: the fd variable — the descriptor, an fd
    /// array of that name, and a named background task.
    Fd(ShortCStr),
    /// `%arr[%src]`: one entry of the fd array `arr` — the one whose provenance
    /// is `%src` — leaving the array in place.
    FdArrayEntry { var: ShortCStr, source: ShortCStr },
    /// `name[idx]` / `name[-idx]` (task #532): one element of the shell string
    /// array `name`, leaving the array in place. A variable, so the `-v`/no-letter
    /// namespace reaches it and `-f`/`-n` do not.
    ArrayEntry {
        name: ShortCStr,
        subscript: Subscript,
    },
    /// `name`: a shell variable, taken out of every store that holds it.
    Var(ShortCStr),
}
