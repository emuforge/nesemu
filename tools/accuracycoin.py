#!/usr/bin/env python3
"""Runs AccuracyCoin (MIT, Chris Siebert) and says which of its tests pass.

    tools/accuracycoin.py FOLDER BUILD [ARGS...]

FOLDER has its `AccuracyCoin.nes` and `AccuracyCoin.asm` (https://github.com/100thCoin/AccuracyCoin),
and BUILD is nesemu-dev. ARGS go to it, such as --headless. The names of the tests, and where in
memory their results are, come from its source. It is read until it has stopped changing.
"""

import re
import subprocess
import sys
from pathlib import Path


def tests_in(source):
    """Each test's name, and the address of its result."""
    lines = source.splitlines()
    place = re.compile(r"(result_\w+)\s*=\s*\$([0-9A-Fa-f]+)")
    addresses = {found[1]: int(found[2], 16) for line in lines if (found := place.match(line))}
    row = re.compile(r"\s*(?:table|tblf1|tblf2)\s+\"([^\"]*)\".*?(result_\w+)\s*,\s*\w+")
    tests, suite, started = [], None, False
    for line in lines:
        started = started or line.startswith("TestPages:")
        if not started:
            continue
        if found := re.match(r"Suite_(\w+):", line):
            suite = found[1]
        if (found := row.match(line)) and addresses.get(found[2], 0) >= 0x400:
            tests.append((f"{suite}/{found[1].strip()}", addresses[found[2]]))
        if suite and line.startswith(("NMI_Routine", "RESET")):
            break
    return tests


def results(folder, build, args):
    """The memory that has the results, once it has stopped changing."""
    before = b""
    for frames in range(3000, 27000, 3000):
        # At the top of the first page, Start runs every test.
        line = [build, "ram", str(folder / "AccuracyCoin.nes"), "--frames", str(frames)]
        line += ["--press", "200-210:8", *args]
        done = subprocess.run(line, capture_output=True, text=True, check=True)
        memory = bytes.fromhex(done.stdout.strip())[0x400:0x500]
        if memory == before and any(memory):
            return memory
        before = memory
    sys.exit("its results never stop changing")


def main():
    """Prints how many tests pass. The status is 0 only when all do."""
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    folder, build, *args = sys.argv[1:]
    folder = Path(folder)
    tests = tests_in((folder / "AccuracyCoin.asm").read_text(encoding="latin-1"))
    memory = results(folder, build, args)
    # Odd is a pass, 0 was not run, and $FF was skipped. Otherwise, it has the number of the error.
    wrong = {}
    for name, address in tests:
        value = memory[address - 0x400]
        if value in (0, 0xFF):
            wrong[name] = "not run" if value == 0 else "skipped"
        elif not value & 1:
            wrong[name] = f"error {value >> 2}"
    print(f"{len(tests) - len(wrong)} of {len(tests)} pass")
    for name, why in wrong.items():
        print(f"  {name}: {why}")
    sys.exit(0 if tests and not wrong else 1)


if __name__ == "__main__":
    main()
