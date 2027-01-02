#!/usr/bin/env python3
"""Tests of the checks in this folder: `python3 scripts/test_checks.py`."""

import json
import tempfile
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest.mock import patch

import check_crates
import check_pictures
import check_repository as repository
import compare_speed
import compare_work
import play_android
import published
import slow_tests
import test_together
import windows_driver

NOW = datetime(2026, 1, 31, tzinfo=timezone.utc)
TABLE = "# T\n\n| Guarantee | Tests |\n|---|---|\n"


def release(version, days, yanked=False):
    day = NOW - timedelta(days=days)
    return {"vers": version, "yanked": yanked, "pubtime": day.strftime("%Y-%m-%dT%H:%M:%SZ")}


class WindowsDriver(unittest.TestCase):
    def test_only_what_needs_it_runs_beside_it_and_another_package_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            driver = Path(folder) / "driver" / windows_driver.NAME
            needs, other = (Path(folder) / it for it in ("prepared-1a2b.exe", "water-1a2b.exe"))
            needs.write_bytes(b"program")
            self.assertEqual(windows_driver.beside(needs, driver), needs)
            driver.parent.mkdir()
            driver.write_bytes(b"driver")
            for _ in range(2):
                there = windows_driver.beside(needs, driver)
                self.assertEqual((there.parent, there.read_bytes()), (driver.parent, b"program"))
            self.assertEqual(windows_driver.beside(other, driver), other)
        with self.assertRaises(SystemExit):
            windows_driver.driver_in(b"another")


class Pictures(unittest.TestCase):
    def test_a_few_other_pixels_are_the_same_picture_and_a_row_is_not(self):
        grey = [[(100, 100, 100)] * 64 for _ in range(64)]
        self.assertEqual(check_pictures.difference(grey, grey), (0, 0))
        dots = [list(row) for row in grey]
        dots[5][7] = (200, 100, 100)
        share, square = check_pictures.difference(grey, dots)
        self.assertLess(share, check_pictures.MOST_DIFFERENT)
        self.assertLess(square, check_pictures.SQUARE_TOLERANCE)
        dots[9] = [(100, 0, 100)] * 64
        self.assertGreater(check_pictures.difference(grey, dots)[0], check_pictures.MOST_DIFFERENT)

    def test_a_soft_change_of_a_part_and_another_size_are_other_pictures(self):
        grey = [[(100, 100, 100)] * 64 for _ in range(64)]
        lighter = [[(111, 111, 111)] * 16 + [(100, 100, 100)] * 48 for _ in range(64)]
        self.assertGreater(check_pictures.difference(grey, lighter)[1], check_pictures.SQUARE_TOLERANCE)
        self.assertEqual(check_pictures.difference(grey, grey[:32]), (1, 255))


class Together(unittest.TestCase):
    def test_runs_the_programs_with_tests_where_cargo_does(self):
        def message(program, is_test):
            return json.dumps({"reason": "compiler-artifact", "executable": program,
                               "manifest_path": "/a/b/Cargo.toml", "profile": {"test": is_test}})

        messages = [message("/t/works", True), message("/t/game", False), message(None, True),
                    '{"reason": "build-finished"}', "a line of a build script"]
        found = test_together.programs_of("\n".join(messages).encode())
        self.assertEqual([(program, folder.as_posix()) for program, folder in found], [("/t/works", "/a/b")])


class Speed(unittest.TestCase):
    def test_only_a_change_that_costs_more_is_told(self):
        def is_slower(now, longest=30.0):
            before = [{"picture": time, "longest": 30.0, "tick": 0.1} for time in (10.0, 10.2, 14.0)]
            now = [{"picture": time, "longest": longest, "tick": 0.1} for time in now]
            return compare_speed.compare(before, now, limit=5)["is_slower"]

        self.assertFalse(is_slower([10.1, 10.1, 19.0]), "one round with bad luck")
        self.assertTrue(is_slower([11.0, 11.1, 15.2]))
        self.assertFalse(is_slower([8.0, 8.0, 8.0]))
        self.assertTrue(is_slower([10.0, 10.2, 14.0], longest=60.0), "a new stutter")


class Work(unittest.TestCase):
    BEFORE = compare_work.work_of([8_000_000, 6_000_000, 2_400_000, 2_000_000, 2_000_000], pictures=4)

    def grew(self, **changed):
        """`others` are three pictures, and what no change names stays as it was."""
        return compare_work.compare(self.BEFORE, {**self.BEFORE, **changed})["grew"]

    def test_what_comes_before_the_first_picture_is_apart(self):
        self.assertEqual(self.BEFORE, {"prepare": 8_000_000, "first": 6_000_000,
                                       "others": [2_400_000, 2_000_000, 2_000_000]})

    def test_what_is_drawn_to_load_a_level_is_of_the_first_picture(self):
        work = compare_work.work_of([8, 5, 2, 3, 4], pictures=3)
        self.assertEqual(work, {"prepare": 8, "first": 7, "others": [3, 4]})

    def test_only_what_grew_over_its_limit_is_told(self):
        self.assertEqual(self.grew(), [])
        self.assertEqual(self.grew(prepare=8_080_000, others=[2_000_000, 2_004_000, 2_004_000]), [])
        self.assertEqual(self.grew(prepare=8_800_000), ["prepare"], "longer shaders")
        self.assertEqual(self.grew(others=[2_424_000, 2_020_000, 2_020_000]), ["picture"])
        self.assertEqual(self.grew(others=[2_400_000, 2_300_000, 2_000_000]), ["worst"],
                         "a new stutter, smaller than the largest picture")

    def test_a_known_cost_needs_its_reason(self):
        self.assertEqual(compare_work.reasons_in("feat: rain\n\nCosts-more: wet ground\nSigned-off-by: A"),
                         ["wet ground"])
        self.assertEqual(compare_work.reasons_in("Costs-more:\nIt says Costs-more: nothing"), [])


class SlowTests(unittest.TestCase):
    def test_reads_the_seconds_of_each_program(self):
        log = ("2027-01-01T12:54:14.9Z lights-99750431a67bfc16: ok in 72 s\r\n"
               "2027-01-01T12:54:15.9Z lights-99750431a67bfc17: FAILED with -1 in 8 s\n"
               "2027-01-01T12:54:16.9Z 2 programs with tests passed\n")
        self.assertEqual(slow_tests.times_in(log), {"lights": 80})

    def test_a_slow_computer_is_not_a_slow_test(self):
        before = [{"still": 40, "quick": 1, "new": 90}] + [{"still": seconds, "quick": 1} for seconds in (45, 80, 300)]
        self.assertEqual(slow_tests.slow_ones({"still": 160, "quick": 50, "new": 900}, before), [])
        self.assertEqual(slow_tests.slow_ones({"still": 270}, before), [("still", 270, 80)])


class SlowPhone:
    """The Android of `play_android.py`, which shows what the finger does `delay` seconds later."""

    def __init__(self, delay, draws_knob=True):
        self.delay, self.draws_knob = delay, draws_knob
        self.now, self.touches = 0.0, []

    def monotonic(self):
        return self.now

    def sleep(self, seconds):
        self.now += seconds

    def touch(self, action, _x, _y):
        self.touches.append((self.now, action))

    def screen(self):
        self.now += 0.1
        seen = [action for when, action in self.touches if when + self.delay <= self.now]
        is_pushed = self.draws_knob and seen and seen[-1] != "UP"
        # What moves in the game is in the first number of each picture.
        return self.now, is_pushed

    def pushes(self, count):
        with patch.multiple(play_android, time=self, touch=self.touch, screen=self.screen,
                            middle_of=lambda picture: picture[0], is_running=lambda: True,
                            shows_knob=lambda picture: bool(picture[1])):
            return [play_android.push_and_look(0, 0, 1) for _ in range(count)]


class Android(unittest.TestCase):
    def test_the_stick_is_seen_however_slow_the_phone_draws(self):
        for delay in (0.0, 0.6, 1.2, 2.5):
            self.assertEqual(SlowPhone(delay).pushes(3), [(True, True)] * 3, delay)

    def test_a_stick_that_is_not_drawn_is_told(self):
        self.assertEqual(SlowPhone(0.6, draws_knob=False).pushes(3), [(True, False)] * 3)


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
            documents = {"docs/guarantees.md": f"{TABLE}{row}\n\nText.\n"}
            return repository.guarantee_problems(documents, {"a/b.rs": ["it_works"]})

        self.assertEqual(problems("| G \\| H | `it_works`, run by `ci-fast` |"), [])
        self.assertEqual(problems("| G | every test in `a/b.rs` |"), [])
        for cell in ["`it_fails`", "`a/c.rs`", "by hand", "`ci-fast`", "`it_works`, `gone`"]:
            for row in [f"| G | {cell} |", f" G | {cell}"]:
                self.assertEqual(len(problems(row)), 1, row)
        self.assertEqual(len(problems("| G | `it_works` |\n\n| G | `gone` |")), 1)
        self.assertEqual(len(repository.guarantee_problems({"docs/guarantees.md": "no table"}, {})), 1)
        self.assertEqual(len(repository.guarantee_problems({}, {})), 1)

    def test_every_file_of_guarantees_is_checked(self):
        texts = {f"docs/{name}.md": f"{TABLE}| G | `{test}` |\n"
                 for name, test in [("guarantees", "it_works"), ("guarantees/light", "gone")]}
        documents = repository.register(texts, "guarantees")
        found = repository.guarantee_problems(documents, {"a.rs": ["it_works"]})
        self.assertEqual(found, ["docs/guarantees/light.md: `gone` is no test"])

    def test_only_functions_marked_as_tests_count(self):
        code = "#[test]\n#[ignore = \"slow\"]\nfn a_b() {}\nfn c_d() {}\n"
        self.assertEqual(repository.TEST.findall(code), ["a_b"])

    def test_a_debt_row_that_is_named_exists_once(self):
        def problems(text, **files):
            debt = {"docs/debt.md": f"{TABLE}| E1 | x |\n"}
            debt.update({f"docs/debt/{name}.md": f"{TABLE}{row}\n" for name, row in files.items()})
            return repository.debt_problems({"a.md": text}, debt)

        self.assertEqual(problems("(E1)"), [])
        self.assertEqual(problems("(E1) (E2)", E2="| E2 | y |"), [])
        self.assertEqual(len(problems("(E2)")), 1)
        self.assertEqual(len(problems("", E1="| E1 | y |")), 1)
        for row in ["| E3 | y |", "| E2 | y |\n| E3 | z |"]:
            self.assertEqual(len(problems("", E2=row)), 1, row)
        self.assertEqual(len(problems("", light="| light | y |")), 1)

    def test_a_register_is_its_document_and_its_folder(self):
        texts = {"docs/debt.md": "a", "docs/debt/E2.md": "b", "docs/debts.md": "c", "debt.md": "d"}
        self.assertEqual(list(repository.register(texts, "debt")), ["docs/debt.md", "docs/debt/E2.md"])

    def test_a_link_leads_to_a_file_or_a_heading(self):
        def problems(text):
            documents = {"docs/a.md": f"# A `b`, c!\n\n## Twice\n\n## Twice\n\n{text}\n", "b.md": "# B\n"}
            return repository.link_problems(documents, [*documents, "games/x/y.rs"])

        for link in ["#a-b-c", "#twice-1", "../b.md", "../b.md#b", "../games/x", "../games/x/y.rs#L3", "https://a.b/c#d"]:
            self.assertEqual(problems(f"[x]({link})"), [], link)
        for link in ["#a", "#twice-2", "b.md", "../b.md#c", "../games/z", "../../b.md"]:
            self.assertEqual(len(problems(f"[x]({link})")), 1, link)
        self.assertEqual(problems("`[x](gone.md)`\n\n```sh\n# A\n[x](gone.md)\n```"), [])
        self.assertEqual(len(problems("[x](#d)\n\n```sh\n# d\n```")), 1)

    def test_the_manual_names_every_crate(self):
        paths = ["crates/a/Cargo.toml", "crates/a/src/lib.rs", "games/b/Cargo.toml"]
        self.assertEqual(repository.crate_problems("| `crates/a` | x |", paths), [])
        self.assertEqual(len(repository.crate_problems("| `crates/ab` | x |", paths)), 1)


class Published(unittest.TestCase):
    SOURCE = """// The secret of the lava.
fn cracks(place: vec3f) -> f32 { return place.x; } /* one /* inside */ other */
  fn light(at: At, facing: f32) -> f32 {
    let warmth = at.numbers.heat - -1.5e3; // hot
    var max = 1;
    return max(warmth, cracks(at.own)) * moss;
}
"""

    def test_a_material_loses_its_comments_and_its_own_names_only(self):
        known = {"at", "At", "light", "facing", "moss", "heat"}
        quiet = published.quiet_material(self.SOURCE, known)
        self.assertEqual(quiet, "fn n0(n1: vec3f) -> f32 { return n1.x; }\n"
                                "fn light(at: At, facing: f32) -> f32 {\n"
                                "let n2 = at.numbers.heat - -1.5e3;\n"
                                "var max = 1;\nreturn max(n2, n0(at.own)) * moss;\n}\n")

    def test_new_names_are_not_in_the_file_yet(self):
        quiet = published.quiet_material("const long = 1; const n1 = long * n0;", {"n1"})
        self.assertEqual(quiet, "const n2 = 1; const n1 = n2 * n0;\n")

    def test_a_package_has_what_its_command_line_names_and_nothing_hidden(self):
        names = [".env", "src", "inputs", "promises.json", "scenes"]
        self.assertEqual(published.left_out(["play"])("game", names), set(names) - {"scenes"})
        named = published.left_out(["run", "--inputs", "inputs/win.json"])("game", names)
        self.assertEqual(named, {".env", "src", "promises.json"})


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
