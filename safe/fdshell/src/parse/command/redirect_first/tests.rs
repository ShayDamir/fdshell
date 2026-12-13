#![allow(clippy::unwrap_used)]
use super::{build, leads};
use crate::parse::heredoc::HeredocBody;
use crate::parse::token::tokenize_statement;
use crate::parse::{CommandLine, Token, envassign};
use crate::redirect::RedirectSource;
use alloc::format;
use alloc::string::String;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;
use sys::Position;

/// `(tokens, heredoc specs)` of the statement, as `parse_command` receives them.
fn parts(line: &[u8]) -> (Vec<Token>, Vec<HeredocBody>) {
    let tokens = tokenize_statement(line).unwrap();
    let specs = crate::parse::heredoc::layout(line, &tokens).unwrap();
    (tokens, specs)
}

/// Whether the gate fires on the statement; panics on a parse error, which the
/// [`gate_err`] table pins separately.
fn gate(line: &[u8]) -> bool {
    let (tokens, specs) = parts(line);
    leads(&tokens, envassign::prefix_len(&tokens), line, &specs).unwrap()
}

/// The gate's parse-error text (a bare operator with no operand is the only
/// shape that produces one).
fn gate_err(line: &[u8]) -> String {
    let (tokens, specs) = parts(line);
    match leads(&tokens, envassign::prefix_len(&tokens), line, &specs) {
        Ok(v) => panic!("expected a parse error for {line:?}, gate={v}"),
        Err(e) => e.current_context().to_string(),
    }
}

fn built(line: &[u8]) -> CommandLine {
    let (tokens, specs) = parts(line);
    build(
        &tokens,
        envassign::prefix_len(&tokens),
        line,
        &specs,
        Position::new(1, 1),
    )
    .unwrap()
}

/// `(fd, target)` of each redirect — the shape, with the mask plumbing ignored:
/// the path text, `dupN`, `close`, `heredoc`, the here-string word.
fn shape(cmd: &CommandLine) -> Vec<(i32, Vec<u8>)> {
    cmd.redirects
        .iter()
        .map(|r| (r.export_to, target(&r.source)))
        .collect()
}

fn target(source: &RedirectSource) -> Vec<u8> {
    match source {
        RedirectSource::Path { path, .. }
        | RedirectSource::Var(path)
        | RedirectSource::HereString { word: path, .. } => path.as_bytes().unwrap_or(&[]).to_vec(),
        RedirectSource::Dup(from) => format!("dup{from}").into_bytes(),
        RedirectSource::DupWord { word, .. } => word.as_bytes().unwrap_or(&[]).to_vec(),
        RedirectSource::Close => Vec::from(b"close".as_slice()),
        RedirectSource::HereDoc { .. } => Vec::from(b"heredoc".as_slice()),
    }
}

/// Every plain redirection shape at word 0 opens the gate: the same four
/// predicates the collection loop uses (this table is where three of them live).
#[test]
fn the_gate_fires_on_every_redirect_shape() {
    for line in [
        b">f" as &[u8],
        b"> f",
        b">>f",
        b">|f",
        b"<>f",
        b"<f",
        b"2>f",
        b"2<f",
        b">f 2>&1",
        b">&2",
        b">&1",
        b">&-",
        b">&x",
        b"0<&-",
        b"&>f",
        b"&>>f",
        b"<<<x",
        b"3<<<x",
        b">f g",
        b"VAR=x >f",
        b">$(echo f)",
    ] {
        assert!(gate(line), "{line:?} must open the gate");
    }
}

/// A **here-doc** word 0 opens the gate with the body in hand (task #345):
/// `<<EOF` is the redirections-only statement, the io-number form carries its
/// descriptor, and a word behind the operator is the command word, exactly as
/// the `>f g` row above. An operator word that **carries its operand** opens the
/// same gate with a here-doc body behind it (task #488): `>f` written alone is
/// already this family, so `>f <<EOF` is too — bash is rc 0 on the row.
#[test]
fn the_gate_fires_on_a_heredoc_word_zero() {
    for line in [
        b"<<EOF\nbody\nEOF" as &[u8],
        b"<<-EOF\n\tbody\n\tEOF",
        b"<<'EOF'\nbody\nEOF",
        b"3<<EOF\nbody\nEOF",
        b"<<EOF g\nbody\nEOF",
        b"<<EOF >f\nbody\nEOF",
        b"VAR=x <<EOF\nbody\nEOF",
        b"<<EOF | cat\nbody\nEOF",
        b">x <<EOF\nbody\nEOF",
        b">| x <<EOF\nbody\nEOF",
        b">>x <<EOF\nbody\nEOF",
        // The `| <<EOF` stage is the same gate seen on the **stage**'s token
        // slice (the pipeline layer splits before `parse_command` runs), pinned
        // in `parse/pipeline/stage/tests.rs`.
    ] {
        assert!(gate(line), "{line:?} must open the gate");
    }
}

/// Word data never opens the gate: a plain word, a **quoted** operator word
/// (every quoting gate is inherited), a non-digit io-number prefix, the bare
/// `&`, the `%` capture word, and the `<<` glued inside a word.
#[test]
fn the_gate_stays_off_on_word_data() {
    for line in [
        b"echo" as &[u8],
        b"echo a >f",
        b"'>f'",
        b"\"&>f\"",
        b"\"2>f\"",
        b"'>&2'",
        b"x>f",
        b"%f>x",
        b"2 > f",
        b"&",
        b"%o",
    ] {
        assert!(!gate(line), "{line:?} must stay word data");
    }
}

/// A here-doc body keeps the gate **off** while word 0 is a plain **word**: every
/// `cat <<EOF`-shaped command — a bare word, a builtin, one behind a scoped
/// `NAME=value` prefix — keeps its command word. The operator words that used to
/// be here (`>x <<EOF`, `>| x <<EOF`, `>>x <<EOF`) carry their operand and open
/// the gate like `>f` alone does (task #488); the bare-operator words moved to
/// the parse-error table below.
#[test]
fn a_heredoc_body_keeps_the_gate_off_behind_a_plain_word_zero() {
    for line in [
        b"cat <<EOF\nbody\nEOF" as &[u8],
        b"builtin cat <<EOF\nbody\nEOF",
        b"VAR=x cat <<EOF\nbody\nEOF",
    ] {
        assert!(
            !gate(line),
            "a here-doc body behind a plain word 0 keeps {line:?} off the gate"
        );
    }
}

/// A here-doc operator with **no body at all** is the end-of-file shape (task
/// #364): `layout` accepts it with an empty body and the statement reaches the
/// gate normally — bash warns and runs at rc 0 (measured 2026-10-29; the
/// integration pins live in `safe/fdshell/tests/heredoc.rs`).
#[test]
fn a_heredoc_operator_without_a_body_reaches_the_gate() {
    for line in [b"<<EOF" as &[u8], b"<<EOF g", b"3<<EOF", b">x <<EOF"] {
        let tokens = tokenize_statement(line).unwrap();
        let specs =
            crate::parse::heredoc::layout(line, &tokens).unwrap_or_else(|_| panic!("{line:?}"));
        assert_eq!(specs.len(), 1, "{line:?} is one operator");
        let spec = specs.first().unwrap_or_else(|| panic!("{line:?}"));
        assert!(spec.body.is_empty(), "{line:?} has no body to claim");
    }
}

/// A bare operator with no operand keeps the collection loop's own parse error:
/// the gate calls the same predicate, so nothing new is reported. The two
/// here-doc-bodied rows are task #488's surviving guards — the operator word has
/// no operand, so the loop's error answers even with a body behind it (bash is a
/// rc-2 syntax error; fdshell maps it to its rc-1 parse error).
#[test]
fn a_bare_operator_without_operand_keeps_the_parse_error() {
    for line in [
        b">" as &[u8],
        b">>",
        b"<",
        b"<>",
        b">|",
        b"&>",
        b"> >",
        b"> <<EOF\nbody\nEOF",
        b">| <<EOF\nbody\nEOF",
    ] {
        assert!(
            gate_err(line).contains("invalid redirect"),
            "{line:?}: {}",
            gate_err(line)
        );
    }
}

/// `>f` builds the empty command: no command word, no argument, one redirect,
/// and `command_quoted == false` — the flag the run-side guard reads.
#[test]
fn build_leaves_the_command_word_empty() {
    let cmd = built(b">f");
    assert!(cmd.command.is_empty());
    assert!(!cmd.command_quoted);
    assert!(cmd.command_mask.is_empty());
    assert!(cmd.command_span.is_empty());
    assert!(cmd.args.is_empty());
    assert!(cmd.env_assigns.is_empty());
    assert_eq!(shape(&cmd), vec![(1, b"f".to_vec())]);
}

/// The leading `NAME=value` words stay the command's scoped prefix.
#[test]
fn build_keeps_the_scoped_prefix() {
    let cmd = built(b"VAR=x ECHO=echo >f");
    assert_eq!(cmd.env_assigns.len(), 2);
    assert!(
        cmd.env_assigns
            .first()
            .is_some_and(|a| a.name.eq_bytes(b"VAR"))
    );
    assert!(cmd.command.is_empty());
    assert_eq!(shape(&cmd), vec![(1, b"f".to_vec())]);
}

/// The command slot is open: the first plain word becomes the command word
/// (`>f g` runs `g` with the redirect, as bash), the rest are its arguments.
#[test]
fn the_first_plain_word_becomes_the_command_word() {
    let cmd = built(b">f g");
    assert!(cmd.command.eq_bytes(b"g"));
    assert!(!cmd.command_quoted);
    assert!(cmd.args.is_empty());
    assert_eq!(shape(&cmd), vec![(1, b"f".to_vec())]);
    let cmd = built(b">f g h");
    assert!(cmd.command.eq_bytes(b"g"));
    assert_eq!(
        cmd.args
            .iter()
            .map(|a| a.as_bytes().unwrap())
            .collect::<Vec<_>>(),
        vec![b"h".as_slice()]
    );
    // A quoted word 0 keeps its quoted flag, the run-side guard's gate.
    let cmd = built(b">f 'g'");
    assert!(cmd.command.eq_bytes(b"g"));
    assert!(cmd.command_quoted);
}

/// The dup and close sources are the loop's, and several redirections keep
/// their written order.
#[test]
fn build_keeps_the_dup_and_multi_redirect_shapes() {
    assert_eq!(shape(&built(b">&2")), vec![(1, b"dup2".to_vec())]);
    assert_eq!(shape(&built(b">&-")), vec![(1, b"close".to_vec())]);
    assert_eq!(shape(&built(b"2>&1")), vec![(2, b"dup1".to_vec())]);
    assert_eq!(
        shape(&built(b">f 2>&1")),
        vec![(1, b"f".to_vec()), (2, b"dup1".to_vec())]
    );
    assert_eq!(
        shape(&built(b">f >g")),
        vec![(1, b"f".to_vec()), (1, b"g".to_vec())]
    );
    assert_eq!(shape(&built(b"<<<x")), vec![(0, b"x".to_vec())]);
}

/// The `&>` family and a substituted target are the loop's shapes too: one
/// redirect, and the target word travels **raw** with its own mask — the
/// expansion is the run side's (`substituted_target_creates_the_expanded_name`
/// in `tests/redirect.rs` pins it end to end).
#[test]
fn build_keeps_the_bg_and_substituted_shapes() {
    assert_eq!(shape(&built(b"&>f")), vec![(1, b"f".to_vec())]);
    assert_eq!(shape(&built(b"&>>f")), vec![(1, b"f".to_vec())]);
    assert_eq!(
        shape(&built(b">$(echo f)")),
        vec![(1, b"$(echo f)".to_vec())]
    );
    assert!(built(b">$(echo f)").command.is_empty());
}

/// `>>&x` is the collection loop's own shape: the operator is `>>` and `&x` is
/// its **path** operand (fdshell never splits a word at an operator byte, so
/// `echo a >>&x` appends to the file `&x` today). The gate inherits that
/// reading, so the statement is a redirections-only command; bash rejects the
/// word outright (rc 2). The `>&x` twin is a file word too, but a **different**
/// rule (task #461): `>&` with no io-number files its non-numeric word, so the
/// operand is `x`, not `&x` — bash creates `x` at rc 0 (measured), which is why
/// the gate fires on it and the shape names `x`.
#[test]
fn an_ampersand_operand_is_the_loops_own_shape() {
    assert!(gate(b">>&x"));
    assert_eq!(shape(&built(b">>&x")), vec![(1, b"&x".to_vec())]);
    assert!(gate(b">&x"));
    assert_eq!(shape(&built(b">&x")), vec![(1, b"x".to_vec())]);
}
