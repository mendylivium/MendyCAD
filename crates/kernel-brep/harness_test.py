#!/usr/bin/env python3
"""stress.py and compare.py held against made-up programs that answer well,
badly or not at all: in STRICT mode only a full and right comparison may
pass. Run by `cargo test -p mendy-kernel-brep --test harness`, or by itself.
"""
import os, pathlib, subprocess, sys, tempfile, unittest

HERE = pathlib.Path(__file__).resolve().parent

# A program like `stress`: stress <kind> <first> <count>. What it does is
# set by the text after the template, run for each case with seed and kind.
TEMPLATE = """#!{py}
import sys, time, os
kind, first, count = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
def step(seed, i, v="1.000000", m=None, bad=""):
    m = v if m is None else m
    print(f"{{seed}}.{{i}}|{{kind}}|{{v}}|6.00000|6|0|{{m}}|{{bad}}", flush=True)
def turned_down(seed, i):
    print(f"{{seed}}.{{i}}|{{kind}}|-|-|-|0|-|cannot", flush=True)
def end(seed, n, how="ok"):
    print(f"{{seed}}.end|{{kind}}|{{n}}|{{how}}", flush=True)
for seed in range(first, first + count):
{body}
"""


def mock(folder, name, body):
    p = pathlib.Path(folder) / name
    p.write_text(TEMPLATE.format(py=sys.executable, body="\n".join("    " + l for l in body.strip().splitlines())))
    p.chmod(0o700)
    return str(p)


def sh(folder, name, text):
    p = pathlib.Path(folder) / name
    p.write_text("#!/bin/sh\n" + text + "\n")
    p.chmod(0o700)
    return str(p)


GOOD = "[step(seed, i) for i in range(1, 6)]; end(seed, 5)"


class Stress(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.d = self.tmp.name
        self.good = mock(self.d, "good", GOOD)

    def tearDown(self):
        self.tmp.cleanup()

    def run_it(self, occt, ours, kinds="bool", first=0, count=3):
        r = subprocess.run([sys.executable, str(HERE / "stress.py"), occt, ours, kinds, str(first), str(count)],
                           env={**os.environ, "STRICT": "1", "CACHE": "", "LIMIT": "3", "JOBS": "2"}, capture_output=True, text=True, timeout=120)
        return r.returncode, r.stdout + r.stderr

    def passes(self, occt, ours, **k):
        code, out = self.run_it(occt, ours, **k)
        self.assertEqual(code, 0, out)

    def fails(self, occt, ours, word=None, **k):
        code, out = self.run_it(occt, ours, **k)
        self.assertNotEqual(code, 0, out)
        if word:
            self.assertIn(word, out)
        return out

    def test_alike_passes(self):
        self.passes(self.good, self.good)
        self.passes(self.good, self.good, kinds="bool,grid", first=7, count=23)

    def test_four_false_successes_of_the_review(self):
        empty = sh(self.d, "empty", "exit 0")
        crash = sh(self.d, "crash", "exit 2")
        partial = sh(self.d, "partial", 'echo "0.1|bool|1|6|6|0|1|"')
        for a, b in [(empty, empty), (empty, partial), (crash, crash), (partial, partial)]:
            self.fails(a, b, count=2)

    def test_whole_seed_missing_on_both_sides(self):
        skip = mock(self.d, "skip", "if seed == 1: continue\n" + GOOD)
        self.fails(skip, skip, "NO END")

    def test_missing_reference_is_not_a_reference_failure(self):
        self.fails(sh(self.d, "empty", "exit 0"), self.good, "OCCT")

    def test_ours_died_hangs_panics_or_stops_early(self):
        died = mock(self.d, "died", "if seed == 1: step(seed, 1); os._exit(3)\n" + GOOD)
        out = self.fails(self.good, died, "DIED")
        hangs = mock(self.d, "hangs", "if seed == 1: step(seed, 1); time.sleep(30)\n" + GOOD)
        self.fails(self.good, hangs, "HANGS")
        panic = mock(self.d, "panic", "if seed == 1: step(seed, 1); end(seed, 1, 'PANIC'); continue\n" + GOOD)
        self.fails(self.good, panic, "PANIC")
        short = mock(self.d, "short", "[step(seed, i) for i in range(1, 4)]; end(seed, 5)")
        self.fails(self.good, short, "STEPS")

    def test_after_a_death_the_rest_still_runs(self):
        died = mock(self.d, "died", "if seed == 0 and os.environ.get('ONCE') is None: os._exit(3)\n" + GOOD)
        out = self.fails(self.good, died, count=4)
        self.assertIn("ours incomplete 1", out)

    def test_numbers_not_finite(self):
        for v in ("nan", "inf", "junk"):
            self.fails(self.good, mock(self.d, "n" + v, f"step(seed, 1, m='{v}'); [step(seed, i) for i in range(2, 6)]; end(seed, 5)"), "BROKEN")

    def test_ours_turns_down_what_occt_makes(self):
        self.fails(self.good, mock(self.d, "no", "turned_down(seed, 1); end(seed, 1)"), "OURS")

    def test_both_turn_it_down_is_no_fault(self):
        no = mock(self.d, "no", "turned_down(seed, 1); end(seed, 1)")
        self.passes(no, no)

    def test_occt_turns_down_what_ours_makes(self):
        self.passes(mock(self.d, "no", "turned_down(seed, 1); end(seed, 1)"), self.good)

    def test_a_step_left_out_is_not_a_step_turned_down(self):
        gap = mock(self.d, "gap", "step(seed, 1); step(seed, 2); step(seed, 4); step(seed, 5); end(seed, 5)")
        self.fails(self.good, gap, "STEPS")

    def test_empty_result_is_a_result(self):
        empty = mock(self.d, "nil", "step(seed, 1); step(seed, 2, v='0.000000'); [step(seed, i) for i in range(3, 6)]; end(seed, 5)")
        self.passes(empty, empty)
        # Nothing made by one, and no line at all by the other, are not alike.
        none = mock(self.d, "none", "step(seed, 1); [step(seed, i) for i in range(3, 6)]; end(seed, 5)")
        self.fails(empty, none)

    def test_differs_or_not_valid(self):
        self.fails(self.good, mock(self.d, "big", "step(seed, 1, v='2.000000'); [step(seed, i) for i in range(2, 6)]; end(seed, 5)"), "DIFFER")
        self.fails(self.good, mock(self.d, "inv", "step(seed, 1, bad='not valid'); [step(seed, i) for i in range(2, 6)]; end(seed, 5)"), "NOT VALID")

    def test_our_own_note(self):
        self.fails(self.good, mock(self.d, "note", "print(f'{seed}.0|{kind}|1|-|-|0|-|should be 2'); " + GOOD), "NOTE")

    def test_nothing_to_compare(self):
        self.fails(self.good, os.path.join(self.d, "not-there"), "no program")
        self.fails(self.good, self.good, "no such kinds", kinds="boool")
        self.fails(self.good, self.good, "no cases", count=0)


class Compare(unittest.TestCase):
    def test_no_parts_found_fails_when_strict(self):
        with tempfile.TemporaryDirectory() as d:
            r = subprocess.run([sys.executable, str(HERE / "compare.py"), d], env={**os.environ, "STRICT": "1"}, capture_output=True, text=True, timeout=60)
            self.assertNotEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertIn("no parts found", r.stdout)


if __name__ == "__main__":
    unittest.main()
