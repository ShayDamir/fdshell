#!/usr/bin/env python3
"""Unit tests for tools/mutants_gate.py (stdlib only, no nix wiring)."""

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

    def test_missing_binary_names_nix_build(self):
        with mock.patch.object(
            mutants_gate,
            "run",
            side_effect=mutants_gate.GateError("`cargo-gamma` not found on PATH"),
        ):
            with self.assertRaises(mutants_gate.GateError) as ctx:
                mutants_gate.mutated_files(Path("/repo"))
        self.assertIn("nix build .#cargo-gamma", str(ctx.exception))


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
