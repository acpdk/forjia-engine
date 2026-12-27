#!/usr/bin/env python3
"""Tests of the checks in this folder: `python3 scripts/test_checks.py`."""

import unittest
from datetime import datetime, timedelta, timezone
from unittest.mock import patch

import check_crates
import check_repository as repository

NOW = datetime(2026, 1, 31, tzinfo=timezone.utc)
TABLE = "# T\n\n| Guarantee | Tests |\n|---|---|\n"


def release(version, days, yanked=False):
    day = NOW - timedelta(days=days)
    return {"vers": version, "yanked": yanked, "pubtime": day.strftime("%Y-%m-%dT%H:%M:%SZ")}


class Repository(unittest.TestCase):
    def test_finds_conflict_markers_and_hidden_characters(self):
        self.assertEqual(repository.text_problems("a.md", "a\t\u00a0b\r\n=======\n| a |\n"), [])
        for line in ["<<<<<<< HEAD", "||||||| base", ">>>>>>> main", "a\u202eb", "a\u200bb", "\ufeffa"]:
            self.assertEqual(len(repository.text_problems("a.md", f"a\n{line}\n")), 1, repr(line))

    def test_limits_only_code_files(self):
        limit = "a\n" * repository.MAX_LINES
        self.assertEqual(repository.text_problems("a.rs", limit), [])
        self.assertEqual(len(repository.text_problems("a.rs", limit + "a\n")), 1)
        self.assertEqual(repository.text_problems("a.md", limit + "a\n"), [])

    def test_a_guarantee_needs_a_test_that_exists(self):
        def problems(row):
            return repository.guarantee_problems(f"{TABLE}{row}\n\n| a | b |\n", {"a/b.rs": ["it_works"]})

        self.assertEqual(problems("| G \\| H | `it_works`, run by `ci-fast` |"), [])
        self.assertEqual(problems("| G | every test in `a/b.rs` |"), [])
        for cell in ["`it_fails`", "`a/c.rs`", "by hand", "`ci-fast`", "`it_works`, `gone`"]:
            for row in [f"| G | {cell} |", f" G | {cell}"]:
                self.assertEqual(len(problems(row)), 1, row)
        self.assertEqual(len(repository.guarantee_problems("no table", {})), 1)

    def test_only_functions_marked_as_tests_count(self):
        code = "#[test]\n#[ignore = \"slow\"]\nfn a_b() {}\nfn c_d() {}\n"
        self.assertEqual(repository.TEST.findall(code), ["a_b"])

    def test_a_debt_row_that_is_named_exists_once(self):
        debt = f"{TABLE}| E1 | x |\n"
        self.assertEqual(repository.debt_problems({"a.md": "(E1)"}, debt), [])
        self.assertEqual(len(repository.debt_problems({"a.md": "(E2)"}, debt)), 1)
        self.assertEqual(len(repository.debt_problems({}, debt + "| E1 | y |\n")), 1)


class Crates(unittest.TestCase):
    def test_reads_only_the_crates_of_the_registry(self):
        lock = (
            '[[package]]\nname = "own"\nversion = "0.1.0"\n\n'
            f'[[package]]\nname = "a"\nversion = "1.0.0"\nsource = "{check_crates.REGISTRY}"\n'
            '[[patch.unused]]\nname = "b"\nversion = "2.0.0"\n'
        )
        self.assertEqual(check_crates.locked(lock), {("a", "1.0.0")})

    def test_finds_a_crate_in_the_index(self):
        for name, path in [("a", "1/a"), ("ab", "2/ab"), ("abc", "3/a/abc"), ("Abcde", "ab/cd/abcde")]:
            self.assertEqual(check_crates.index_path(name), path)

    def test_a_new_version_waits(self):
        listed = [release("1.0.0", 7), release("1.0.1", 6)]
        self.assertIsNone(check_crates.young_problem("a", "1.0.0", listed, NOW))
        self.assertIn("younger", check_crates.young_problem("a", "1.0.1", listed, NOW))
        self.assertIn("not on", check_crates.young_problem("a", "2.0.0", listed, NOW))
        with patch.dict(check_crates.EARLY, {("a", "1.0.1"): "RUSTSEC-2026-0001"}):
            self.assertIsNone(check_crates.young_problem("a", "1.0.1", listed, NOW))

    def test_only_an_old_stable_release_makes_a_crate_outdated(self):
        def problem(*listed):
            return check_crates.outdated_problem("a", "1.9.0", listed, NOW)

        self.assertIn("1.10.0", problem(release("1.10.0", 31)))
        for item in [
            release("1.10.0", 30),
            release("1.10.0", 99, yanked=True),
            release("2.0.0-rc.1", 99),
            release("1.8.9", 99),
        ]:
            self.assertIsNone(problem(item), item)
        with patch.dict(check_crates.HELD, {"a": ("2.0.0", "2026-12-31", "reason")}):
            self.assertIsNone(problem(release("2.0.0", 99)))
            self.assertIn("1.10.0", problem(release("1.10.0", 99)))

    def test_a_hold_is_reviewed_on_its_day(self):
        for day, count in [("2026-01-31", 1), ("2026-02-01", 0)]:
            with (
                patch.dict(check_crates.HELD, {"a": ("2.0.0", day, "reason")}),
                patch.object(check_crates, "direct_dependencies", return_value=[]),
            ):
                self.assertEqual(len(check_crates.check_outdated(NOW)[0]), count, day)

    def test_an_exception_for_a_crate_that_left_is_stale(self):
        with (
            patch.dict(check_crates.EARLY, {("no-such-crate", "1.0.0"): "RUSTSEC-2026-0001"}),
            patch.object(check_crates, "output", return_value=""),
            patch.object(check_crates, "releases", return_value=[]),
        ):
            found = check_crates.check_age("main", NOW)[0]
        self.assertIn("no-such-crate 1.0.0 is in EARLY but not in Cargo.lock; remove it", found)


if __name__ == "__main__":
    unittest.main()
