#!/usr/bin/env python3
"""Unit tests for tools/mutants_gate.py (stdlib only, no nix wiring)."""

import contextlib
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import mutants_gate


def fake_proc(returncode, stdout="", stderr=""):
    return SimpleNamespace(returncode=returncode, stdout=stdout, stderr=stderr)


def write_source(root: Path, rel: str, content: str) -> Path:
    path = root / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")
    return Path(rel)


def parse_payload(root: Path, payload: str, package: str = "fdshell"):
    write_source(root, "src/lib.rs", f"// mutants: {payload}\n")
    return mutants_gate.parse_comment(Path("src/lib.rs"), root, package)


class ParseCommentTests(unittest.TestCase):
    def test_lib_only(self):
        with tempfile.TemporaryDirectory() as tmp:
            mapping = parse_payload(Path(tmp), "--test-lib")
        self.assertTrue(mapping.test_lib)
        self.assertEqual(mapping.include_tests, ())
        self.assertEqual(mapping.gamma_args, ("--test-lib",))

    def test_mixed_preserves_order(self):
        with tempfile.TemporaryDirectory() as tmp:
            mapping = parse_payload(
                Path(tmp), "--include-test fdshell --include-test repl"
            )
        self.assertFalse(mapping.test_lib)
        self.assertEqual(mapping.include_tests, ("fdshell", "repl"))
        self.assertEqual(
            mapping.gamma_args,
            ("--include-test", "fdshell", "--include-test", "repl"),
        )

    def test_test_only(self):
        with tempfile.TemporaryDirectory() as tmp:
            mapping = parse_payload(Path(tmp), "--include-test timerfd")
        self.assertEqual(mapping.include_tests, ("timerfd",))
        self.assertEqual(mapping.gamma_args, ("--include-test", "timerfd"))

    def test_missing_annotation(self):
        with tempfile.TemporaryDirectory() as tmp:
            write_source(Path(tmp), "src/lib.rs", "pub fn f() {}\n")
            with self.assertRaises(mutants_gate.MissingComment):
                mutants_gate.parse_comment(Path("src/lib.rs"), Path(tmp), "fdshell")

    def test_duplicate_annotation(self):
        with tempfile.TemporaryDirectory() as tmp:
            write_source(
                Path(tmp),
                "src/lib.rs",
                "// mutants: --test-lib\n// mutants: --test-lib\n",
            )
            with self.assertRaises(mutants_gate.GateError) as ctx:
                mutants_gate.parse_comment(Path("src/lib.rs"), Path(tmp), "fdshell")
            self.assertNotIsInstance(ctx.exception, mutants_gate.MissingComment)
            self.assertIn("multiple", str(ctx.exception))

    def test_duplicate_include_test(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(mutants_gate.GateError):
                parse_payload(Path(tmp), "--include-test repl --include-test repl")

    def test_duplicate_test_lib(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(mutants_gate.GateError):
                parse_payload(Path(tmp), "--test-lib --test-lib")

    def test_test_lib_with_include_test(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(mutants_gate.GateError):
                parse_payload(Path(tmp), "--test-lib --include-test repl")

    def test_unknown_token(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(mutants_gate.GateError):
                parse_payload(Path(tmp), "--exclude-test repl")

    def test_glob_names_rejected(self):
        for payload in ("--include-test repl*", "--include-test rep?"):
            with self.subTest(payload=payload), tempfile.TemporaryDirectory() as tmp:
                with self.assertRaises(mutants_gate.GateError):
                    parse_payload(Path(tmp), payload)

    def test_include_test_without_argument(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(mutants_gate.GateError):
                parse_payload(Path(tmp), "--include-test")

    def test_include_test_name_starting_with_dash(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(mutants_gate.GateError):
                parse_payload(Path(tmp), "--include-test --test-lib")

    def test_empty_payload(self):
        with tempfile.TemporaryDirectory() as tmp:
            write_source(Path(tmp), "src/lib.rs", "// mutants:\n")
            with self.assertRaises(mutants_gate.GateError):
                mutants_gate.parse_comment(Path("src/lib.rs"), Path(tmp), "fdshell")

    def test_old_cargo_mutants_form_is_unmigrated(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(mutants_gate.UnmigratedComment) as ctx:
                parse_payload(Path(tmp), "-C --lib -- -E 'test(/strict::/)'")
            self.assertIn("old cargo-mutants -C/-E form", str(ctx.exception))

    def test_old_form_with_test_target_is_unmigrated(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(mutants_gate.UnmigratedComment):
                parse_payload(
                    Path(tmp),
                    "-C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'",
                )


class ValidateTargetsTests(unittest.TestCase):
    TARGETS = (
        ("lib", "fdshell"),
        ("bin", "fdshell"),
        ("test", "repl"),
        ("bench", "bench1"),
        ("example", "ex1"),
        ("custom-build", "build-script-build"),
    )

    def mapping(self, payload: str) -> mutants_gate.Mapping:
        with tempfile.TemporaryDirectory() as tmp:
            return parse_payload(Path(tmp), payload)

    def test_valid_selectors(self):
        for payload in (
            "--test-lib",
            "--include-test repl",
            "--include-test fdshell",
            "--include-test fdshell --include-test repl",
        ):
            with self.subTest(payload=payload):
                mutants_gate.validate_targets(self.mapping(payload), self.TARGETS)

    def test_nonexistent_target(self):
        with self.assertRaises(mutants_gate.GateError):
            mutants_gate.validate_targets(
                self.mapping("--include-test nope"), self.TARGETS
            )

    def test_bench_and_example_are_not_include_test_targets(self):
        for name in ("bench1", "ex1"):
            with self.subTest(name=name), self.assertRaises(mutants_gate.GateError):
                mutants_gate.validate_targets(
                    self.mapping(f"--include-test {name}"), self.TARGETS
                )

    def test_test_lib_requires_a_lib_target(self):
        with self.assertRaises(mutants_gate.GateError):
            mutants_gate.validate_targets(
                self.mapping("--test-lib"), (("test", "repl"), ("bin", "fdshell"))
            )


class CargoMetadataTests(unittest.TestCase):
    def test_packages_sorted_longest_first_with_targets(self):
        data = {
            "packages": [
                {
                    "name": "inner",
                    "manifest_path": "/repo/a/b/Cargo.toml",
                    "targets": [
                        {"name": "inner", "kind": ["lib"], "src_path": "/repo/a/b/src/lib.rs"},
                        {"name": "t1", "kind": ["test"], "src_path": "/repo/a/b/tests/t1.rs"},
                    ],
                },
                {
                    "name": "outer",
                    "manifest_path": "/repo/Cargo.toml",
                    "targets": [{"name": "outer", "kind": ["lib"], "src_path": "/repo/src/lib.rs"}],
                },
            ]
        }
        with mock.patch.object(
            mutants_gate, "run", return_value=fake_proc(0, stdout=json.dumps(data))
        ) as run:
            packages = mutants_gate.cargo_metadata(Path("/repo"))
        self.assertEqual([info.name for info in packages], ["inner", "outer"])
        self.assertEqual(
            packages[0].targets, (("lib", "inner"), ("test", "t1"))
        )
        self.assertEqual(
            packages[0].src_paths,
            (
                Path("/repo/a/b/src/lib.rs").resolve(),
                Path("/repo/a/b/tests/t1.rs").resolve(),
            ),
        )
        self.assertEqual(run.call_args.args[0][:2], ["cargo", "metadata"])

    def test_failed_metadata_raises(self):
        with mock.patch.object(
            mutants_gate, "run", return_value=fake_proc(1, stderr="boom\n")
        ):
            with self.assertRaises(mutants_gate.GateError):
                mutants_gate.cargo_metadata(Path("/repo"))


class MutatedFilesTests(unittest.TestCase):
    def test_prefixes_deduplicated_and_rs_only(self):
        stdout = (
            "safe/builtins/src/strict.rs:20:100: require_dirfd: ...\n"
            "safe/builtins/src/strict.rs:21:8: require_dirfd: ...\n"
            "notes.md:1:1: not a source file\n"
            "\n"
            "plain.rs\n"
            "no-colon-line\n"
        )
        with mock.patch.object(
            mutants_gate, "run", return_value=fake_proc(0, stdout=stdout)
        ) as run:
            files = mutants_gate.mutated_files(Path("/repo"))
        self.assertEqual(
            files, {Path("safe/builtins/src/strict.rs"), Path("plain.rs")}
        )
        self.assertEqual(
            run.call_args.args[0], ["cargo-gamma", "list", "mutants"]
        )

    def test_empty_output_is_empty_set(self):
        with mock.patch.object(
            mutants_gate, "run", return_value=fake_proc(0, stdout="")
        ):
            self.assertEqual(mutants_gate.mutated_files(Path("/repo")), set())

    def test_failed_listing_raises(self):
        with mock.patch.object(
            mutants_gate, "run", return_value=fake_proc(1, stderr="boom\n")
        ):
            with self.assertRaises(mutants_gate.GateError):
                mutants_gate.mutated_files(Path("/repo"))

    def test_missing_binary_names_nix_develop(self):
        with mock.patch.object(
            mutants_gate,
            "run",
            side_effect=mutants_gate.GateError("`cargo-gamma` not found on PATH"),
        ):
            with self.assertRaises(mutants_gate.GateError) as ctx:
                mutants_gate.mutated_files(Path("/repo"))
        self.assertIn("nix develop", str(ctx.exception))


class BuildScriptCompiledFilesTests(unittest.TestCase):
    def info(self, directory: Path, src_paths: list[Path]) -> mutants_gate.PackageInfo:
        return mutants_gate.PackageInfo(
            directory.resolve(), "pkg", (), tuple(src_paths)
        )

    def test_non_target_bin_is_excluded(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_source(root, "pkg/tests/bins/fd_probe.rs", "fn main() {}\n")
            write_source(root, "pkg/tests/bins/exec_ok.rs", "fn main() {}\n")
            packages = [
                self.info(
                    root / "pkg",
                    [(root / "pkg/tests/bins/exec_ok.rs").resolve()],
                )
            ]
            self.assertEqual(
                mutants_gate.build_script_compiled_files(root, packages),
                {Path("pkg/tests/bins/fd_probe.rs")},
            )

    def test_declared_bin_without_build_rs_is_kept(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_source(root, "pkg/tests/bins/exec_ok.rs", "fn main() {}\n")
            packages = [
                self.info(
                    root / "pkg",
                    [(root / "pkg/tests/bins/exec_ok.rs").resolve()],
                )
            ]
            self.assertEqual(
                mutants_gate.build_script_compiled_files(root, packages), set()
            )

    def test_target_also_compiled_by_build_rs_is_excluded(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_source(root, "pkg/tests/bins/exec_ok.rs", "fn main() {}\n")
            write_source(root, "pkg/tests/bins/kept.rs", "fn main() {}\n")
            write_source(
                root,
                "pkg/build.rs",
                'fn main() {\n    compile("exec_ok");\n}\n',
            )
            packages = [
                self.info(
                    root / "pkg",
                    [
                        (root / "pkg/tests/bins/exec_ok.rs").resolve(),
                        (root / "pkg/tests/bins/kept.rs").resolve(),
                    ],
                )
            ]
            self.assertEqual(
                mutants_gate.build_script_compiled_files(root, packages),
                {Path("pkg/tests/bins/exec_ok.rs")},
            )

    def test_src_module_is_never_excluded(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_source(root, "pkg/src/mod.rs", "pub fn f() {}\n")
            write_source(root, "pkg/tests/bins/kept.rs", "fn main() {}\n")
            packages = [
                self.info(
                    root / "pkg",
                    [(root / "pkg/tests/bins/kept.rs").resolve()],
                )
            ]
            self.assertEqual(
                mutants_gate.build_script_compiled_files(root, packages), set()
            )

    def test_nested_non_target_bin_is_excluded(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_source(root, "pkg/tests/bins/nested/helper.rs", "fn main() {}\n")
            packages = [self.info(root / "pkg", [])]
            self.assertEqual(
                mutants_gate.build_script_compiled_files(root, packages),
                {Path("pkg/tests/bins/nested/helper.rs")},
            )

    def test_package_without_bins_dir_is_skipped(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_source(root, "pkg/src/lib.rs", "pub fn f() {}\n")
            packages = [self.info(root / "pkg", [])]
            self.assertEqual(
                mutants_gate.build_script_compiled_files(root, packages), set()
            )


class SelectFilesTests(unittest.TestCase):
    def package_with_excluded_bin(self, root: Path) -> list[mutants_gate.PackageInfo]:
        write_source(root, "pkg/tests/bins/fd_probe.rs", "fn main() {}\n")
        return [
            mutants_gate.PackageInfo(
                (root / "pkg").resolve(), "pkg", (("bin", "other"),)
            )
        ]

    def args(self, **overrides) -> SimpleNamespace:
        base = SimpleNamespace(files=None, changed=None, all=False)
        return SimpleNamespace(**{**base.__dict__, **overrides})

    def test_all_subtracts_build_script_compiled_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            packages = self.package_with_excluded_bin(root)
            with mock.patch.object(
                mutants_gate,
                "mutated_files",
                return_value={Path("pkg/tests/bins/fd_probe.rs"), Path("src/lib.rs")},
            ), mock.patch.object(
                mutants_gate, "cargo_metadata", return_value=packages
            ):
                selected, mutated = mutants_gate.select_files(
                    self.args(all=True), root
                )
        self.assertEqual(selected, [Path("src/lib.rs")])
        self.assertEqual(mutated, {Path("src/lib.rs")})

    def test_changed_subtracts_build_script_compiled_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            packages = self.package_with_excluded_bin(root)
            with mock.patch.object(
                mutants_gate,
                "mutated_files",
                return_value={Path("pkg/tests/bins/fd_probe.rs"), Path("src/lib.rs")},
            ), mock.patch.object(
                mutants_gate, "changed_files", return_value={Path("pkg/tests/bins/fd_probe.rs"), Path("src/lib.rs")}
            ), mock.patch.object(
                mutants_gate, "cargo_metadata", return_value=packages
            ):
                selected, _mutated = mutants_gate.select_files(
                    self.args(changed="master"), root
                )
        self.assertEqual(selected, [Path("src/lib.rs")])

    def test_explicit_bin_stays_selected_but_leaves_mutated(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            packages = self.package_with_excluded_bin(root)
            with mock.patch.object(
                mutants_gate,
                "mutated_files",
                return_value={Path("pkg/tests/bins/fd_probe.rs")},
            ), mock.patch.object(
                mutants_gate, "cargo_metadata", return_value=packages
            ):
                selected, mutated = mutants_gate.select_files(
                    self.args(files=["pkg/tests/bins/fd_probe.rs"]), root
                )
        self.assertEqual(selected, [Path("pkg/tests/bins/fd_probe.rs")])
        self.assertEqual(mutated, set())


class ChangedFilesTests(unittest.TestCase):
    def test_union_of_four_git_commands_rs_only(self):
        procs = [
            fake_proc(0, stdout="a.rs\nb.txt\n"),
            fake_proc(0, stdout="c.rs\na.rs\n"),
            fake_proc(0, stdout="d.rs\n"),
            fake_proc(0, stdout="e.rs\nf.txt\n"),
        ]
        with mock.patch.object(mutants_gate, "run", side_effect=procs) as run:
            files = mutants_gate.changed_files(Path("/repo"), "master")
        self.assertEqual(files, {Path("a.rs"), Path("c.rs"), Path("d.rs"), Path("e.rs")})
        self.assertEqual(
            [call.args[0] for call in run.call_args_list],
            [
                ["git", "diff", "--name-only", "--diff-filter=ACMR", "master...HEAD"],
                ["git", "diff", "--name-only", "--diff-filter=ACMR"],
                ["git", "diff", "--cached", "--name-only", "--diff-filter=ACMR"],
                ["git", "ls-files", "--others", "--exclude-standard"],
            ],
        )

    def test_failed_git_command_raises(self):
        with mock.patch.object(
            mutants_gate, "run", return_value=fake_proc(128, stderr="bad\n")
        ):
            with self.assertRaises(mutants_gate.GateError):
                mutants_gate.changed_files(Path("/repo"), "master")


class GammaArgvTests(unittest.TestCase):
    def test_basic_group_argv(self):
        argv = mutants_gate.gamma_argv(
            "fdshell",
            [Path("safe/fdshell/src/repl/line/editor.rs")],
            ("--include-test", "fdshell", "--include-test", "repl"),
            jobs=4,
            profile=None,
            incremental=False,
            artifact_dir=Path("/repo/mutants.out.gate/group-00"),
        )
        self.assertEqual(
            argv,
            [
                "cargo-gamma", "run", "-p", "fdshell",
                "--file", "safe/fdshell/src/repl/line/editor.rs",
                "--include-test", "fdshell", "--include-test", "repl",
                "-j", "4", "--artifact-dir", "/repo/mutants.out.gate/group-00",
            ],
        )

    def test_profile_incremental_and_repeated_files(self):
        argv = mutants_gate.gamma_argv(
            "builtins",
            [Path("a.rs"), Path("b.rs")],
            ("--test-lib",),
            jobs=2,
            profile="release",
            incremental=True,
            artifact_dir=Path("out/group-01"),
        )
        self.assertEqual(
            argv,
            [
                "cargo-gamma", "run", "-p", "builtins",
                "--file", "a.rs", "--file", "b.rs",
                "--test-lib",
                "-j", "2", "--artifact-dir", "out/group-01",
                "--profile", "release", "--incremental", "build",
            ],
        )


class ShardedGammaArgvTests(unittest.TestCase):
    def test_shard_argv_carries_index_count_and_cache_dir(self):
        argv = mutants_gate.gamma_argv(
            "fdshell",
            [Path("safe/fdshell/src/optparse.rs")],
            ("--include-test", "fdshell"),
            jobs=8,
            profile=None,
            incremental=False,
            artifact_dir=Path("/repo/mutants.out.gate/group-00/shard-1"),
            shard_index=1,
            shard_count=4,
            cache_dir=Path("/repo/mutants.out.gate/group-00/cache-1"),
        )
        self.assertEqual(
            argv,
            [
                "cargo-gamma", "run", "-p", "fdshell",
                "--file", "safe/fdshell/src/optparse.rs",
                "--include-test", "fdshell",
                "-j", "8", "--artifact-dir", "/repo/mutants.out.gate/group-00/shard-1",
                "--shard-count", "4", "--shard-index", "1",
                "--cache-dir", "/repo/mutants.out.gate/group-00/cache-1",
            ],
        )

    def test_merge_argv_combines_shard_reports(self):
        argv = mutants_gate.merge_argv(
            Path("/repo/mutants.out.gate/group-00"),
            [
                Path("/repo/mutants.out.gate/group-00/shard-0"),
                Path("/repo/mutants.out.gate/group-00/shard-1"),
            ],
        )
        self.assertEqual(
            argv,
            [
                "cargo-gamma", "merge",
                "--json-report", "/repo/mutants.out.gate/group-00/gamma-report.json",
                "--html-report", "/repo/mutants.out.gate/group-00/gamma-report.html",
                "/repo/mutants.out.gate/group-00/shard-0/gamma-report.json",
                "/repo/mutants.out.gate/group-00/shard-1/gamma-report.json",
            ],
        )


def sharded_args(
    tmp: Path, shards: int = 3, prune_caches: bool = True
) -> SimpleNamespace:
    return SimpleNamespace(
        shards=shards,
        jobs=2,
        profile=None,
        incremental=False,
        output=tmp / "out",
        prune_caches=prune_caches,
    )


def seed_sentinel(directory: Path) -> None:
    """Create a dummy file inside `directory` so pruning is observable."""
    directory.mkdir(parents=True, exist_ok=True)
    (directory / "sentinel.txt").write_text("sentinel", encoding="utf-8")


def seed_shard_caches(argv: list[str], kwargs: dict) -> None:
    """Seed the cache/xdg dirs a real gamma shard would create."""
    if "--cache-dir" in argv:
        seed_sentinel(Path(argv[argv.index("--cache-dir") + 1]))
    env = kwargs.get("env") or {}
    if "XDG_CACHE_HOME" in env:
        seed_sentinel(Path(env["XDG_CACHE_HOME"]))


def has_cache_dirs(group_dir: Path) -> bool:
    return any(group_dir.glob("cache-*")) or any(group_dir.glob("xdg-*"))


class RunGroupShardedTests(unittest.TestCase):
    def test_all_shards_ok_then_merge(self):
        with tempfile.TemporaryDirectory() as tmp:
            args = sharded_args(Path(tmp))
            calls: list[list[str]] = []
            envs: list[dict[str, str] | None] = []

            def fake_run(argv, root, **kwargs):
                calls.append(argv)
                envs.append(kwargs.get("env"))
                if argv[:2] == ["cargo-gamma", "merge"]:
                    write_report(
                        Path(argv[argv.index("--json-report") + 1]), ["Killed"]
                    )
                    return fake_proc(0)
                seed_shard_caches(argv, kwargs)
                if "--artifact-dir" in argv:
                    artifact_dir = Path(argv[argv.index("--artifact-dir") + 1])
                    write_report(artifact_dir / "gamma-report.json", ["Killed"])
                return fake_proc(0)

            with mock.patch.object(mutants_gate, "run", side_effect=fake_run):
                status = mutants_gate.run_group_sharded(
                    args, Path(tmp), 7, "fdshell", ("--test-lib",), [Path("src/lib.rs")]
                )
            self.assertEqual(status, 0)
            group_dir = args.output / "group-07"
            # Successful merge: caches pruned, shard + merged reports kept.
            self.assertFalse(has_cache_dirs(group_dir))
            for shard in range(3):
                self.assertTrue(
                    (group_dir / f"shard-{shard}" / "gamma-report.json").is_file()
                )
            self.assertTrue((group_dir / "gamma-report.json").is_file())
        self.assertEqual(status, 0)
        self.assertEqual(len(calls), 4)  # 3 shards + merge
        self.assertEqual(
            [call[call.index("--shard-index") + 1] for call in calls[:3]],
            ["0", "1", "2"],
        )
        self.assertTrue(all("--cache-dir" in call for call in calls[:3]))
        self.assertEqual(calls[3][:2], ["cargo-gamma", "merge"])
        # Each shard needs its own XDG_CACHE_HOME: gamma's per-workspace
        # lock lives there and applies even with --cache-dir set.
        xdg = [env["XDG_CACHE_HOME"] for env in envs[:3] if env]
        self.assertEqual(len(xdg), 3)
        self.assertEqual(len(set(xdg)), 3)
        self.assertTrue(all(xdg_dir.endswith(f"xdg-{shard}") for shard, xdg_dir in enumerate(xdg)))
        self.assertIsNone(envs[3])  # merge runs in the gate's environment

    def test_empty_shards_are_excluded_from_merge(self):
        with tempfile.TemporaryDirectory() as tmp:
            args = sharded_args(Path(tmp), shards=3)
            calls: list[list[str]] = []

            def fake_run(argv, root, **kwargs):
                calls.append(argv)
                if argv[:2] == ["cargo-gamma", "merge"]:
                    write_report(
                        Path(argv[argv.index("--json-report") + 1]), ["Killed"]
                    )
                    return fake_proc(0)
                seed_shard_caches(argv, kwargs)
                # Shard 1 has no mutants: gamma exits 0 and writes no report.
                if argv[argv.index("--shard-index") + 1] == "1":
                    return fake_proc(0)
                artifact_dir = Path(argv[argv.index("--artifact-dir") + 1])
                write_report(artifact_dir / "gamma-report.json", ["Killed"])
                return fake_proc(0)

            with mock.patch.object(mutants_gate, "run", side_effect=fake_run):
                status = mutants_gate.run_group_sharded(
                    args, Path(tmp), 0, "fdshell", ("--test-lib",), [Path("src/lib.rs")]
                )
            self.assertEqual(status, 0)
            self.assertFalse(has_cache_dirs(args.output / "group-00"))
            self.assertTrue((args.output / "group-00" / "gamma-report.json").is_file())
        self.assertEqual(status, 0)
        merged = " ".join(calls[-1])
        self.assertIn("shard-0/gamma-report.json", merged)
        self.assertIn("shard-2/gamma-report.json", merged)
        self.assertNotIn("shard-1/gamma-report.json", merged)

    def test_failed_shard_skips_merge(self):
        with tempfile.TemporaryDirectory() as tmp:
            args = sharded_args(Path(tmp))
            calls: list[list[str]] = []

            def fake_run(argv, root, **kwargs):
                calls.append(argv)
                if "--shard-index" in argv and argv[argv.index("--shard-index") + 1] == "1":
                    return fake_proc(1, stderr="boom")
                seed_shard_caches(argv, kwargs)
                return fake_proc(0)

            with mock.patch.object(mutants_gate, "run", side_effect=fake_run):
                status = mutants_gate.run_group_sharded(
                    args, Path(tmp), 0, "fdshell", ("--test-lib",), [Path("src/lib.rs")]
                )
            self.assertEqual(status, 1)
            # No merge attempted, so the caches stay for diagnosis.
            self.assertTrue(has_cache_dirs(args.output / "group-00"))
        self.assertEqual(status, 1)
        self.assertEqual(len(calls), 3)  # shards only, no merge

    def test_missing_executable_is_status_2(self):
        with tempfile.TemporaryDirectory() as tmp:
            args = sharded_args(Path(tmp))
            with mock.patch.object(
                mutants_gate,
                "run",
                side_effect=mutants_gate.GateError("`cargo-gamma` not found on PATH"),
            ):
                status = mutants_gate.run_group_sharded(
                    args, Path(tmp), 0, "fdshell", ("--test-lib",), [Path("src/lib.rs")]
                )
        self.assertEqual(status, 2)

    def test_merge_failure_is_status_1(self):
        with tempfile.TemporaryDirectory() as tmp:
            args = sharded_args(Path(tmp))

            def fake_run(argv, root, **kwargs):
                if argv[:2] == ["cargo-gamma", "merge"]:
                    return fake_proc(1, stderr="merge boom")
                seed_shard_caches(argv, kwargs)
                if "--artifact-dir" in argv:
                    artifact_dir = Path(argv[argv.index("--artifact-dir") + 1])
                    write_report(artifact_dir / "gamma-report.json", ["Killed"])
                return fake_proc(0)

            with mock.patch.object(mutants_gate, "run", side_effect=fake_run):
                status = mutants_gate.run_group_sharded(
                    args, Path(tmp), 0, "fdshell", ("--test-lib",), [Path("src/lib.rs")]
                )
            self.assertTrue(has_cache_dirs(args.output / "group-00"))
        self.assertEqual(status, 1)

    def test_missing_executable_during_merge_is_status_2(self):
        with tempfile.TemporaryDirectory() as tmp:
            args = sharded_args(Path(tmp))

            def fake_run(argv, root, **kwargs):
                if argv[:2] == ["cargo-gamma", "merge"]:
                    raise mutants_gate.GateError("`cargo-gamma` not found on PATH")
                seed_shard_caches(argv, kwargs)
                if "--artifact-dir" in argv:
                    artifact_dir = Path(argv[argv.index("--artifact-dir") + 1])
                    write_report(artifact_dir / "gamma-report.json", ["Killed"])
                return fake_proc(0)

            with mock.patch.object(mutants_gate, "run", side_effect=fake_run):
                status = mutants_gate.run_group_sharded(
                    args, Path(tmp), 0, "fdshell", ("--test-lib",), [Path("src/lib.rs")]
                )
            self.assertTrue(has_cache_dirs(args.output / "group-00"))
        self.assertEqual(status, 2)


    def _sharded_run(self, tmp, *, prune_caches=True, merge_writes_report=True,
                     merge_status=0, shard_writes_report=True):
        """Run one sharded group with seeded caches; return (args, status)."""
        args = sharded_args(Path(tmp), prune_caches=prune_caches)

        def fake_run(argv, root, **kwargs):
            if argv[:2] == ["cargo-gamma", "merge"]:
                if merge_writes_report:
                    write_report(
                        Path(argv[argv.index("--json-report") + 1]), ["Killed"]
                    )
                return fake_proc(merge_status, stderr="merge boom")
            seed_shard_caches(argv, kwargs)
            if shard_writes_report:
                artifact_dir = Path(argv[argv.index("--artifact-dir") + 1])
                write_report(artifact_dir / "gamma-report.json", ["Killed"])
            return fake_proc(0)

        with mock.patch.object(mutants_gate, "run", side_effect=fake_run):
            status = mutants_gate.run_group_sharded(
                args, Path(tmp), 0, "fdshell", ("--test-lib",), [Path("src/lib.rs")]
            )
        return args, status

    def test_no_prune_caches_keeps_caches_on_success(self):
        with tempfile.TemporaryDirectory() as tmp:
            args, status = self._sharded_run(tmp, prune_caches=False)
            self.assertEqual(status, 0)
            self.assertTrue(has_cache_dirs(args.output / "group-00"))
            self.assertTrue((args.output / "group-00" / "gamma-report.json").is_file())

    def test_no_shard_reports_keeps_caches(self):
        with tempfile.TemporaryDirectory() as tmp:
            args, status = self._sharded_run(tmp, shard_writes_report=False)
            self.assertEqual(status, 1)
            self.assertTrue(has_cache_dirs(args.output / "group-00"))

    def test_merge_exit_zero_without_report_keeps_caches(self):
        with tempfile.TemporaryDirectory() as tmp:
            args, status = self._sharded_run(tmp, merge_writes_report=False)
            self.assertEqual(status, 0)
            self.assertTrue(has_cache_dirs(args.output / "group-00"))
            self.assertFalse((args.output / "group-00" / "gamma-report.json").is_file())

    def test_prune_group_caches_removes_only_listed_dirs(self):
        with tempfile.TemporaryDirectory() as tmp:
            group_dir = Path(tmp) / "group-00"
            for name in ("cache-0", "cache-1", "xdg-0"):
                seed_sentinel(group_dir / name)
            seed_sentinel(group_dir / "shard-0")
            write_report(group_dir / "gamma-report.json", ["Killed"])
            mutants_gate.prune_group_caches(
                [
                    group_dir / "cache-0",
                    group_dir / "cache-1",
                    group_dir / "xdg-0",
                    group_dir / "cache-99",  # absent: tolerated
                ]
            )
            self.assertFalse(has_cache_dirs(group_dir))
            self.assertTrue((group_dir / "shard-0" / "sentinel.txt").is_file())
            self.assertTrue((group_dir / "gamma-report.json").is_file())

    def test_prune_group_caches_warns_and_continues_on_oserror(self):
        with tempfile.TemporaryDirectory() as tmp:
            group_dir = Path(tmp) / "group-00"
            seed_sentinel(group_dir / "cache-0")
            seed_sentinel(group_dir / "xdg-0")
            real_rmtree = mutants_gate.shutil.rmtree

            def flaky_rmtree(path):
                if Path(path).name == "cache-0":
                    raise OSError("locked")
                return real_rmtree(path)

            with mock.patch.object(
                mutants_gate.shutil, "rmtree", side_effect=flaky_rmtree
            ), contextlib.redirect_stderr(io.StringIO()):
                mutants_gate.prune_group_caches(
                    [group_dir / "cache-0", group_dir / "xdg-0"]
                )
            self.assertTrue((group_dir / "cache-0" / "sentinel.txt").is_file())
            self.assertFalse((group_dir / "xdg-0").exists())


def gate_args(
    tmp: Path,
    shards: int = 1,
    dry_run: bool = False,
    min_score: float = 0.0,
    prune_caches: bool = True,
) -> SimpleNamespace:
    return SimpleNamespace(
        shards=shards,
        jobs=2,
        profile=None,
        incremental=False,
        output=Path(tmp) / "out",
        dry_run=dry_run,
        min_score=min_score,
        prune_caches=prune_caches,
    )


def write_report(path: Path, statuses: list[str]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(
            {
                "schemaVersion": "2",
                "files": {
                    "src/lib.rs": {
                        "mutants": [
                            {"id": f"m{i}", "status": status}
                            for i, status in enumerate(statuses)
                        ]
                    }
                },
            }
        ),
        encoding="utf-8",
    )


def one_mapping() -> list[mutants_gate.Mapping]:
    return [
        mutants_gate.Mapping(
            Path("src/lib.rs"), "fdshell", True, ()
        )
    ]


class RunGateShardingTests(unittest.TestCase):
    def test_sharded_dry_run_prints_shards_and_merge_without_running(self):
        with tempfile.TemporaryDirectory() as tmp:
            args = gate_args(tmp, shards=3, dry_run=True)
            captured = io.StringIO()
            with mock.patch.object(mutants_gate, "run") as run:
                with contextlib.redirect_stdout(captured):
                    status = mutants_gate.run_gate(args, Path(tmp), one_mapping())
        run.assert_not_called()
        self.assertEqual(status, 0)
        lines = [line for line in captured.getvalue().splitlines() if line.startswith("$ ")]
        self.assertEqual(len(lines), 4)  # 3 shards + merge
        self.assertEqual(lines[-1].count("cargo-gamma merge"), 1)
        self.assertTrue(all("--shard-count" in line for line in lines[:3]))
        self.assertIn("--shard-index 0", lines[0])
        self.assertIn("--shard-index 2", lines[2])
        self.assertIn("shard-0/gamma-report.json", lines[-1])

    def test_sharded_dispatch_routes_to_run_group_sharded(self):
        with tempfile.TemporaryDirectory() as tmp:
            args = gate_args(tmp, shards=2)
            with (
                mock.patch.object(mutants_gate, "suite_baseline"),
                mock.patch.object(
                    mutants_gate, "run_group_sharded", return_value=1
                ) as sharded,
            ):
                status = mutants_gate.run_gate(args, Path(tmp), one_mapping())
        self.assertEqual(status, 1)
        sharded.assert_called_once()
        self.assertEqual(sharded.call_args.args[3], "fdshell")

    def test_single_shard_uses_unsharded_path(self):
        with tempfile.TemporaryDirectory() as tmp:
            args = gate_args(tmp, shards=1)

            def fake_run(argv, root, **kwargs):
                write_report(Path(argv[argv.index("--artifact-dir") + 1]) / "gamma-report.json", ["Killed"])
                return fake_proc(0)

            with (
                mock.patch.object(mutants_gate, "suite_baseline"),
                mock.patch.object(mutants_gate, "run", side_effect=fake_run) as run,
                mock.patch.object(mutants_gate, "run_group_sharded") as sharded,
            ):
                status = mutants_gate.run_gate(args, Path(tmp), one_mapping())
        self.assertEqual(status, 0)
        sharded.assert_not_called()
        self.assertEqual(run.call_count, 1)
        self.assertNotIn("--shard-count", run.call_args.args[0])

    def test_shards_below_one_is_rejected(self):
        with contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit) as ctx:
                mutants_gate.main(["--shards", "0", "--check", "--all"])
        self.assertEqual(ctx.exception.code, 2)


class TallyReportTests(unittest.TestCase):
    def test_tallies_statuses_across_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "gamma-report.json"
            path.write_text(
                json.dumps(
                    {
                        "schemaVersion": "2",
                        "files": {
                            "a.rs": {"mutants": [{"status": "Killed"}, {"status": "Survived"}]},
                            "b.rs": {"mutants": [{"status": "Killed"}, {"status": "CompileError"}]},
                        },
                    }
                ),
                encoding="utf-8",
            )
            self.assertEqual(
                mutants_gate.tally_report(path),
                {"Killed": 2, "Survived": 1, "CompileError": 1},
            )

    def test_missing_report_raises_gate_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(mutants_gate.GateError) as ctx:
                mutants_gate.tally_report(Path(tmp) / "nope.json")
            self.assertNotIsInstance(ctx.exception, mutants_gate.UnknownStatus)

    def test_unparseable_report_raises_gate_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "gamma-report.json"
            path.write_text("{not json", encoding="utf-8")
            with self.assertRaises(mutants_gate.GateError) as ctx:
                mutants_gate.tally_report(path)
            self.assertNotIsInstance(ctx.exception, mutants_gate.UnknownStatus)

    def test_wrong_shape_raises_gate_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "gamma-report.json"
            path.write_text(json.dumps({"schemaVersion": "2"}), encoding="utf-8")
            with self.assertRaises(mutants_gate.GateError):
                mutants_gate.tally_report(path)

    def test_unknown_status_fails_loudly(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "gamma-report.json"
            write_report(path, ["Killed", "Melted"])
            with self.assertRaises(mutants_gate.UnknownStatus):
                mutants_gate.tally_report(path)


class AggregateScoreTests(unittest.TestCase):
    def test_killed_only_is_100(self):
        self.assertEqual(mutants_gate.aggregate_score({"Killed": 3}), 100.0)

    def test_survivor_drops_score(self):
        self.assertEqual(mutants_gate.aggregate_score({"Killed": 8, "Survived": 1}), 100.0 * 8 / 9)

    def test_timeout_outofmem_and_uncovered_count_in_denominator(self):
        # `Timeout`/`NoCoverage` are documented status-set spellings
        # not observed live here; `OutOfMemory` is a defensive
        # internal-verdict spelling (live timeout/OOM arrive as
        # `Survived`). All count in the denominator when emitted.
        self.assertEqual(
            mutants_gate.aggregate_score(
                {"Killed": 1, "Timeout": 1, "OutOfMemory": 1, "NoCoverage": 1}
            ),
            25.0,
        )

    def test_excluded_statuses_do_not_count(self):
        self.assertEqual(
            mutants_gate.aggregate_score(
                {"Killed": 1, "CompileError": 5, "Ignored": 2, "Flaky": 1, "Pending": 1, "NotBuilt": 1}
            ),
            100.0,
        )

    def test_denominator_zero_is_none(self):
        self.assertIsNone(mutants_gate.aggregate_score({"CompileError": 2, "Ignored": 1}))
        self.assertIsNone(mutants_gate.aggregate_score({}))


class CheckReportsTests(unittest.TestCase):
    def check(self, tmp: Path, statuses: list[list[str]], min_score: float) -> int:
        paths = []
        for index, group in enumerate(statuses):
            path = Path(tmp) / f"group-{index:02d}" / "gamma-report.json"
            write_report(path, group)
            paths.append(path)
        return mutants_gate.check_reports(paths, min_score)

    def test_survived_row_lowers_score_as_timeout_oom_encoding(self):
        # Gamma 0.4.0 exports timeout and out-of-memory verdicts as
        # `Survived` with a `reason` (no `Timeout`/`OutOfMemory`
        # report spelling is observed), so a `Survived` row is the
        # real timeout/OOM encoding and must lower the score below
        # the threshold here, where all-killed passes.
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(self.check(tmp, [["Killed"] * 4], 90.0), 0)
            self.assertEqual(self.check(tmp, [["Killed"] * 3 + ["Survived"]], 90.0), 1)

    def test_timeout_oom_and_uncovered_alone_do_not_hard_fail(self):
        # Presence of timeout/OOM/uncovered mutants lowers the score
        # (denominator) but a report with enough kills still passes;
        # only the aggregate score decides.
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(
                self.check(tmp, [["Killed"] * 9 + ["Timeout", "OutOfMemory", "NoCoverage"]], 50.0),
                0,
            )

    def test_passes_above_threshold_aggregating_groups(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(self.check(tmp, [["Killed", "Killed"], ["Killed", "Survived"]], 50.0), 0)

    def test_fails_below_threshold(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(self.check(tmp, [["Killed", "Survived", "Survived"]], 50.0), 1)

    def test_denominator_zero_passes_vacuously(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(self.check(tmp, [["CompileError", "Ignored"]], 90.0), 0)

    def test_missing_report_is_environment_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(mutants_gate.check_reports([Path(tmp) / "missing.json"], 0.0), 2)

    def test_unknown_status_is_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "gamma-report.json"
            write_report(path, ["Killed", "Melted"])
            self.assertEqual(mutants_gate.check_reports([path], 0.0), 1)

    def test_stale_reports_outside_the_list_are_not_ingested(self):
        with tempfile.TemporaryDirectory() as tmp:
            stale = Path(tmp) / "group-99" / "gamma-report.json"
            write_report(stale, ["Survived"] * 10)
            self.assertEqual(self.check(tmp, [["Killed"]], 90.0), 0)


class RunGateScoreCheckTests(unittest.TestCase):
    def run_with_report(self, tmp: str, statuses: list[str], min_score: float) -> int:
        args = gate_args(tmp, shards=1, min_score=min_score)

        def fake_run(argv, root, **kwargs):
            artifact_dir = Path(argv[argv.index("--artifact-dir") + 1])
            write_report(artifact_dir / "gamma-report.json", statuses)
            return fake_proc(0)

        with mock.patch.object(mutants_gate, "suite_baseline"), mock.patch.object(
            mutants_gate, "run", side_effect=fake_run
        ):
            return mutants_gate.run_gate(args, Path(tmp), one_mapping())

    def test_below_threshold_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(self.run_with_report(tmp, ["Killed", "Survived"], 90.0), 1)

    def test_above_threshold_passes(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(self.run_with_report(tmp, ["Killed", "Killed", "Survived"], 50.0), 0)

    def test_missing_report_is_environment_error(self):
        # Fake gamma exits 0 but writes no report: run_gate must
        # propagate check_reports' exit 2, not flatten it to 1.
        with tempfile.TemporaryDirectory() as tmp:
            args = gate_args(tmp, shards=1, min_score=90.0)
            with mock.patch.object(mutants_gate, "suite_baseline"), mock.patch.object(
                mutants_gate, "run", return_value=fake_proc(0)
            ):
                status = mutants_gate.run_gate(args, Path(tmp), one_mapping())
        self.assertEqual(status, 2)

    def test_gamma_failure_skips_score_check(self):
        with tempfile.TemporaryDirectory() as tmp:
            args = gate_args(tmp, shards=1, min_score=90.0)
            with mock.patch.object(mutants_gate, "suite_baseline"), mock.patch.object(
                mutants_gate, "run", return_value=fake_proc(1, stderr="boom")
            ):
                status = mutants_gate.run_gate(args, Path(tmp), one_mapping())
        self.assertEqual(status, 1)

    def test_dry_run_skips_score_check(self):
        with tempfile.TemporaryDirectory() as tmp:
            args = gate_args(tmp, shards=1, dry_run=True, min_score=90.0)
            with mock.patch.object(mutants_gate, "run") as run:
                status = mutants_gate.run_gate(args, Path(tmp), one_mapping())
        run.assert_not_called()
        self.assertEqual(status, 0)

    def test_sharded_success_checks_merged_report(self):
        with tempfile.TemporaryDirectory() as tmp:
            args = gate_args(tmp, shards=2, min_score=90.0)

            def fake_sharded(args, root, index, package, gamma_args, files):
                write_report(args.output / f"group-{index:02d}" / "gamma-report.json", ["Killed", "Survived"])
                return 0

            with mock.patch.object(mutants_gate, "suite_baseline"), mock.patch.object(
                mutants_gate, "run_group_sharded", side_effect=fake_sharded
            ):
                status = mutants_gate.run_gate(args, Path(tmp), one_mapping())
        self.assertEqual(status, 1)


class MinScoreFlagTests(unittest.TestCase):
    def test_out_of_range_is_rejected(self):
        for value in ("-1", "100.1", "101"):
            with self.subTest(value=value), contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit) as ctx:
                    mutants_gate.main(["--min-score", value, "--check", "--all"])
            self.assertEqual(ctx.exception.code, 2)

    def test_bounds_are_accepted(self):
        for value in ("0", "100"):
            with self.subTest(value=value), contextlib.redirect_stderr(io.StringIO()):
                with mock.patch.object(
                    mutants_gate, "select_files", return_value=([], set())
                ), mock.patch.object(
                    mutants_gate, "collect_mappings", return_value=([], 0, 0)
                ):
                    self.assertEqual(mutants_gate.main(["--min-score", value, "--check", "--all"]), 0)


class IncrementalFlagTests(unittest.TestCase):
    def captured_incremental(self, argv: list[str]) -> bool:
        captured: dict[str, bool] = {}

        def fake_run_gate(args, root, mappings):
            captured["incremental"] = args.incremental
            return 0

        mapping = mutants_gate.Mapping(Path("src/lib.rs"), "fdshell", True, ())
        with mock.patch.object(
            mutants_gate, "select_files", return_value=([Path("src/lib.rs")], {Path("src/lib.rs")})
        ), mock.patch.object(
            mutants_gate, "collect_mappings", return_value=([mapping], 0, 0)
        ), mock.patch.object(
            mutants_gate, "run_gate", side_effect=fake_run_gate
        ):
            self.assertEqual(mutants_gate.main(argv), 0)
        return captured["incremental"]

    def test_default_is_incremental(self):
        self.assertTrue(self.captured_incremental(["--run", "src/lib.rs"]))

    def test_explicit_incremental_is_on(self):
        self.assertTrue(
            self.captured_incremental(["--run", "--incremental", "src/lib.rs"])
        )

    def test_no_incremental_is_off(self):
        self.assertFalse(
            self.captured_incremental(["--run", "--no-incremental", "src/lib.rs"])
        )


class PruneCachesFlagTests(unittest.TestCase):
    def captured_prune_caches(self, argv: list[str]) -> bool:
        captured: dict[str, bool] = {}

        def fake_run_gate(args, root, mappings):
            captured["prune_caches"] = args.prune_caches
            return 0

        mapping = mutants_gate.Mapping(Path("src/lib.rs"), "fdshell", True, ())
        with mock.patch.object(
            mutants_gate, "select_files", return_value=([Path("src/lib.rs")], {Path("src/lib.rs")})
        ), mock.patch.object(
            mutants_gate, "collect_mappings", return_value=([mapping], 0, 0)
        ), mock.patch.object(
            mutants_gate, "run_gate", side_effect=fake_run_gate
        ):
            self.assertEqual(mutants_gate.main(argv), 0)
        return captured["prune_caches"]

    def test_default_is_prune_caches(self):
        self.assertTrue(self.captured_prune_caches(["--run", "src/lib.rs"]))

    def test_explicit_prune_caches_is_on(self):
        self.assertTrue(
            self.captured_prune_caches(["--run", "--prune-caches", "src/lib.rs"])
        )

    def test_no_prune_caches_is_off(self):
        self.assertFalse(
            self.captured_prune_caches(["--run", "--no-prune-caches", "src/lib.rs"])
        )


class CollectMappingsTests(unittest.TestCase):
    def test_unmigrated_counted_separately_from_errors(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_source(root, "good.rs", "// mutants: --test-lib\n")
            write_source(root, "old.rs", "// mutants: -C --lib -- -E 'test(/x/)'\n")
            write_source(root, "bare.rs", "pub fn f() {}\n")
            packages = [
                mutants_gate.PackageInfo(
                    root.resolve(), "fdshell", (("lib", "fdshell"),)
                )
            ]
            args = SimpleNamespace(no_target_validation=False, allow_missing=False)
            with mock.patch.object(
                mutants_gate, "cargo_metadata", return_value=packages
            ):
                mappings, errors, unmigrated = mutants_gate.collect_mappings(
                    args,
                    root,
                    [Path("good.rs"), Path("old.rs"), Path("bare.rs")],
                    {Path("good.rs"), Path("old.rs"), Path("bare.rs")},
                )
        self.assertEqual([m.path for m in mappings], [Path("good.rs")])
        self.assertEqual(errors, 1)  # bare.rs missing
        self.assertEqual(unmigrated, 1)  # old.rs


def write_mutant_report(path: Path, mutants: list[dict]) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps({"files": {"src/lib.rs": {"mutants": mutants}}}), encoding="utf-8"
    )
    return path


class ExecutorManifestTests(unittest.TestCase):
    def test_build_and_match_round_trip(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_source(root, "src/lib.rs", "pub fn f() {}\n")
            report = write_mutant_report(
                root / "out" / "gamma-report.json",
                [
                    {"id": "aa", "status": "Killed", "killedBy": ["m::tests::killer"]},
                    {"id": "bb", "status": "Survived", "killedBy": []},
                ],
            )
            manifest = mutants_gate.build_manifest(
                root, "fdshell", ("--test-lib",), [Path("src/lib.rs")], report
            )
            self.assertTrue(
                mutants_gate.manifest_matches(
                    root, manifest, "fdshell", ("--test-lib",), [Path("src/lib.rs")]
                )
            )
            self.assertEqual(manifest["mutants"][0]["killedBy"], ["m::tests::killer"])

    def test_match_rejects_changed_source(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_source(root, "src/lib.rs", "pub fn f() {}\n")
            report = write_mutant_report(
                root / "out" / "gamma-report.json",
                [{"id": "aa", "status": "Killed", "killedBy": []}],
            )
            manifest = mutants_gate.build_manifest(
                root, "fdshell", ("--test-lib",), [Path("src/lib.rs")], report
            )
            write_source(root, "src/lib.rs", "pub fn f() { let _ = 1; }\n")
            self.assertFalse(
                mutants_gate.manifest_matches(
                    root, manifest, "fdshell", ("--test-lib",), [Path("src/lib.rs")]
                )
            )

    def test_match_rejects_other_package_or_args(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_source(root, "src/lib.rs", "pub fn f() {}\n")
            report = write_mutant_report(
                root / "out" / "gamma-report.json",
                [{"id": "aa", "status": "Killed", "killedBy": []}],
            )
            manifest = mutants_gate.build_manifest(
                root, "fdshell", ("--test-lib",), [Path("src/lib.rs")], report
            )
            self.assertFalse(
                mutants_gate.manifest_matches(
                    root, manifest, "builtins", ("--test-lib",), [Path("src/lib.rs")]
                )
            )
            self.assertFalse(
                mutants_gate.manifest_matches(
                    root, manifest, "fdshell", ("--include-test", "fdshell"), [Path("src/lib.rs")]
                )
            )

    def test_load_manifest_rejects_missing(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(mutants_gate.GateError):
                mutants_gate.load_manifest(Path(tmp) / "nope.json")


class ReplayTests(unittest.TestCase):
    def test_replay_argv_is_cold_exact_and_mutant_per_id(self):
        argv = mutants_gate.replay_argv(
            "fdshell", [Path("src/lib.rs")], ("--test-lib",),
            ["aa", "bb"], ["m::tests::killer"], jobs=4, profile="dev",
            artifact_dir=Path("out/group-00"),
        )
        self.assertEqual(argv[argv.index("--incremental") + 1], "no")
        self.assertEqual(argv[argv.index("--") + 1:], ["--exact", "m::tests::killer"])
        self.assertEqual([argv[i + 1] for i, a in enumerate(argv) if a == "--mutant"], ["aa", "bb"])

    def test_compare_replay_accepts_same_verdicts(self):
        with tempfile.TemporaryDirectory() as tmp:
            report = write_mutant_report(
                Path(tmp) / "gamma-report.json",
                [
                    {"id": "aa", "status": "Killed", "killedBy": ["m::tests::killer"]},
                    {"id": "bb", "status": "Survived", "killedBy": []},
                ],
            )
            manifest = {
                "version": 1,
                "mutants": [
                    {"id": "aa", "status": "Killed", "killedBy": ["m::tests::killer"]},
                    {"id": "bb", "status": "Survived", "killedBy": []},
                ],
            }
            self.assertIsNone(mutants_gate.compare_replay(manifest, report))

    def test_compare_replay_flags_flipped_verdict(self):
        with tempfile.TemporaryDirectory() as tmp:
            report = write_mutant_report(
                Path(tmp) / "gamma-report.json",
                [{"id": "aa", "status": "Survived", "killedBy": []}],
            )
            manifest = {
                "version": 1,
                "mutants": [{"id": "aa", "status": "Killed", "killedBy": ["m::tests::killer"]}],
            }
            reason = mutants_gate.compare_replay(manifest, report)
            self.assertIsNotNone(reason)
            self.assertIn("aa", reason)

    def test_control_argv_filters_named_killers(self):
        argv = mutants_gate.control_argv("fdshell", ["m::tests::a", "m::tests::b"])
        self.assertEqual(argv[-1], "test(m::tests::a) | test(m::tests::b)")
        # No --no-tests allowance: an absent killer must fail the control.
        self.assertNotIn("--no-tests", argv)

    def test_control_argv_workspace(self):
        argv = mutants_gate.control_argv("fdshell", ["m::tests::a"], test_workspace=True)
        self.assertIn("--workspace", argv)
        self.assertNotIn("-p", argv)

    def test_replay_argv_hinted_uses_incremental_build(self):
        argv = mutants_gate.replay_argv(
            "fdshell", [Path("src/lib.rs")], ("--test-lib",),
            ["aa"], ["m::tests::killer"], jobs=4, profile="dev",
            artifact_dir=Path("out/group-00"), incremental="build",
        )
        self.assertEqual(argv[argv.index("--incremental") + 1], "build")
        self.assertNotIn("no", argv[argv.index("--incremental") + 1 :])

    def test_replay_argv_test_workspace(self):
        argv = mutants_gate.replay_argv(
            "fdshell", [Path("src/lib.rs")], ("--test-lib",),
            ["aa"], ["m::tests::killer"], jobs=4, profile="dev",
            artifact_dir=Path("out/group-00"), test_workspace=True,
        )
        self.assertIn("--test-workspace", argv)

    def test_compare_replay_accepts_unattributed_kill(self):
        with tempfile.TemporaryDirectory() as tmp:
            report = write_mutant_report(
                Path(tmp) / "gamma-report.json",
                [{"id": "aa", "status": "Killed"}],
            )
            manifest = {
                "version": 1,
                "mutants": [{"id": "aa", "status": "Killed", "killedBy": []}],
            }
            self.assertIsNone(mutants_gate.compare_replay(manifest, report))

    def test_compare_replay_skips_excluded_statuses(self):
        # Ignored/CompileError mutants are unselectable via --mutant, so
        # the replay report need not contain them.
        with tempfile.TemporaryDirectory() as tmp:
            report = write_mutant_report(
                Path(tmp) / "gamma-report.json",
                [{"id": "aa", "status": "Killed", "killedBy": ["m::tests::killer"]}],
            )
            manifest = {
                "version": 1,
                "mutants": [
                    {"id": "aa", "status": "Killed", "killedBy": ["m::tests::killer"]},
                    {"id": "bb", "status": "Ignored", "killedBy": []},
                    {"id": "cc", "status": "CompileError", "killedBy": []},
                ],
            }
            self.assertIsNone(mutants_gate.compare_replay(manifest, report))

    def test_compare_replay_flags_attributed_kill_without_killer(self):
        with tempfile.TemporaryDirectory() as tmp:
            report = write_mutant_report(
                Path(tmp) / "gamma-report.json",
                [{"id": "aa", "status": "Killed"}],
            )
            manifest = {
                "version": 1,
                "mutants": [
                    {"id": "aa", "status": "Killed", "killedBy": ["m::tests::killer"]}
                ],
            }
            self.assertIsNotNone(mutants_gate.compare_replay(manifest, report))


class BatchTests(unittest.TestCase):
    def test_union_gamma_args_mixes_test_lib_and_includes(self):
        mappings = [
            mutants_gate.Mapping(Path("a.rs"), "fdshell", True, ()),
            mutants_gate.Mapping(
                Path("b.rs"), "fdshell", False, ("fdshell", "arith", "set_opts")
            ),
            mutants_gate.Mapping(
                Path("c.rs"), "fdshell", False, ("arith", "redirect")
            ),
        ]
        self.assertEqual(
            mutants_gate.union_gamma_args(mappings),
            ("--test-lib", "--include-test", "fdshell", "--include-test", "arith",
             "--include-test", "set_opts", "--include-test", "redirect"),
        )

    def test_batch_groups_one_per_package_sorted(self):
        mappings = [
            mutants_gate.Mapping(Path("z.rs"), "sys", False, ("shellfd",)),
            mutants_gate.Mapping(Path("a.rs"), "fdshell", True, ()),
            mutants_gate.Mapping(Path("m.rs"), "fdshell", False, ("fdshell",)),
        ]
        batches = mutants_gate.batch_groups(mappings)
        self.assertEqual([b[0] for b in batches], ["fdshell", "sys"])
        self.assertEqual(batches[0][2], [Path("a.rs"), Path("m.rs")])
        # `--test-lib` absorbed: the lib target is already named.
        self.assertEqual(batches[0][1], ("--include-test", "fdshell"))

    def test_batch_groups_splits_when_lib_target_not_named(self):
        mappings = [
            mutants_gate.Mapping(Path("a.rs"), "fdshell", True, ()),
            mutants_gate.Mapping(Path("m.rs"), "fdshell", False, ("arith",)),
        ]
        batches = mutants_gate.batch_groups(mappings)
        self.assertEqual(
            [(b[0], b[1], b[2]) for b in batches],
            [
                ("fdshell", ("--test-lib",), [Path("a.rs")]),
                ("fdshell", ("--include-test", "arith"), [Path("m.rs")]),
            ],
        )


class ManifestHardeningTests(unittest.TestCase):
    def test_build_manifest_records_versions_and_classes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_source(root, "src/lib.rs", "pub fn f() {}\n")
            report = write_mutant_report(
                root / "out" / "gamma-report.json",
                [
                    {"id": "aa", "status": "Killed", "killedBy": ["m::tests::killer"]},
                    {"id": "bb", "status": "Timeout", "killedBy": []},
                    {"id": "cc", "status": "CompileError", "killedBy": []},
                ],
            )
            with mock.patch.object(
                mutants_gate, "tool_versions",
                return_value={"gamma": "cargo-gamma 0.9.3", "rustc": "rustc 1.99.0"},
            ), mock.patch.object(
                mutants_gate, "hints_sha256", return_value="abc"
            ):
                manifest = mutants_gate.build_manifest(
                    root, "fdshell", ("--test-lib",), [Path("src/lib.rs")], report
                )
            self.assertEqual(manifest["gamma_version"], "cargo-gamma 0.9.3")
            self.assertEqual(manifest["toolchain"], "rustc 1.99.0")
            self.assertEqual(manifest["hints_sha256"], "abc")
            classes = {m["id"]: m["class"] for m in manifest["mutants"]}
            self.assertEqual(classes, {"aa": "denominator", "bb": "denominator", "cc": "excluded"})

    def test_versions_match_rejects_drift(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_source(root, "src/lib.rs", "pub fn f() {}\n")
            with mock.patch.object(
                mutants_gate, "tool_versions",
                return_value={"gamma": "cargo-gamma 0.9.4", "rustc": "rustc 1.99.0"},
            ):
                self.assertFalse(
                    mutants_gate.versions_match(
                        root, {"gamma_version": "cargo-gamma 0.9.3", "toolchain": "rustc 1.99.0"}
                    )
                )
                self.assertTrue(mutants_gate.versions_match(root, {"mutants": []}))


class CliFlagTests(unittest.TestCase):
    def captured_batch(self, argv: list[str]) -> bool:
        captured: dict[str, bool] = {}

        def fake_run_gate(args, root, mappings):
            captured["batch"] = args.batch
            return 0

        mapping = mutants_gate.Mapping(Path("src/lib.rs"), "fdshell", True, ())
        with mock.patch.object(
            mutants_gate, "select_files", return_value=([Path("src/lib.rs")], {Path("src/lib.rs")})
        ), mock.patch.object(
            mutants_gate, "collect_mappings", return_value=([mapping], 0, 0)
        ), mock.patch.object(
            mutants_gate, "run_gate", side_effect=fake_run_gate
        ):
            self.assertEqual(mutants_gate.main(argv), 0)
        return captured["batch"]

    def test_batch_default_off(self):
        self.assertFalse(self.captured_batch(["--run", "src/lib.rs"]))

    def test_batch_flag_on(self):
        self.assertTrue(self.captured_batch(["--run", "--batch", "src/lib.rs"]))

    def test_reviewer_incremental_rejects_other_values(self):
        with self.assertRaises(SystemExit):
            mutants_gate.main(["--reviewer", "--reviewer-incremental", "maybe", "src/lib.rs"])


if __name__ == "__main__":
    unittest.main()
