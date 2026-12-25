#!/usr/bin/env python3
"""Unit tests for tools/mutants_gate.py (stdlib only, no nix wiring)."""

import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import mutants_gate


def fake_proc(returncode, stdout="", stderr=""):
    return SimpleNamespace(returncode=returncode, stdout=stdout, stderr=stderr)


class ParseNextestFailuresTests(unittest.TestCase):
    def test_lib_and_integration_fail_lines(self):
        text = (
            "        FAIL [   0.004s] fdshell tests::run::umask_set_via_run_one\n"
            "        FAIL [   0.010s] fdshell::arrays a_bracket_read_is_an_element\n"
            "     Summary [   0.014s] 5 tests run: 3 passed, 2 failed\n"
        )
        self.assertEqual(
            mutants_gate.parse_nextest_failures(text),
            [
                "fdshell tests::run::umask_set_via_run_one",
                "fdshell::arrays a_bracket_read_is_an_element",
            ],
        )

    def test_noise_and_duplicates(self):
        text = (
            " Nextest run ID abc with nextest profile: default\n"
            "        FAIL [   0.004s] fdshell tests::run::red_row\n"
            "  stdout ───\n"
            "    test tests::run::red_row ... FAILED\n"
            "        FAIL [   0.004s] fdshell tests::run::red_row\n"
            "error: test run failed\n"
        )
        self.assertEqual(
            mutants_gate.parse_nextest_failures(text),
            ["fdshell tests::run::red_row"],
        )

    def test_green_output_has_no_failures(self):
        self.assertEqual(
            mutants_gate.parse_nextest_failures(
                "     Summary [   0.027s] 14 tests run: 14 passed, 5131 skipped\n"
            ),
            [],
        )


class GroupBaselineArgvTests(unittest.TestCase):
    def test_packages_sorted_and_deduplicated(self):
        argv = mutants_gate.group_baseline_argv(
            ["sys", "fdshell", "sys"], ("--lib", "--test", "arrays"),
            "test(/^tests::run::/)",
        )
        self.assertEqual(
            argv,
            [
                "cargo", "nextest", "run",
                "-p", "fdshell", "-p", "sys",
                "--lib", "--test", "arrays",
                "--status-level", "fail",
                "--show-progress", "none",
                "--no-fail-fast",
                "-E", "test(/^tests::run::/)",
            ],
        )


class CheckGroupBaselineTests(unittest.TestCase):
    def _mappings(self):
        return [
            mutants_gate.Mapping(
                Path("safe/fdshell/src/run_dispatch.rs"),
                "fdshell",
                ("--lib",),
                "test(/^tests::run::/)",
            ),
            mutants_gate.Mapping(
                Path("unsafe/sys/src/lib.rs"),
                "sys",
                ("--lib",),
                "binary(close)",
            ),
        ]

    def test_green_baseline_returns_no_red_rows(self):
        with mock.patch.object(
            mutants_gate, "run", return_value=fake_proc(0, stdout="ok\n")
        ) as run:
            red = mutants_gate.check_group_baseline(
                self._mappings(), ("--lib",), "(a) | (b)", Path("/repo")
            )
        self.assertEqual(red, [])
        self.assertEqual(run.call_args.args[0][0:3], ["cargo", "nextest", "run"])
        self.assertTrue(run.call_args.kwargs["capture"])
        # No env override: the inherited environment is the point of the check.
        self.assertNotIn("env", run.call_args.kwargs)

    def test_red_rows_are_named(self):
        stderr = "        FAIL [   0.004s] fdshell tests::run::export_set_env_var\n"
        with mock.patch.object(
            mutants_gate, "run", return_value=fake_proc(100, stderr=stderr)
        ):
            red = mutants_gate.check_group_baseline(
                self._mappings(), ("--lib",), "(a)", Path("/repo")
            )
        self.assertEqual(red, ["fdshell tests::run::export_set_env_var"])

    def test_nonzero_without_parseable_rows_still_aborts(self):
        with mock.patch.object(
            mutants_gate, "run", return_value=fake_proc(101, stderr="error: boom\n")
        ):
            red = mutants_gate.check_group_baseline(
                self._mappings(), ("--lib",), "(a)", Path("/repo")
            )
        self.assertEqual(len(red), 1)
        self.assertIn("status 101", red[0])


if __name__ == "__main__":
    unittest.main()
