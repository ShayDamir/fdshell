#!/usr/bin/env python3
"""Run cargo-gamma from per-file `// mutants:` comments.

A mutated source file declares its test oracle on one line:

    // mutants: --test-lib
    // mutants: --include-test fdshell --include-test repl
    // mutants: --include-test timerfd

The payload is exactly the cargo-gamma test-selection arguments for one
file, copy-pasteable into a `cargo-gamma run` invocation:

    cargo-gamma run -p fdshell --file safe/fdshell/src/repl/line/editor.rs \\
        --include-test fdshell --include-test repl

`--test-lib` narrows the oracle to library unit-test harnesses only.
`--include-test <name>` names a cargo target (a lib/bin unit-test
harness, or a file under `tests/`); repeat it for a mixed oracle. The
two forms are mutually exclusive: `--test-lib` cannot be combined with
`--include-test` — name the lib target explicitly instead. Names are
exact: globs (`*`/`?`) are rejected, because the migration from the old
cargo-mutants `-C`/`-E` form is an exact-name translation and a glob
would silently widen the oracle. Gamma has no `-E` filterset option;
its per-case reachability inference replaces the filter, so a payload
containing `-C`, `--`, or `-E` is an *unmigrated* cargo-mutants
annotation, not a parse error, and it fails the gate until migrated.

The tool validates the comments against `cargo metadata` (the named
targets must exist in the file's package) and groups files by
`(package, gamma_args)`, running one cargo-gamma invocation per group.

`cargo-gamma list mutants` discovers files by extension, not by cargo
target membership, so a `tests/bins/` file that a package's `build.rs`
compiles with a bare `rustc` appears in the mutated set even though
gamma's instrumented build cannot compile it: plain `rustc` cannot
resolve `::gamma_rt`. `select_files` subtracts those files before any
selection mode is resolved, so `--changed`, `--all`, and an explicitly
named one all skip them; such bins carry no `// mutants:` comment.
Because `gamma.toml` sets `no-baseline = true`, `--run` first runs the
full nextest suite and only invokes cargo-gamma if it passes; a red
suite aborts the gate with exit 2.

Gamma exits 0 on survivors, so the gate applies its own score check
after every group succeeds: it tallies the `gamma-report.json` of each
group run in this invocation and fails (`--min-score`, default
`MIN_SCORE`) if the aggregate assertion-killed score
`100 * killed / (killed + timeout + out-of-memory + survived +
uncovered)` falls below the threshold. The threshold is a ratchet set
to the measured clean-tree aggregate (see `gamma.toml`); timeouts and
out-of-memory verdicts count against the score, while unviable
(`CompileError`), ignored, not-built, flaky, and pending mutants are
excluded. A gamma failure or a `--dry-run` skips the check.

`--shards N` (default 1) splits each group's mutants into N shards run
concurrently, each with its own `--cache-dir` and its own
`XDG_CACHE_HOME` under the output directory. Both are needed: gamma
clones the workspace into its `--cache-dir`, but its per-workspace
lock lives under the user cache directory (keyed by workspace root)
and applies even with `--cache-dir` set, so shards sharing one
`XDG_CACHE_HOME` serialize on that lock and all but one fail.
`--jobs` is the mutant concurrency *per shard*, so total concurrency
is `shards * jobs`. Shard reports are combined with `cargo-gamma
merge` into one `gamma-report.json` per group; if any shard fails,
the group fails and no merge is attempted (a merge of the survivors
would silently shrink the population). After a successful merge the
per-shard `cache-*`/`xdg-*` dirs are pruned by default (each holds
~1.3G of instrumented build and no verdict data), retaining only the
`shard-*` reports and the merged `gamma-report.{json,html}`; use
`--no-prune-caches` to keep them, e.g. to promote hints from a shard's
`last-gamma-run.json`. Pruning happens only on merge success — a
failed or unmerged group keeps its caches for diagnosis.

Incremental runs are default-on: every cargo-gamma invocation passes
`--incremental build` (and `gamma.toml` sets the same policy), so gamma
reuses context-gated compiler unviability, checks previous killer tests
first, and loads the checked-in `gamma-hints.yaml` automatically. Use
`--no-incremental` for a cold control run. Incremental reuse never
reuses test verdicts.

Commands:

    tools/mutants_gate.py --check <file>...
    tools/mutants_gate.py --check --changed [BASE]
    tools/mutants_gate.py --check --all
    tools/mutants_gate.py --run <file>...
    tools/mutants_gate.py --run --changed [BASE]
    tools/mutants_gate.py --run --all

Executor/Reviewer split: `--executor` runs the full search
(plus `--update-hints`, which promotes the run's killers into the
checked-in `gamma-hints.yaml`), then writes one `executor-manifest.json`
per unit — package, gamma args, sha256 of every mutated file, tool
versions, hints hash, and every mutant's id/status/class/`killedBy`.
Units are (package, gamma_args) groups by default; `--batch` makes one
unit per package with the union oracle (see `batch_groups` for the
`--test-lib` absorption rule). `--reviewer` re-verifies the manifest
without a full search: it requires the file fingerprints and tool
versions to still match, independently regenerates the mutant
population with `cargo-gamma list mutants --json-report` and diffs
the id sets, runs the unique named killers unmutated as a control,
then replays every manifest mutant with `--mutant <id> ... --
--exact <killers>` and `--incremental no` (no hint or verdict
adoption). Any mismatch — stale manifest, population drift, control
failure — falls back to a full run for that unit at preflight; a
replay verdict disagreement retries once, then also falls back.
`--reviewer-strict` instead replays one invocation per unique killer
(plus one for survivors) and compares killer attribution; it costs
one instrumented build per killer. The replay run is only a *claim
check*: it proves each claimed kill with its named killer and that
no named killer touches a claimed survivor; it does not re-search
for undiscovered killers, which remains the executor's full run's
job. Executor and reviewer both default to `--profile dev` with
`CARGO_PROFILE_DEV_DEBUG=0` (measured 71s vs 87s on
`safe/fdshell/src/envvars.rs`); the reviewer also skips the full
nextest suite baseline, replaced by the named-killer control.
Reviewer replay needs `--shards 1`; sharded reviewer groups fall
back to a full run.

Exit codes: 0 = clean, 1 = validation or mutation failure, 2 = usage or
environment error (missing tooling, bad root, no files selected).
Unmigrated files fail with exit 1 and are reported separately from
other validation failures.
"""

from __future__ import annotations

import argparse
from collections.abc import Iterable
import hashlib
import json
from concurrent.futures import ThreadPoolExecutor
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import NamedTuple

COMMENT_RE = re.compile(r"^[ \t]*//[ \t]*mutants:[ \t]*(.*?)[ \t]*$")
# Cargo target kinds that `--include-test` can name: lib/bin unit-test
# harnesses and `tests/` files. `bench`, `example`, and `custom-build`
# targets are excluded.
INCLUDE_TEST_KINDS = frozenset({"lib", "bin", "test"})

# Starting aggregate mutation score for the gate's score check, measured
# on a clean tree (see `gamma.toml` for the measurement date and command).
# A ratchet: raise it only after a fresh `--run --all` re-measurement.
MIN_SCORE = 90.5

# `gamma-report.json` (schemaVersion 2) status spellings. A fresh
# cargo-gamma 0.4.0 probe run in this repo observed only `Killed`,
# `Survived`, `CompileError`, and `Ignored`; a cargo-gamma 0.9.3 run
# (#910, 3 files, 167 mutants) observed only `Killed` and `Survived`;
# gamma's documented status
# set adds `Timeout`, `NoCoverage`, `RuntimeError`, and `Pending`,
# which are not observed live here (hangs and runaway allocations are
# absorbed as `Killed` by nextest's slow-timeout / memory abort).
# The remaining spellings (`OutOfMemory`, `Uncovered`, `Unviable`,
# `Flaky`, `NotBuilt`) are defensive internal-verdict spellings, not
# observed report spellings: gamma's diagnostics use `outOfMemory`
# for out-of-memory verdicts and exports timeout/out-of-memory
# verdicts as `Survived` with a `reason`, so a `Survived` row already
# counts against the score. They are kept so a future gamma emitting
# them scores per gamma's definition instead of failing as unknown.
# Statuses in the denominator count against the score; `Killed` is
# the only numerator. Excluded statuses say nothing about the suite:
# unviable (`CompileError`) mutants did not compile, and
# ignored/flaky/pending/not-built mutants were not decided.
DENOMINATOR_STATUSES = frozenset(
    {"Killed", "Survived", "Timeout", "OutOfMemory", "NoCoverage", "RuntimeError", "Uncovered"}
)
EXCLUDED_STATUSES = frozenset(
    {"CompileError", "Unviable", "Ignored", "Flaky", "Pending", "NotBuilt"}
)
KNOWN_STATUSES = DENOMINATOR_STATUSES | EXCLUDED_STATUSES


class GateError(RuntimeError):
    """Raised when a comment or the environment makes the gate impossible."""


class MissingComment(GateError):
    """Raised when a mutated file has no `// mutants:` comment."""


class UnmigratedComment(GateError):
    """Raised when a comment still uses the cargo-mutants `-C`/`-E` form."""


class UnknownStatus(GateError):
    """Raised when a report carries a status spelling this gate does not know."""


class PackageInfo(NamedTuple):
    directory: Path  # package directory (manifest parent)
    name: str
    targets: tuple[tuple[str, str], ...]  # (kind, name) per cargo target
    src_paths: tuple[Path, ...] = ()  # absolute `src_path` per cargo target


class Mapping(NamedTuple):
    path: Path  # repo-relative source file
    package: str
    test_lib: bool
    include_tests: tuple[str, ...]

    @property
    def gamma_args(self) -> tuple[str, ...]:
        """Canonical cargo-gamma selection arguments, in written order."""
        if self.test_lib:
            return ("--test-lib",)
        args: list[str] = []
        for name in self.include_tests:
            args.extend(["--include-test", name])
        return tuple(args)


def run(
    argv: list[str],
    root: Path,
    *,
    env: dict[str, str] | None = None,
    capture: bool = True,
) -> subprocess.CompletedProcess[str]:
    """Run a command from `root`, raising GateError on missing executables."""
    try:
        return subprocess.run(
            argv,
            cwd=root,
            env=env,
            capture_output=capture,
            text=True,
        )
    except FileNotFoundError as err:
        raise GateError(f"`{argv[0]}` not found on PATH") from err


def cargo_metadata(root: Path) -> list[PackageInfo]:
    """Return package info (directory, name, targets), longest path first."""
    proc = run(["cargo", "metadata", "--no-deps", "--format-version", "1"], root)
    if proc.returncode != 0:
        raise GateError(f"`cargo metadata` failed:\n{proc.stderr.strip()}")
    try:
        data = json.loads(proc.stdout)
    except json.JSONDecodeError as err:
        raise GateError(f"`cargo metadata` returned invalid JSON: {err}") from err
    packages: list[PackageInfo] = []
    for package in data.get("packages", []):
        manifest = package.get("manifest_path")
        name = package.get("name")
        if not manifest or not name:
            continue
        target_pairs: list[tuple[str, str]] = []
        src_paths: list[Path] = []
        for target in package.get("targets", []):
            if not target.get("name"):
                continue
            kinds = target.get("kind", [])
            if isinstance(kinds, str):
                kinds = [kinds]
            for kind in kinds:
                target_pairs.append((str(kind), str(target["name"])))
            if target.get("src_path"):
                src_paths.append(Path(target["src_path"]).resolve())
        packages.append(
            PackageInfo(
                Path(manifest).parent.resolve(),
                name,
                tuple(target_pairs),
                tuple(src_paths),
            )
        )
    packages.sort(key=lambda item: len(item[0].parts), reverse=True)
    return packages


def package_info_for(
    path: Path, root: Path, packages: list[PackageInfo]
) -> PackageInfo:
    """Return the package containing `path`, or fail if there is no match."""
    absolute = (root / path).resolve()
    for info in packages:
        if absolute.is_relative_to(info.directory):
            return info
    raise GateError(f"cannot determine the cargo package for `{path}`")


def package_for(path: Path, root: Path, packages: list[PackageInfo]) -> str:
    """Return the package name containing `path`."""
    return package_info_for(path, root, packages).name


# `compile("name")` calls in a package-root `build.rs`; the build script
# compiles `tests/bins/<name>.rs` with a bare `rustc` (see
# `safe/fdshell/build.rs`).
BUILD_SCRIPT_COMPILE_RE = re.compile(r'compile\(\s*"([^"]+)"\s*\)')


def build_script_compiled_files(
    root: Path, packages: list[PackageInfo]
) -> set[Path]:
    """Repo-relative `tests/bins/` files a package's `build.rs` compiles.

    `cargo-gamma list mutants` discovers files by extension, so these
    files appear in the mutated set although gamma's instrumented build
    cannot compile them: the build script recompiles them with a bare
    `rustc`, which cannot resolve `::gamma_rt`. A file counts when it
    is named by a `compile("...")` call in the package's `build.rs`
    (which catches a declared `[[bin]]` the build script also compiles)
    or when it is not the `src_path` of any target of the package (a
    build-script-only input). The `tests/bins/` restriction is
    load-bearing: module files under `src/` are never target `src_path`s
    either, so a bare "not a target source" predicate would drop every
    module file.
    """
    root_resolved = root.resolve()
    excluded: set[Path] = set()
    for info in packages:
        bins_dir = info.directory / "tests" / "bins"
        if not bins_dir.is_dir():
            continue
        target_sources = {path.resolve() for path in info.src_paths}
        compiled: set[str] = set()
        build_rs = info.directory / "build.rs"
        if build_rs.is_file():
            compiled = set(
                BUILD_SCRIPT_COMPILE_RE.findall(
                    build_rs.read_text(encoding="utf-8")
                )
            )
        for candidate in sorted(bins_dir.rglob("*.rs")):
            absolute = candidate.resolve()
            is_target_source = absolute in target_sources
            is_compiled = (
                candidate.parent == bins_dir and candidate.stem in compiled
            )
            if is_target_source and not is_compiled:
                continue
            try:
                excluded.add(absolute.relative_to(root_resolved))
            except ValueError:
                continue
    return excluded


def mutated_files(root: Path) -> set[Path]:
    """Return every source file cargo-gamma would mutate."""
    try:
        proc = run(["cargo-gamma", "list", "mutants"], root)
    except GateError as err:
        if "not found" in str(err):
            raise GateError(
                "`cargo-gamma` not found on PATH; "
                "run the gate inside `nix develop`"
            ) from err
        raise
    if proc.returncode != 0:
        raise GateError(f"`cargo-gamma list mutants` failed:\n{proc.stderr.strip()}")
    files: set[Path] = set()
    for line in proc.stdout.splitlines():
        line = line.strip()
        if not line:
            continue
        path = line.split(":", 1)[0]
        if path.endswith(".rs"):
            files.add(Path(path))
    return files


def changed_files(root: Path, base: str) -> set[Path]:
    """Return modified, staged, and untracked `*.rs` files since `base`."""
    commands = [
        ["git", "diff", "--name-only", "--diff-filter=ACMR", f"{base}...HEAD"],
        ["git", "diff", "--name-only", "--diff-filter=ACMR"],
        ["git", "diff", "--cached", "--name-only", "--diff-filter=ACMR"],
        ["git", "ls-files", "--others", "--exclude-standard"],
    ]
    files: set[Path] = set()
    for argv in commands:
        proc = run(argv, root)
        if proc.returncode != 0:
            raise GateError(
                f"`{shlex.join(argv)}` failed:\n{proc.stderr.strip()}"
            )
        for line in proc.stdout.splitlines():
            path = Path(line.strip())
            if path.suffix == ".rs":
                files.add(path)
    return files


def parse_comment(path: Path, root: Path, package: str) -> Mapping:
    """Parse and syntactically validate one `// mutants:` comment."""
    source = root / path
    if not source.is_file():
        raise GateError(f"`{path}` does not exist")
    matches = [
        (line_number, match.group(1))
        for line_number, line in enumerate(
            source.read_text(encoding="utf-8").splitlines(), 1
        )
        if (match := COMMENT_RE.match(line))
    ]
    if not matches:
        raise MissingComment(f"`{path}` has no `// mutants:` comment")
    if len(matches) > 1:
        lines = ", ".join(str(number) for number, _ in matches)
        raise GateError(f"`{path}` has multiple `// mutants:` comments (lines {lines})")

    payload = matches[0][1]
    try:
        tokens = shlex.split(payload)
    except ValueError as err:
        raise GateError(f"`{path}`: cannot parse comment: {err}") from err
    if not tokens:
        raise GateError(f"`{path}`: `// mutants:` payload is empty")
    if any(token in {"-C", "--", "-E"} for token in tokens):
        raise UnmigratedComment(
            f"{path} (old cargo-mutants -C/-E form; "
            "migrate to --test-lib/--include-test)"
        )

    test_lib = False
    include_tests: list[str] = []
    index = 0
    while index < len(tokens):
        token = tokens[index]
        if token == "--test-lib":
            if test_lib:
                raise GateError(f"`{path}`: duplicate `--test-lib`")
            test_lib = True
            index += 1
        elif token == "--include-test":
            if index + 1 >= len(tokens):
                raise GateError(f"`{path}`: `--include-test` needs a target name")
            name = tokens[index + 1]
            if name.startswith("-"):
                raise GateError(f"`{path}`: invalid `--include-test` name `{name}`")
            if "*" in name or "?" in name:
                raise GateError(
                    f"`{path}`: `--include-test` name `{name}` must be exact, not a glob"
                )
            if name in include_tests:
                raise GateError(f"`{path}`: duplicate `--include-test {name}`")
            include_tests.append(name)
            index += 2
        else:
            raise GateError(f"`{path}`: unknown `// mutants:` token `{token}`")
    if test_lib and include_tests:
        raise GateError(
            f"`{path}`: `--test-lib` cannot be combined with `--include-test`"
        )
    return Mapping(path, package, test_lib, tuple(include_tests))


def validate_targets(
    mapping: Mapping, targets: tuple[tuple[str, str], ...]
) -> None:
    """Check that the mapping's selectors name real targets of the package."""
    if mapping.test_lib and not any(kind == "lib" for kind, _ in targets):
        raise GateError(
            f"`{mapping.path}`: `--test-lib` but package `{mapping.package}` "
            "has no lib target"
        )
    available = {
        name for kind, name in targets if kind in INCLUDE_TEST_KINDS
    }
    for name in mapping.include_tests:
        if name not in available:
            raise GateError(
                f"`{mapping.path}`: `--include-test {name}` names no "
                f"lib/bin/test target in package `{mapping.package}`"
            )


def normalize_path(raw: str, root: Path) -> Path:
    """Return a repo-relative path, accepting absolute and `./` forms."""
    path = Path(raw)
    if path.is_absolute():
        try:
            path = path.resolve().relative_to(root.resolve())
        except ValueError as err:
            raise GateError(f"`{raw}` is outside the repository") from err
    return Path(os.path.normpath(path))


def select_files(args: argparse.Namespace, root: Path) -> tuple[list[Path], set[Path]]:
    """Resolve the requested files and the set of files cargo-gamma mutates."""
    # Build.rs-compiled `tests/bins/` files cannot be mutated (see
    # `build_script_compiled_files`); subtract them before any selection
    # mode, so `--changed`/`--all` never select them and an explicitly
    # named one hits the `skip (no mutants)` path in `collect_mappings`.
    mutated = mutated_files(root) - build_script_compiled_files(
        root, cargo_metadata(root)
    )
    if args.files:
        selected = [normalize_path(raw, root) for raw in args.files]
        for path in selected:
            if not (root / path).is_file():
                raise GateError(f"`{path}` does not exist")
    elif args.changed is not None:
        selected = sorted(changed_files(root, args.changed) & mutated)
    elif args.all:
        selected = sorted(mutated)
    else:
        raise GateError("specify files, `--changed [BASE]`, or `--all`")
    return selected, mutated


def collect_mappings(
    args: argparse.Namespace, root: Path, selected: list[Path], mutated: set[Path]
) -> tuple[list[Mapping], int, int]:
    """Parse and validate the comments for the selected files.

    Returns (mappings, validation errors, unmigrated count). Unmigrated
    files are reported separately and are never treated as missing or
    duplicate annotations.
    """
    packages = cargo_metadata(root)
    mappings: list[Mapping] = []
    errors = 0
    unmigrated = 0
    for path in selected:
        if path not in mutated:
            print(f"skip {path} (no mutants)")
            continue
        try:
            info = package_info_for(path, root, packages)
            mapping = parse_comment(path, root, info.name)
            if not args.no_target_validation:
                validate_targets(mapping, info.targets)
        except UnmigratedComment as err:
            print(f"unmigrated: {err}", file=sys.stderr)
            unmigrated += 1
            continue
        except GateError as err:
            if args.allow_missing and isinstance(err, MissingComment):
                print(f"warning: {err} (allowed by --allow-missing)")
                continue
            print(f"error: {err}", file=sys.stderr)
            errors += 1
            continue
        mappings.append(mapping)
        print(f"ok   {path} [{info.name}] {' '.join(mapping.gamma_args)}")
    return mappings, errors, unmigrated


def _union_names(mappings: Iterable[Mapping]) -> list[str]:
    names: list[str] = []
    for mapping in mappings:
        for name in mapping.include_tests:
            if name not in names:
                names.append(name)
    return names


def union_gamma_args(mappings: Iterable[Mapping]) -> tuple[str, ...]:
    """Union of a package's oracles, as a single gamma selection.

    Every distinct `--include-test` name in first-appearance order, plus
    `--test-lib` if any member has it. The union is a superset of each
    member's own oracle: batch verdicts are recorded against the union,
    never against a member's own oracle.
    """
    mappings = list(mappings)
    args: list[str] = []
    if any(mapping.test_lib for mapping in mappings):
        args.append("--test-lib")
    for name in _union_names(mappings):
        args.extend(["--include-test", name])
    return tuple(args)


def batch_groups(mappings: list[Mapping]) -> list[tuple[str, tuple[str, ...], list[Path]]]:
    """One (package, union gamma_args, files) unit per package, sorted by package.

    `--test-lib` and `--include-test` cannot be unioned blindly: with
    `--test-lib`, gamma matches `--include-test` against lib targets
    only, so a tests/ target (`parse`, `envvars`) errors out live
    (dry-run does not resolve targets). When a package has both kinds
    and some include member already names the package's lib target,
    `--test-lib` is absorbed into the union (the lib target is already
    included) and the package stays one batch; otherwise the package
    splits into a `--test-lib` batch and an include-test batch.
    """
    by_package: dict[str, list[Mapping]] = {}
    for mapping in mappings:
        by_package.setdefault(mapping.package, []).append(mapping)
    batches: list[tuple[str, tuple[str, ...], list[Path]]] = []
    for package, group in sorted(by_package.items()):
        has_test_lib = any(mapping.test_lib for mapping in group)
        has_includes = any(mapping.include_tests for mapping in group)
        if has_test_lib and has_includes and package not in _union_names(group):
            for subset in (
                [m for m in group if m.test_lib],
                [m for m in group if m.include_tests],
            ):
                batches.append(
                    (package, union_gamma_args(subset), sorted(m.path for m in subset))
                )
            continue
        if has_test_lib and has_includes:
            batches.append(
                (package, _includes_union(group), sorted(m.path for m in group))
            )
            continue
        batches.append(
            (package, union_gamma_args(group), sorted(m.path for m in group))
        )
    return batches


def _includes_union(mappings: list[Mapping]) -> tuple[str, ...]:
    """Include-test union with `--test-lib` absorbed (lib target already named)."""
    args: list[str] = []
    for name in _union_names(mappings):
        args.extend(["--include-test", name])
    return tuple(args)


def verdict_class(status: str | None) -> str:
    """Verdict class for a report status, separate from assertion failures."""
    if status in DENOMINATOR_STATUSES:
        return "denominator"
    if status in EXCLUDED_STATUSES:
        return "excluded"
    return "unknown"


def tool_versions(root: Path) -> dict[str, str | None]:
    """Best-effort `{gamma, rustc}` version strings for manifest provenance."""
    versions: dict[str, str | None] = {}
    for key, argv in (("gamma", ["cargo-gamma", "--version"]), ("rustc", ["rustc", "--version"])):
        try:
            proc = run(argv, root, capture=True)
        except GateError:
            versions[key] = None
            continue
        versions[key] = proc.stdout.strip() if proc.returncode == 0 else None
    return versions


def hints_sha256(root: Path) -> str | None:
    """Hex sha256 of the checked-in `gamma-hints.yaml`, or None when absent."""
    hints = root / "gamma-hints.yaml"
    return hashlib.sha256(hints.read_bytes()).hexdigest() if hints.is_file() else None


def versions_match(root: Path, manifest: dict[str, object]) -> bool:
    """True when the manifest's recorded tool versions still match `root`."""
    if "gamma_version" not in manifest and "toolchain" not in manifest:
        return True
    current = tool_versions(root)
    for key, field in (("gamma", "gamma_version"), ("rustc", "toolchain")):
        recorded = manifest.get(field)
        if recorded is not None and recorded != current.get(key):
            return False
    return True


def suite_baseline_argv() -> list[str]:
    """The full nextest run that guards `no-baseline` gamma runs."""
    return [
        "cargo",
        "nextest",
        "run",
        "--status-level",
        "fail",
        "--show-progress",
        "none",
    ]


def suite_baseline(root: Path) -> None:
    """Run the full test suite once, so `no-baseline` gamma runs are safe."""
    argv = suite_baseline_argv()
    print(f"$ {shlex.join(argv)}")
    proc = run(argv, root, capture=False)
    if proc.returncode != 0:
        raise GateError(f"full test suite failed with status {proc.returncode}")


def gamma_argv(
    package: str,
    files: list[Path],
    gamma_args: tuple[str, ...],
    *,
    jobs: int,
    profile: str | None,
    incremental: bool,
    artifact_dir: Path,
    shard_index: int | None = None,
    shard_count: int | None = None,
    cache_dir: Path | None = None,
    update_hints: bool = False,
    mutants: Iterable[str] | None = None,
    test_args: Iterable[str] | None = None,
    incremental_no: bool = False,
) -> list[str]:
    """Build one `cargo-gamma run` argv for a (package, gamma_args) group.

    With `shard_index`/`shard_count` set this is one shard of a sharded
    group; `cache_dir` must then be distinct per shard, or the shards
    would share gamma's synced workspace. `mutants`/`test_args` build
    a reviewer replay: one `--mutant` per id, then `--` and the
    `--exact` killer names.
    """
    argv = ["cargo-gamma", "run", "-p", package]
    for file in files:
        argv.extend(["--file", str(file)])
    argv.extend(gamma_args)
    argv.extend(["-j", str(jobs), "--artifact-dir", str(artifact_dir)])
    if shard_index is not None and shard_count is not None:
        argv.extend(["--shard-count", str(shard_count), "--shard-index", str(shard_index)])
    if cache_dir is not None:
        argv.extend(["--cache-dir", str(cache_dir)])
    if profile:
        argv.extend(["--profile", profile])
    if incremental:
        argv.extend(["--incremental", "build"])
    if incremental_no:
        argv.extend(["--incremental", "no"])
    if update_hints:
        argv.append("--update-hints")
    if mutants:
        for mutant_id in mutants:
            argv.extend(["--mutant", mutant_id])
    if test_args:
        argv.append("--")
        argv.extend(test_args)
    return argv


def gamma_env(profile: str | None) -> dict[str, str] | None:
    """Environment for a gamma invocation, or None to inherit as-is."""
    if profile == "dev":
        return {**os.environ, "CARGO_PROFILE_DEV_DEBUG": "0"}
    return None


def merge_argv(group_dir: Path, shard_dirs: list[Path]) -> list[str]:
    """Build the `cargo-gamma merge` argv combining one group's shards."""
    return [
        "cargo-gamma",
        "merge",
        "--json-report",
        str(group_dir / "gamma-report.json"),
        "--html-report",
        str(group_dir / "gamma-report.html"),
        *[str(shard_dir / "gamma-report.json") for shard_dir in shard_dirs],
    ]


def prune_group_caches(dirs: Iterable[Path]) -> None:
    """Delete per-shard cache/xdg dirs, tolerating absent dirs.

    Only the dirs passed in are removed (never a ``cache-*`` glob, so a
    stale dir from a run with a different shard count is untouched).
    A cleanup failure warns and continues: a successful merge's exit
    status must not be masked by a cleanup failure.
    """
    removed = 0
    for directory in dirs:
        if not directory.is_dir():
            continue
        try:
            shutil.rmtree(directory)
        except OSError as err:
            print(f"warning: could not prune {directory}: {err}", file=sys.stderr)
            continue
        removed += 1
    if removed:
        print(f"pruned {removed} per-shard cache/xdg dir(s)")


def run_group_sharded(
    args: argparse.Namespace, root: Path, index: int, package: str, gamma_args: tuple[str, ...], files: list[Path]
) -> int:
    """Run one group as `args.shards` concurrent shards, then merge them.

    Returns 0 if every shard and the merge succeeded, 1 if any shard
    failed, 2 on a missing executable. Shard output is captured and
    echoed only on failure, so concurrent shards do not interleave.
    """
    group_dir = args.output / f"group-{index:02d}"
    shard_dirs = [group_dir / f"shard-{shard}" for shard in range(args.shards)]
    cache_dirs = [group_dir / f"cache-{shard}" for shard in range(args.shards)]
    # Gamma's per-workspace lock lives under the user cache directory
    # and applies even with --cache-dir set, so each shard also gets a
    # distinct XDG_CACHE_HOME (its lock domain), or all but one shard
    # fail with "another `cargo gamma` run is already using ...".
    xdg_dirs = [group_dir / f"xdg-{shard}" for shard in range(args.shards)]

    def run_shard(shard: int) -> tuple[int, subprocess.CompletedProcess[str]]:
        argv = gamma_argv(
            package,
            files,
            gamma_args,
            jobs=args.jobs,
            profile=getattr(args, "profile", None),
            incremental=args.incremental,
            artifact_dir=shard_dirs[shard],
            shard_index=shard,
            shard_count=args.shards,
            cache_dir=cache_dirs[shard],
            update_hints=bool(getattr(args, "executor", False)),
        )
        print(f"$ {shlex.join(argv)}")
        env = {**os.environ, "XDG_CACHE_HOME": str(xdg_dirs[shard])}
        if getattr(args, "profile", None) == "dev":
            env["CARGO_PROFILE_DEV_DEBUG"] = "0"
        return shard, run(argv, root, env=env)

    try:
        with ThreadPoolExecutor(max_workers=args.shards) as pool:
            results = sorted(pool.map(run_shard, range(args.shards)), key=lambda item: item[0])
    except GateError as err:
        print(f"error: {err}", file=sys.stderr)
        return 2

    failures = 0
    for shard, proc in results:
        if proc.returncode != 0:
            print(
                f"error: cargo-gamma group {index:02d} shard {shard} exited "
                f"with status {proc.returncode} (see {shard_dirs[shard]})",
                file=sys.stderr,
            )
            if proc.stdout:
                print(proc.stdout, file=sys.stderr, end="")
            if proc.stderr:
                print(proc.stderr, file=sys.stderr, end="")
            failures += 1
    if failures:
        return 1
    # A shard assigned no mutants exits 0 and writes no report, so it
    # must not be handed to merge (which fails on the missing file).
    reported = [d for d in shard_dirs if (d / "gamma-report.json").is_file()]
    if not reported:
        print(f"error: cargo-gamma group {index:02d} shards produced no report", file=sys.stderr)
        return 1
    argv = merge_argv(group_dir, reported)
    print(f"$ {shlex.join(argv)}")
    try:
        proc = run(argv, root, capture=False)
    except GateError as err:
        print(f"error: {err}", file=sys.stderr)
        return 2
    if proc.returncode != 0:
        print(f"error: cargo-gamma merge for group {index:02d} exited with status {proc.returncode}", file=sys.stderr)
        return 1
    # Prune only on a successful merge that actually produced the merged
    # report: the ThreadPoolExecutor has exited and the merge has read
    # the shard reports, so the caches hold no verdict data any more.
    # A zero exit without a report keeps the caches for diagnosis.
    if args.prune_caches and (group_dir / "gamma-report.json").is_file():
        prune_group_caches([*cache_dirs, *xdg_dirs])
    if getattr(args, "executor", False) and (group_dir / "gamma-report.json").is_file():
        manifest = build_manifest(root, package, gamma_args, files, group_dir / "gamma-report.json")
        manifest_path = manifest_path_for(args.output, index)
        manifest_path.write_text(json.dumps(manifest, indent=1, sort_keys=True) + "\n", encoding="utf-8")
        print(f"executor manifest: {manifest_path}")
    return 0


def tally_report(path: Path) -> dict[str, int]:
    """Tally mutant statuses in one `gamma-report.json`.

    Raises GateError when the report is missing, unparseable, or not in
    the expected `files -> mutants` shape, and UnknownStatus when a
    mutant carries a status spelling this gate does not map.
    """
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except FileNotFoundError as err:
        raise GateError(f"missing gamma report `{path}`") from err
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as err:
        raise GateError(f"cannot read gamma report `{path}`: {err}") from err
    files = data.get("files") if isinstance(data, dict) else None
    if not isinstance(files, dict):
        raise GateError(f"gamma report `{path}` has no `files` mapping")
    counts: dict[str, int] = {}
    for file_entry in files.values():
        mutants = file_entry.get("mutants") if isinstance(file_entry, dict) else None
        if not isinstance(mutants, list):
            raise GateError(f"gamma report `{path}` has a file entry without a `mutants` list")
        for mutant in mutants:
            status = mutant.get("status") if isinstance(mutant, dict) else None
            if status not in KNOWN_STATUSES:
                raise UnknownStatus(f"gamma report `{path}`: unknown mutant status {status!r}")
            counts[status] = counts.get(status, 0) + 1
    return counts


def aggregate_score(counts: dict[str, int]) -> float | None:
    """The assertion-killed score, or None when no mutant bears a score."""
    denominator = sum(counts.get(status, 0) for status in DENOMINATOR_STATUSES)
    if denominator == 0:
        return None
    return 100.0 * counts.get("Killed", 0) / denominator


def check_reports(paths: list[Path], min_score: float) -> int:
    """Check the aggregate score of this invocation's group reports.

    Returns 0 on pass (including a denominator of 0: only excluded
    mutants), 1 when the score is below `min_score` or a report carries
    an unknown status, and 2 when a report is missing or unparseable.
    """
    totals: dict[str, int] = {}
    try:
        for path in paths:
            for status, count in tally_report(path).items():
                totals[status] = totals.get(status, 0) + count
    except UnknownStatus as err:
        print(f"error: {err}", file=sys.stderr)
        return 1
    except GateError as err:
        print(f"error: {err}", file=sys.stderr)
        return 2
    order = ("Killed", "Survived", "Timeout", "OutOfMemory", "NoCoverage", "RuntimeError", "CompileError", "Ignored", "Flaky", "Pending", "NotBuilt", "Unviable", "Uncovered")
    tally = ", ".join(f"{status}={totals[status]}" for status in order if totals.get(status))
    print(f"mutation score tally: {tally or 'no mutants'}")
    score = aggregate_score(totals)
    if score is None:
        print("warning: no score-bearing mutants; score check passes vacuously")
        return 0
    print(f"mutation score: {score:.1f}% (min-score {min_score:g}%)")
    if score < min_score:
        print(f"error: mutation score {score:.1f}% is below the minimum {min_score:g}%", file=sys.stderr)
        return 1
    return 0


def file_sha256(root: Path, path: Path) -> str:
    """Hex sha256 of one mutated file, for manifest fingerprints."""
    return hashlib.sha256((root / path).read_bytes()).hexdigest()


def report_mutants(report_path: Path) -> dict[str, dict[str, object]]:
    """Return `{id: {"status": ..., "killedBy": [...]}}` from a gamma report."""
    try:
        data = json.loads(report_path.read_text(encoding="utf-8"))
    except FileNotFoundError as err:
        raise GateError(f"missing gamma report `{report_path}`") from err
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as err:
        raise GateError(f"cannot read gamma report `{report_path}`: {err}") from err
    files = data.get("files") if isinstance(data, dict) else None
    if not isinstance(files, dict):
        raise GateError(f"gamma report `{report_path}` has no `files` mapping")
    mutants: dict[str, dict[str, object]] = {}
    for file_entry in files.values():
        entries = file_entry.get("mutants") if isinstance(file_entry, dict) else None
        if not isinstance(entries, list):
            raise GateError(f"gamma report `{report_path}` has a file entry without a `mutants` list")
        for mutant in entries:
            if not isinstance(mutant, dict) or not isinstance(mutant.get("id"), str):
                raise GateError(f"gamma report `{report_path}` has a mutant without an id")
            killed_by = mutant.get("killedBy") or []
            if not isinstance(killed_by, list) or not all(isinstance(item, str) for item in killed_by):
                raise GateError(f"gamma report `{report_path}`: mutant {mutant['id']} has a malformed killedBy")
            mutants[mutant["id"]] = {"status": mutant.get("status"), "killedBy": list(killed_by)}
    return mutants


def build_manifest(
    root: Path, package: str, gamma_args: tuple[str, ...], files: list[Path], report_path: Path
) -> dict[str, object]:
    """Build an executor manifest from a completed gamma report."""
    versions = tool_versions(root)
    return {
        "version": 1,
        "package": package,
        "gamma_args": list(gamma_args),
        "files": {str(path): file_sha256(root, path) for path in files},
        "gamma_version": versions.get("gamma"),
        "toolchain": versions.get("rustc"),
        "hints_sha256": hints_sha256(root),
        "mutants": [
            {
                "id": mutant_id,
                "status": info["status"],
                "class": verdict_class(info["status"]),
                "killedBy": info["killedBy"],
            }
            for mutant_id, info in sorted(report_mutants(report_path).items())
        ],
    }


def manifest_path_for(output: Path, index: int) -> Path:
    """Path of group `index`'s executor manifest under `output`."""
    return output / f"group-{index:02d}" / "executor-manifest.json"


def load_manifest(path: Path) -> dict[str, object]:
    """Load an executor manifest, raising GateError when unusable."""
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except FileNotFoundError as err:
        raise GateError(f"missing executor manifest `{path}`") from err
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as err:
        raise GateError(f"cannot read executor manifest `{path}`: {err}") from err
    if not isinstance(data, dict) or data.get("version") != 1:
        raise GateError(f"executor manifest `{path}` has an unsupported version")
    if not isinstance(data.get("mutants"), list) or not isinstance(data.get("files"), dict):
        raise GateError(f"executor manifest `{path}` is malformed")
    return data


def manifest_matches(
    root: Path, manifest: dict[str, object], package: str, gamma_args: tuple[str, ...], files: list[Path]
) -> bool:
    """True when the manifest was recorded for exactly this unit and sources."""
    if manifest.get("package") != package or manifest.get("gamma_args") != list(gamma_args):
        return False
    if not versions_match(root, manifest):
        return False
    recorded = manifest.get("files")
    if not isinstance(recorded, dict):
        return False
    return all(recorded.get(str(path)) == file_sha256(root, path) for path in files)


def population_ids(root: Path, package: str, files: list[Path]) -> set[str]:
    """Independently regenerate the mutant id set for one group (no builds)."""
    argv = ["cargo-gamma", "list", "mutants", "--json-report"]
    with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as handle:
        report = Path(handle.name)
    try:
        argv.append(str(report))
        argv.extend(["-p", package])
        for file in files:
            argv.extend(["--file", str(file)])
        proc = run(argv, root)
        if proc.returncode != 0:
            raise GateError(f"`cargo-gamma list mutants` failed:\n{proc.stderr.strip()}")
        return set(report_mutants(report))
    finally:
        report.unlink(missing_ok=True)


def control_argv(package: str, killers: list[str], *, test_workspace: bool = False) -> list[str]:
    """Unmutated nextest run of exactly the named killers.

    Package-wide by default (`-p package`); workspace-wide with
    `test_workspace`. No `--no-tests` allowance: an absent killer must
    fail the control, not pass vacuously.
    """
    filter_expr = " | ".join(f"test({killer})" for killer in killers)
    argv = ["cargo", "nextest", "run"]
    if test_workspace:
        argv.append("--workspace")
    else:
        argv.extend(["-p", package])
    argv.extend(["--status-level", "fail", "--show-progress", "none", "-E", filter_expr])
    return argv


def run_control(root: Path, package: str, killers: list[str], *, test_workspace: bool = False) -> None:
    """Run the named killers unmutated; GateError when any fails or is absent."""
    argv = control_argv(package, killers, test_workspace=test_workspace)
    print(f"$ {shlex.join(argv)}")
    proc = run(argv, root, capture=False)
    if proc.returncode != 0:
        raise GateError(f"named-killer control failed with status {proc.returncode}")


def replay_argv(
    package: str, files: list[Path], gamma_args: tuple[str, ...], mutant_ids: list[str],
    killers: list[str], *, jobs: int, profile: str | None, artifact_dir: Path,
    incremental: str = "no", test_workspace: bool = False,
) -> list[str]:
    """Gamma argv replaying every manifest mutant with only its named killers.

    `incremental` is `"no"` (default; no hint or unviability adoption) or
    `"build"` (hinted replay A/B). `test_workspace` lets every workspace
    package's tests decide the verdict instead of the mutant's package.
    """
    args = list(gamma_args)
    if test_workspace:
        args.append("--test-workspace")
    return gamma_argv(
        package, files, tuple(args), jobs=jobs, profile=profile,
        incremental=incremental == "build",
        artifact_dir=artifact_dir, mutants=mutant_ids,
        test_args=["--exact", *killers], incremental_no=incremental == "no",
    )


def compare_replay(manifest: dict[str, object], replay_report: Path) -> str | None:
    """None when the replay reproduces every manifest verdict, else a reason."""
    recorded = manifest.get("mutants")
    if not isinstance(recorded, list):
        return "manifest mutants list is malformed"
    replayed = report_mutants(replay_report)
    # Only denominator-status mutants are replayed: excluded verdicts
    # (Ignored suppressions, CompileError) are build/suppression
    # determined and unselectable via `--mutant`.
    replayable = [
        entry for entry in recorded if entry.get("status") in DENOMINATOR_STATUSES
    ]
    if set(replayed) != {entry.get("id") for entry in replayable}:
        return "replay population differs from the manifest"
    for entry in replayable:
        mutant_id = entry.get("id")
        if not isinstance(mutant_id, str):
            return "manifest has a mutant without an id"
        if replayed[mutant_id]["status"] != entry.get("status"):
            return f"mutant {mutant_id}: manifest {entry.get('status')} vs replay {replayed[mutant_id]['status']}"
        # A kill the executor recorded with a named killer must be killed
        # by some named killer in the replay; an executor kill recorded
        # with no killedBy (gamma's whole-binary fallback stage publishes
        # no killing test) only needs its status reproduced.
        if entry.get("status") == "Killed" and entry.get("killedBy") and not replayed[mutant_id]["killedBy"]:
            return f"mutant {mutant_id}: replay killed with no named killer"
    return None


def assemble_strict_report(artifact_dir: Path) -> None:
    """Combine strict sub-reports into `artifact_dir/gamma-report.json`.

    The score check reads that path; strict replays write only
    `strict-XX/gamma-report.json` files.
    """
    merged: dict[str, dict[str, object]] = {}
    plan_index = 0
    while (subdir := artifact_dir / f"strict-{plan_index:02d}" / "gamma-report.json").is_file():
        for file_name, file_entry in json.loads(subdir.read_text(encoding="utf-8")).get("files", {}).items():
            merged.setdefault(file_name, {"mutants": []})["mutants"].extend(file_entry.get("mutants", []))
        plan_index += 1
    (artifact_dir / "gamma-report.json").write_text(
        json.dumps({"files": merged}, indent=1, sort_keys=True) + "\n", encoding="utf-8"
    )


def reviewer_verdict(
    root: Path, package: str, gamma_args: tuple[str, ...], files: list[Path],
    killers: list[str], *, mode: str,
) -> dict[str, object]:
    """Evidence a successful replay writes as `reviewer-verdict.json`."""
    versions = tool_versions(root)
    return {
        "package": package,
        "gamma_args": list(gamma_args),
        "files": [str(path) for path in files],
        "killers": list(killers),
        "control": "passed",
        "replay": mode,
        "gamma_version": versions.get("gamma"),
        "toolchain": versions.get("rustc"),
        "hints_sha256": hints_sha256(root),
    }


def _run_gamma_replay(
    args: argparse.Namespace, root: Path, index: int, package: str,
    gamma_args: tuple[str, ...], files: list[Path], mutant_ids: list[str],
    killers: list[str], artifact_dir: Path,
) -> tuple[int, str | None]:
    """One replay invocation; (0, None) ok, (1, err) gamma exit, (2, err) exe."""
    argv = replay_argv(
        package, files, gamma_args, mutant_ids, killers, jobs=args.jobs,
        profile=getattr(args, "profile", None), artifact_dir=artifact_dir,
        incremental=getattr(args, "reviewer_incremental", "no"),
        test_workspace=bool(getattr(args, "reviewer_test_workspace", False)),
    )
    print(f"$ {shlex.join(argv)}")
    try:
        proc = run(argv, root, capture=False, env=gamma_env(getattr(args, "profile", None)))
    except GateError as err:
        print(f"error: {err}", file=sys.stderr)
        return 2, str(err)
    if proc.returncode != 0:
        print(
            f"error: reviewer replay group {index:02d} exited with status "
            f"{proc.returncode} (see {artifact_dir})",
            file=sys.stderr,
        )
        return 1, "gamma replay failed"
    return 0, None


def _run_strict_replay(
    args: argparse.Namespace, root: Path, index: int, package: str,
    gamma_args: tuple[str, ...], files: list[Path], recorded: list[dict[str, object]],
    killers: list[str], artifact_dir: Path,
) -> tuple[int, str | None]:
    """Strict replay: one invocation per unique killer, plus survivors.

    Returns (0, None) when every claimed kill is reproduced by its own
    recorded killer and every survivor stays survived against all
    killers; (3, reason) on an attribution disagreement (caller falls
    back to a full run); (1, ...) on a gamma failure; (2, ...) on a
    missing executable.
    """
    by_killer: dict[str, list[str]] = {}
    for entry in recorded:
        if entry.get("status") not in DENOMINATOR_STATUSES:
            continue  # excluded verdicts are unselectable via `--mutant`
        if entry.get("status") == "Killed":
            if not entry.get("killedBy"):
                return 3, f"mutant {entry.get('id')}: unattributed kill cannot be strictly replayed"
            for killer in entry["killedBy"]:
                by_killer.setdefault(killer, []).append(entry["id"])
    survivor_ids = [
        entry["id"]
        for entry in recorded
        if entry.get("status") in DENOMINATOR_STATUSES and entry.get("status") != "Killed"
    ]
    plan: list[tuple[list[str], list[str]]] = [
        (mutant_ids, [killer]) for killer, mutant_ids in sorted(by_killer.items())
    ]
    if survivor_ids:
        plan.append((survivor_ids, killers))
    for plan_index, (mutant_ids, exact_killers) in enumerate(plan):
        status, err = _run_gamma_replay(
            args, root, index, package, gamma_args, files, mutant_ids,
            exact_killers, artifact_dir / f"strict-{plan_index:02d}",
        )
        if status != 0:
            return status, err
    try:
        replayed: dict[str, dict[str, object]] = {}
        for plan_index in range(len(plan)):
            replayed.update(report_mutants(artifact_dir / f"strict-{plan_index:02d}" / "gamma-report.json"))
    except GateError as err:
        print(f"reviewer group {index:02d}: {err}", file=sys.stderr)
        return 2, str(err)
    for entry in recorded:
        if entry.get("status") not in DENOMINATOR_STATUSES:
            continue  # excluded verdicts are unselectable via `--mutant`
        mutant_id = entry.get("id")
        if mutant_id not in replayed:
            return 3, f"mutant {mutant_id}: missing from strict replay"
        if replayed[mutant_id]["status"] != entry.get("status"):
            return 3, f"mutant {mutant_id}: manifest {entry.get('status')} vs strict replay {replayed[mutant_id]['status']}"
        if entry.get("status") == "Killed" and not set(entry.get("killedBy") or []) <= set(
            replayed[mutant_id].get("killedBy") or []
        ):
            return 3, f"mutant {mutant_id}: replay killed by {replayed[mutant_id].get('killedBy')}, manifest named {entry.get('killedBy')}"
    return 0, None


def run_replay(
    args: argparse.Namespace, root: Path, index: int, package: str,
    gamma_args: tuple[str, ...], files: list[Path], manifest: dict[str, object],
) -> int:
    """Verify one unit's manifest by replaying its named killers.

    Returns 0 when the replay reproduces every manifest verdict, 1
    when the replay run or control fails, 2 on a missing executable,
    and 3 when a replay disagreement survives one retry (the caller
    then falls back to a full run for the unit).
    """
    recorded = manifest.get("mutants")
    if not isinstance(recorded, list):
        print(f"reviewer group {index:02d}: malformed manifest", file=sys.stderr)
        return 1
    # Excluded-status mutants (Ignored, CompileError) are unselectable
    # via `--mutant`; only denominator-status mutants are replayed.
    replayable = [entry for entry in recorded if entry.get("status") in DENOMINATOR_STATUSES]
    killers = sorted({killer for entry in replayable for killer in (entry.get("killedBy") or [])})
    mutant_ids = [entry["id"] for entry in replayable if isinstance(entry.get("id"), str)]
    if len(mutant_ids) != len(replayable) or not killers:
        print(f"reviewer group {index:02d}: manifest has no replayable kills", file=sys.stderr)
        return 1
    try:
        run_control(
            root, package, killers,
            test_workspace=bool(getattr(args, "reviewer_test_workspace", False)),
        )
    except GateError as err:
        print(f"reviewer group {index:02d}: {err}", file=sys.stderr)
        return 1
    artifact_dir = args.output / f"group-{index:02d}"
    if getattr(args, "reviewer_strict", False):
        status, reason = _run_strict_replay(
            args, root, index, package, gamma_args, files, recorded, killers, artifact_dir
        )
        if status == 3:
            print(f"reviewer group {index:02d}: strict discrepancy — {reason}; retrying", file=sys.stderr)
            status, reason = _run_strict_replay(
                args, root, index, package, gamma_args, files, recorded, killers, artifact_dir
            )
            if status == 3:
                print(f"reviewer group {index:02d}: strict discrepancy — {reason}; full run", file=sys.stderr)
                return 3
            if status != 0:
                return status
        elif status != 0:
            return status
        mode = "strict"
    else:
        reason: str | None = None
        for attempt in range(2):
            status, err = _run_gamma_replay(
                args, root, index, package, gamma_args, files, mutant_ids, killers, artifact_dir
            )
            if status != 0:
                return status
            try:
                reason = compare_replay(manifest, artifact_dir / "gamma-report.json")
            except GateError as err:
                print(f"reviewer group {index:02d}: {err}", file=sys.stderr)
                return 2
            if reason is None:
                break
            print(f"reviewer group {index:02d}: discrepancy — {reason}; retrying", file=sys.stderr)
        if reason:
            print(f"reviewer group {index:02d}: discrepancy — {reason}; full run", file=sys.stderr)
            return 3
        mode = "replay"
    if mode == "strict":
        assemble_strict_report(artifact_dir)
    (artifact_dir / "reviewer-verdict.json").write_text(
        json.dumps(reviewer_verdict(root, package, gamma_args, files, killers, mode=mode), indent=1, sort_keys=True) + "\n",
        encoding="utf-8",
    )
    print(f"reviewer group {index:02d}: replay reproduces the manifest")
    return 0


def run_gate(
    args: argparse.Namespace, root: Path, mappings: list[Mapping]
) -> int:
    """Run one cargo-gamma invocation per unit.

    Units are (package, gamma_args) groups by default, or one batch per
    package with the union oracle when `--batch` is set.
    """
    if getattr(args, "batch", False):
        units = batch_groups(mappings)
    else:
        groups: dict[tuple[str, tuple[str, ...]], list[Mapping]] = {}
        for mapping in mappings:
            groups.setdefault((mapping.package, mapping.gamma_args), []).append(mapping)
        units = [
            (package, gamma_args, sorted(mapping.path for mapping in group))
            for (package, gamma_args), group in sorted(groups.items())
        ]
    executor = bool(getattr(args, "executor", False))
    reviewer = bool(getattr(args, "reviewer", False))
    if (executor or reviewer) and args.profile is None:
        args.profile = "dev"

    # Reviewer replay preflight: a unit is replayable only with a fresh
    # manifest, a matching population, and at least one named killer.
    replayable: dict[int, dict[str, object]] = {}
    if reviewer and not args.dry_run and args.shards == 1:
        executor_output = getattr(args, "executor_output", None) or args.output
        for index, (package, gamma_args, files) in enumerate(units):
            try:
                manifest = load_manifest(manifest_path_for(executor_output, index))
                if not manifest_matches(root, manifest, package, gamma_args, files):
                    print(f"reviewer group {index:02d}: manifest fingerprint mismatch; full run")
                    continue
                recorded = manifest.get("mutants")
                if not isinstance(recorded, list) or not recorded:
                    print(f"reviewer group {index:02d}: empty manifest; full run")
                    continue
                if {entry.get("id") for entry in recorded} != population_ids(root, package, files):
                    print(f"reviewer group {index:02d}: population differs from manifest; full run")
                    continue
                killers = sorted({killer for entry in recorded for killer in (entry.get("killedBy") or [])})
                if not killers:
                    print(f"reviewer group {index:02d}: no named killers; full run")
                    continue
            except GateError as err:
                print(f"reviewer group {index:02d}: {err}; full run")
                continue
            replayable[index] = manifest
            print(f"reviewer group {index:02d}: replaying {len(recorded)} mutants against {len(killers)} named killers")

    if args.dry_run:
        print(f"# suite baseline would run first: $ {shlex.join(suite_baseline_argv())}")
    elif mappings and (not reviewer or len(replayable) < len(units)):
        # A reviewer group that cannot replay falls back to a full run,
        # which still needs the suite baseline gamma.toml's no-baseline
        # relies on. Purely replayable reviewers skip it (control instead).
        try:
            suite_baseline(root)
        except GateError as err:
            print(f"error: {err}", file=sys.stderr)
            return 2

    failures = 0
    report_paths: list[Path] = []
    for index, (package, gamma_args, files) in enumerate(units):
        if index in replayable:
            status = run_replay(args, root, index, package, gamma_args, files, replayable[index])
            if status == 2:
                return 2
            if status == 0:
                report_paths.append(args.output / f"group-{index:02d}" / "gamma-report.json")
                continue
            if status == 3:
                print(f"reviewer group {index:02d}: replay failed after retry; full run")
                # The preflight counted this unit as replayable, so the
                # suite baseline was skipped; run it before the fallback.
                try:
                    suite_baseline(root)
                except GateError as err:
                    print(f"error: {err}", file=sys.stderr)
                    return 2
                # Fall through to a full run for this unit below.
            else:
                failures += 1
                continue
        if args.shards > 1:
            if args.dry_run:
                for shard in range(args.shards):
                    argv = gamma_argv(
                        package,
                        files,
                        gamma_args,
                        jobs=args.jobs,
                        profile=args.profile,
                        incremental=args.incremental,
                        artifact_dir=args.output / f"group-{index:02d}" / f"shard-{shard}",
                        shard_index=shard,
                        shard_count=args.shards,
                        cache_dir=args.output / f"group-{index:02d}" / f"cache-{shard}",
                    )
                    print(f"$ {shlex.join(argv)}")
                # Preview only: list every shard dir. The real path
                # merges only shard dirs that actually wrote a report
                # (empty shards write none); dry-run cannot know which.
                print(f"$ {shlex.join(merge_argv(args.output / f'group-{index:02d}', [args.output / f'group-{index:02d}' / f'shard-{shard}' for shard in range(args.shards)]))}")
            else:
                status = run_group_sharded(args, root, index, package, gamma_args, files)
                if status == 2:
                    return 2
                failures += status
                if status == 0:
                    report_paths.append(args.output / f"group-{index:02d}" / "gamma-report.json")
            continue
        artifact_dir = args.output / f"group-{index:02d}"
        argv = gamma_argv(
            package,
            files,
            gamma_args,
            jobs=args.jobs,
            profile=args.profile,
            incremental=args.incremental,
            artifact_dir=artifact_dir,
            update_hints=executor,
        )
        print(f"$ {shlex.join(argv)}")
        if args.dry_run:
            continue
        try:
            proc = run(argv, root, capture=False, env=gamma_env(args.profile))
        except GateError as err:
            print(f"error: {err}", file=sys.stderr)
            return 2
        if proc.returncode != 0:
            print(
                f"error: cargo-gamma group {index:02d} exited with status "
                f"{proc.returncode} (see {artifact_dir})",
                file=sys.stderr,
            )
            failures += 1
        else:
            report_paths.append(artifact_dir / "gamma-report.json")
            if executor:
                manifest = build_manifest(root, package, gamma_args, files, artifact_dir / "gamma-report.json")
                manifest_path = manifest_path_for(args.output, index)
                manifest_path.write_text(json.dumps(manifest, indent=1, sort_keys=True) + "\n", encoding="utf-8")
                print(f"executor manifest: {manifest_path}")

    if args.dry_run:
        print(f"dry run: {len(units)} group(s)")
        return 0
    if failures:
        print(f"error: {failures} group(s) failed", file=sys.stderr)
        return 1
    status = check_reports(report_paths, args.min_score)
    if status != 0:
        # Preserve check_reports' distinction: 1 = score/unknown-status
        # failure, 2 = missing/unparseable report (environment error).
        return status
    print("mutation gate clean")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Validate and run cargo-gamma from per-file `// mutants:` comments."
    )
    parser.add_argument("files", nargs="*", help="source files to use")
    parser.add_argument(
        "--root",
        default=None,
        help="repository root (default: the tool's parent's parent)",
    )
    parser.add_argument(
        "--changed",
        nargs="?",
        const="master",
        default=None,
        metavar="BASE",
        help="use source files changed since BASE (default: master)",
    )
    parser.add_argument(
        "--all",
        action="store_true",
        help="use every source file that cargo-gamma would mutate",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="validate comments only (the default)",
    )
    parser.add_argument(
        "--run",
        action="store_true",
        help="run cargo-gamma after validating the comments",
    )
    parser.add_argument(
        "--jobs",
        type=int,
        default=4,
        help="cargo-gamma jobs per shard (default: 4)",
    )
    parser.add_argument(
        "--shards",
        type=int,
        default=1,
        help="run each group's mutants as this many concurrent shards "
        "with distinct --cache-dir, then merge (default: 1)",
    )
    parser.add_argument(
        "--prune-caches",
        action=argparse.BooleanOptionalAction,
        default=True,
        help="delete per-shard cache-*/xdg-* dirs after a successful "
        "merge (default: on). Use --no-prune-caches to keep them, "
        "e.g. to promote hints with `cargo gamma hints --cache-dir`.",
    )
    parser.add_argument(
        "--profile",
        default=None,
        help="cargo profile passed to cargo-gamma",
    )
    parser.add_argument(
        "--incremental",
        action=argparse.BooleanOptionalAction,
        default=True,
        help="pass `--incremental build` to cargo-gamma for the mutation "
        "runs (default: on; use --no-incremental for a cold run). "
        "`gamma.toml` sets the same policy.",
    )
    parser.add_argument(
        "--no-target-validation",
        action="store_true",
        help="skip `cargo metadata` target validation (syntax check only)",
    )
    parser.add_argument(
        "--allow-missing",
        action="store_true",
        help="warn, instead of failing, on files without a comment",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="print the cargo-gamma commands without running them",
    )
    parser.add_argument(
        "--output",
        default="mutants.out.gate",
        help="directory for per-group cargo-gamma artifact dirs "
        "(default: mutants.out.gate)",
    )
    parser.add_argument(
        "--min-score",
        type=float,
        default=MIN_SCORE,
        help="aggregate mutation score the gate requires "
        f"(default: {MIN_SCORE:g})",
    )
    parser.add_argument(
        "--executor",
        action="store_true",
        help="full search plus --update-hints and an executor manifest "
        "per group (implies --run)",
    )
    parser.add_argument(
        "--reviewer",
        action="store_true",
        help="verify the executor manifest by replaying named killers "
        "instead of a full search (implies --run)",
    )
    parser.add_argument(
        "--executor-output",
        default=None,
        help="directory holding the executor's group-XX/executor-manifest.json "
        "(default: --output)",
    )
    parser.add_argument(
        "--batch",
        action="store_true",
        help="one gamma run per package with the union oracle instead of "
        "one per (package, gamma_args) group; verdicts are recorded "
        "against the union oracle",
    )
    parser.add_argument(
        "--reviewer-incremental",
        choices=("no", "build"),
        default="no",
        help="incremental policy for reviewer replays (default: no; "
        "build enables hint/unviability adoption, A/B only)",
    )
    parser.add_argument(
        "--reviewer-strict",
        action="store_true",
        help="strict reviewer replay: one invocation per unique killer "
        "(plus one for survivors), comparing killer attribution",
    )
    parser.add_argument(
        "--reviewer-test-workspace",
        action="store_true",
        help="reviewer replay and control over the whole workspace "
        "instead of the mutant's package (cross-package oracles)",
    )
    args = parser.parse_args(argv)

    if args.executor and args.reviewer:
        parser.error("--executor and --reviewer are mutually exclusive")
    if args.check and (args.run or args.executor or args.reviewer):
        parser.error("--check is mutually exclusive with --run/--executor/--reviewer")
    if args.executor or args.reviewer:
        args.run = True
    if args.jobs < 1:
        parser.error("--jobs must be at least 1")
    if args.shards < 1:
        parser.error("--shards must be at least 1")
    if not 0.0 <= args.min_score <= 100.0:
        parser.error("--min-score must be between 0 and 100")
    if sum(bool(value) for value in (args.files, args.changed is not None, args.all)) > 1:
        parser.error("choose one of: files, --changed, --all")

    root = (
        Path(args.root)
        if args.root is not None
        else Path(__file__).resolve().parent.parent
    )
    root = root.resolve()
    if not root.is_dir():
        print(f"error: repository root '{root}' is not a directory", file=sys.stderr)
        return 2
    args.output = (root / args.output).resolve()
    if getattr(args, "executor_output", None) is not None:
        args.executor_output = (root / args.executor_output).resolve()

    try:
        selected, mutated = select_files(args, root)
        mappings, errors, unmigrated = collect_mappings(
            args, root, selected, mutated
        )
    except GateError as err:
        print(f"error: {err}", file=sys.stderr)
        return 2

    if errors:
        print(f"error: {errors} comment validation failure(s)", file=sys.stderr)
    if unmigrated:
        print(
            f"unmigrated: {unmigrated} file(s) still use the cargo-mutants form",
            file=sys.stderr,
        )
    if errors or unmigrated:
        return 1
    if not args.run:
        print(f"checked {len(mappings)} mapping(s)")
        return 0
    if not mappings:
        print("nothing to run")
        return 0
    return run_gate(args, root, mappings)


if __name__ == "__main__":
    raise SystemExit(main())
