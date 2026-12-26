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
                        {"name": "inner", "kind": ["lib"]},
                        {"name": "t1", "kind": ["test"]},
                    ],
                },
                {
                    "name": "outer",
                    "manifest_path": "/repo/Cargo.toml",
                    "targets": [{"name": "outer", "kind": ["lib"]}],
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


def sharded_args(tmp: Path, shards: int = 3) -> SimpleNamespace:
    return SimpleNamespace(
        shards=shards,
        jobs=2,
        profile=None,
        incremental=False,
        output=tmp / "out",
    )


class RunGroupShardedTests(unittest.TestCase):
    def test_all_shards_ok_then_merge(self):
        with tempfile.TemporaryDirectory() as tmp:
            args = sharded_args(Path(tmp))
            calls: list[list[str]] = []
            envs: list[dict[str, str] | None] = []

            def fake_run(argv, root, **kwargs):
                calls.append(argv)
                envs.append(kwargs.get("env"))
                return fake_proc(0)

            with mock.patch.object(mutants_gate, "run", side_effect=fake_run):
                status = mutants_gate.run_group_sharded(
                    args, Path(tmp), 7, "fdshell", ("--test-lib",), [Path("src/lib.rs")]
                )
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

    def test_failed_shard_skips_merge(self):
        with tempfile.TemporaryDirectory() as tmp:
            args = sharded_args(Path(tmp))
            calls: list[list[str]] = []

            def fake_run(argv, root, **kwargs):
                calls.append(argv)
                if "--shard-index" in argv and argv[argv.index("--shard-index") + 1] == "1":
                    return fake_proc(1, stderr="boom")
                return fake_proc(0)

            with mock.patch.object(mutants_gate, "run", side_effect=fake_run):
                status = mutants_gate.run_group_sharded(
                    args, Path(tmp), 0, "fdshell", ("--test-lib",), [Path("src/lib.rs")]
                )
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
                return fake_proc(0)

            with mock.patch.object(mutants_gate, "run", side_effect=fake_run):
                status = mutants_gate.run_group_sharded(
                    args, Path(tmp), 0, "fdshell", ("--test-lib",), [Path("src/lib.rs")]
                )
        self.assertEqual(status, 1)

    def test_missing_executable_during_merge_is_status_2(self):
        with tempfile.TemporaryDirectory() as tmp:
            args = sharded_args(Path(tmp))

            def fake_run(argv, root, **kwargs):
                if argv[:2] == ["cargo-gamma", "merge"]:
                    raise mutants_gate.GateError("`cargo-gamma` not found on PATH")
                return fake_proc(0)

            with mock.patch.object(mutants_gate, "run", side_effect=fake_run):
                status = mutants_gate.run_group_sharded(
                    args, Path(tmp), 0, "fdshell", ("--test-lib",), [Path("src/lib.rs")]
                )
        self.assertEqual(status, 2)


def gate_args(tmp: Path, shards: int = 1, dry_run: bool = False) -> SimpleNamespace:
    return SimpleNamespace(
        shards=shards,
        jobs=2,
        profile=None,
        incremental=False,
        output=Path(tmp) / "out",
        dry_run=dry_run,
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
            with (
                mock.patch.object(mutants_gate, "suite_baseline"),
                mock.patch.object(
                    mutants_gate, "run", return_value=fake_proc(0)
                ) as run,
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


if __name__ == "__main__":
    unittest.main()
