# Pattern matching and regex

## The glob star's `sn` never runs ahead of `ni` — one name test decides the backtrack guard
In `match_component`'s single backtrack arm the invariant `ni >= sn` holds: a
star is recorded with `sn = ni`, forward steps only raise `ni`, and an
extension sets `ni = sn + 1` = the new `sn`. So the guard needs exactly one
name test, `ni < name.len()`: the `sn < name.len()` conjunct it used to carry
is implied by that invariant, so it was a duplicate rule whose
`<`→`<=`/`==`/`>` family no test could see — task #455 deleted the conjunct
and the family with it. The surviving `<` carries the rule and is killed:
`<`→`<=` fails `glob/match/tests.rs::heavy_star_backtracking_stays_finite` and
three sibling rows (measured by hand). The same invariant is why the guard
needs no pattern-exhausted special case: an exhausted pattern with a fully
consumed name is a match regardless of star state.

## `dot_blocked`'s `[`-arm is pinned on both answers — a literal `[` never matches a leading dot
The glob dot rule's quote test is **one** gate:
`name.first() != Some(&b'.') || dotglob || bracket::quoted(mask, 0)` returns
early and each arm states only its own rule (task #455 hoisted the test out of
the two arms, where each arm carried its own `&& !quoted` copy). The hoist is
what killed the old `&&`→`||` acceptance: that proof
("a **quoted** leading `[` is blocked too, and the matcher reads it as the literal byte `[`, which can never equal a leading `.`")
covered the *quoted* half of the disjunction, and the hoisted gate now refuses
a quoted pattern byte before any arm runs — measured by hand, `109:36` and
`109:47` `||`→`&&`, `109:21` `!=`→`==`, and both `delete match arm` rows fail
the existing dot/dotglob rows. The `[`-arm is pinned on **both** answers now
(task #569):
`glob/match/tests.rs::the_bracket_arm_answers_only_for_a_closed_class` asserts
the closed class blocks the dot name and the **unclosed** leading `[` answers
`false`, leaving the matcher to read the literal byte — the shape the old
`with true` acceptance called unkillable at program level (no name can match a
literal `[` as a leading dot, so no program-level test tells the builds apart;
the helper-level rows measure the arm's answer instead, rules 2/9).
`glob/match/tests.rs::dot_rule_blocks_leading_bracket_class` kills
`with false`. Rule: when a guard's disjunct decides a byte class the matcher
can never match on the name, only the *blocking* direction is observable at
program level; pin that answer at the helper and stop chasing it at the
program.

## The brace gobbler's `btype` overwrite: comma outranks `..` by construction
The gobbler's top-level comma branch sets `btype = Comma` unconditionally,
while the `..` branch sets `btype = Seq` only when `btype` is still `None`. So
a group is a sequence only if it contains *no* top-level unquoted comma, and
`valid_seqterm` is consulted only for such comma-free groups. `{1..2,3..4}` is
a comma group whose elements (`1..2`, `3..4`) are plain literal words — bash's
`expand_amble` never re-tries sequence expansion on an element, so the output
is `1..2 3..4`, not `1 2 3 4`. A refactor that makes the two branches
symmetric (first separator wins, or `..` allowed to overwrite a comma)
silently changes that output; pin it with a test.

## A single-pass PikeVM sorts threads by start first, rank second (task #836)

The `[[ x =~ re ]]` VM once restarted the thread simulation at every start
position, so a non-matching pattern rescanned the subject O(n) times. The
single pass seeds a start thread at every position as the simulation
advances, with per-pc generation marks bumped once per position (the
advanced threads and the new seed share one batch, so seeding last gives
earlier starts priority at a shared instruction). The trap is the
per-step sort: sorting the thread list by instruction rank alone lets a
later start's thread at a low pc (rank 0) consume first and steal the
continuation of an earlier start's thread at a higher pc — `b+` on
`aabbb` answered `(2, 3)`, not `(2, 5)`. The sort key is therefore
`(start, rank)`: start first for the leftmost rule, rank second for the
within-start priority the old restart loop had. Generation marks are
`Vec<u32>` plus a generation counter, never a whole-vector clear.
Pins: `safe/fdshell/src/regex/tests.rs::leftmost_longest_rows`,
`safe/fdshell/src/regex/tests.rs::loop_group_spans`,
`safe/fdshell/src/regex/tests.rs::long_non_matching_subject_rows`.
