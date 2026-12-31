## Conditionals and loops

```shell
if test -f "$file"; then
    echo "found"
elif [ "$file" = "-" ]; then
    echo "stdin"
else
    echo "missing"
fi

for name in a b c; do echo "$name"; done
for name; do echo "$name"; done
for ((i = 0; i < 3; i++)); do :; done
while read line; do echo "$line"; done
until [ -e ready ]; do sleep 1; done

case "$1" in
    start) echo starting ;;
    stop|halt) echo stopping ;;
    *) echo "unknown" ;;
esac
```

A redirection written after a block's closing keyword belongs to the **whole**
block: `for x in a b; do echo $x; done > f` files the loop's output in `f`, the
glued `done>f` included, and the block's own fd changes are undone when it ends
(see "Redirection" above). The `&>` family is part of that tail (task #409):
`done &> f` and `done &>> f` write the block's **two** streams through the one open
the operator stands for, and its pidvar spelling (`done &>&job`) is a parse error at
a closer — the pidvar is a simple-command position (POSIX_COMPATIBILITY "`&` names
background tasks").

A block's **condition** must be a non-empty list: `if ; then echo x; fi`,
`elif ; then`, `while ; do :; done`, `until ; do :; done` and their `&` and
newline spellings (`if` newline `then`, `if & then`, `while & do`) are parse
errors — bash stops with rc 2, fdshell with rc 1 and its own message
(`missing condition` for `if`/`elif`, `expected condition` for the loops). An
empty condition is *true* at run time, so `while ; do echo x; done` would never
end. The rule covers conditions only: a `for` **word list** may be empty
(`for i in; do echo x; done` iterates zero times, bash rc 0), and an empty
`for ((…))` arithmetic condition is true, as in bash. The `case` **word** is not
a condition but has its own rule: POSIX #2.9.1 requires a `word` between `case`
and `in`, so `case; in esac`, `case ; in esac`, `case in esac`, `case` + newline
`in esac` and a comment-only word are parse errors (bash rc 2, here rc 1 with
`case: empty word`) — while a quoted empty pair and a quoted `";"` **are** words,
and those spellings run at rc 0 as bash does. Task **#470** decides the operators
of this position too: a word-opening `(`, a bare `)` and the rest of the operator
set bash rejects at `case WORD in` (`case (abc) in (a*) echo m;; esac`,
`case a ) b in …`, `case a & b in …` — bash rc 2) are parse errors here at rc 1
with `case: '(' and ')' are control operators here (quote them)`; the slot's own
owned `;` (`case x; in esac`) and the quoted, escaped and mid-word spellings stay
words.

A condition that lists **several** commands is a compound list, as bash reads
it: every command runs, in order, and the **last** one's status gates the test
— `if true; false; then echo y; fi` prints nothing and `if false; true; then
echo y; fi` prints `y` (bash parity, task **#557**; the splitter is the one
shared scanner, so quotes, comments, regions and blocks keep their owners'
rules, and a trailing plain `&` makes the whole list one job, task **#716**).
A newline **behind**
an operator is not such a separator — it belongs to the operator (POSIX #2.9's
AND-IF/OR-IF terminator), so the list continues onto the next line there as
one command (task **#492**, "Pipelines and lists").

A `\`+newline pair **at the start of a word** is bash's line-continuation join,
which bash performs before tokenization, so the tokenizer drops both bytes and
the head is the plain spelling its gap rule already accepts: `for i in 1 2 ;\` +
newline + `do …`, `while false ;\` + newline + `do …` and `if true ;\` + newline
+ `then …` run at rc 0 as bash does (task **#570**). The pair stays word bytes
**inside** a word — the folding surfaces drop it there.

A pair at a **closing** keyword is the scan layer's, not the tokenizer's: the
recognition table reads a keyword word **without the pairs at its edges**
(`\<newline>done`, `done\<newline>`, both), so `for i in 1 2; do echo a; \` +
newline + `done` and `… done\` + newline + `; echo b` run at rc 0 as bash does
(task **#573**). What that fold does not reach stays a word: a **mid-word** pair
(`d\<newline>one`), the brace-group and subshell run tails and the opener side
(`\<newline>if`) are task **#765**'s. A `\` with no line break behind it — at
end of input, an escaped space, an escaped backslash — is no continuation at
all, so bash's syntax error stays one.

A `for` **word list** is read as **words**: no keyword scores inside it, so
`for i in done`, `for i in esac`, `for i in { 1 2` and `for i in }` are ordinary
words and the block runs from its own `do` to its own `done` —
`for i in done; do echo "$i"; done` prints `done`, at rc 0 as in bash. A `case`
**pattern list** is the opposite place: `esac` **terminates** it, so
`case x in esac` is a complete `case`, while a closer-shaped **pattern** is a
word — `case done in done) echo p;; esac` prints `p`, at rc 0 as in bash. The
word between `case` and `in` — the **match word** — is a word too: bash
recognizes no reserved word there, so `case esac in *) echo p;; esac` prints
`p` and `case if in *) :;; esac` opens no block of its own, both at rc 0
(task #310). The one shape that stays a parse error is an `esac` a pattern `)`
follows (`case x in esac) echo p;; esac`, bash rc 2), because that `esac` is
the clause's pattern. A list word glued to an operator is word
data here, so `for x in done>f; do echo A; done>f2` files `A` in `f2` and
`for i in x& ; do echo "$i"; done` prints `x&` — both at rc 0 where bash
stops at rc 2 (accepted divergences). The **standalone** operator words are the
ones the list rejects, by one predicate shared with the `case` pattern list (task
#524): `&` (task #360), `&&`, `||`, the pipeline `|` and a `;` that is not the
list's own terminator before `do` — bash's list ends at an operator and its parser
fails the `do` expectation there, so `for i in 1 & ; do :; done`,
`for i in 1 && ; do :; done`, `for i in 1 | ; do :; done` and
`for i in ; 1; do :; done` are parse errors (rc 1 here, rc 2 in bash), while
`"&"`, `'&'`, `"&&"` and `\&` stay words; the glued family above is the surviving
divergence (owner #496). Task **#470** decided the parens at both word slots: a
word-opening `(` and the bare `)` join the rejects (`for x in (a); do` and
`case (abc) in …` are parse errors, bash rc 2), while a quoted `"(a)"`, an
escaped `\(` and a `(` **inside** a word stay words — the first two are bash
parity, the last the surviving divergence (pinned as measured). A missing `in` stays fdshell's own rc 1:
`for i 1 2` is `expected 'in'`, bash rc 2.

The `in word-list` of a `for` clause is **optional** (POSIX #2.9.1), and a clause
without it — `for name; do …`, `for name` + newline `do`, or the same clause with
the `newline_list` slot left **empty**, `for name do …` — iterates the
**positional parameters**: one word per parameter, verbatim (no IFS
split, no pathname expansion), exactly the words `"$@"` expands to, and no word
at all when none are set. The glued spelling is the only clause keyword that
needs no terminator: `if`, `while` and `until` still need theirs in front of
`then`/`do` (bash rc 2), and a **word** in that slot — `for name "do" …` — stays
fdshell's parse error (bash rc 2). The empty list right beside it is a **different** row —
`for name in; do` iterates zero times — so the parse keeps the two apart as a
field of the block. A keyword written in the name slot is the name, and bash
iterates the parameters there too (`for in; do`, `for fi; do`, `for then; do`) —
the block's **own** closer included (task **#522**): `for done; do`,
`for done do`, `for done in a; do` all run at bash parity, the name is `done`
and the word list keeps its words.

A block's **closing keyword** needs a command-list terminator in front of it —
POSIX #2.9's `;` (a newline is one) or the plain `&` — with the one exception
bash makes: the terminator after a **compound command** is optional, so a body
whose last statement is an `if`, a loop, a `case`, a group, a subshell or a
function definition closes straight at its own keyword. `while false; do if :;
then :; fi done`, `for i in a; do if :; then echo f; fi done`,
`if true; then { echo a; } fi`, `if true; then f() { :; } fi` and
`while false; do ( : ) done` (a subshell's `)` is a closer too; a subshell that
**runs** is task #316's gap), mid-run (`true && if …; fi`) and as a pipeline
stage (`echo a | while …; done`) alike, all run at rc 0. The rule reaches a
function definition's **own** `}` too (task **#424**): `f() { echo a }` reports
`function definition is missing a closing brace` — the `}` is a **keyword**, so
the place rule of task #189 leaves it as word data behind the argument and the
body never sees a closer — at rc 1 where bash stops at rc 2, and nothing of the
statement runs (`f() { echo a } ; f` prints nothing, `f() { echo a } >f` opens no
file), while the compound-command exception applies at the def site as
everywhere else, so `f() { if :; then :; fi }` and `f() { { :; } }` run at rc 0;
the glued spellings the tokenizer never reads as a def (`f() {}`, `f() {:;}`) and
the comment-line predecessor — the group arm's half of the set, which task #189
brought to parity — are pinned as measured in
`safe/fdshell/tests/block_bodies.rs`. A block keyword written as an
**argument** is word data and never swallows the closer, so
`if true; then echo a else fi` and `while false; do echo a else done` are parse
errors (bash rc 2, fdshell rc 1 with its own
 `'if' is missing its closing 'fi'`). The same optional terminator reaches the
**clause** keywords: bash makes the `;` in front of `then`/`elif`/`else`/`do`
optional behind a **compound command** too (task **#711**), so
`if :; then { echo a; } else { echo b; } fi`, its `;`-terminated twin,
`if :; then { echo a; } else echo b; fi` and the `} elif` spelling all run at
rc 0 as bash does. The gate is the clause keyword's **place**, not the
predecessor byte alone — a `}` written as a command's word keeps the keyword
behind it a word, so `if :; then echo a } else echo b; fi` is one `echo`
printing `} else echo b` — and a `for` word list keeps the `;`-only rule, its
`do` taking no compound exception. `} then` and `} do` stay the accepted
rc-1-vs-bash-2 family: those words are not valid continuations there. Pinned by
`safe/fdshell/tests/block_closers.rs::a_clause_keyword_behind_a_compound_closer_is_accepted`.
A closer glued straight behind a clause
keyword reports the missing `;` first — `if true; then fi` is
`expected ';' before 'fi'`, `while true; do done` is
`expected ';' before 'done'` (the message `for` pinned first) — while a real
`;`/newline in front of the closer keeps the empty-body message
(`if true; then; fi`). The rest of the family stays fdshell's own rc-1 parse
error where bash stops at rc 2: `while :; do : done`, `if true; then b fi`,
`for i in a; do echo done`, `if true; then echo a >f fi`, and a closer glued to
a redirection (`while false; do { :; }>f done`). The closing keyword is the one
place the glue is read the way bash reads it: the operand behind it
(`done>f`, `fi>f`, `esac>f`, task #413) **and** the byte in front of it — a `case`
pattern word's `)` (`case x in a)esac`, task **#421**) — so those shapes run at
rc 0. A `;;` written in a `then` body is the stray-`;;` rule below, not this
one's: `if true; then echo a ;; echo b; fi` reports (rc 1, nothing prints, bash
rc 2). Its **one** exception is this rule's: a pair written immediately in front
of the closer, where the token in front of it is claimed as POSIX's `;` and the
body the guard then reads holds a single `;` and no pair —
`if true; then echo a ;; fi` prints `a` at rc 0, and so does its spaced twin
`if true; then echo a ; ; fi`; what the claim leaves behind still parses, so
`if true; then b ;; fi` ends at its runtime miss `"b" not found`. All three are
pinned as measured
(`safe/fdshell/tests/block_closers.rs::a_double_semi_body_is_the_separator_rule_not_this_one`,
the spaced twin in `safe/fdshell/tests/semi_semi.rs`), bash rejecting each at rc 2.

This rule answers only the closer's **predecessor** question, so a body that
ends in a **dangling `&&`/`||`** behind a legal terminator reaches its own
condition list — and that list reports (task #367, rc 1 where bash stops at rc
2): `if true; then echo a ||; fi`, `if true; then echo a ||` + newline + `fi`,
`for i in 1; do echo a ||` + newline + `done`, `{ echo a ||; }`,
`f() { echo a || }; f` — the function body's missing terminator before `}` of
#424, whose row reports through this rule now — and `case x in x) echo a || ;;
esac`, the same for the `;;` rule of #423. A body whose list *runs* stays
bash-parity: `while false; do echo a ||` + newline + `done` never reaches the
operator. The `|` twin reports the same way: a pipeline stage must begin, so
`if true; then echo a |; fi` is
`expected command after pipe` (rc 1, bash rc 2). A plain `&` behind the body is
a terminator, not an operator, and is bash parity (`if true; then echo a & fi`
runs `a` in the background).

A closing keyword closes **its own kind of block**: `fi` an `if`, `done` a
`while`/`until`/`for`, `esac` a `case`, `}` a group. A closing keyword word that
stands in **command position** with no block of its kind open closes nothing, and
bash's grammar has no command that is a lone `fi`/`done`/`esac`: it refuses the
whole line at rc 2 before running anything, and fdshell answers the same way at
its house rc 1 — `stray 'fi' — it closes no open block` with a suggestion naming
the block that closer serves, the caret on the word, and **nothing run** (the
preflight of `script.rs`, the same shape as the async-`&` and stray-`;;` arms; a
line carrying both answers with the earlier arm's message).
`while :; do echo if; fi; echo x; break; done; echo after` is such a line: the
`if` is `echo`'s argument, so the `fi` behind the `;` is in command position and
reports, where bash prints nothing either (the command position is the rule, and
the rows it covers are the *sample* pinned by
`safe/fdshell/tests/cond_blocks.rs::a_stray_closer_in_command_position_reports`,
not its extent). A closer-shaped **argument** word stays word data — bash runs
those lines at rc 0 — so `while :; do echo a; esac; …` and a `done` of a `case`
**pattern** list keep their bodies:
`while :; do case x in done) echo p;; esac; break; done; echo after` runs at
rc 0, as bash does. Task #467 brought the **brace** closer into the decision:
bash's grammar has a rule for a lone `}` — it refuses the line at rc 2 and runs
nothing — so the decision answers it like the other closers at the house rc 1
(`tests/group.rs::a_lone_brace_closer_reports_like_the_other_closers`); the
`comment` walk's recorder keeps not recording braces (its pairing counts exact
brace words, so a glued definer's `{` keeps no depth), while the run path's mark
(`segment/marks.rs`) asks the decision directly. Argument-position and claimed-span
rows keep their old answers. A `time [-p]`
prefix written in front of the closer is transparent: the report names the closer
behind it. When no closer of the block's **own** kind is left, the line is the
"unclosed mid-run construct" report of "Errors":
`while :; do echo a; fi; echo after` is
`'while' is missing its closing 'done'` (rc 1, bash rc 2). A body whose **own**
closer ends it above the `break` runs **forever**, and bash hangs on those
shapes too (`while :; do echo while; done; echo after`); where such a line keeps
a second closer of the block's kind, bash escapes at rc 2 — and so does fdshell,
at rc 1, since the stray report covers it (the bash-parity hangs are pinned
separately in `safe/fdshell/tests/cond_blocks.rs`).

A brace word is gated by the **same place rule** as every other keyword (task
#189, POSIX #1.2): `{`/`}` score only where the grammar allows a clause start,
so a literal brace written as an argument inside a block body is word data —
`if true; then echo { x; fi` prints `{ x`, `if true; then echo }; fi` prints
`}`, `while :; do echo }; break; done` prints `}`, and `case x in x) echo {;;
esac` prints `{`, all at rc 0 as bash does. A comment-terminated body line keeps
the separator its newline earned, so `{ echo a # c` + `}` runs at rc 0 too. The
one carve-out is a **definition's body brace**: `function f { … }` writes its
`{` in argument position and the definer head claims it
(`keywords/position/score.rs::definer_body_brace`), so `function f { echo a; };
f` runs and a nested `function f { function g { echo in; }; g; }; f` nests; the
POSIX `f() { … }` spelling needs no carve-out, its `)` already ending the word
in command position. The byte-level brace counter is gated by the **same** rule (task #193): the group
scanner's walk (`brace/block.rs::scan_brace_block`) and the cond-list walk
(`cond/boundary.rs`, `cond/boundary/gate.rs`) count a brace only in command
position, read through the one predicate `segment/group/depth.rs` shares with the
run rule — an empty run, a cond operator, a pipeline stage, an arith-`for` head,
a definer head, a clause keyword, or (for a `}`) a compound command's closer. So
`{ { echo a; } && { echo b; }; }` runs at rc 0 as bash does, `f() { { echo a; }
&& echo b; }; f` too, and an argument brace inside a group or definer body
(`{ echo x{; }`, `{ echo }; echo b; }`, `f() { echo {; }; f`) is word data. The
carve-out stays: a definition's body brace is still claimed by the definer head.
Pinned by
`keywords/position/tests.rs::brace_words_follow_the_clause_rule`,
`tests/group.rs::literal_brace_argument_in_a_block_body` and
`tests/group.rs::nested_group_at_the_body_start_keeps_the_depth`.

A `case` **arm may be empty**: bash reads an arm body as a command list, and an
empty list is a list, so an arm closed straight at `esac` is a complete clause —
`case x in a) esac` runs at rc 0, and so does an empty **last** clause
(`case x in a) echo one;; b) esac`). This is the opposite of the `then`/`do`
bodies above, which bash requires non-empty. Clauses are separated by `;;`, and
a clause written without it is a parse error: the next clause's pattern paren is
a token the arm's command list cannot take, so `case x in a) b) ;; esac`,
`case x in a) *) esac` and `case x in a) echo hi; b) ;; esac` run **nothing** at
rc 1 with `case: missing ';;' between clauses` (bash stops at rc 2). A `)` that
closes nothing the arm opened is judged (task **#419**): only a word-list place
passes, and a depth-0 paren behind an argument (`a) echo hi) ;;`,
`a) echo a[b) ;;`, `a) echo (b) ;;`), behind an operator token
(`a) echo hi; ) ;;`) or with no word before it at all (`a) ) ;;`) is a paren the
command list cannot take — rc 1, bash rc 2. What stays arm text, as it always
was — measured to parse at rc 0: a quoted `")"` and
an escaped `\)` are word text, `a) ((1)) ;;` and an arithmetic
`for ((i=0;i<2;i++)); do …; done` clause are arithmetic data (the `((` word owns
**two** closers), and the paren of a
group **the arm itself opened** closes that group: a function definition
(`case x in x) f() { echo y; }; f ;; esac` prints `y` in bash and here, rc 0,
and the same holds for a definition behind a `;` or inside the arm's
`if`/`while`/`for`/`{ …; }` bodies) and a subshell the arm wrote (`a) (cat) ;;`,
`a) echo hi | (cat) ;;`, `a) g() ( : ) ;;`). An **array-literal assignment**
carries its group's `(` **mid-word** — the tokenizer's word for `m=(1)` is `m=(1`
— so `case x in a) m=(1) ;; esac`, `a) x=(1) y=2 ;;` and `a) arr=("$@") ;;` parse
at rc 0 as bash does; the parse is the gate here, and since task #422 assembles
the literal at the token level the run is an assignment too —
`case x in x) m=(1); echo done ;; esac` prints `done` at rc 0 with clean stderr
(bash). The paren test reads a word's
bytes **with its quote mask** and asks the counter only in **command position**,
so a quoted `(` (`a) echo "x(" b) ;;`) and an
escaped one (`a) echo x\() ;;`, where the mask marks the pair unquoted and only
the backslash says it is escaped) open no group, and the `)` written behind them
is then the arm's stray paren — rc 1. Shapes that stay open: a subshell arm that
**runs** (task #316). A closer glued behind a pattern's `)` is the block's closing
keyword and is read the way bash reads it (the closing-keyword rule, the glued
`esac>f` included): `case x in a)esac`, `case x in a) echo hi;;b)esac` and the
last clause closed straight at `esac` all run at rc 0, and the block-redirect tail
`case x in a) echo hi;;b)esac>f` files nothing in `f` at rc 0 too (task **#421**).
A closer-shaped **pattern** word stays word data (`case x in done) echo p;; esac`
matches the word `done`, task #306), and `case x in esac)esac` keeps its measured
answer — fdshell rc 0 where bash stops at rc 2. Pinned in
`safe/fdshell/tests/case.rs`.

bash's extended clause terminators are not open any more (task **#420**): `;;` stops,
`;&` runs the next clause's body, `;;&` tests the next clause's patterns against the
same word. The tokenizer emits a token for `;` alone and `&` is a word byte, so `;&` and
`;;&` arrive as two and three tokens and only a **glued** pair is the terminator — `; &`,
`; ;&` and `;; &` stay body data, and a plain `&` written in front of a glued terminator
stays the job marker of tasks #354/#355. A `;&`-forced clause never tests — so never
expands — its patterns; a `;;&` retest does. `exit`, `set -e` and loop control raised in
any body of the chain propagate whole, and the status of the last run body owns the
result. The pattern-list rows stay parse errors of their own position (task #524):
`case a in a;& b) echo B;;` and `case x in 1 ;& ) echo hit;;` answer
`case: empty pattern` (rc 1, bash rc 2). Two rows stay divergent by rule, pinned as
measured: `;&esac` (a non-keyword word keeps its whole word, so the block never closes)
and bash's `;;` + newline + `&` — the newline is the list separator, and a
terminator's head is a real `;` byte. Pinned in `safe/fdshell/tests/case.rs` and
`safe/fdshell/src/parse/case_clause/terminator/tests.rs`.

The `;;` is the clause separator **and only that**: POSIX #2.10 puts it inside a
clause and nowhere else, so a `;;` written in any other command list is a parse
error — bash names the token and stops at rc 2, fdshell answers
`stray ';;' — it only separates 'case' clauses` at its house rc 1 and prints
nothing. The rule is **one predicate read at two granularities** (LESSONS, the
task **#355** entry), because the two halves of a command list are seen by
different layers. The **byte** reader owns everything the statement split shows the
scanner — the top-level list, a pipeline, a `&&`/`||` chain: `echo a ;; echo b`,
the glued `echo a;;echo b`, the spaced `echo a ; ; echo b`, a pair opening a
statement (`;; echo b`, `echo a; ;; echo b`) or closing one (`echo a ;;`). A `;;`
*is* a separator there, so the report is a **preflight** over the whole scan and
nothing on the line runs — `echo z; echo a ;; echo b` prints nothing, which is
bash's answer too; a statement run from an **earlier line** of a multi-line input
stays run in bash (`echo z` + newline + `echo a ;; echo b` prints `z`) and stays
unrun here, exactly as the invalid `&`-split preflight of tasks #354/#355 behaves.

The **token** reader owns the lists the scanner never re-splits: a block body, a
group or a function body, and an opener's condition slot — `{ : ;; }`,
`f() { : ;; }; f`, `for i in a; do : ;; done`, `while false; do echo a ;; echo b;
done`, `if : ;; then :; fi`. A body that never **runs** is guarded all the same
(bash calls that row a parse error too); what stays lazy is an inner construct
*inside* an unrun body, the pinned family of
`tests/block_closers.rs::a_never_run_body_is_never_parsed`. The guard answers
**after** the non-empty ensures and only outside a slice's **leading** separator
run, so those spellings keep their own messages — `'then' body is empty`
(`if true; then ;; fi`, and the same pair written as two lines), `group is empty`
(`{ ;; }`), `function definition body is empty` (`f() { ;; }`),
`missing condition` (`if ;; then :; fi`), `malformed if block` (`elif ;; then`),
`expected condition` (`while ;; do :; done`) — while a leading pair with content
behind it runs at rc 0 (`if true; then ;; echo a; fi` prints `a`, `{ ;; :; }` and
`bar() { ;; :; }; bar` print nothing; bash rc 2 on all three). Its **one**
exception is the pair written immediately before a closing keyword, where the
closer-claim above has already claimed the token in front of it:
`if true; then echo a ;; fi` and its spaced twin `if true; then echo a ; ; fi`
print `a` at rc 0, and the body that survives the claim still parses
(`if true; then b ;; fi` ends at its runtime miss `"b" not found`) — pinned as
measured, bash rejecting each at rc 2. What the rule does **not** reach stays as
measured too: a quoted `";;"`/`";"` and an escaped `\;\;` are word data (tasks
#247/#336); a here-doc body, a `$( … )` substitution and an arithmetic
`for (( … ))` region stay opaque; a `;\n;` pair is task **#487**'s — decided:
the line-leading `;` reports at a scan unit's head (single-line rows), while a
newline gap stays no pair, the gap between the two `;` being spaces and tabs
only, at both granularities; `;&`/`;;&`
written **outside** a clause keep the split's own message
(`unexpected character in this context`, bash names the token and stops at rc 2),
and so does a line carrying both shapes, since the preflight order is pinned; and
the `case` clause's own terminator — all three kinds of it, single- and
multi-line, in a body and in an arm — stays legal. Pinned in
`safe/fdshell/tests/semi_semi.rs`, `safe/fdshell/tests/case.rs` and
`safe/fdshell/src/parse/semi/semisemi/tests.rs`.

A `;;` written inside a block **nested in an arm** belongs to that block: the
clause walk's `;;` search accepts a window only at the arm's **own level** — the
same walk the closing-keyword search runs (the block's seed, the `case` word-list
rule, LESSONS "One clause rule, three scorers"), stopped by a different predicate
— so `case a in a) case b in b) echo y;; esac;; esac` and
`case a in a) case b in b) echo y;; esac;; c) echo outer;; esac` print `y` at
rc 0 as bash does, and so does the nested `case` reached through a `while`
(`case a in a) while :; do case b in b) echo y;; esac; break; done ;; esac`) and
the heredoc-carrying nested arm — there the pair **is** a clause's own separator,
which the rule above leaves legal. A `;;` written in the nested block's **body** is
not, so that rule's token reader answers: the nested group
(`case a in a) { echo y;; } ;; esac`), the nested definer
(`case a in a) f() { echo y;; }; f ;; esac`) and a nested `for`/`while` body all
report at rc 1 and print nothing, bash rc 2. The nested `if` row
(`case a in a) if true; then echo y;; fi ;; esac`) still prints `y` at rc 0, and
only through the closer-claim exception above. The pairing counts keyword openers
and exact brace words only, so a `;;` inside a **subshell** in an arm is still the
arm's (`case a in a) (echo y;; ) ;; esac` keeps its verdict), and the nested
`case`'s first pattern `)` stays word-list data behind `in`. One row stays
divergent by rule, pinned: a nested clause list with a **second** clause
(`case a in a) case b in x) echo n;; *) echo inner;; esac;; esac`) — the
stray-`)` rule above reads the nested clause's pattern paren and answers at rc 1,
bash rc 0. Pinned in
`safe/fdshell/tests/case.rs::a_nested_block_in_an_arm_keeps_its_semi_semi` (the
walk's rows) and `…::a_semi_inside_a_nested_arm_block_stays_as_measured` (the two
bodies that now report, the `if` row that does not).

An **empty clause list** is legal only in the spellings bash allows: its slot is
POSIX #2.9.1's `newline_list`, so `case x in esac`, `case x in` + newline `esac`
and the blank-line spelling run at rc 0 in both shells, while a real `;` **byte**
in that slot — `case x in; esac`, `case x in ; esac`, `case x in;; esac`,
`case x in ;;; esac`, and the same `;` written as a newline — is a syntax error
there (bash rc 2, here rc 1 with `case: ';' before an empty clause list`). The
test is on the token's **byte**, so the newline the tokenizer spells as a `;`
token stays legal (task #355's rule); and the guard covers only the **empty**
slot, so the walk's own verdicts (`case: empty pattern`, `case: missing ')'`) and
the leading-`;`-before-a-clause leniency of task #300 stay as they are. The gap
in front of the `esac` is whitespace, and the block scan splits a run's words on
spaces **and tabs** — the two bytes of the "Words and quoting" section above —
so `case x in` + tab + `esac` is the same parse as the spaced spelling, at rc 0
in both shells (task **#520**). `\v`, `\f` and `\r` break no word there, and bash
refuses those rows (rc 2, here rc 1). Pinned in `safe/fdshell/tests/case.rs`.

`for ((init; cond; step))` is bash's arithmetic loop: the three clauses are
evaluated exactly like an `((expr))` command — in the current shell, so the
assignments they make survive the loop and `$i` expands in the body (and after
it). The init runs once, the condition before every body, the step after it; a
clause written empty is a no-op and an **empty condition is true**, so
`for ((;;))` runs until its body `break`s out. The loop's status is the body's
last command, and `0` when the body never ran. `do` is required: the region is
followed by at most one real `;`, then any run of newlines, then the keyword
`do` (`)) do`, `)) ; do`, `))`+ newline, `))`+ two newlines, `)) ;`+ newline,
and the glued `))do`), and the body is the usual `do … done` block — a
here-doc inside it is re-read once per iteration. The region is read as raw
bytes, so `;`, `|`, `<<`, a quote and a newline inside it are data:
`for ((i=0;i<$(echo 3);i++))` has three clauses, and the `<<` of `1<<2` claims no
here-doc; a closed `${…}` region in a clause is expanded before the clauses are
cut, as on every arithmetic surface (task #397, see "Arithmetic" above). A word
whose bytes are exactly a keyword word **ends** at an unquoted
metacharacter — one byte set, one reserved list, read at both granularities —
so the glued `for((i=0;i<3;i++))` runs the loop as bash does (task #396).
Behind the region stands `do` — or the `{` of a **group body** (task #394:
bash's `for_action` ends with a compound list), so
`for ((i=0;i<2;i++)) { echo $i; }` runs the group as the loop's body. The group's own
rules are then the body's: its `;`-before-`}` terminator, its emptiness rule, its
trailing redirections, and the gap the tail rule allows before the opener — one
real `;`, then any run of newlines (`)) ; { …; }` and `)); { …; }` both run, and
so do `)) ;`+ newline + `{ …; }` and `))`+ two newlines + `{ …; }`). Shapes that stay open: a
word that is **not** a keyword word keeps its whole word — bash's
general break, the open work of tasks #316/#470/#422/#499. A step spaced as `i ++` is **parity**, not an open shape (task
#395): whitespace never separates an operand from its `++`/`--`, so
`for ((i = 0 ; i < 2 ; i ++)) { echo $i; }` ends like bash's, pinned in
`tests/loops.rs::c_style_for_a_spaced_step_matches_bash`. A clause count that is
not three (`for ((i=0))`, `for ((i=0;i<2;i++;))`) and any word between `))` and
`do` (`))x`, `)) 2>/dev/null`, `)) ;;`) are parse errors, as they are in bash (rc
2 there, rc 1 here) — so is a gap that breaks the rule: a second `;` (`; ;`), a
`;` written **after** a newline, and the `&` family (`&`, `;&`). A pipe behind
the body, the loop behind a pipe and a here-doc in the body stay pinned divergences
for the brace body: bash runs them, fdshell reports an error at rc 1 (#188/#192 for
the here-doc). A trailing `&` backgrounds the whole brace loop as one job since
task #705 (owner #352): the loop's body runs in the forked child and the parent
records the job — task #716 moved the wrap that produces it to the cond-list
entry's whole-list wrap. The plain group's own readings of the
two pipeline positions are parity now — a group runs as a pipeline stage since #186
(see "Functions and groups") — so what the brace body keeps from that layer is the
group **tail**'s refusal of a pipe behind `}` and task #467's stray closer, not a
pipeline split.

`break` and `continue` accept an optional loop count (`break 2`), and are builtins
whose own status is `0`: right after a loop that ends through one of them, `$?` is
`0`, not the status of the last command that ran. The status of a command is `0`
for success and non-zero for failure, so `&&` runs the next command only on success
and `||` only on failure:

```shell
make && echo built || echo "build failed"
for x in 1 2 3; do false; break; done; echo $?   # 0
```

A **function body is a loop boundary**, as in bash: a `break`/`continue` written
in one refers only to loops inside that body. With no loop of its own to act on it
is an outside-loop keyword, and the caller's loop runs every call —
`f() { echo in-f; break; }; for a in 1 2 3; do f; done` prints `in-f` three times
and finishes the loop at rc 0, reporting `'break' is not inside a loop` where bash
warns `only meaningful in a 'for', 'while', or 'until' loop` (the wording is the
accepted divergence; the rc is `0` in both shells, because the keyword's own run
succeeded). `set -e` does not fire on the call, for the same reason. An `eval`
inside the body hits the same boundary. `source` and `{ …; }` are **not**
boundaries — they share the caller's loop depth, so a `break` in a sourced file or
a group reaches the caller's loop as it does in bash. A counted signal in a body
that has loops of its own stays clamped to the **global** depth, so its remainder
escapes the boundary and is reported where bash clamps to the body's depth and
says nothing. Pinned in `tests/loops.rs`
(`break_in_a_function_body_does_not_break_the_callers_loop` and its twins,
`a_group_is_not_a_loop_boundary`, `source_break_2_exits_both_loops`).

Every loop's own status — `while`, `until` and both `for` forms — is the status of
the **last command its body ran**, and `0` when the body never ran (POSIX #2.9.3).
`i=0; while ((i++ < 3)); do echo $i; done; echo $?` answers `0` after the three
lines, and `i=0; while ((i++ < 3)); do sh -c 'exit 7'; done; echo $?` answers `7`,
because the loop reports what its body left, never the condition's own status: the
condition decides the test and nothing else. A loop whose **first** test fails
printed no body and reports `0` (`while false; do :; done; echo $?`), and a trap
action at the loop boundary does not move `$?` either ("Signals and traps"). Pinned
in `tests/loops.rs::the_loop_status_is_the_bodys_last_command`.

`set -e` treats these lists as exemptions: which failing command ends the shell
is spelled out in "Pipelines and lists" below.

## The `[[ … ]]` conditional command

```shell
[[ -f "$file" && "$name" == [a-z]* ]] && echo matched
[[ ! $v == a* ]] || echo other
```

`[[ … ]]` is a compound command recognized on the **raw statement bytes**, like
`((expr))`: its body is opaque to the statement splitters and to the tokenizer, so
`&&`, `||`, `(`, `)`, `;`, `|` and `*` inside it are data of the expression, never
separators — `[[ a == a && b == b ]] && echo both` is one conditional with its
connective inside and one outside. Its grammar is bash's: `! EXPR`, `( EXPR )`,
`EXPR && EXPR`, `EXPR || EXPR`, the `test` primaries — read from the **same**
registry `[`/`test` uses, so a primary cannot exist on one surface only — and the
pattern operators `==`, `!=` and `=`, which match with the `case` matcher:
`[^…]`/`[!…]` negation, POSIX classes and ranges, and a **quoted** pattern byte is
literal (`[[ ab == a["^"c] ]]` does not match). A word pattern has no FNM_PERIOD
rule, so `[[ .b == [^x]b ]]` matches.

Neither side is split or globs: `v="a b"; [[ $v == a* ]]` holds and `[[ f == * ]]`
leaves `f` unexpanded. The pattern side is the `case` **pattern** word (PATTERN
expansion, boundary cut, take-first), so `$@` in a pattern is the first
positional. The status is `0` when the expression holds and `1` when it does not.
A `[[ … ]]` may open a pipeline: `[[ a ]] | cat` runs as a pipeline whose first
stage is the conditional (task #823); a trailing redirect stays a parse error.

The six integer comparisons `-eq`/`-ne`/`-lt`/`-le`/`-gt`/`-ge` are registry rows
for the grammar but **not** for their operands: bash evaluates both sides
arithmetically inside `[[ ]]`, and so does fdshell, so `[[ 0x3 -eq 3 ]]` holds,
`[[ x -eq y ]]` is `0 -eq 0`, `[[ 2#11 -eq 3 ]]` holds and `x=0; [[ x++ -eq 0 ]]`
compares the pre-increment value and writes `x` back. `[`/`test` keeps the strict
decimal reading, where bash agrees with it. An operand whose arithmetic fails
reports here (`[[ 1 -eq 0/0 ]]`), as it does in `((expr))` and `let`.

`=~` matches an **extended regular expression** and fills `BASH_REMATCH`. The
right-hand side is one word read by the conditional-mode tokenizer: `|`, `{`,
`}`, `,`, `*`, `+`, `?`, `[`, `]` and `#` mid-word are word bytes, an unquoted
`(` opens a matched pair whose bytes are word bytes wholesale
(`[[ "a;b" =~ (a;b) ]]` holds), and a `)`, `&`, `<` or `>` at pair depth 0 ends
the word. A **quoted** right-hand side is the literal pattern (`[[ ab =~ "a|b" ]]`
does not match) and an unquoted `$var` is an ERE (`p="(a|b)"; [[ ab =~ $p ]]`
does). The engine is a from-scratch Thompson NFA with a priority thread
simulation, so it answers POSIX **leftmost-longest** — `[[ ab =~ (a|ab) ]]`
captures `ab`, not `a` — with `BASH_REMATCH` holding the whole match and every
group's span, a loop group keeping the last iteration's and a group that did not
participate answering the empty string. The array is cleared when the expression
does not match, is unset until the first match, shadows under `local` and refuses
a `readonly` write while the match itself still succeeds.

`-a`/`-o`, the rc of a malformed expression and an arithmetic failure inside
an integer comparison are the deliberate divergences listed in
[POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md) ("`[[ … ]]` is a bash extension").

## Functions and groups

```shell
greet() {
    local who=$1
    echo "hello, $who"
}
greet world

{ echo a; echo b; } > both.txt     # `{ list; }` groups commands in the current shell
```

A function sees its arguments as `$1..`; a group shares the surrounding
shell, so its assignments and `cd` survive it.

A function is a definition, and `unset NAME` reaches it only when no variable of
that name exists (the priority is spelled out in "Variables" above). Definitions
are global, so a name removed by an `unset` inside a function stays gone after the
call returns; a `local NAME` in that same frame is a variable, so the function
survives that one.

A group's closing `}` obeys the closer rule of "Conditionals and loops": a
statement the group opened must be terminated before it — `{ echo a }` is the
parse error `group is missing a closing brace`, `{ echo a; }` runs. The message
is the unclosed-group one because the `}` is a **keyword**, so the place rule
gates it like every other keyword (task #189, below): written behind an argument
it is word data, and the group never sees a closer. A **bare `&`** behind the
closer ends the statement the group opened: the group's span stops at it, the
scanner marks the group as one background job (the same carrier every other
block rides, task #705), and a word written behind the `&` is a statement of its
own — `{ echo g; } & echo y` runs both, as bash does. A **second** bare `&`, a
`&&`, a `|` and the `&>`/pidvar family keep their own readings.

A **subshell** `( list; )` is the same compound in a forked child (task #316):
the body runs in a copy of the shell, so its assignments and `cd` stay in the
child — the group's opposite — and `exit`/`break` inside it stop the child, never
the script (`( exit 3 )` ends the child at rc 3 while the script continues). The
closer needs **no** terminator in front of it: `( echo a )` is the accepted
spelling, and a redirection written behind the `)` is the subshell's own. A
**bare `&`** behind the closer is the same background carrier every block rides
(task #705): `( echo g; ) & echo y` runs both, as bash does. The subshell is also
a **pipeline stage** (task #749): `( echo a ) | cat` runs the body in the
stage's fork, as the `{ …; }` group's stage fold does — a pipe *inside* the
parens is the stage's own, and a redirection behind the `)` is claimed before the
pipe splits. The empty body
`( )` and the missing closer are parse errors at rc 1 (`subshell is empty`,
`'(' is missing its closing ')'`), where bash is rc 2 — the rc-1-vs-2 family.
A `(` at a **word start** is the control operator (task #750), so the **glued**
`(echo hi)` and the half-glued `( echo a)` are the compound too — the `(` ends
the word and emits its own separator token, the `)` twin — while a `(` glued
**inside** a word stays a word byte, which is what keeps `f()`, `m=(1 2)` and
`(( … ))` their own shapes. A stray `)` behind a word stays word data
(`echo a)`), where bash is rc 2.

A function's body obeys the block-body rule, the same one the arms and the
group follow: it must be a non-empty list, so `f() { }`, `f() {; }`,
`f() { ;; }`, the comment-only `f() { # c` + `}` and the multi-line `f() {` +
`}` are parse errors — `function definition body is empty`, rc 1 where bash is
rc 2 — and the definition is never made, so `f() { }; f` and `f() { }; echo
tail` run nothing; the `function f { … }` spelling follows the same rule. A
body of only the plain `&` is **not** an empty body, and a definition's body
**text** is judged when the function runs, so `f() { & }` defines at rc 0 and
its call is the parse error (bash rejects the definition outright, rc 2 — the
statement-by-statement parse rule,
[POSIX_COMPATIBILITY.md](../../POSIX_COMPATIBILITY.md#quoted-keywords-are-command-words-quoted-control-keywords-are-not)).

A definer's body may also be spelled `( … )` (task #802): bash accepts a
compound command behind the name, so `f() ( echo x ); f` runs the subshell body
at rc 0, and the body **forks** — its assignments stay in the child, where the
`{ …; }` body runs in the current shell (`f() ( v=leak; echo $v ); v=outer; f;
echo $v` prints `leak` then `outer`; the brace twin prints `leak` twice). The
body opener is the first `{` or non-filler `(` past the definer words, so the
`( )` parameter-list filler is not one (`function f ( ) { … }` keeps its
reading), a `((` arithmetic body stays out of the shape, and a definer with no
body at all keeps its `'f()' is missing its closing '}'` report. The placement
rules follow the brace form: the body's own `&&`/`||` are body data, a
mid-run definer (`true && f() ( echo x )`) claims its span, and a redirection
behind the `)` is the definition's.

A definition ends at its `}`, and a **word** written behind it is fdshell's accepted
define-and-call idiom: `function f { echo hi; } f` runs the body at rc 0
and `f() { echo hi; } $( echo x )` runs the trailing word at rc 1, where POSIX and
bash want `;`, a newline or the end of input and reject both with a syntax error at
rc 2. The `;`-twin control `f() { :; }; echo ok` runs in both shells at rc 0; the
family is pinned in
`tests/function_keyword.rs::a_definition_behind_a_trailing_word_runs_it` (task
#368). A **redirection** word behind the `}` is the one exception to "a word": it is
claimed by the definition (task #180, POSIX #2.4), stored with it, and applied at every
call — `f(){ echo f; } > a; f` files `f`, the definition itself writes nothing, and a
target naming a variable or `"$1"` is expanded when the call runs. The boundary is
pinned in `tests/redirect_scope.rs` and `keywords/function/tail/tests.rs`.

POSIX and bash put the `{` right behind the definer words, so a **redirection**
written between them is a syntax error (bash rc 2, naming the token it trips on), and
fdshell reports it at rc 1: `f() <<E { :; }`, `f() > /dev/null { :; }`,
`f() >/dev/null { :; }`, `f() <<<x { :; }`, `f() 2>&1 { :; }`, `f() &>f { :; }` and
the io-number `f() 3<<T { :; }`, each in both definer spellings, are one report each
— `'<word>' cannot be written between the function definer and its '{'` — with no
definition made and nothing else in the script run. The **trailing** form
`f(){ …; } > a` stays the accepted spelling, and it is the behaviour as well (task
#180, POSIX #2.4): the redirection written behind the closing `}` belongs to the
definition, so the definition runs as if it had none and **every call** performs it —
`f(){ echo f; } > a; f` files `f`. The claim covers redirect words only, so a quoted
operator word stays word data (task #247), a plain filler word in front of the `{`
stays the documented leniency (`function f x { …; }`), and a plain word behind the `}`
is the define-and-call idiom above. The report family is pinned in
`tests/function_keyword.rs::a_redirection_before_the_opening_brace_is_a_parse_error`
(task #433), the trailing rule in `tests/redirect_scope.rs`.

## Pipelines and lists

`cmd1 | cmd2` connects cmd1's stdout to cmd2's stdin. `;` separates
statements, `&&`/`||` gate them, and a trailing `&` turns the statement before
it into a background job (fdshell also offers the named form `cmd &>&name`,
above). `! cmd` negates cmd's exit status — zero becomes one, anything else
becomes zero — and composes with `&&`/`||`; `PIPESTATUS` keeps the
un-negated stage statuses. `time cmd` reports how long cmd
took; `timeout seconds cmd` stops it after a deadline. A list takes **one** `;`:
the doubled `;;` is the `case` clause separator and nothing else, so a stray one
anywhere in a list is a parse error — `echo a ;; echo b`, its glued
`echo a;;echo b` and its spaced `echo a ; ; echo b` are one report each, not two
statements (bash rc 2, fdshell rc 1, and nothing on the line runs — the preflight's
shape; the full rule, its two readers and its boundaries are in "Conditionals and
loops" above).

The `time` report honors `TIMEFORMAT` (bash's variable): the value is
rendered with bash's specifier set — `%%` (a literal `%`), `%[p][l]R/U/S`
(real/user/sys at an optional one-digit precision, default 3, clamped at 6;
`l` is the minutes form `MMmSS.FFs`), `%E` as real, and `%P` (the CPU
 percent, whose fraction always renders `00`). `-p` wins over `TIMEFORMAT`
(bash's order), an unset value keeps the default layout, an empty value
prints nothing, and a trailing newline is always appended. The default and
`-p` layouts round half-up like bash's `mkfmt` (task #727), including the
no-carry edge `0m0.:00s` (bash 5.3 bug #68745, fixed only in bash devel;
pinned in `format/tests.rs` and `format/timespec/tests.rs`). The `times`
builtin follows bash's `times` layout instead: two bare, space-separated
minutes-form lines — the shell's user then system time, then the reaped
children's — rendered by bash's different `print_timeval`/`timeval_to_secs`
renderer, half-up to milliseconds *with carry* (so `0m0.999s` at 999.5 ms
prints `0m1.000s`, unlike the `time` report's no-carry `mkfmt` quirk).
An invalid format
character prints a `time: TIMEFORMAT: …: invalid format character` diagnostic
and **no report at all** (bash's `internal_error` + `return`), rc unchanged.
The specifier set is exactly bash's: bash has no `%p` (processor) and no
`%L` (max RSS), so neither does fdshell (measured).

`set -e` (`set -o errexit`) ends the shell at a failing command, with that
command's own status. Three positions are exempt, as in bash: a command run in an
`if`/`elif`/`while`/`until` **condition**, any command that is part of a
`&&`/`||` list except the command following the final operator, and every
**pipeline stage but the last**. The list
exemption reaches **everything a compound in that position executes** — a
`for`/`while`/`until` body, a `{ …; }` group, an `if` then/elif/else body, a
`case` arm, a function frame, a `source`d file — so
`set -e; { false; } && echo after; echo rc=$?` prints `rc=1` and ends 0, and
`set -e; for x in 1; do false; done && echo after` runs on. The condition exemption **is**
the same execution-context flag, so it reaches everything a compound written in the
condition executes — `set -e; if { false; }; then echo yes; fi; echo rc=$?` prints `rc=0`
and ends 0 (task #491). The exemption
suppresses the exit, never the status: the list ends with the failing status,
and it ends with the list, so the next statement's failure is fatal again. A
compound that **is** the command following the final operator keeps exiting —
`set -e; true && { false; }; echo rc=$?` exits 1. The pipeline exemption is the
**fork**: every stage runs in its own subshell and errexit stays live inside it,
so a failing command in a non-final stage ends *that stage* — its own loop stops
there — while the shell sees only the last stage's status and runs on:
`set -e; for x in 1; do false; done | cat; echo rc=$?` prints `rc=0` at rc 0, and
a keyword block written *before* the pipe is read as the pipeline's first stage
(task #490). A redirection whose target cannot be
opened fails only the command, and the gate decides from that status — with
`set -e` written the shell exits, without it it runs on — at bash's parity
(task #179).

A `&&`/`||` with **no command behind it** reports, at statement level too:
`echo a &&`, `echo a && #c` and `echo a && ; echo b` print nothing at fdshell's
rc 1 where bash stops at rc 2 (task #367). The report fires **before** any part
of the list runs. Bash parses its whole input before running any of it, while
fdshell's report reaches one scan pass, so a statement that already ran stays
run: `echo z; echo a &&` prints `z` and stops at rc 1. The interactive shell
keeps buffering such a line, as "Interactive shell" below says, because the
construct is not complete; at the end of input it runs the buffer, and the
report fires there. A `&&`/`||` at the end of a physical line **does** continue
the list onto the next line, as
POSIX #2.9's AND-IF/OR-IF terminator says: the short circuit, the gate and the
list's status all span the joined lines, so `false &&` + newline + `echo b` runs
nothing and ends 1, and `true ||` + newline + `echo b` runs nothing and ends 0.
Glued (`false&&`), trailing-blank (` &&`) and leading-blank (` echo b`) spellings
join the same way; a quoted `"&&"` or an escaped `\&&` stays a word, so nothing
joins there (task #496), and `;` or the end of input ends the list (task #367). A `#`
comment tail is not part of the predicate's text, so `false && #c` + newline + `echo b`
joins too and reaches bash's answer; a comment written on one of the **middle** lines of a
joined chain keeps its own newline (the parse layer reads comment text only up to it), so the
chain splits there and `cat <<B &&` + `body` + `B` + `echo c1 && #c` + `echo c2 &&` +
`echo last` prints `body`, `c1` and `c2 && echo last` where bash prints `body`, `c1`, `c2`
and `last`. The
`set -e` exemption of the paragraph above spans the joined lines too, so
`set -e; false &&` + newline + `echo b` + newline + `echo tail` prints `tail` and
ends 0.

The rule reads **both** sides of the operator, so one that **opens** a physical line
reports: in `echo a` + newline + `&& echo y` nothing sits in front of the `&&`, and bash
rejects the line at rc 2 while fdshell reports `expected command before '&&'` / `'||'` at
the house rc 1. The report fires **before** any part of the list runs and what already ran
stays run, so that row prints `a` and ends 1 — the same shape written as the first line of a
block body, a loop body, a `case` arm, a function body or a `{ …; }` group, and through the
interactive shell, where the session reads on to its own end-of-input answer. The walk covers
a text that **begins at a physical-line start**, so an operator opening a part inside such a
text reports too (`echo a && && echo b`, `echo a &&` + newline + `&& echo b`, `false || &&
builtin true`). What stays outside is a text that begins **mid-line** — the tail of a line
whose head another mechanism claimed: a definition's body (`f() { echo hi; } && echo done`
runs in both shells at rc 0) or a here-doc region — and a text that is **only** an operator,
where both sides are blank and each rule declines it. A `#` comment on the line above does
not shield the operator either: the parse layer reads comment text only up to its newline, so
`if :; then` + `#c` + `&& echo y` + `fi` reports too (task #406).

A stage is a **command**, so the word behind a `|` starts a command and a keyword
block can be a stage: `echo a | while read l; do echo "$l"; done` runs the loop in
the stage's own fork with the upstream stage's output on its stdin, and
`echo a | if :; then echo y; fi` the `if`. The block ends at its own closing
keyword, and what is written behind it (`; echo tail`, `&& echo y`) is the next
statement; a redirection written there belongs to the block, so
`echo a | while :; do echo b; break; done > f` files the stage's output (see
"Redirection" above). A `name() { … }` definition in a stage dies with the fork:
`f() { echo f; } > a | cat` defines `f` in the stage's subshell, so the definition's
own redirection never runs in the parent and no file is created — and the call after
the pipeline answers `command not found` (bash rc 127). fdshell agrees on the file
and diverges on the answer: the definer's span claim stops at the `|`, so the
redirection is the definition's and the stage tail is a parse error (`unexpected
pipe`, rc 1) where bash forks the stage and reports the missing function. Pinned in
`tests/redirect_scope.rs::definition_tail_in_a_pipeline_stage_creates_no_file`.
One shape deviates: `time` behind the `|` is the stage's command name, not a
prefix of the block's keyword (bash rejects that line outright, rc 2). A
`{ …; }` written as a stage is parity since task #186 — the byte rule claims its
brace behind the tokenizer's pipe, the parse splitter keeps the stage one unit (a
pipe *inside* the braces is the body's own), and the group runs in the stage's fork:
`echo a | { echo b; }` prints `b` at rc 0, as bash does (see "Functions and groups"
above). Two group shapes stay pinned as they were: **two groups in one pipeline**
(`{ …; } | { …; }`), where the group builder's own tail rule answers the pipe (bash
prints `b` at rc 0), and the multi-line spelling `echo a |` + newline + `{ …; }`
(bash prints `b` at rc 0; fdshell's report is the rule below). A `|`
at the end of a line stays a hard parse error: a stage must begin on the line
that opens the pipe, so `echo a |` + `while :; do :; done` is rejected where
bash runs the loop.

A stage's **name** resolves through the same order a plain command uses: a user
function first, then the builtin tables, then `PATH`. So `f(){ echo hi; }; f | cat`
prints `hi` at rc 0, and `f(){ echo a; }; g(){ cat; }; f | g` runs a function in
each of the two forks. The stage's fork is a **subshell**, so what a function
changes there dies with it: a `cd`, an assignment or an `exit` written in the body
leaves the parent's working directory, variables and life alone — bash's stage
subshell behaves the same, and `f(){ exit 3; }; cat | f; echo rc=$?` prints `rc=3`
in both. The `builtin`/`command` prefixes bypass functions (POSIX #2.4), and so do
the handlers a plain command runs in the parent before forking — `cd`, `read`,
`set --`, `wait`, `eval`, `alias`, `export`, `local`, `exit`, … — which a stage runs
in its own fork (task #381): what they change dies with the fork there too, so
`cd sub | cat; pwd` prints the directory the stage started in,
`export E=1; echo a | export E=2; echo "$E"` prints `1`, and a stage's `exit 3` is
the pipeline's code only when the stage is its last one. What stays outside a stage
is what has no builtin at all — the parse-level commands of "Builtins" above — and
the forked table answers `builtin` first, so `echo a | builtin cd sub` reports
`"cd" is not a shell builtin` at rc 1.

`PIPESTATUS` is the array of the last pipeline's statuses, one element per stage,
in stage order — and a single command counts as a pipeline of one, so the array is
**never** empty. It is set after **every** command, not only after a pipeline, so
the read on the line below prints the status of whatever ran last:
`true | false` then `printf "[%s]" "${PIPESTATUS[@]}"` prints `[0][1]`, `false`
alone prints `[1]`, and a `:`, a `for` body, a `{ …; }` group, an `if`, an
assignment or a command substitution give the one element of their own status. A
signal death is `128 + signal`, so `true | bash -c 'kill -INT $$' | true` prints
`[0][130][0]`. `$?` stays the **last** element, which is the reference decorator's
shape: `--status=$? --pipestatus=${PIPESTATUS[*]}` prints
`--status=1 --pipestatus=0 1` after `true | false`.

The name is answered by the array store, so every read of "Parameter expansion"
applies to it: `[idx]`, `[@]`/`[*]` with the **two join rules**
(`"x${PIPESTATUS[*]}y"` is `[x0 1y]` with a space `IFS`, `[x0,1y]` with `IFS=,`
and `[x01y]` with `IFS=`, while `"x${PIPESTATUS[@]}y"` is `[x0][1y]`), and
`${#PIPESTATUS[@]}` counts the stages. It is **not** bash-readonly — `readonly -p`
does not list the name — writes simply land nowhere, silently at rc 0
(`PIPESTATUS=x`, `=(a b)`, `[0]=9`, `+=(7)`): the array is regenerated after the
write command, and that is what makes a write unobservable. `unset` takes nothing
away, `export` puts no `PIPESTATUS=` row in a child's environment, and `set -u`
treats the name as always set — an unresolved `[idx]` still bails, naming the whole
`PIPESTATUS[9]`. Four things diverge from bash: `local PIPESTATUS=q` wins inside a
bash function; bash's `set` and its bare `export` list the name while fdshell's
print the stores only (`export -p` agrees at nothing); and the arms that read the
store rather than the parameter layer — the bare `${#PIPESTATUS}`,
`$((PIPESTATUS))` and the indirect `${!PIPESTATUS}` — answer the store, which
holds nothing for the name (the rule task #651 states for `RANDOM`).
The word-carrying forms answer through the shared lookup, both spellings, so the
name is set for them and they print element 0 (or their word) at parity. Pinned in
`tests/pipestatus.rs`.

A `#` at the start of a word comments out the rest of its **physical** line, so
no `&&`/`||` written inside it splits a list: the rule reaches a keyword block's
closing keyword (`while :; do echo a; break; done # c && echo y` prints `a`
alone, and the mid-run block `true && while :; do :; break; done # c && echo y`
prints nothing), and the gate of a short-circuited `||` ends at the comment's
newline — `true || if :; then :; fi # c ; echo tail` never resumes inside the
comment and runs nothing. The rule reaches a here-doc operator on a
comment-terminated line too: `cat <<Q # c` + `body` + `Q` prints `body`, because
the comment's newline is where the body starts and the line keeps its own region.
A `#` inside a word (`echo a#b`) is data.
