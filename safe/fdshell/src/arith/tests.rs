#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::CStr;

use sys::ImportedStr;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::op::Op;
use crate::error::resolve::ResolveError;
use crate::state::ShellState;

fn cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

fn eval(cell: &ForkCell<ShellState>, body: &str) -> i64 {
    crate::arith::eval(body.as_bytes(), cell).unwrap()
}

fn eval_err(cell: &ForkCell<ShellState>, body: &str) -> error_stack::Report<ResolveError> {
    match crate::arith::eval(body.as_bytes(), cell) {
        Ok(v) => panic!("expected an error for {body:?}, got {v}"),
        Err(e) => e,
    }
}

fn eval_wrapped(cell: &ForkCell<ShellState>, body: &str) -> i64 {
    crate::arith::eval_wrapped(body.as_bytes(), cell).unwrap()
}

fn set_var(cell: &ForkCell<ShellState>, name: &'static CStr, value: &'static CStr) {
    cell.borrow_mut()
        .unwrap()
        .set_var(name.into(), ImportedStr::shell(value.into()));
}

fn var_bytes(cell: &ForkCell<ShellState>, name: &'static CStr) -> Vec<u8> {
    let state = cell.borrow().unwrap();
    let key = ShortCStr::from(name);
    let value = state.strings.get(&key).unwrap().value.clone();
    value.as_bytes().unwrap().to_vec()
}

fn var_is_unset(cell: &ForkCell<ShellState>, name: &'static CStr) -> bool {
    let state = cell.borrow().unwrap();
    state.strings.get(&ShortCStr::from(name)).is_none()
}

/// Build a `ShortCStr` from a runtime string (the `&'static` helpers above
/// can't name the generated `a1..aN` depth-chain variables).
fn nm(s: &str) -> ShortCStr {
    ShortCStr::from_vec(s.as_bytes().to_vec()).unwrap()
}

/// A cell with the positionals `set -- <args>` would leave, each spliced as
/// the arithmetic pre-expansion pass sees it (task #517).
fn positional_cell(args: &[&'static CStr]) -> ForkCell<ShellState> {
    let cell = cell();
    let positional: VecDeque<ImportedStr> = args
        .iter()
        .map(|a| ImportedStr::shell(ShortCStr::from(*a)))
        .collect();
    cell.borrow_mut().unwrap().set_positional(positional);
    cell
}

/// A cell whose `$?` is `code` — the `$?` splice reads `last_status`.
fn status_cell(code: i32) -> ForkCell<ShellState> {
    let cell = cell();
    cell.borrow_mut().unwrap().last_status = sys::siginfo::WaitStatus::Exited(code);
    cell
}

// --- operators: each test yields a distinct value (mutant resistance) ---

#[test]
fn arith_add() {
    assert_eq!(eval(&cell(), "1+2"), 3);
}

#[test]
fn arith_sub() {
    assert_eq!(eval(&cell(), "5-2"), 3);
}

#[test]
fn arith_mul() {
    assert_eq!(eval(&cell(), "3*4"), 12);
}

#[test]
fn arith_div_truncates() {
    assert_eq!(eval(&cell(), "7/2"), 3);
    assert_eq!(eval(&cell(), "7/-2"), -3);
}

#[test]
fn arith_rem() {
    assert_eq!(eval(&cell(), "7%2"), 1);
}

#[test]
fn arith_pow_is_right_associative() {
    // 2**(3**2) = 512, not (2**3)**2 = 64.
    assert_eq!(eval(&cell(), "2**3**2"), 512);
}

#[test]
fn arith_pow_negative_exponent_is_zero() {
    // Documented deviation: bash errors with "exponent less than 0"; v1
    // returns 0 instead (no error variant for it in scope).
    assert_eq!(eval(&cell(), "2**-1"), 0);
    assert_eq!(eval(&cell(), "0**0"), 1);
    assert_eq!(eval(&cell(), "0**5"), 0);
    assert_eq!(eval(&cell(), "2**63"), i64::MIN);
}

#[test]
fn arith_pow_exponent_walk() {
    // The exponentiation-by-squaring walk, both sides of every exponent bit:
    // `e == 0` (the loop never runs), odd and even `e`, a multi-bit `e`, a
    // negative `e`, and the wrapping rows (`wrapping_mul`, no overflow panic
    // in any profile: `2^64` is `0` mod 2^64).
    assert_eq!(eval(&cell(), "2**0"), 1);
    assert_eq!(eval(&cell(), "3**0"), 1);
    assert_eq!(eval(&cell(), "2**1"), 2);
    assert_eq!(eval(&cell(), "5**2"), 25);
    assert_eq!(eval(&cell(), "3**3"), 27);
    assert_eq!(eval(&cell(), "2**10"), 1024);
    assert_eq!(eval(&cell(), "-2**3"), -8);
    assert_eq!(eval(&cell(), "2**-1"), 0);
    assert_eq!(eval(&cell(), "0**0"), 1);
    assert_eq!(eval(&cell(), "2**64"), 0);
    assert_eq!(eval(&cell(), "3**42"), -1261475310744950487);
}

#[test]
fn arith_unary_binds_tighter_than_pow() {
    // bash: -2**2 = (-2)**2 = 4, not -(2**2) = -4.
    assert_eq!(eval(&cell(), "-2**2"), 4);
    assert_eq!(eval(&cell(), "-2**3**2"), -512);
    assert_eq!(eval(&cell(), "~2**2"), 9);
    assert_eq!(eval(&cell(), "-5"), -5);
    assert_eq!(eval(&cell(), "--5"), 5);
}

#[test]
fn arith_unary_plus() {
    assert_eq!(eval(&cell(), "+5"), 5);
}

#[test]
fn arith_logical_not() {
    // Logical not: 1 for zero, 0 for anything else (including negatives).
    assert_eq!(eval(&cell(), "!0"), 1);
    assert_eq!(eval(&cell(), "!5"), 0);
    assert_eq!(eval(&cell(), "!-3"), 0);
}

#[test]
fn arith_bit_not() {
    assert_eq!(eval(&cell(), "~0"), -1);
    assert_eq!(eval(&cell(), "~5"), -6);
}

#[test]
fn arith_shift() {
    assert_eq!(eval(&cell(), "1<<10"), 1024);
    assert_eq!(eval(&cell(), "1024>>10"), 1);
    // Shift counts wrap mod 64, like C/bash.
    assert_eq!(eval(&cell(), "1<<64"), 1);
}

#[test]
fn arith_shift_binds_looser_than_add() {
    assert_eq!(eval(&cell(), "1<<2+1"), 8);
}

#[test]
fn arith_less() {
    assert_eq!(eval(&cell(), "1<2"), 1);
    assert_eq!(eval(&cell(), "2<1"), 0);
    // Equal operands: 0 (the `<`→`<=` mutant would give 1).
    assert_eq!(eval(&cell(), "2<2"), 0);
}

#[test]
fn arith_less_eq() {
    assert_eq!(eval(&cell(), "2<=2"), 1);
    assert_eq!(eval(&cell(), "3<=2"), 0);
}

#[test]
fn arith_greater() {
    assert_eq!(eval(&cell(), "2>1"), 1);
    assert_eq!(eval(&cell(), "1>2"), 0);
    // Equal operands: 0 (the `>`→`>=` mutant would give 1).
    assert_eq!(eval(&cell(), "2>2"), 0);
}

#[test]
fn arith_greater_eq() {
    assert_eq!(eval(&cell(), "2>=2"), 1);
    assert_eq!(eval(&cell(), "1>=2"), 0);
}

#[test]
fn arith_eq() {
    assert_eq!(eval(&cell(), "1==1"), 1);
    assert_eq!(eval(&cell(), "1==2"), 0);
}

#[test]
fn arith_ne() {
    assert_eq!(eval(&cell(), "1!=2"), 1);
    assert_eq!(eval(&cell(), "1!=1"), 0);
}

#[test]
fn arith_bit_and() {
    assert_eq!(eval(&cell(), "12&10"), 8);
    assert_eq!(eval(&cell(), "12&3"), 0);
}

#[test]
fn arith_bit_or() {
    assert_eq!(eval(&cell(), "12|10"), 14);
    assert_eq!(eval(&cell(), "12|3"), 15);
}

#[test]
fn arith_bit_xor() {
    assert_eq!(eval(&cell(), "12^10"), 6);
    assert_eq!(eval(&cell(), "12^12"), 0);
}

#[test]
fn arith_andand_is_boolean() {
    // Like C: the result is 0 or 1, never the operand's value.
    assert_eq!(eval(&cell(), "1&&2"), 1);
    assert_eq!(eval(&cell(), "1&&0"), 0);
    assert_eq!(eval(&cell(), "0&&2"), 0);
}

#[test]
fn arith_oror_is_boolean() {
    assert_eq!(eval(&cell(), "0||0"), 0);
    assert_eq!(eval(&cell(), "0||2"), 1);
    assert_eq!(eval(&cell(), "1||2"), 1);
}

#[test]
fn arith_short_circuit_skips_div_zero() {
    assert_eq!(eval(&cell(), "0&&1/0"), 0);
    assert_eq!(eval(&cell(), "1||1/0"), 1);
    // The taken side still evaluates (div-by-zero there is an error).
    assert!(matches!(
        eval_err(&cell(), "1&&1/0").current_context(),
        ResolveError::ArithDivZero
    ));
}

#[test]
fn arith_ternary() {
    assert_eq!(eval(&cell(), "1?2:3"), 2);
    assert_eq!(eval(&cell(), "0?2:3"), 3);
    // Right-associative: 1 ? 0 : (0 ? 1 : 2) = 0, not (1 ? 0 : 0) ? 1 : 2 = 2.
    assert_eq!(eval(&cell(), "1?0:0?1:2"), 0);
    // The non-taken branch is not evaluated.
    assert_eq!(eval(&cell(), "1?5:1/0"), 5);
    assert_eq!(eval(&cell(), "0?1/0:5"), 5);
}

#[test]
fn arith_precedence() {
    assert_eq!(eval(&cell(), "2+3*4"), 14);
    assert_eq!(eval(&cell(), "2*3+4"), 10);
    assert_eq!(eval(&cell(), "1|2&3"), 3);
    // `^` binds tighter than `|`: (1^2)|3 = 3, not 1^(2|3) = 2.
    assert_eq!(eval(&cell(), "1^2|3"), 3);
    // `&` binds tighter than `^`: (1&2)^3 = 3, not 1&(2^3) = 0.
    assert_eq!(eval(&cell(), "1&2^3"), 3);
    assert_eq!(eval(&cell(), "2<3==1"), 1);
    // `!=`/`==` are left-associative: (2!=3)==0 = 1==0 = 0.
    assert_eq!(eval(&cell(), "2!=3==0"), 0);
    assert_eq!(eval(&cell(), "1!=1==0"), 1);
    assert_eq!(eval(&cell(), "-2*3"), -6);
}

#[test]
fn arith_paren_grouping() {
    assert_eq!(eval(&cell(), "(1+2)*3"), 9);
    assert_eq!(eval(&cell(), "((2))"), 2);
}

// --- literals ---

#[test]
fn arith_decimal() {
    assert_eq!(eval(&cell(), "42"), 42);
    assert_eq!(eval(&cell(), "  7  "), 7);
}

#[test]
fn arith_hex() {
    assert_eq!(eval(&cell(), "0xff"), 255);
    assert_eq!(eval(&cell(), "0Xff"), 255);
    // Uppercase A–F digits (each value, so no single digit is untested).
    assert_eq!(eval(&cell(), "0xFF"), 255);
    assert_eq!(eval(&cell(), "0xABCDEF"), 11259375);
    assert_eq!(eval(&cell(), "0xffffffffffffffff"), -1);
}

#[test]
fn arith_octal() {
    assert_eq!(eval(&cell(), "010"), 8);
    assert_eq!(eval(&cell(), "0"), 0);
    // The octal scan is seeded at the leading `0` (it contributes value 0 in
    // base 8 and advances the run by one), so every row is the same value the
    // offset form produced.
    assert_eq!(eval(&cell(), "00"), 0);
    assert_eq!(eval(&cell(), "007"), 7);
    assert_eq!(eval(&cell(), "0777"), 511);
    assert_eq!(eval(&cell(), "010+1"), 9);
}

#[test]
fn arith_octal_digit_outside_base_is_error() {
    // The out-of-base digit ends the octal run and lexes as its own number
    // token; the parser's trailing-input rule reports the syntax error.
    for body in ["08", "09", "0109", "08+1", "0109*2", "08-0"] {
        let err = eval_err(&cell(), body);
        assert!(
            matches!(err.current_context(), ResolveError::ArithSyntax),
            "{body:?} should be a syntax error, got {err:?}"
        );
    }
}

#[test]
fn arith_bare_x_is_error() {
    assert!(matches!(
        eval_err(&cell(), "0x").current_context(),
        ResolveError::ArithSyntax
    ));
}

#[test]
fn arith_radix_literal() {
    assert_eq!(eval(&cell(), "16#ff"), 255);
    assert_eq!(eval(&cell(), "2#1010"), 10);
    assert_eq!(eval(&cell(), "8#17"), 15);
    // 35·36+35 (bash prints 1295; the task's 1195 was a typo).
    assert_eq!(eval(&cell(), "36#zz"), 1295);
    assert_eq!(eval(&cell(), "36#ZZ"), 1295);
    assert_eq!(eval(&cell(), "36#z"), 35);
    assert_eq!(eval(&cell(), "10#8"), 8);
    // Bash's base range is 2–64, not POSIX's 2–36.
    assert_eq!(eval(&cell(), "64#zz"), 2275);
    assert_eq!(eval(&cell(), "16#ff+1"), 256);
    assert_eq!(eval(&cell(), "-16#ff"), -255);
    assert_eq!(eval(&cell(), "16#FFFFFFFFFFFFFFFF"), -1);
}

#[test]
fn arith_radix_errors() {
    for body in [
        "0#1", "1#0", "1#5", "65#z", "100#10", "16#", "2#2", "5#ff", "16#g", "16#1g", "16# ff",
        "2#102", "08#1", "02#1", "00#1", "016#ff",
        // Digits outside the base end the run and lex as their own number
        // token, so the parser's trailing-input rule reports these.
        "2#18", "2#19", "3#18", "3#19", "8#18", "8#19", "9#19", "2#102+1", "9#19*2",
    ] {
        let err = eval_err(&cell(), body);
        assert!(
            matches!(err.current_context(), ResolveError::ArithSyntax),
            "{body:?} should be a syntax error, got {err:?}"
        );
    }
}

#[test]
fn arith_decimal_overflow_wraps() {
    assert_eq!(eval(&cell(), "9999999999999999999999"), 1864712049423024127);
}

#[test]
fn arith_wrapping_ops() {
    assert_eq!(eval(&cell(), "9223372036854775807+1"), i64::MIN);
    // 9223372036854775808 lexes as i64::MIN; unary minus wraps back.
    assert_eq!(eval(&cell(), "-9223372036854775808"), i64::MIN);
    // MIN / -1 wraps (C semantics), not an error.
    assert_eq!(eval(&cell(), "9223372036854775808/-1"), i64::MIN);
}

#[test]
fn arith_div_by_zero() {
    assert!(matches!(
        eval_err(&cell(), "1/0").current_context(),
        ResolveError::ArithDivZero
    ));
    assert!(matches!(
        eval_err(&cell(), "5%0").current_context(),
        ResolveError::ArithDivZero
    ));
}

#[test]
fn arith_binop_rejects_non_binary_ops() {
    // The parser only puts binary ops into `Bin` nodes; every other op is a
    // defensive `Never`, not a domain error the user can fix.
    for op in [
        Op::AndAnd,
        Op::OrOr,
        Op::Question,
        Op::Colon,
        Op::Bang,
        Op::Tilde,
        Op::Incr,
        Op::Decr,
        Op::Comma,
        Op::Assign,
        Op::AddAssign,
        Op::SubAssign,
        Op::MulAssign,
        Op::DivAssign,
        Op::RemAssign,
        Op::AndAssign,
        Op::OrAssign,
        Op::XorAssign,
        Op::ShlAssign,
        Op::ShrAssign,
    ] {
        let err = super::binop::binop(op, 1, 2).unwrap_err();
        assert!(
            matches!(err.current_context(), ResolveError::Never),
            "{op:?} should be a Never"
        );
    }
}

// --- variables ---

#[test]
fn arith_var_numeric_value() {
    let c = cell();
    set_var(&c, c"x", c"5");
    assert_eq!(eval(&c, "x"), 5);
    assert_eq!(eval(&c, "$x"), 5);
    assert_eq!(eval(&c, "x+1"), 6);
}

#[test]
fn arith_unset_var_is_zero() {
    assert_eq!(eval(&cell(), "nope"), 0);
    assert_eq!(eval(&cell(), "nope+1"), 1);
}

#[test]
fn arith_empty_var_is_zero() {
    let c = cell();
    set_var(&c, c"x", c"");
    assert_eq!(eval(&c, "x+1"), 1);
}

#[test]
fn arith_var_value_is_re_evaluated() {
    let c = cell();
    set_var(&c, c"x", c"1+1");
    assert_eq!(eval(&c, "x"), 2);
    set_var(&c, c"y", c"0x10");
    assert_eq!(eval(&c, "y"), 16);
}

#[test]
fn arith_var_chains() {
    let c = cell();
    set_var(&c, c"a", c"3");
    set_var(&c, c"b", c"a+1");
    assert_eq!(eval(&c, "b"), 4);
}

#[test]
fn arith_env_var_resolves() {
    let c = cell();
    c.borrow_mut()
        .unwrap()
        .environ
        .push((ShortCStr::from(c"EVAR"), ShortCStr::from(c"7")));
    assert_eq!(eval(&c, "EVAR"), 7);
}

#[test]
fn arith_circular_var() {
    let c = cell();
    set_var(&c, c"x", c"x");
    let err = eval_err(&c, "x");
    assert!(matches!(
        err.current_context(),
        ResolveError::ArithCircular { var } if var.eq_bytes(b"x")
    ));
}

#[test]
fn arith_circular_var_chain() {
    let c = cell();
    set_var(&c, c"x", c"y");
    set_var(&c, c"y", c"x");
    assert!(matches!(
        eval_err(&c, "x").current_context(),
        ResolveError::ArithCircular { .. }
    ));
}

#[test]
fn arith_var_chain_at_depth_cap_is_ok() {
    // A non-cyclic chain exactly at the cap (a1→…→a100="5") resolves: the
    // `>`→`==`/`>=` mutants would cut it off at depth 99.
    let c = cell();
    {
        let mut state = c.borrow_mut().unwrap();
        for i in 1..=99 {
            state.set_var(
                nm(&format!("a{i}")),
                ImportedStr::shell(nm(&format!("a{}", i + 1))),
            );
        }
        state.set_var(nm("a100"), ImportedStr::shell(nm("5")));
    }
    assert_eq!(eval(&c, "a1"), 5);
}

#[test]
fn arith_var_chain_over_depth_cap_is_circular() {
    // One past the cap (a1→…→a101="5") is circular: the `+`→`*` mutant
    // would let it resolve.
    let c = cell();
    {
        let mut state = c.borrow_mut().unwrap();
        for i in 1..=100 {
            state.set_var(
                nm(&format!("a{i}")),
                ImportedStr::shell(nm(&format!("a{}", i + 1))),
            );
        }
        state.set_var(nm("a101"), ImportedStr::shell(nm("5")));
    }
    assert!(matches!(
        eval_err(&c, "a1").current_context(),
        ResolveError::ArithCircular { .. }
    ));
}

#[test]
fn arith_unparseable_value_is_not_integer() {
    let c = cell();
    set_var(&c, c"x", c"hello world");
    let err = eval_err(&c, "x");
    assert!(matches!(
        err.current_context(),
        ResolveError::ArithNotInteger { var } if var.eq_bytes(b"x")
    ));
    set_var(&c, c"y", c"1+");
    assert!(matches!(
        eval_err(&c, "y").current_context(),
        ResolveError::ArithNotInteger { .. }
    ));
}

#[test]
fn arith_deep_value_errors_keep_identity() {
    // The value parses, but evaluating it divides by zero — that error
    // must not be relabeled "not an integer".
    let c = cell();
    set_var(&c, c"x", c"1/0");
    assert!(matches!(
        eval_err(&c, "x").current_context(),
        ResolveError::ArithDivZero
    ));
}

// --- nounset (`set -u`) ---

#[test]
fn arith_nounset_bails_an_unbound_name() {
    // Under `set -u` an unset name read bails (bash reports it and exits); a
    // bound name is unaffected.
    let c = cell();
    c.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    assert!(matches!(
        eval_err(&c, "nope+1").current_context(),
        ResolveError::UnboundVariable { var } if var.eq_bytes(b"nope")
    ));
    set_var(&c, c"x", c"5");
    assert_eq!(eval(&c, "x+1"), 6);
}

#[test]
fn arith_nounset_keeps_an_empty_value_zero() {
    // An empty value is a value, not unbound: the empty-value stay survives
    // `set -u` (bash prints 1 at rc 0).
    let c = cell();
    set_var(&c, c"x", c"");
    c.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    assert_eq!(eval(&c, "x+1"), 1);
}

#[test]
fn arith_nounset_allows_pure_assignment() {
    // A pure assignment does not read its target, so it is exempt from the
    // nounset bail (bash: `(( q = 5 ))` on an unset name is rc 0, no report;
    // `q=foo; (( q = 5 ))` is 5).
    let c = cell();
    c.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    assert_eq!(eval(&c, "q = 5"), 5);
    assert_eq!(var_bytes(&c, c"q"), b"5");
    set_var(&c, c"q", c"foo");
    assert_eq!(eval(&c, "q = 7"), 7);
}

#[test]
fn arith_nounset_bails_a_compound_target() {
    // Compound assignments read their target before the RHS, so an unset
    // target bails under `set -u` (bash names it).
    let c = cell();
    c.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    assert!(matches!(
        eval_err(&c, "q += 5").current_context(),
        ResolveError::UnboundVariable { var } if var.eq_bytes(b"q")
    ));
}

#[test]
fn arith_nounset_bails_an_increment_operand() {
    // `++`/`--` evaluate their operand, so an unset operand bails under
    // `set -u` (bash: `unsetx: unbound variable`).
    let c = cell();
    c.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    assert!(matches!(
        eval_err(&c, "q++").current_context(),
        ResolveError::UnboundVariable { var } if var.eq_bytes(b"q")
    ));
    assert!(matches!(
        eval_err(&c, "++q").current_context(),
        ResolveError::UnboundVariable { .. }
    ));
}

#[test]
fn arith_nounset_bails_the_inner_name_of_a_chain() {
    // A variable whose value is re-evaluated as an expression reaches the
    // inner lookup, and the bail names the inner name — the shared lookup
    // produces bash's naming for free (measured 2026-12-07: bash reports
    // `unsetinner`).
    let c = cell();
    set_var(&c, c"v2", c"unsetinner");
    c.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    assert!(matches!(
        eval_err(&c, "v2").current_context(),
        ResolveError::UnboundVariable { var } if var.eq_bytes(b"unsetinner")
    ));
}

#[test]
fn arith_pid() {
    let c = cell();
    let pid = c.borrow().unwrap().shell_pid;
    assert_eq!(eval(&c, "$$"), i64::from(pid.as_raw()));
}

#[test]
fn arith_last_bg() {
    let c = cell();
    assert_eq!(eval(&c, "$!"), 0);
    c.borrow_mut().unwrap().last_bg_pid = Some(sys::Pid::from_raw(4242));
    assert_eq!(eval(&c, "$!"), 4242);
}

// --- in-body substitution: `$(…)` and nested `$((…))` ---

#[test]
fn arith_cmd_subst_in_body() {
    assert_eq!(eval(&cell(), "$(echo 1) + 1"), 2);
    // The captured output is re-parsed by the arith parser, not pre-evaluated.
    assert_eq!(eval(&cell(), "$(echo 1+1)"), 2);
}

#[test]
fn arith_nested_arith_in_body() {
    // Both closers of the nested `$((…))` are consumed by the expansion pass.
    assert_eq!(eval(&cell(), "$((1+2)) * 3"), 9);
}

#[test]
fn arith_percent_not_eaten_by_fd_var() {
    // The expansion pass is targeted: `%` stays arithmetic modulo, never an
    // fd-var reference (the reason it is not the generic word-substitution pass).
    assert_eq!(eval(&cell(), "5 % $(echo 3)"), 2);
}

#[test]
fn arith_cmd_subst_in_parens() {
    assert_eq!(eval(&cell(), "$(echo 1) * ( $(echo 2) + 1 )"), 3);
}

#[test]
fn arith_cmd_subst_capture_limit() {
    let c = cell();
    c.borrow_mut().unwrap().capture_limit = 2;
    let err = eval_err(&c, "$(printf abc)");
    assert!(
        matches!(err.current_context(), ResolveError::ArithSubst),
        "expected ArithSubst, got {err:?}"
    );
}

#[test]
fn arith_unclosed_subst_paren() {
    // `$((1+2)` has one closer (the nested form needs two); `$((1+2` and
    // `$(echo` have none at all.
    for body in ["$((1+2)", "$((1+2", "$(echo"] {
        let err = eval_err(&cell(), body);
        assert!(
            matches!(err.current_context(), ResolveError::UnclosedParen),
            "{body:?} should be UnclosedParen, got {err:?}"
        );
    }
}

#[test]
fn arith_subst_backslash_in_quotes() {
    // A backslash inside double quotes shields the next byte in the scan;
    // `true "a\b"` ignores its argument, so the command outputs 5.
    assert_eq!(eval(&cell(), r#"$(true "a\b" && echo 5) + 1"#), 6);
}

#[test]
fn arith_subst_escaped_backslash_in_quotes() {
    // A backslash escaping a backslash inside double quotes: the scan must
    // step fully past the escaped byte, not let it re-escape the closing
    // quote (the `i += 1`→`i *= 1` mutant re-processes the escaped byte,
    // leaves the quote open, and the scan runs to end-of-input).
    assert_eq!(eval(&cell(), r#"$(true "a\\" && echo 5) + 1"#), 6);
}

#[test]
fn arith_subst_quote_tracking() {
    // A `)` inside double quotes in the inner `$( )` does not end the scan;
    // `true "a)"` ignores its argument, so the command outputs 5.
    assert_eq!(eval(&cell(), "$(true \"a)\" && echo 5) + 1"), 6);
}

#[test]
fn arith_subst_open_paren_in_quotes() {
    // A `(` inside double quotes in the inner `$( )` must not raise the paren
    // depth (the `!in_quotes`→`true` guard mutant would, so the closer no
    // longer terminates the scan); `true "a("` ignores its argument, so the
    // command outputs 5.
    assert_eq!(eval(&cell(), "$(true \"a(\" && echo 5) + 1"), 6);
}

#[test]
fn arith_nested_depth_cap() {
    let body = |levels: usize| {
        let mut s = String::from("1");
        for _ in 0..levels {
            s = format!("$(({s}))");
        }
        s
    };
    // 100 nested levels resolve; 101 exceeds the shared nesting cap.
    assert_eq!(eval(&cell(), &body(100)), 1);
    assert!(matches!(
        eval_err(&cell(), &body(101)).current_context(),
        ResolveError::ArithTooDeep
    ));
}

// One row per eval arm (mutation gate): the shared data-depth cap
// (`depth.rs`, 1000) must bite *below* the arm. The additive chain is the one
// construct the parser builds iteratively, so it is what each arm hangs below
// (rows `(C)`/`q=(C)` keep the arm as the tree root); at the boundary the arm
// reports `ArithTooDeep`, and one chain level shallower answers with the value
// — which is what a `depth + 1`→`depth * 1` mutant returns, because it
// freezes the walk's depth under the row's root arm. The increment arms take
// only a name (`++(C)` would parse as two unary plus arms), so their chain
// rides in the variable's value and the boundary sits one level shorter
// (measured).
/// The parse depth cap bites in a **non-taken** ternary branch, where the
/// eval cap cannot: `parse_assign`/`parse_ternary` pass `depth + 1` down
/// the parse, so a deep assignment chain under `0 ? … : 2` reports
/// `ArithTooDeep` before any evaluation — the rows that kill the
/// `depth + 1` → `depth * 1` mutants at those sites (the eval walk skips
/// the branch and would answer `2`).
#[test]
fn arith_parse_depth_cap_bites_in_a_non_taken_branch() {
    let chain = |n: usize| {
        let mut s = String::new();
        for i in 0..n {
            s.push_str(&format!("a{i}="));
        }
        s.push('1');
        s
    };
    // The boundary is measured: 999 assignments parse, 1000 reports.
    assert_eq!(eval(&cell(), &format!("0 ? {} : 2", chain(999))), 2);
    assert!(matches!(
        eval_err(&cell(), &format!("0 ? {} : 2", chain(1000))).current_context(),
        ResolveError::ArithTooDeep
    ));
}

#[test]
fn arith_depth_cap_bites_below_each_eval_arm() {
    let chain = |n: usize| {
        let mut s = String::from("1");
        for _ in 0..n {
            s.push_str(" + 0");
        }
        s
    };

    // (arm form with the chain as `C`, boundary chain depth, control chain
    // depth, value the arm answers below the boundary)
    let rows: [(&str, usize, usize, i64); 17] = [
        ("-(C)", 1000, 999, -1),
        ("+(C)", 1000, 999, 1),
        ("!(C)", 1000, 999, 0),
        ("~(C)", 1000, 999, -2),
        ("++x", 999, 998, 2),
        ("x++", 999, 998, 1),
        ("--x", 999, 998, 0),
        ("x--", 999, 998, 1),
        ("((C)),0", 1000, 999, 0),
        ("0,(C)", 1000, 999, 1),
        ("1&&(C)", 1000, 999, 1),
        ("0||(C)", 1000, 999, 1),
        ("0+(C)", 1000, 999, 1),
        ("(C)?1:2", 1000, 999, 1),
        ("1?(C):2", 1000, 999, 1),
        ("0?1:(C)", 1000, 999, 1),
        ("q=(C)", 1000, 999, 1),
    ];
    for (form, boundary, control, value) in rows {
        // Rows without a `C` take a name operand; their chain rides in the
        // variable's value (the lookup re-evaluates it).
        let deep = cell();
        if !form.contains('C') {
            deep.borrow_mut()
                .unwrap()
                .set_var(nm("x"), ImportedStr::shell(nm(&chain(boundary))));
        }
        let body = form.replace("C", &chain(boundary));
        assert!(
            matches!(
                eval_err(&deep, &body).current_context(),
                ResolveError::ArithTooDeep
            ),
            "{body} should hit the cap"
        );
        let under = cell();
        let body = form.replace("C", &chain(control));
        if !form.contains('C') {
            under
                .borrow_mut()
                .unwrap()
                .set_var(nm("x"), ImportedStr::shell(nm(&chain(control))));
        }
        assert_eq!(eval(&under, &body), value, "{body} is under the cap");
    }
}

#[test]
fn arith_var_value_cmd_subst_not_expanded() {
    // A variable's value is re-evaluated unexpanded, so `$(…)` in it is a
    // syntax error relabeled "not an integer" (not a command substitution).
    // bash expands values in arithmetic context (it reports the `${n}` row's
    // parse failure at rc 1 with its own message), but fdshell's rule stands:
    // the pre-expansion pass runs on the body, not on spliced values (task #397).
    let c = cell();
    set_var(&c, c"x", c"$(echo 3)");
    assert!(matches!(
        eval_err(&c, "x").current_context(),
        ResolveError::ArithNotInteger { .. }
    ));
    set_var(&c, c"y", c"${n}");
    assert!(matches!(
        eval_err(&c, "y").current_context(),
        ResolveError::ArithNotInteger { .. }
    ));
}

#[test]
fn arith_brace_region_spliced_in_body() {
    // A `${…}` region joins the pre-expansion pass: the closed region is
    // rebuilt as the tokenizer's word and run through the word path's non-split
    // substitution entry (bash 5.3.9 rows measured 2026-11-02: 2, 20, 1).
    let c = cell();
    set_var(&c, c"n", c"2");
    assert_eq!(eval(&c, "${n}"), 2);
    assert_eq!(eval(&c, "${n} * 10"), 20);
    assert_eq!(eval(&c, "i<${n:-2}"), 1);
}

#[test]
fn arith_brace_operator_forms_match_bash() {
    // The param-op arms live behind the substitution entry, so the braced
    // forms answer bash's rows (measured 5.3.9: 1, 0, 1, 3 — the `${n#a}` row
    // strips the matching `a` from `ab`, and the bare name `b` reads 0). The
    // last row nests a `$(…)` inside the region, which the word pass owns
    // (#174 is the mirror direction).
    let c = cell();
    set_var(&c, c"n", c"2");
    assert_eq!(eval(&c, "${#n}"), 1);
    set_var(&c, c"n", c"ab");
    assert_eq!(eval(&c, "${n#a}"), 0);
    set_var(&c, c"m", c"x1");
    assert_eq!(eval(&c, "${m#x}"), 1);
    set_var(&c, c"n", c"2");
    assert_eq!(eval(&c, "${n:-$(echo 3)} + ${#n}"), 3);
}

#[test]
fn arith_percent_arm_inside_region_inherited() {
    // A `%` byte in region content reaches the word path's shellfd arm —
    // pre-existing word-path semantics this reuse inherits (task #397's risk
    // list). The default is not taken, so the arm never runs and the row is
    // bash parity (measured 5.3.9: 5).
    let c = cell();
    set_var(&c, c"x", c"5");
    assert_eq!(eval(&c, "${x:-%data}"), 5);
}

#[test]
fn arith_brace_unclosed_region_stays_literal() {
    // An unclosed region takes the byte-at-a-time fallback: the `$` is copied
    // and the region stays literal text for the lexer (the word-level parse of
    // the full `$(( ${n:-2 ))` spelling differs from bash's, so the pin lives
    // at the eval level). bash closes the word and reports `bad
    // substitution` at rc 1 (measured 5.3.9); fdshell reaches its own syntax
    // error at the same rc.
    let c = cell();
    set_var(&c, c"n", c"2");
    assert!(matches!(
        eval_err(&c, "${n:-2 ").current_context(),
        ResolveError::ArithSyntax
    ));
}

#[test]
fn arith_brace_unset_var_splices_empty() {
    // An unset variable in a region splices to empty, landing on bash's
    // empty-expression rule: `0` at rc 0 (measured bash 5.3.20).
    assert_eq!(eval(&cell(), "${x}"), 0);
}

#[test]
fn arith_brace_quote_marker_in_region() {
    // A quote inside a region is a marker the scanner strips, so the spliced
    // text is ` a b  + 0 ` and both shells fail the parse (bash: its arithmetic
    // syntax error at rc 1, measured 5.3.9; fdshell: the same answer, its own
    // message). The mask-fidelity risk stays invisible here: nothing in the
    // content matches a pattern or nests `$@`.
    assert!(matches!(
        eval_err(&cell(), r#"${x:-"a b"} + 0 "#).current_context(),
        ResolveError::ArithSyntax
    ));
}

#[test]
fn arith_unbraced_specials_splice_like_the_word_path() {
    // Task #517: the unbraced positional/special spellings are spliced by
    // `expand_special` as a two-byte word through the word path, so they answer
    // bash's rows (bash 5.3.20, measured 2026-12-14). `$10` is the load-bearing
    // one: the splice word is the trigger byte and nothing after it, so it reads
    // `$1` plus a literal `0` → `30`, not positional 10 (bash's row). Since task
    // #762 the word path's digit arm collects one digit on its own, so this row
    // pins the shared rule rather than `arg/arms.rs`'s region cap.
    let c = positional_cell(&[c"3", c"4"]);
    assert_eq!(eval(&c, "$1"), 3);
    assert_eq!(eval(&c, "$1+1"), 4);
    assert_eq!(eval(&c, "$1$2"), 34);
    assert_eq!(eval(&c, "$10"), 30);
    assert_eq!(eval(&c, "$#"), 2);
    // `$0` is the program name, unset here, so the spliced text parses to 0 —
    // bash's row, for the same reason.
    assert_eq!(eval(&c, "$0"), 0);
    assert_eq!(eval(&status_cell(5), "$?"), 5);
    assert_eq!(eval(&status_cell(5), "$? + 1"), 6);
}

#[test]
fn arith_unbraced_star_and_at_join_with_ifs() {
    // The `$*`/`$@` rows only fall out of bash's expand-then-parse model, so
    // they pin the `Join::Text` mode the splice must keep: `$*` joins with the
    // first `IFS` byte and concatenates on an empty one, `$@` space-joins. The
    // joined text is then re-parsed, which is what makes `IFS=,` the comma
    // operator and `IFS=:`/the default space a syntax error.
    let default_ifs = positional_cell(&[c"3", c"4"]);
    // The default `IFS` is a space, so the body is `3 4` — measured a syntax
    // error on both shells.
    assert!(matches!(
        eval_err(&default_ifs, "$*").current_context(),
        ResolveError::ArithSyntax
    ));

    let comma = positional_cell(&[c"3", c"4"]);
    comma.borrow_mut().unwrap().ifs = c",".into();
    assert_eq!(eval(&comma, "$*"), 4); // body `3,4` → the comma operator

    let empty = positional_cell(&[c"3", c"4"]);
    empty.borrow_mut().unwrap().ifs = ShortCStr::new();
    assert_eq!(eval(&empty, "$*"), 34); // concatenation on an empty IFS

    let colon = positional_cell(&[c"3", c"4"]);
    colon.borrow_mut().unwrap().ifs = c":".into();
    assert!(matches!(
        eval_err(&colon, "$*").current_context(),
        ResolveError::ArithSyntax
    )); // body `3:4`
    // `$@` space-joins whatever the IFS is, so its body is always `3 4`.
    assert!(matches!(
        eval_err(&colon, "$@").current_context(),
        ResolveError::ArithSyntax
    ));
}

#[test]
fn arith_unbraced_special_unset_positional_is_the_empty_body_answer() {
    // An unset positional splices to empty, landing on bash's empty-expression
    // rule: `0` at rc 0 (`set --; echo $(( $1 ))`). Same family as the
    // `${x}`-unset row above.
    let c = positional_cell(&[]);
    assert_eq!(eval(&c, "$1"), 0);
    // Only `$2` is unset here, but the body is `0 + ` — a parse failure
    // *inside* the expression (operand expected after `+`), not an empty
    // body, so it still reports (bash agrees, measured 5.3.20).
    let one = positional_cell(&[c"3"]);
    assert!(matches!(
        eval_err(&one, "0 + $2").current_context(),
        ResolveError::ArithSyntax
    ));
}

#[test]
fn arith_unbraced_special_honours_nounset() {
    // The splice hands the word path the state, so `set -u` answers through
    // `positional_value` with the index verbatim — exactly the braced row.
    let c = positional_cell(&[]);
    c.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    assert!(matches!(
        eval_err(&c, "$1").current_context(),
        ResolveError::UnboundVariable { .. }
    ));
    // A set positional never trips it.
    let set = positional_cell(&[c"3"]);
    set.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    assert_eq!(eval(&set, "$1"), 3);
}

#[test]
fn arith_unbraced_special_text_is_reparsed() {
    // The spliced text goes back through the lexer, so a positional's own text
    // is re-parsed (`1+1` is an expression, `a` an unset name, `08` an
    // out-of-base digit) rather than read as a value.
    assert_eq!(eval(&positional_cell(&[c"1+1"]), "$1"), 2);
    assert_eq!(eval(&positional_cell(&[c"a"]), "$1"), 0);
    assert!(matches!(
        eval_err(&positional_cell(&[c"08"]), "$1").current_context(),
        ResolveError::ArithSyntax
    ));
}

// --- assignment ---

#[test]
fn arith_assign_returns_value_and_writes_back() {
    let c = cell();
    assert_eq!(eval(&c, "x=5"), 5);
    assert_eq!(var_bytes(&c, c"x"), b"5");
}

#[test]
fn arith_compound_assigns() {
    let c = cell();
    set_var(&c, c"x", c"7");
    assert_eq!(eval(&c, "x+=3"), 10);
    assert_eq!(var_bytes(&c, c"x"), b"10");
    assert_eq!(eval(&c, "x-=4"), 6);
    assert_eq!(eval(&c, "x*=2"), 12);
    assert_eq!(eval(&c, "x/=5"), 2);
    assert_eq!(eval(&c, "x%=2"), 0);
    set_var(&c, c"x", c"12");
    assert_eq!(eval(&c, "x&=10"), 8);
    // `|=` on an overlapping operand: with bit 0 set, `9|1=9` but the
    // `|`→`^` mutant would give `9^1=8`.
    set_var(&c, c"x", c"9");
    assert_eq!(eval(&c, "x|=1"), 9);
    assert_eq!(eval(&c, "x^=1"), 8);
    assert_eq!(eval(&c, "x<<=1"), 16);
    assert_eq!(eval(&c, "x>>=2"), 4);
}

#[test]
fn arith_assign_chains_right_to_left() {
    let c = cell();
    assert_eq!(eval(&c, "a=b=7"), 7);
    assert_eq!(var_bytes(&c, c"a"), b"7");
    assert_eq!(var_bytes(&c, c"b"), b"7");
}

#[test]
fn arith_assign_unset_compound() {
    let c = cell();
    assert_eq!(eval(&c, "x+=3"), 3);
    assert_eq!(var_bytes(&c, c"x"), b"3");
}

#[test]
fn arith_assign_lhs_must_be_name() {
    assert!(matches!(
        eval_err(&cell(), "1=2").current_context(),
        ResolveError::ArithSyntax
    ));
    assert!(matches!(
        eval_err(&cell(), "(1)=2").current_context(),
        ResolveError::ArithSyntax
    ));
}

#[test]
fn arith_assign_reads_lhs_before_rhs() {
    // bash reads the LHS value before evaluating the RHS, so an increment in
    // the RHS does not feed the compound assignment (`x+=++x` is 3+4 = 7).
    let c = cell();
    set_var(&c, c"x", c"3");
    assert_eq!(eval(&c, "x+=++x"), 7);
    assert_eq!(var_bytes(&c, c"x"), b"7");
    let d = cell();
    set_var(&d, c"x", c"3");
    assert_eq!(eval(&d, "x+=x++"), 6);
    assert_eq!(var_bytes(&d, c"x"), b"6");
}

#[test]
fn arith_assign_div_by_zero() {
    assert!(matches!(
        eval_err(&cell(), "x/=0").current_context(),
        ResolveError::ArithDivZero
    ));
}

// --- increment / decrement ---

#[test]
fn arith_post_inc_yields_old_value() {
    let c = cell();
    set_var(&c, c"x", c"3");
    assert_eq!(eval(&c, "x++"), 3);
    assert_eq!(var_bytes(&c, c"x"), b"4");
}

#[test]
fn arith_pre_inc_yields_new_value() {
    let c = cell();
    set_var(&c, c"y", c"3");
    assert_eq!(eval(&c, "++y"), 4);
    assert_eq!(var_bytes(&c, c"y"), b"4");
}

#[test]
fn arith_post_dec_yields_old_value() {
    let c = cell();
    set_var(&c, c"x", c"3");
    assert_eq!(eval(&c, "x--"), 3);
    assert_eq!(var_bytes(&c, c"x"), b"2");
}

#[test]
fn arith_pre_dec_yields_new_value() {
    let c = cell();
    set_var(&c, c"y", c"3");
    assert_eq!(eval(&c, "--y"), 2);
    assert_eq!(var_bytes(&c, c"y"), b"2");
}

#[test]
fn arith_inc_unset_var() {
    let c = cell();
    assert_eq!(eval(&c, "x++"), 0);
    assert_eq!(var_bytes(&c, c"x"), b"1");
}

#[test]
fn arith_inc_wraps_at_i64_max() {
    // Post-fix yields the old value; the wrap shows in the stored variable.
    let c = cell();
    set_var(&c, c"x", c"9223372036854775807");
    assert_eq!(eval(&c, "x++"), i64::MAX);
    assert_eq!(var_bytes(&c, c"x"), b"-9223372036854775808");
    set_var(&c, c"x", c"-9223372036854775808");
    assert_eq!(eval(&c, "x--"), i64::MIN);
    assert_eq!(var_bytes(&c, c"x"), b"9223372036854775807");
    // Pre-fix yields the wrapped value.
    set_var(&c, c"x", c"9223372036854775807");
    assert_eq!(eval(&c, "++x"), i64::MIN);
}

#[test]
fn arith_post_inc_binds_tighter_than_mul() {
    let c = cell();
    set_var(&c, c"x", c"1");
    // `x++*2` is `(x++)*2` = 2, and the increment lands.
    assert_eq!(eval(&c, "x++*2"), 2);
    assert_eq!(var_bytes(&c, c"x"), b"2");
}

#[test]
fn arith_pre_inc_binds_tighter_than_mul() {
    let c = cell();
    set_var(&c, c"x", c"1");
    assert_eq!(eval(&c, "++x*2"), 4);
}

#[test]
fn arith_post_inc_binds_tighter_than_pow() {
    let c = cell();
    set_var(&c, c"x", c"2");
    assert_eq!(eval(&c, "x++**2"), 4);
    assert_eq!(var_bytes(&c, c"x"), b"3");
}

#[test]
fn arith_inc_evaluates_left_to_right() {
    let c = cell();
    set_var(&c, c"x", c"3");
    assert_eq!(eval(&c, "x++ + x++"), 7);
    assert_eq!(var_bytes(&c, c"x"), b"5");
}

#[test]
fn arith_inc_in_ternary_and_logic() {
    let c = cell();
    set_var(&c, c"x", c"1");
    assert_eq!(eval(&c, "x++ ? 1 : 2"), 1);
    assert_eq!(eval(&c, "x++ && 1"), 1);
    set_var(&c, c"x", c"0");
    assert_eq!(eval(&c, "x++ || 1"), 1);
}

#[test]
fn arith_inc_of_non_variable_is_evaluated() {
    // bash lexes `++`/`--` only next to a name, so `++1` is `+ (+1)` = 1 and
    // `++(1+2)` is `+ (1+2)` = 3.
    assert_eq!(eval(&cell(), "++1"), 1);
    assert_eq!(eval(&cell(), "++(1+2)"), 3);
    assert_eq!(eval(&cell(), "++1 + 1"), 2);
    assert_eq!(eval(&cell(), "++0"), 0);
    let c = cell();
    set_var(&c, c"x", c"1");
    assert_eq!(eval(&c, "~x++"), -2);
    assert_eq!(eval(&c, "!x++"), 0);
}

#[test]
fn arith_inc_needs_a_name_neighbor() {
    // A spaced prefix (`++ x`) and a spaced postfix (`x ++`) are both the
    // increment token; `1--1`/`1++1` are two separate `-`/`+` tokens. The
    // spaced decrement pair is the same rule, so both spellings write back.
    let c = cell();
    set_var(&c, c"x", c"3");
    assert_eq!(eval(&c, "++ x"), 4);
    let d = cell();
    set_var(&d, c"x", c"3");
    assert_eq!(eval(&d, "x ++"), 3);
    assert_eq!(var_bytes(&d, c"x"), b"4");
    let g = cell();
    set_var(&g, c"x", c"3");
    assert_eq!(eval(&g, "x --"), 3);
    assert_eq!(var_bytes(&g, c"x"), b"2");
    let h = cell();
    set_var(&h, c"x", c"3");
    assert_eq!(eval(&h, "-- x"), 2);
    assert_eq!(var_bytes(&h, c"x"), b"2");
    assert_eq!(eval(&cell(), "1--1"), 2);
    assert_eq!(eval(&cell(), "1++1"), 2);
    let e = cell();
    set_var(&e, c"x", c"1");
    assert_eq!(eval(&e, "x++--1"), 2);
    let f = cell();
    set_var(&f, c"x", c"1");
    assert_eq!(eval(&f, "x+++-1"), 0);
    assert_eq!(eval(&cell(), "1 + ++1"), 2);
}

#[test]
fn arith_inc_re_evaluates_var_value() {
    // A variable's value is re-evaluated as an expression, then incremented.
    let c = cell();
    set_var(&c, c"x", c"1+1");
    assert_eq!(eval(&c, "++x"), 3);
    assert_eq!(var_bytes(&c, c"x"), b"3");
    let d = cell();
    set_var(&d, c"x", c"1+1");
    assert_eq!(eval(&d, "x++"), 2);
    assert_eq!(var_bytes(&d, c"x"), b"3");
    let e = cell();
    set_var(&e, c"x", c"y");
    set_var(&e, c"y", c"9");
    assert_eq!(eval(&e, "++x"), 10);
}

#[test]
fn arith_dollar_name_post_inc() {
    // Deviation: fdshell treats `$x` as a variable node, so `$x++` increments
    // `x`; bash expands `$x` textually first and reports a syntax error.
    let c = cell();
    set_var(&c, c"x", c"3");
    assert_eq!(eval(&c, "$x++"), 3);
    assert_eq!(var_bytes(&c, c"x"), b"4");
}

#[test]
fn arith_inc_of_inc_is_accepted_without_outer_write() {
    // Deviation: bash rejects `++x++` ("assignment requires lvalue"). fdshell
    // evaluates the operand chain and stores only the inner variable write.
    let c = cell();
    set_var(&c, c"x", c"3");
    assert_eq!(eval(&c, "++x++"), 4);
    assert_eq!(var_bytes(&c, c"x"), b"4");
}

// --- comma operator ---

#[test]
fn arith_comma_yields_last() {
    assert_eq!(eval(&cell(), "1,2,3"), 3);
    let c = cell();
    assert_eq!(eval(&c, "i=1, j=2, i+j"), 3);
    assert_eq!(var_bytes(&c, c"i"), b"1");
    assert_eq!(var_bytes(&c, c"j"), b"2");
}

#[test]
fn arith_comma_evaluates_left_for_effect() {
    let c = cell();
    assert_eq!(eval(&c, "x=5, x*=2, x"), 10);
    assert_eq!(var_bytes(&c, c"x"), b"10");
    // Assignment outranks the comma: `x=1,2` assigns 1, then yields 2.
    let d = cell();
    assert_eq!(eval(&d, "x=1,2"), 2);
    assert_eq!(var_bytes(&d, c"x"), b"1");
}

#[test]
fn arith_comma_is_lowest_precedence() {
    assert_eq!(eval(&cell(), "1,2+3"), 5);
    assert_eq!(eval(&cell(), "1?2:3,4"), 4);
    assert_eq!(eval(&cell(), "1,2?3:4"), 3);
}

#[test]
fn arith_comma_in_parens() {
    // A paren group takes the comma level, so the group's value is its last
    // operand and the outer operator applies to it.
    assert_eq!(eval(&cell(), "(1,2)+3"), 5);
    assert_eq!(eval(&cell(), "(1,2)*3"), 6);
    assert_eq!(eval(&cell(), "(1,2,3)+1"), 4);
}

#[test]
fn arith_comma_left_error_propagates() {
    // The left operand is evaluated for its side effects, so its error wins.
    assert!(matches!(
        eval_err(&cell(), "1/0,2").current_context(),
        ResolveError::ArithDivZero
    ));
}

// --- syntax errors ---

#[test]
fn arith_empty_body_is_zero() {
    // bash's empty-expression rule: a body that lexes to zero tokens answers
    // `0` with no report (measured bash 5.3.20).
    assert_eq!(eval(&cell(), ""), 0);
    assert_eq!(eval(&cell(), "   "), 0);
    // A `$((…))` body arrives wrapped in the paren scan's own pair, so an
    // empty `$(( ))` is `( )` on the wrapped entry — still `0`. Through the
    // unwrapped entries (`let`, `((…))`, `for`, substring) a written `( )`
    // is an empty parenthesized expression and stays a syntax error.
    assert_eq!(eval_wrapped(&cell(), "( )"), 0);
    assert_eq!(eval_wrapped(&cell(), "(\t\n )"), 0);
    for body in ["( )", " ( ) "] {
        assert!(matches!(
            eval_err(&cell(), body).current_context(),
            ResolveError::ArithSyntax
        ));
        assert!(matches!(
            crate::arith::eval_no_fold(body.as_bytes(), &cell())
                .unwrap_err()
                .current_context(),
            ResolveError::ArithSyntax
        ));
    }
    assert!(matches!(
        eval_err(&cell(), "(( ))").current_context(),
        ResolveError::ArithSyntax
    ));
}

#[test]
fn arith_trailing_garbage() {
    for body in [
        "1+", "1 2", ")", "+", "$", "1:2", "1?", "1?2", "(1", "1))", "a=b=c d", "@", "1@2", "1,",
        ",1", "1,,2", "1,2,3)+1",
    ] {
        let err = eval_err(&cell(), body);
        assert!(
            matches!(err.current_context(), ResolveError::ArithSyntax),
            "{body:?} should be a syntax error, got {err:?}"
        );
    }
}

/// A complete expression followed by trailing tokens: the prefix is
/// evaluated — its side effects stand — and only then the syntax error is
/// reported (bash's partial-evaluation rule, measured bash 5.3.20).
#[test]
fn arith_trailing_tokens_evaluate_the_prefix() {
    let c = cell();
    assert!(matches!(
        eval_err(&c, "x = 1 2").current_context(),
        ResolveError::ArithSyntax
    ));
    assert_eq!(var_bytes(&c, c"x"), b"1");
    let c = cell();
    assert!(matches!(
        eval_err(&c, "x++ 2").current_context(),
        ResolveError::ArithSyntax
    ));
    assert_eq!(var_bytes(&c, c"x"), b"1");
    let c = cell();
    assert!(matches!(
        eval_err(&c, "x = 1, y = 2 3").current_context(),
        ResolveError::ArithSyntax
    ));
    assert_eq!(var_bytes(&c, c"x"), b"1");
    assert_eq!(var_bytes(&c, c"y"), b"2");
    let c = cell();
    assert!(matches!(
        eval_err(&c, "a=b=c d").current_context(),
        ResolveError::ArithSyntax
    ));
    assert_eq!(var_bytes(&c, c"a"), b"0");
    assert_eq!(var_bytes(&c, c"b"), b"0");
    assert!(var_is_unset(&c, c"c"));
}

/// A parse failure *inside* the expression leaves nothing to evaluate, so
/// no side effect stands.
#[test]
fn arith_parse_failure_inside_leaves_no_side_effect() {
    for body in ["x = 1 +", "x = "] {
        let c = cell();
        assert!(matches!(
            eval_err(&c, body).current_context(),
            ResolveError::ArithSyntax
        ));
        assert!(var_is_unset(&c, c"x"), "{body:?}");
    }
}

/// An evaluation error in the prefix wins over the trailing check.
#[test]
fn arith_div_by_zero_in_prefix_wins_over_trailing() {
    let c = cell();
    set_var(&c, c"x", c"9");
    assert!(matches!(
        eval_err(&c, "x = 1/0 2").current_context(),
        ResolveError::ArithDivZero
    ));
    assert_eq!(var_bytes(&c, c"x"), b"9");
}

/// `++`/`--` need a variable name next to them, and an operand after them.
#[test]
fn arith_malformed_inc_dec_is_syntax_error() {
    for body in [
        "x--1",
        "x-- 1",
        "x++++",
        "x++ +",
        "x++y",
        "x ++x",
        "x++x",
        "x+ +",
        "1++",
        "1--",
        "++",
        "--",
        "x++ *",
        "x++ ,",
        "x++ + x++ +",
    ] {
        let err = eval_err(&cell(), body);
        assert!(
            matches!(err.current_context(), ResolveError::ArithSyntax),
            "{body:?} should be a syntax error, got {err:?}"
        );
    }
}

#[test]
fn arith_unsupported_dollar_forms() {
    // `$` before a byte that is not one of the splice triggers is a syntax
    // error. `$(` is a substitution (an unmatched one is `UnclosedParen`, see
    // above), `${` the brace arm, and the positional/special bytes
    // (`0..9`, `*`, `@`, `?`, `#`, `-`) `expand_special` (task #517) — what is
    // left is the byte the lexer genuinely does not know. `$+1` is the pin for
    // `lex_dollar`'s name guard: an operator byte there must bail, not fall
    // through to the name arm (which would splice an empty name and parse).
    for body in ["$)", "$ x", "$", "$+1"] {
        let err = eval_err(&cell(), body);
        assert!(
            matches!(err.current_context(), ResolveError::ArithSyntax),
            "{body:?} should be a syntax error"
        );
    }
}

// --- render ---

#[test]
fn arith_render() {
    assert!(crate::arith::render(0).unwrap().eq_bytes(b"0"));
    assert!(crate::arith::render(-42).unwrap().eq_bytes(b"-42"));
    assert!(
        crate::arith::render(i64::MAX)
            .unwrap()
            .eq_bytes(b"9223372036854775807")
    );
    assert!(
        crate::arith::render(i64::MIN)
            .unwrap()
            .eq_bytes(b"-9223372036854775808")
    );
}

// --- lex_name / lex_dollar at nonzero offsets ---

fn name_tok(toks: &[super::lex::Tok]) -> &ShortCStr {
    match toks.first() {
        Some(super::lex::Tok::Name(name)) => name,
        other => panic!(
            "expected a Name token, got {:?}",
            other.map(|t| matches!(t, super::lex::Tok::Name(_)))
        ),
    }
}

#[test]
fn lex_name_from_nonzero_offset() {
    let mut toks = Vec::new();
    let next = super::lex_name::lex_name(b"xxfoo1_bar yy", 2, &mut toks).unwrap();
    assert_eq!(next, 10);
    assert_eq!(name_tok(&toks).as_bytes().unwrap(), b"foo1_bar");
}

#[test]
fn lex_dollar_pid_from_nonzero_offset() {
    let mut toks = Vec::new();
    let next = super::lex_name::lex_dollar(b"x$$+1", 1, &mut toks).unwrap();
    assert_eq!(next, 3);
    assert!(matches!(toks.first(), Some(super::lex::Tok::Pid)));
}

#[test]
fn lex_dollar_last_bg_from_nonzero_offset() {
    let mut toks = Vec::new();
    let next = super::lex_name::lex_dollar(b"ab$!+1", 2, &mut toks).unwrap();
    assert_eq!(next, 4);
    assert!(matches!(toks.first(), Some(super::lex::Tok::LastBg)));
}

#[test]
fn lex_dollar_underscore_name_from_nonzero_offset() {
    let mut toks = Vec::new();
    let next = super::lex_name::lex_dollar(b"$_x9+1", 0, &mut toks).unwrap();
    assert_eq!(next, 4);
    assert_eq!(name_tok(&toks).as_bytes().unwrap(), b"_x9");
}

#[test]
fn lex_dollar_operator_byte_bails() {
    let mut toks = Vec::new();
    let Err(err) = super::lex_name::lex_dollar(b"$+1", 0, &mut toks) else {
        panic!("expected a syntax error");
    };
    assert!(matches!(err.current_context(), ResolveError::ArithSyntax));
}

#[test]
fn arith_nested_pair_folded_only_in_folding_entry() {
    // The `fold` flag reaches the nested `$((…))`: in the folding entry the
    // `\<newline>` pair inside the inner body joins the digits, in the
    // no-fold entry it stays literal bytes and errors.
    assert_eq!(eval(&cell(), "$(( $((1\\\n2)) ))"), 12);
    let Err(err) = crate::arith::eval_no_fold("$(( $((1\\\n2)) ))".as_bytes(), &cell()) else {
        panic!("expected an error in the no-fold entry");
    };
    assert!(matches!(err.current_context(), ResolveError::ArithSyntax));
}

#[test]
fn expand_body_keeps_brace_after_non_dollar() {
    let c = cell();
    let expanded = super::expand::expand_body(b"x{1", &c, true).unwrap();
    assert_eq!(&*expanded, b"x{1");
}

#[test]
fn expand_body_splices_dollar_brace_and_paren() {
    let c = cell();
    set_var(&c, c"x", c"7");
    assert_eq!(
        &*super::expand::expand_body(b"${x}+1", &c, true).unwrap(),
        b"7+1"
    );
    assert_eq!(
        &*super::expand::expand_body(b"$(echo 1)+1", &c, true).unwrap(),
        b"1+1"
    );
    assert_eq!(
        &*super::expand::expand_body(b"$((1+2))*3", &c, true).unwrap(),
        b"3*3"
    );
}

// --- array subscripts (task #872) ---

fn set_arr(cell: &ForkCell<ShellState>, name: &'static CStr, values: &[&'static CStr]) {
    let name_scs = ShortCStr::from(name);
    cell.borrow_mut().unwrap().set_str_array(
        &name_scs,
        values
            .iter()
            .map(|v| ImportedStr::shell((*v).into()))
            .collect(),
    );
}

fn elem_bytes(cell: &ForkCell<ShellState>, name: &'static CStr, index: i64) -> Option<Vec<u8>> {
    let state = cell.borrow().unwrap();
    state
        .str_element(&ShortCStr::from(name), index)
        .map(|v| v.as_bytes().unwrap().to_vec())
}

fn nounset_arr_cell() -> ForkCell<ShellState> {
    let c = cell();
    c.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    set_arr(&c, c"a", &[c"10", c"20"]);
    c
}

#[test]
fn arith_elem_reads() {
    let c = cell();
    set_arr(&c, c"a", &[c"10", c"20"]);
    assert_eq!(eval(&c, "a[1]"), 20);
    assert_eq!(eval(&c, "a[1+0]"), 20);
    assert_eq!(eval(&c, "a[ 1 ]"), 20);
    assert_eq!(eval(&c, "a[1]*2"), 40);
    assert_eq!(eval(&c, "a[1]**2"), 400);
    set_arr(&c, c"a", &[c"1", c"20"]);
    assert_eq!(eval(&c, "a[a[0]]"), 20);
    assert_eq!(eval(&c, "a[$(echo 1)]"), 20);
    // Element values re-evaluate like scalar values.
    set_arr(&c, c"b", &[c"1+2", c"20"]);
    assert_eq!(eval(&c, "b[0]"), 3);
}

#[test]
fn arith_elem_read_with_side_effect_subscript() {
    let c = cell();
    set_arr(&c, c"a", &[c"10", c"20"]);
    set_var(&c, c"x", c"0");
    assert_eq!(eval(&c, "a[x++]"), 10);
    assert_eq!(var_bytes(&c, c"x"), b"1");
}

#[test]
fn arith_elem_write_and_compound() {
    let c = cell();
    set_arr(&c, c"a", &[c"10", c"20"]);
    assert_eq!(eval(&c, "a[1]=42"), 42);
    assert_eq!(elem_bytes(&c, c"a", 1), Some(b"42".to_vec()));
    assert_eq!(eval(&c, "a[1]+=5"), 47);
    assert_eq!(eval(&c, "a[1]++"), 47);
    assert_eq!(elem_bytes(&c, c"a", 1), Some(b"48".to_vec()));
    assert_eq!(eval(&c, "++a[1]"), 49);
    assert_eq!(eval(&c, "a[1]--"), 49);
    assert_eq!(eval(&c, "--a[1]"), 47);
    // The subscript is evaluated once: `a[i++]=…` advances `i` once.
    set_var(&c, c"i", c"1");
    assert_eq!(eval(&c, "a[i++]=99"), 99);
    assert_eq!(var_bytes(&c, c"i"), b"2");
    assert_eq!(elem_bytes(&c, c"a", 1), Some(b"99".to_vec()));
    // Compound reads the element before the RHS (`a[1] += ++a[0]`).
    set_arr(&c, c"a", &[c"10", c"20"]);
    assert_eq!(eval(&c, "a[1] += ++a[0]"), 31);
}

#[test]
fn arith_elem_write_materializes_scalar() {
    let c = cell();
    set_var(&c, c"a", c"hello");
    assert_eq!(eval(&c, "a[1]=5"), 5);
    let state = c.borrow().unwrap();
    assert_eq!(
        state.elements_of(&ShortCStr::from(c"a")),
        alloc::vec![ShortCStr::from(c"hello"), ShortCStr::from(c"5")]
    );
}

#[test]
fn arith_elem_scalar_index_zero_reads_the_scalar() {
    let c = cell();
    set_var(&c, c"a", c"7");
    assert_eq!(eval(&c, "a[0]"), 7);
    assert_eq!(eval(&c, "a[1]"), 0);
}

#[test]
fn arith_elem_negative_subscripts_are_signed_keys() {
    // Task #872's plan: arithmetic subscripts are signed keys, unlike the
    // braced from-the-end rule.
    let c = cell();
    set_arr(&c, c"a", &[c"10", c"20"]);
    assert_eq!(eval(&c, "a[-1]"), 0);
    assert_eq!(eval(&c, "a[-1]=99"), 99);
    assert_eq!(eval(&c, "a[-1]"), 99);
    assert_eq!(elem_bytes(&c, c"a", -1), Some(b"99".to_vec()));
    set_arr(&c, c"a", &[c"10", c"20"]);
    assert_eq!(eval(&c, "a[0-1]=77"), 77);
    assert_eq!(elem_bytes(&c, c"a", -1), Some(b"77".to_vec()));
    assert_eq!(eval(&c, "a[-1]++"), 77);
    assert_eq!(eval(&c, "a[-1]"), 78);
}

#[test]
fn arith_elem_unset_is_zero() {
    assert_eq!(eval(&cell(), "a[1]"), 0);
    let c = cell();
    set_arr(&c, c"a", &[c"10"]);
    assert_eq!(eval(&c, "a[5]"), 0);
    assert_eq!(eval(&c, "a[-1]"), 0);
}

#[test]
fn arith_elem_nounset_bails_unset_element() {
    let c = nounset_arr_cell();
    assert!(matches!(
        eval_err(&c, "a[5]").current_context(),
        ResolveError::UnboundVariable { var } if var.eq_bytes(b"a")
    ));
    assert!(matches!(
        eval_err(&c, "a[-1]").current_context(),
        ResolveError::UnboundVariable { .. }
    ));
    // A scalar's index 1 is an unset element too.
    let d = cell();
    d.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    set_var(&d, c"a", c"7");
    assert!(matches!(
        eval_err(&d, "a[1]").current_context(),
        ResolveError::UnboundVariable { .. }
    ));
}

#[test]
fn arith_elem_nounset_bails_unbound_index_name() {
    let c = nounset_arr_cell();
    assert!(matches!(
        eval_err(&c, "a[unsetidx]+1").current_context(),
        ResolveError::UnboundVariable { var } if var.eq_bytes(b"unsetidx")
    ));
}

#[test]
fn arith_elem_nounset_exempts_pure_assignment() {
    let c = cell();
    c.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    assert_eq!(eval(&c, "a[5]=1"), 1);
    assert_eq!(elem_bytes(&c, c"a", 5), Some(b"1".to_vec()));
}

#[test]
fn arith_elem_nounset_bails_compound_and_increment() {
    let c = nounset_arr_cell();
    assert!(matches!(
        eval_err(&c, "a[5]+=1").current_context(),
        ResolveError::UnboundVariable { .. }
    ));
    let d = nounset_arr_cell();
    assert!(matches!(
        eval_err(&d, "a[5]++").current_context(),
        ResolveError::UnboundVariable { .. }
    ));
    let e = nounset_arr_cell();
    assert!(matches!(
        eval_err(&e, "++a[5]").current_context(),
        ResolveError::UnboundVariable { .. }
    ));
}

#[test]
fn arith_elem_syntax_errors() {
    // An overflowing subscript literal wraps like any other decimal literal
    // (see `arith_decimal_overflow_wraps`), so it is not a syntax error.
    for body in [
        "a[]", "a[@]", "a[1][0]", "a[1.5]", "a[1++]", "a[1", "a[1 2]",
    ] {
        let err = eval_err(&cell(), body);
        assert!(
            matches!(err.current_context(), ResolveError::ArithSyntax),
            "{body:?} should be a syntax error, got {err:?}"
        );
    }
}

#[test]
fn arith_elem_bad_value_is_not_integer() {
    let c = cell();
    set_arr(&c, c"a", &[c"1+", c"20"]);
    assert!(matches!(
        eval_err(&c, "a[0]").current_context(),
        ResolveError::ArithNotInteger { var } if var.eq_bytes(b"a")
    ));
}

#[test]
fn arith_elem_readonly_write_answers_zero() {
    let c = cell();
    set_arr(&c, c"a", &[c"10", c"20"]);
    c.borrow_mut().unwrap().readonly.insert(c"a".into(), ());
    assert_eq!(eval(&c, "a[1]=42"), 0);
    assert_eq!(elem_bytes(&c, c"a", 1), Some(b"20".to_vec()));
    assert_eq!(eval(&c, "a[1]++"), 0);
    assert_eq!(elem_bytes(&c, c"a", 1), Some(b"20".to_vec()));
}
