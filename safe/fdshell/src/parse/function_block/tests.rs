#![allow(clippy::unwrap_used)]
use alloc::vec;
use alloc::vec::Vec;

use crate::error::parse::ParseError;
use error_stack::Report;
use sys::{Origin, Position, ScriptText, ShortCStr};

fn text(b: &[u8]) -> ScriptText {
    ScriptText::new(
        ShortCStr::from_vec(b.to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    )
}

fn parse(b: &[u8]) -> crate::parse::ParsedLine {
    crate::parse::parse(&text(b)).unwrap()
}

fn try_parse(b: &[u8]) -> Result<crate::parse::ParsedLine, Report<ParseError>> {
    crate::parse::parse(&text(b))
}

#[test]
fn parses_function_name_and_body() {
    let crate::parse::ParsedLine::Function(def) = parse(b"foo() { echo hi; }") else {
        panic!("expected Function");
    };
    assert!(def.name.eq_bytes(b"foo"));
    assert!(def.body.data.eq_bytes(b"echo hi"));
}

/// The block-body rule of the arms and the group covers a function-definition
/// body too (task #302): POSIX #2.9's `function_def` nests the group's
/// `compound_list`, and bash stops on `f() { }` with rc 2. Every spelling of a
/// body with no command is a parse error, in both definer forms.
///
/// The rows are also the message-order pins of task #424: the emptiness check runs
/// first, so an empty body keeps *this* message and never the terminator's (the
/// group's `{ ; }` is `group is empty` for the same reason).
#[test]
fn empty_body_is_a_parse_error() {
    for text in [
        &b"bar() { }"[..],
        &b"bar() {; }"[..],
        &b"bar() {\n}"[..],
        &b"bar() { ;; }"[..],
        &b"bar() { # c\n}"[..],
        &b"function bar { }"[..],
        &b"function bar() { }"[..],
    ] {
        // `ParsedLine` is not `Debug`, so map the `Ok` arm to `()` before unwrap_err.
        assert!(
            matches!(
                try_parse(text).map(|_| ()).unwrap_err().current_context(),
                ParseError::FunctionEmptyBody
            ),
            "{text:?} is not the empty-body error"
        );
    }
}

/// The non-empty guards: one command in the same shapes keeps the definition,
/// with the body slice the shared `block_body` helper gives (the rule must not
/// widen past the empty body).
#[test]
fn non_empty_bodies_stay_definitions() {
    for (text, body) in [
        (&b"bar() { :; }"[..], b":".as_slice()),
        (&b"bar() { ;; :; }"[..], b":".as_slice()),
        (&b"function bar { :; }"[..], b":".as_slice()),
        (&b"bar() {\necho hi\n}"[..], b"echo hi".as_slice()),
    ] {
        let crate::parse::ParsedLine::Function(def) = parse(text) else {
            panic!("expected a definition for {text:?}");
        };
        assert!(def.name.eq_bytes(b"bar"), "name of {text:?}");
        assert!(def.body.data.eq_bytes(body), "body of {text:?}");
    }
}

/// The def-site twin of the `;`-before-closer rule task #301 wrote (the group's
/// own twin is `group_block.rs`): the body is a `compound_list`, so the `}` needs
/// a command-list terminator in front of it — `;` (the newline's token), the plain
/// `&`, or the closer of a compound command.
///
/// Task #189 moved the message these three rows report: the definer's closer is
/// a **keyword**, so a `}` written as an argument is word data and the walk never
/// finds it — the definition is missing its closing brace, not its `;`. The
/// terminator gate itself is unchanged; what moves is which of the two errors a
/// body without a terminator reaches. Glued-brace spellings (`f() {}`,
/// `f() {:;}`) never reach this layer — the tokenizer's gate is what rejects them,
/// pinned in `tests/block_bodies.rs`.
#[test]
fn a_body_without_a_terminator_reports_the_missing_semicolon() {
    for text in [
        &b"bar() { echo hi }"[..],
        &b"function bar { echo hi }"[..],
        &b"bar() { echo a ';' }"[..],
    ] {
        // `ParsedLine` is not `Debug`, so map the `Ok` arm to `()` before unwrap_err.
        assert!(
            matches!(
                try_parse(text).map(|_| ()).unwrap_err().current_context(),
                ParseError::FunctionMissingCloseBrace
            ),
            "{text:?} is not the unclosed-definition error"
        );
    }
    // The accepted predecessors keep the definition: the plain `&`, and two closers
    // of a compound command — an `if` and a group. The newline is covered by
    // `non_empty_bodies_stay_definitions`.
    for text in [
        &b"bar() { echo hi & }"[..],
        &b"bar() { if :; then :; fi }"[..],
        &b"bar() { { :; } }"[..],
    ] {
        assert!(
            matches!(parse(text), crate::parse::ParsedLine::Function(_)),
            "{text:?} stays a definition"
        );
    }
}

/// A body of only the plain `&` is **not** an empty body (tasks #354/#355): the
/// definition is accepted and the body's own scan is what rejects the call, so
/// the empty-body rule must not fire on it.
#[test]
fn ampersand_only_body_is_not_the_empty_body_error() {
    for text in [&b"bar() { & }"[..], &b"bar() { & ; }"[..]] {
        assert!(
            matches!(parse(text), crate::parse::ParsedLine::Function(_)),
            "{text:?} is a definition"
        );
    }
}

#[test]
fn body_is_verbatim_not_expanded() {
    let crate::parse::ParsedLine::Function(def) = parse(b"f() { g=$x; }") else {
        panic!("expected Function");
    };
    assert!(def.body.data.eq_bytes(b"g=$x"));
}

#[test]
fn body_keeps_nested_commands() {
    let crate::parse::ParsedLine::Function(def) = parse(b"f() { a=1; b=2; }") else {
        panic!("expected Function");
    };
    assert!(def.body.data.eq_bytes(b"a=1; b=2"));
}

/// The def body is a block body, so it carries the here-doc regions its own
/// operators claim (task #305, `parse/part_text`): the `;`-terminated operator's
/// region sits past the closing brace, and the stored text is a self-contained
/// heredoc the call can re-run. The trimmed slice ends at the operator's word,
/// so the `;` of the body line does not travel.
#[test]
fn body_carries_the_regions_of_a_terminated_operator() {
    let crate::parse::ParsedLine::Function(def) = parse(b"f() { cat <<E; }\nbody\nE\n") else {
        panic!("expected Function");
    };
    assert_eq!(def.body.data.as_bytes().unwrap(), b"cat <<E\nbody\nE\n");
}

/// Two operators in one def body append **both** regions, in operator order —
/// the same order the line's body stream allocates them in.
#[test]
fn body_of_a_two_operator_definition_keeps_both_regions_in_order() {
    let crate::parse::ParsedLine::Function(def) =
        parse(b"f() { cat <<E; cat <<F; }\none\nE\ntwo\nF\n")
    else {
        panic!("expected Function");
    };
    assert_eq!(
        def.body.data.as_bytes().unwrap(),
        b"cat <<E; cat <<F\none\nE\ntwo\nF\n"
    );
}

/// Extension mode stays verbatim: a multi-line definition's delimiter lines are
/// already inside the slice, so the stored body is the block text as written
/// (the rule that kept `heredoc_in_function_body` green).
#[test]
fn body_stays_verbatim_for_a_multi_line_definition() {
    let crate::parse::ParsedLine::Function(def) = parse(b"f() { cat <<EOF\nin-func\nEOF\n}") else {
        panic!("expected Function");
    };
    assert_eq!(
        def.body.data.as_bytes().unwrap(),
        b"cat <<EOF\nin-func\nEOF"
    );
}

/// A `}` written **inside** a body region is body data, never the closer: the
/// tokenizer blanks the region's words (task #266), so the closer search keeps
/// the definer's own brace. This pins that decision. The **terminator** line's
/// words stay tokens by the same rule, so the shared walk the definer now reads
/// gates them (and the delimiter word) on the way — task #432's gate, without
/// which this builder had to keep its own search (task #305 measured the walk
/// closing the definition on a delimiter word):
/// `parse/semi/closing/tests.rs::a_heredoc_structure_word_never_scores`.
#[test]
fn closer_shaped_body_word_stays_body_data() {
    let crate::parse::ParsedLine::Function(def) = parse(b"f() { cat <<E; }\n}\nE\n") else {
        panic!("expected Function");
    };
    assert_eq!(def.body.data.as_bytes().unwrap(), b"cat <<E\n}\nE\n");
}

#[test]
fn no_parens_is_not_a_function() {
    assert!(!matches!(
        parse(b"foo { x }"),
        crate::parse::ParsedLine::Function(_)
    ));
}

#[test]
fn empty_name_is_not_a_function() {
    // `() { x }` is bash's rc-2 syntax error; since task #316 fdshell's
    // subshell arm claims the `()` and answers its own empty-body parse error
    // (the rc-1-vs-2 family) — either way it is not a function.
    assert!(try_parse(b"() { x }").is_err());
}

#[test]
fn paren_but_no_brace_is_not_a_function() {
    assert!(!matches!(
        parse(b"foo() x"),
        crate::parse::ParsedLine::Function(_)
    ));
}

/// The bash/ksh keyword form: every definer shape stores the same name and body.
#[test]
fn keyword_form_definer_shapes() {
    for text in [
        &b"function f { echo hi; }"[..],
        &b"function f() { echo hi; }"[..],
        &b"function f () { echo hi; }"[..],
        &b"function f ( ) { echo hi; }"[..],
    ] {
        let crate::parse::ParsedLine::Function(def) = parse(text) else {
            panic!("expected Function for {text:?}");
        };
        assert!(
            def.name.eq_bytes(b"f"),
            "name of {text:?} is {:?}",
            def.name
        );
        assert!(def.body.data.eq_bytes(b"echo hi"), "body of {text:?}");
    }
}

/// Name leniency is a *word* rule: an option-shaped word is a name, and a
/// **quoted** word is not (task #247, POSIX §2.9.1 — bash: `` 'f'': not a valid
/// identifier ``). A reserved word as the name stays the lenient case.
#[test]
fn keyword_form_keeps_the_name_leniency() {
    // A reserved word and an option-shaped word are names.
    let crate::parse::ParsedLine::Function(def) = parse(b"function if { echo hi; }") else {
        panic!("expected Function");
    };
    assert!(def.name.eq_bytes(b"if"));
    let crate::parse::ParsedLine::Function(def) = parse(b"function -a f { echo hi; }") else {
        panic!("expected Function");
    };
    assert!(def.name.eq_bytes(b"-a"));
    // A quoted definer name is word data: no definition (bash rc 1, the same
    // "not a valid identifier" the name lookup then reports).
    for text in [
        &b"function \"f\" { echo hi; }"[..],
        &b"function 'f'() { echo hi; }"[..],
        &b"function 'if' { echo hi; }"[..],
        &b"function f'oo' { echo hi; }"[..],
    ] {
        assert!(
            !matches!(parse(text), crate::parse::ParsedLine::Function(_)),
            "{text:?} is not a definition"
        );
    }
}

/// A definer-shaped statement whose name-slot word carries a `$( … )` region is
/// the name rejection bash makes at parse time (task #368): the production matches
/// the statement, so the word lands in the name slot, the report names it, and
/// nothing runs (fdshell's parse-error rc 1, bash's identifier rc 1). The name
/// slot is the word behind `function` in the keyword form and the `name(` word in
/// the POSIX form — the pair the accepted definer uses.
#[test]
fn a_definer_word_carrying_a_region_is_reported() {
    for text in [
        &b"f$( echo x )() { :; }"[..],
        &b"$( echo f )() { :; }"[..],
        &b"function $( echo x ) { :; }"[..],
    ] {
        // `ParsedLine` is not `Debug`, so map the `Ok` arm to `()` before unwrap_err.
        assert!(
            matches!(
                try_parse(text).map(|_| ()).unwrap_err().current_context(),
                ParseError::FunctionNameWithSubstitution { .. }
            ),
            "{text:?} is the name-slot report"
        );
    }
}

/// The rule reaches only a word the production *matches*: the accepted definers
/// keep defining, and every shape it does not match stays an ordinary command
/// line the runner walks — a region word that is not definer-shaped, a
/// quote-gated word (task #247), an escape fold (no region to carry), a shape with
/// no `{` token, and the split-paren definer that both layers reject
/// (task #368; bash's own rc for these rows is its stray-closer and
/// command-position family, README "Words and quoting").
#[test]
fn only_the_production_shape_reports() {
    for text in [
        &b"f() { echo hi; }"[..],
        &b"f( ) { echo hi; }"[..],
        &b"function f  (  )  { echo hi; }"[..],
    ] {
        assert!(
            matches!(parse(text), crate::parse::ParsedLine::Function(_)),
            "{text:?} stays a definition"
        );
    }
    for text in [
        &b"$( echo hi ) { :; }"[..],
        &b"x$( echo hi ) { :; }"[..],
        &b"$() { :; }"[..],
        &b"x=$( echo a )"[..],
        &b"f'$(echo x)'() { :; }"[..],
        &b"f\\$(echo x)() { :; }"[..],
        &b"f$(echo x)() echo hi"[..],
        &b"f ( ) { echo hi; }"[..],
    ] {
        assert!(
            !matches!(parse(text), crate::parse::ParsedLine::Function(_)),
            "{text:?} is neither a definition nor a report"
        );
    }
}

/// The definer rule rejects a `function` word with no definer name.
#[test]
fn keyword_form_without_a_name_is_not_a_function() {
    for text in [
        &b"function { echo hi; }"[..],
        &b"function f(x) { echo hi; }"[..],
        &b"function"[..],
        &b"function f"[..],
        &b"function ) f { echo hi; }"[..],
        // The tokenizer emits `)` as its own separator token, so the definer
        // pair of `function)f` is `function` + `)`: no name, not a definition.
        &b"function)f g { echo hi; }"[..],
    ] {
        assert!(
            !matches!(parse(text), crate::parse::ParsedLine::Function(_)),
            "{text:?} is not a definition"
        );
    }
}

#[test]
fn keyword_form_missing_close_brace_is_an_error() {
    // `ParsedLine` is not `Debug`, so map the `Ok` arm to `()` before unwrap_err.
    assert!(matches!(
        try_parse(b"function f {")
            .map(|_| ())
            .unwrap_err()
            .current_context(),
        ParseError::FunctionMissingCloseBrace
    ));
}

/// The POSIX rule applied to the word `function` names the function `function`.
#[test]
fn keyword_word_as_posix_name_is_a_function() {
    let crate::parse::ParsedLine::Function(def) = parse(b"function() { echo fn; }") else {
        panic!("expected Function");
    };
    assert!(def.name.eq_bytes(b"function"));
    assert!(def.body.data.eq_bytes(b"echo fn"));
}

/// Task #247: every definer word is quote-gated, so a quoted `function`, a
/// quoted `name(` and a quoted body brace all leave the shape a command line
/// (bash: `` 'function' f() `` is a syntax error, `` f'oo'() `` and `` 'f'() ``
/// are `` not a valid identifier ``). The unquoted forms are unchanged.
#[test]
fn quoted_definer_words_do_not_define() {
    for text in [
        &b"'function' f() { echo hi; }"[..],
        &b"\"function\" f() { echo hi; }"[..],
        &b"''function f() { echo hi; }"[..],
        &b"f'oo'() { echo hi; }"[..],
        &b"'foo'() { echo hi; }"[..],
        &b"foo'(') { echo hi; }"[..],
    ] {
        assert!(
            !matches!(parse(text), crate::parse::ParsedLine::Function(_)),
            "{text:?} is not a definition"
        );
    }
    // The unquoted twins are definitions, with the same name and body.
    for (text, name) in [
        (&b"foo() { echo hi; }"[..], b"foo".as_slice()),
        (&b"function foo { echo hi; }"[..], b"foo".as_slice()),
    ] {
        let crate::parse::ParsedLine::Function(def) = parse(text) else {
            panic!("expected Function for {text:?}");
        };
        assert!(def.name.eq_bytes(name), "name of {text:?}");
        assert!(def.body.data.eq_bytes(b"echo hi"), "body of {text:?}");
    }
}

/// A redirection word written **between** the definer and its `{` is a syntax error
/// in bash (POSIX #2.9 puts the `{` right behind the definer words, rc 2), so the
/// parse dispatch reports it and makes no definition (task #433). One row per owner,
/// in the collection loop's own order (the principle
/// `parse/command/redirect_first.rs::leads` states): the `&>` family, the
/// here-string, the path/dup operator (bare and attached), and the here-doc (its
/// io-number form included) — both definer spellings, and the `(`/`)` filler of the
/// split-paren spellings must not trip the gate. The report names the word, as
/// bash's own message names it.
#[test]
fn a_redirection_in_the_definer_prefix_is_reported() {
    for (text, want) in [
        (&b"f() &>f { :; }"[..], b"&>f".as_slice()),
        (&b"f() <<<x { :; }"[..], b"<<<x".as_slice()),
        (&b"f() > /dev/null { :; }"[..], b">".as_slice()),
        (&b"f() >/dev/null { :; }"[..], b">/dev/null".as_slice()),
        (&b"f() 2>&1 { :; }"[..], b"2>&1".as_slice()),
        (&b"f() <<E { :; }"[..], b"<<E".as_slice()),
        (&b"f() 3<<T { :; }"[..], b"3<<T".as_slice()),
        (&b"function f <<E { :; }"[..], b"<<E".as_slice()),
        (&b"function f > /dev/null { :; }"[..], b">".as_slice()),
        (&b"function f ( ) > /dev/null { :; }"[..], b">".as_slice()),
    ] {
        // `ParsedLine` is not `Debug`, so map the `Ok` arm to `()` before unwrap_err.
        let err = try_parse(text).map(|_| ()).unwrap_err();
        assert!(
            matches!(
                err.current_context(),
                ParseError::FunctionRedirectBeforeBrace { word } if word.eq_bytes(want)
            ),
            "{text:?} is not the definer-prefix report: {err:?}"
        );
    }
}

/// The message order: the prefix gate runs **before** the builder, so on
/// `f() <<E { }` the definer-prefix message wins over the empty body's, and the
/// plain `f() { }` keeps the empty-body message (the task #424 precedent — both
/// rows are pinned so the order stays measurable).
#[test]
fn the_prefix_gate_runs_before_the_empty_body_rule() {
    assert!(matches!(
        try_parse(b"f() <<E { }")
            .map(|_| ())
            .unwrap_err()
            .current_context(),
        ParseError::FunctionRedirectBeforeBrace { .. }
    ));
    assert!(matches!(
        try_parse(b"f() { }")
            .map(|_| ())
            .unwrap_err()
            .current_context(),
        ParseError::FunctionEmptyBody
    ));
}

/// What the prefix gate must **not** report: the accepted definers (both spellings,
/// split parens included), the plain-word leniency (task #247 — a plain filler word
/// is the documented divergence, bash rejects it too), a **quoted** operator word
/// (word data to every owner's own quote gate), an operator written inside the body,
/// and the operator sitting in the keyword form's **name slot**, so the prefix
/// holds only its operand.
#[test]
fn a_prefix_of_plain_or_quoted_words_stays_a_definition() {
    for text in [
        &b"f() { :; }"[..],
        &b"function f { :; }"[..],
        &b"function f ( ) { :; }"[..],
        &b"f( ) { :; }"[..],
        &b"function f x { :; }"[..],
        &b"f() x { :; }"[..],
        &b"f() \">\" /dev/null { :; }"[..],
        &b"f() { cat <<E; }"[..],
        &b"function > /dev/null { :; }"[..],
    ] {
        assert!(
            matches!(parse(text), crate::parse::ParsedLine::Function(_)),
            "{text:?} stays a definition"
        );
    }
}

/// The definer-name rule is **wider** than the identifier rule, measured on bash
/// 5.3.20: `x-y()`, `1abc()`, `x*y()`, `f[g]()`, `f/g()`, `.fg()`, `..()`, a
/// backtick name and non-ASCII all define. What bash reports is a name carrying
/// an expansion — `a$b()`, `$F()`, `function $F` — and the byte-level scan keeps
/// claiming those words (the pin above), so the report is this rule's. The
/// region-carrying rows belong to task #368's variant, and so does the empty name.
#[test]
fn the_definer_rule_reports_only_the_expansion_byte() {
    for text in [
        &b"x-y() { :; }"[..],
        &b"1abc() { :; }"[..],
        &b"x*y() { :; }"[..],
        &b"f[g]() { :; }"[..],
        &b"f/g() { :; }"[..],
        &b".fg() { :; }"[..],
        &b"\xC3\xA9x() { :; }"[..],
        &b"f`b`() { :; }"[..],
        &b"function x-y { :; }"[..],
    ] {
        assert!(
            matches!(parse(text), crate::parse::ParsedLine::Function(_)),
            "{text:?} defines a function"
        );
    }
    for text in [
        &b"a$b() { :; }"[..],
        &b"$F() { :; }"[..],
        &b"function a$b { :; }"[..],
        &b"function $F { :; }"[..],
    ] {
        assert!(
            matches!(
                try_parse(text).map(|_| ()).unwrap_err().current_context(),
                ParseError::DefinerNameNotAnIdentifier { .. }
            ),
            "{text:?} is not the definer-name report"
        );
    }
}

// ── task #180: the tail the definer's span claims ──────────────────────────

/// `(fd, direction, target)` of the definition's collected redirects. The byte
/// rule (`keywords/function/tail.rs`) decides how far the span reaches; the
/// collectors then read the tail with the block tail's one rule, shared with the
/// keyword-block arms (LESSONS "Byte-level definer words must be the tokenizer's
/// tokens"), so every arm the collectors take must survive a definer's tail.
fn shapes(b: &[u8]) -> Vec<(i32, crate::redirect::RedirectDirection, Vec<u8>)> {
    use crate::redirect::RedirectSource;
    let crate::parse::ParsedLine::Function(def) = parse(b) else {
        panic!("{b:?} is not a function definition");
    };
    def.redirects
        .iter()
        .map(|r| {
            let target = match &r.source {
                RedirectSource::Path { path, .. }
                | RedirectSource::Var(path)
                | RedirectSource::HereString { word: path, .. } => {
                    path.as_bytes().unwrap_or(&[]).to_vec()
                }
                RedirectSource::Dup(from) => alloc::format!("dup{from}").into_bytes(),
                RedirectSource::DupWord { word, .. } => word.as_bytes().unwrap_or(&[]).to_vec(),
                RedirectSource::Close => Vec::from(b"close".as_slice()),
                RedirectSource::HereDoc { .. } => Vec::from(b"heredoc".as_slice()),
            };
            (r.export_to, r.direction, target)
        })
        .collect()
}

/// One row per family the tail can hold, each claimed by the byte rule and
/// collected at the closer — the same list `keywords/function/tail/tests.rs`
/// measures in bytes, seen from the collector side.
#[test]
fn every_collected_arm_survives_a_definer_tail() {
    use crate::redirect::RedirectDirection::*;
    assert_eq!(shapes(b"f() { :; } > a"), vec![(1, Write, b"a".to_vec())]);
    assert_eq!(shapes(b"f() { :; } >a"), vec![(1, Write, b"a".to_vec())]);
    assert_eq!(shapes(b"f() { :; } >> a"), vec![(1, Append, b"a".to_vec())]);
    assert_eq!(shapes(b"f() { :; } >|a"), vec![(1, Clobber, b"a".to_vec())]);
    assert_eq!(shapes(b"f() { :; } < a"), vec![(0, Read, b"a".to_vec())]);
    assert_eq!(shapes(b"f() { :; } >&1"), vec![(1, Read, b"dup1".to_vec())]);
    assert_eq!(
        shapes(b"f() { :; } 2>&1"),
        vec![(2, Read, b"dup1".to_vec())]
    );
    assert_eq!(shapes(b"f() { :; } 3>a"), vec![(3, Write, b"a".to_vec())]);
    assert_eq!(shapes(b"f() { :; } &>a"), vec![(1, Write, b"a".to_vec())]);
    assert_eq!(
        shapes(b"f() { :; } >&-"),
        vec![(1, Read, b"close".to_vec())]
    );
    assert_eq!(shapes(b"f() { :; } >&v"), vec![(1, Write, b"v".to_vec())]);
}

/// Two redirections in one definition are kept in source order (last-wins per
/// target fd is the run rule, not the parse rule).
#[test]
fn a_definer_keeps_its_whole_redirect_list() {
    use crate::redirect::RedirectDirection::*;
    assert_eq!(
        shapes(b"f() { :; } > a > b"),
        vec![(1, Write, b"a".to_vec()), (1, Write, b"b".to_vec())]
    );
    assert_eq!(
        shapes(b"f() { :; } > a 2>&1"),
        vec![(1, Write, b"a".to_vec()), (2, Read, b"dup1".to_vec())]
    );
    assert_eq!(
        shapes(b"f() { :; } 2>&1 > a"),
        vec![(2, Read, b"dup1".to_vec()), (1, Write, b"a".to_vec())]
    );
}

/// The byte rule is **redirect-only**, and that is what the word rule enforces: a
/// word behind the closing brace that is not a redirection is the
/// `BlockTrailingWord` report (the define-and-call idiom survives end-to-end only
/// because the segment scan ends the definer's span at its brace — the pinned rows
/// `definer_extra_words_and_trailing_run_are_dropped` and
/// `a_definition_behind_a_trailing_word_runs_it`, and the redirect-only control in
/// `tests/redirect_scope.rs`). A quoted operator word is word data (task #247's
/// rule), so it is a word too.
#[test]
fn a_word_behind_the_brace_that_is_not_a_redirect_is_reported() {
    for line in [
        &b"f() { :; } echo hi"[..],
        &b"f() { :; } f"[..],
        &b"f() { :; } > a echo hi"[..],
        &b"f() { :; } \">\" /dev/null"[..],
    ] {
        let err = try_parse(line).map(|_| ()).unwrap_err();
        assert!(
            matches!(
                err.current_context(),
                ParseError::BlockTrailingWord { closer } if closer.eq_bytes(b"}")
            ),
            "{line:?} is not the trailing-word report: {err:?}"
        );
    }
    // No tail at all: the definition ends at its brace with an empty list.
    assert_eq!(shapes(b"f() { :; }"), vec![]);
}

// ── task #802: the `( … )` definer body ────────────────────────────────────────
//
// The body opener is the first unquoted `{` **or** non-filler `(` token past the
// definer pair, and the stored body of the paren arm **keeps its parens**: every
// call re-runs the compound through the subshell arm and forks (bash-measured,
// `tests/function_keyword.rs::a_paren_body_forks_and_a_brace_body_does_not`).

/// The acceptance shape: a definition whose body is the subshell, the name the
/// definer carries, and the body text the parens make it.
#[test]
fn a_paren_body_definer_stores_its_parenthesized_body() {
    for (text, want) in [
        (&b"f() ( echo x )"[..], b"( echo x )".as_slice()),
        (&b"f() (echo x)"[..], b"(echo x)".as_slice()),
        (&b"function f ( echo x )"[..], b"( echo x )".as_slice()),
        (&b"function f ( ) ( echo x )"[..], b"( echo x )".as_slice()),
    ] {
        let crate::parse::ParsedLine::Function(def) = parse(text) else {
            panic!("expected Function for {text:?}");
        };
        assert!(def.name.eq_bytes(b"f"), "name of {text:?}");
        assert!(def.body.data.eq_bytes(want), "body of {text:?}");
    }
}

/// The empty-body rule reaches the paren arm too: `f() ( ; )` is the definer
/// family's message. The `( )`/`()` spellings never get here — the filler rule
/// leaves them the byte layer's unclosed claim.
#[test]
fn a_paren_body_with_no_command_is_the_empty_body_error() {
    let err = try_parse(b"f() ( ; )").map(|_| ()).unwrap_err();
    assert!(
        matches!(err.current_context(), ParseError::FunctionEmptyBody),
        "not the empty-body error: {err:?}"
    );
}

/// The prefix gate's window ends at the **body opener**, so a redirection written
/// in front of a paren body reports like the brace spelling's does (bash: syntax
/// error rc 2) instead of silently dropping the redirect.
#[test]
fn a_redirection_in_front_of_a_paren_body_is_reported() {
    let err = try_parse(b"f() > f ( echo x )").map(|_| ()).unwrap_err();
    assert!(
        matches!(
            err.current_context(),
            ParseError::FunctionRedirectBeforeBrace { word } if word.eq_bytes(b">")
        ),
        "not the definer-prefix report: {err:?}"
    );
}

/// The name-slot production test accepts the `(` opener, so the #166 name refusal
/// covers the paren spelling in both definer forms.
#[test]
fn an_expansion_in_the_name_slot_reports_behind_a_paren_body() {
    for text in [&b"a$b() ( echo x )"[..], &b"function a$b ( echo x )"[..]] {
        let err = try_parse(text).map(|_| ()).unwrap_err();
        assert!(
            matches!(
                err.current_context(),
                ParseError::DefinerNameNotAnIdentifier { word } if word.eq_bytes(b"a$b")
            ),
            "{text:?} is not the name report: {err:?}"
        );
    }
}

/// A word behind the closing `)` that is not a redirection is the family's
/// trailing-word report, with the paren closer named — the brace row's twin.
#[test]
fn a_word_behind_a_paren_closer_that_is_not_a_redirect_is_reported() {
    let err = try_parse(b"f() ( : ) f").map(|_| ()).unwrap_err();
    assert!(
        matches!(
            err.current_context(),
            ParseError::BlockTrailingWord { closer } if closer.eq_bytes(b")")
        ),
        "not the trailing-word report: {err:?}"
    );
}
