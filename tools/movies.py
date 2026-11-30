#!/usr/bin/env python3
"""Makes tool-assisted movies (TAS) into input for `nesemu-dev`, and finds the person's game for each.

    tools/movies.py convert MOVIE OUT.inp
    tools/movies.py match --movies FOLDER --games FOLDER... --out FOLDER [--jobs N]

It reads FM2 and FM3 (FCEUX), BK2 (BizHawk), FCM (FCEU), FMV (Famtasia) and Chimera's projects.
**A movie is read as it was recorded, or it is refused, with the reason.** Movies that start from a
state, need another device or turn the console off and on are refused. A paddle's numbers are not
known to mean the same here, so movies with one are refused too.

OUT.inp has 16 bytes for each frame: 1 for a reset, four controllers (A, B, select, start, up, down,
left and right, from bit 0), the light gun's x and y, its trigger, two bytes for the Power Pad, and
6 that are 0. **nesemu lets go of opposite directions on a D-pad, and some movies hold them.** Such
a movie can lose sync, and `match` says how many there are.

`match` takes a movie's hash of its game from the movie itself, so it works with any collection. It
tries the hash of the file, and of it without its header. Then it tries the header that older sets
gave the same data, so that a match shows that the data are the same. It writes ID.inp for each
movie, `cases.json` for forge's `tools/builds.py`, and `left-out.json` with the reasons. A movie
without a hash (FMV) has to be converted by itself. Games are only read into memory, and nothing about
them is sent anywhere. **The output has names and paths of games, so keep it outside of every
repository.** Credit each movie's authors, with its license and a link, wherever its results are shown.
"""

import argparse
import base64
import hashlib
import json
import os
import re
import struct
import sys
import zipfile
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

BUTTONS = ("A", "B", "Select", "Start", "Up", "Down", "Left", "Right")
BIT = {name: bit for bit, name in enumerate(BUTTONS)}
# The letters that BK2 and Chimera have for each button. A letter has to be the button's own.
LETTERS = {"A": "A", "B": "B", "Select": "sS", "Start": "ST"} | {n: n[0] for n in BUTTONS[4:]}
KINDS = (".fm2", ".fm3", ".bk2", ".fcm", ".fmv", ".chimeraproject")
RESET, POWER = 1, 2


class Refused(Exception):
    """Why a movie is not used."""


class Frame:
    """What the players do in a frame."""

    __slots__ = ("aim", "command", "mat", "pads", "trigger")

    def __init__(self, command=0, pads=(0, 0, 0, 0)):
        self.command, self.pads = command, [*pads]
        self.aim, self.trigger, self.mat = [0, 0], 0, 0

    def pack(self):
        """The frame's 16 bytes."""
        return bytes([self.command, *self.pads, *self.aim, self.trigger]) + struct.pack("<H6x", self.mat)


def fm2(raw):
    """FCEUX's movies. FM3 has the same header, and bytes in place of text."""
    start = raw.index(b"\n|") + 1
    head = {}
    for line in raw[:start].decode("utf-8", "replace").splitlines():
        name, _, value = line.partition(" ")
        head.setdefault(name, value.strip())
    if "savestate" in head or any(head.get(k, "0") not in ("", "0") for k in ("FDS", "fourscore", "microphone")):
        raise Refused("it needs a state, a disk, four controllers or a microphone")
    ports = [int(head.get(name) or 0) for name in ("port0", "port1")]
    if any(port not in (0, 1) for port in ports):
        raise Refused(f"it needs other devices: {ports}")
    binary, other = head.get("binary") == "1", head.get("port2", "0") not in ("", "0")
    frames = []
    if binary:
        size, count = 1 + sum(ports), int(head["length"])
        data = raw[start + 1 :][: size * count]
        if other or len(data) != size * count:
            raise Refused("another device, or fewer frames than its header says")
        for at in range(0, len(data), size):
            pads = iter(data[at + 1 : at + size])
            frames.append(Frame(data[at], [next(pads) if port else 0 for port in ports] + [0, 0]))
        return frames, head.get("palFlag") == "1"
    for line in raw[start:].decode("latin1").splitlines():
        if not line:
            continue
        parts = line.split("|")
        # Some have a number for a third device that nothing was plugged in for.
        if not line.startswith("|") or len(parts) < 5 or other and parts[4].strip():
            raise Refused(f"frame {len(frames)} has something else")
        frame = Frame(int(parts[1] or 0))
        for port, text in enumerate(parts[2:4]):
            if (len(text) != 8) if ports[port] else text.strip(". "):
                raise Refused(f"frame {len(frames)} has another number of buttons")
            for letter, bit in zip(text, range(7, -1, -1)):
                if ports[port] and letter not in ". ":
                    frame.pads[port] |= 1 << bit
        frames.append(frame)
    return frames, head.get("palFlag") == "1"


def press(frame, name, letter):
    """A button of BK2 or Chimera that is held."""
    if name in ("Reset", "Power"):
        # Their order has changed, and the letter says which one it is.
        if letter not in "rRP":
            raise Refused(f"{name} is {letter!r}")
        frame.command |= POWER if letter == "P" else RESET
        return
    button = re.fullmatch(r"P([1-4]) (\w+)", name)
    if button and button[2] in BIT:
        if letter not in LETTERS[button[2]]:
            raise Refused(f"{name} is {letter!r}")
        frame.pads[int(button[1]) - 1] |= 1 << BIT[button[2]]
    elif name == "P2 Fire":
        frame.trigger = 1
    elif mat := re.fullmatch(r"P2 PP(\d+)", name):
        frame.mat |= 1 << (int(mat[1]) - 1)
    else:
        raise Refused(f"it needs {name}")


def keyed(lines, groups, fewer=False):
    """Frames as text, in the order that these groups of names have."""
    aims, frames = {"P2 Zapper X": 0, "P2 Zapper Y": 1}, []
    for line in lines:
        parts, frame = line.split("|")[1:-1], Frame()
        if len(parts) > len(groups) or len(parts) < len(groups) - fewer:
            raise Refused(f"frame {len(frames)} has {len(parts)} parts for {len(groups)}")
        for part, names in zip(parts, groups):
            for name in names:
                if name in aims:
                    number = re.match(r"\s*(\d+),", part)
                    if not number or int(number[1]) > 255:
                        raise Refused(f"frame {len(frames)}: {name}")
                    frame.aim[aims[name]], part = int(number[1]), part[number.end() :]
                elif not part:
                    raise Refused(f"frame {len(frames)} is too short")
                else:
                    if part[0] not in ". ":
                        press(frame, name, part[0])
                    part = part[1:]
            if part:
                raise Refused(f"frame {len(frames)} is too long")
        frames.append(frame)
    return frames


def names_of(key):
    """The groups of names in a log's key. Each starts with a #, and can be empty."""
    return [[name for name in group.split("|") if name] for group in key[1:].split("#")]


def bk2_header(movie):
    """BizHawk's header: a name and its value in each line."""
    text = movie.read("Header.txt").decode("utf-8-sig", "replace")
    return dict(line.strip().partition(" ")[::2] for line in text.splitlines())


def bk2(path):
    """BizHawk's movies."""
    with zipfile.ZipFile(path) as movie:
        head, log = bk2_header(movie), movie.read("Input Log.txt").decode("utf-8", "replace")
        there = "SyncSettings.json" in movie.namelist()
        settings = movie.read("SyncSettings.json").decode("utf-8", "replace") if there else ""
    if any(head.get(k, "").lower() in ("1", "true") for k in ("StartsFromSavestate", "StartsFromSaveRam")):
        raise Refused("it starts from a state or a save")
    key = re.search(r"LogKey:([^\r\n]*)", log)
    key = key[1].strip() if key else ""
    # Some have no key. It is NesHawk's usual one, and each letter has to agree with it.
    pad = "|".join("P{} " + name for name in ("Up", "Down", "Left", "Right", "Start", "Select", "B", "A"))
    usual = f"#Power|Reset|#{pad}|#{pad}|".format(*[1] * 8, *[2] * 8)
    groups = names_of(key or usual)
    lines = [line for line in log.splitlines() if line.startswith("|")]
    unplugged = re.search(r'"NesRightPort":\s*"UnpluggedNES"', settings) is not None
    region = re.search(r'"RegionOverride":\s*(\d)', settings)
    pal = head.get("PAL") in ("1", "True") or region is not None and region[1] == "2"
    return keyed(lines, groups, fewer=unplugged or not key), pal


def chimera(raw, path):
    """Chimera's projects: an archive, or JSON by itself."""
    if raw.startswith(b"PK"):
        with zipfile.ZipFile(path) as movie:
            project = json.loads(movie.read("project.json"))
            log = movie.read("input.input").decode()
    else:
        project = json.loads(raw)
        log = "\n".join(project.get("inputs", {}).get("entries") or [project.get("input", "")])
    groups = project.get("inputs", {}).get("columns")
    if groups is None:
        key = re.search(r"LogKey:([^\r\n]*)", log)
        groups = names_of(key[1].strip()) if key else []
    lines = [line for line in log.splitlines() if line.startswith("|")]
    frames = keyed(lines, groups)
    # What was recorded beyond a movie's end can be left in a project.
    while len(frames) > 1 and frames[-1].pack() == Frame().pack():
        frames.pop()
    return frames, False


def fcm(raw):
    """FCEU's movies: each change of a button or command, with the frames since the last one."""
    if raw[:4] != b"FCM\x1a" or struct.unpack("<I", raw[4:8])[0] != 2 or not raw[8] & 2:
        raise Refused("another version, or it starts from a state")
    count, _, size, _, at = struct.unpack("<5I", raw[12:32])
    end, now, started, pads, frames = at + size, 0, False, [0, 0, 0, 0], []
    while at < end:
        change, extra = raw[at], raw[at] >> 5 & 3
        now += int.from_bytes(raw[at + 1 : at + 1 + extra], "little")
        at += 1 + extra
        frames += [Frame(0, pads) for _ in range(min(now, count) - len(frames))]
        if not change & 0x80:
            pads[change >> 3 & 3] ^= 1 << (change & 7)
        elif change & 0x1F in (1, 2) and now == 0:
            started = True
        elif change & 0x1F:
            raise Refused(f"command {change & 0x1F} at frame {now}")
    if not started:
        # The flag is also set in movies that load the state that is in them.
        raise Refused("it does not turn the console on or reset it at its start")
    frames += [Frame(0, pads) for _ in range(count - len(frames))]
    if any(frame.pads[2] or frame.pads[3] for frame in frames):
        raise Refused("it needs four controllers")
    return frames, bool(raw[8] & 4)


def fmv(raw):
    """Famtasia's movies: a byte in each frame for each controller that is used."""
    if raw[:4] != b"FMV\x1a" or raw[4] & 0x84 or raw[5] & 0x20:
        raise Refused("it starts from a state, or needs a disk")
    used = [pad for pad, bit in ((0, 0x80), (1, 0x40)) if raw[5] & bit]
    data, order = raw[144:], (7, 6, 4, 5, 1, 0, 2, 3)
    if not used or len(data) % len(used):
        raise Refused("it ends within a frame")
    frames = []
    for at in range(0, len(data), len(used)):
        frame = Frame()
        for pad, byte in zip(used, data[at:]):
            frame.pads[pad] = sum(1 << order[bit] for bit in range(8) if byte >> bit & 1)
        frames.append(frame)
    return frames, False


def convert(path):
    """A movie's frames, and whether it is for a PAL console."""
    raw, kind = path.read_bytes(), path.suffix.lower()
    readers = {
        ".fm2": lambda: fm2(raw),
        ".fm3": lambda: fm2(raw),
        ".bk2": lambda: bk2(path),
        ".fcm": lambda: fcm(raw),
        ".fmv": lambda: fmv(raw),
        ".chimeraproject": lambda: chimera(raw, path),
    }
    if kind not in readers:
        raise Refused(f"movies of kind {kind} are not read")
    try:
        frames, pal = readers[kind]()
    except (ValueError, KeyError, IndexError, struct.error, zipfile.BadZipFile) as error:
        raise Refused(f"it is damaged: {error}") from error
    if not frames:
        raise Refused("it has no frames")
    # A reset or a start at the first frame is how the movie starts.
    frames[0].command &= ~(RESET | POWER)
    if any(frame.command not in (0, RESET) for frame in frames):
        raise Refused("it turns the console off and on, or has another command")
    return frames, pal


def hashes_of(path):
    """What a movie says the hash of its game is. Not every kind says it."""
    kind, found = path.suffix.lower(), set()
    if kind in (".fm2", ".fm3"):
        line = re.search(rb"^romChecksum base64:(\S+)", path.read_bytes()[:65536], re.MULTILINE)
        found |= {base64.b64decode(line[1]).hex()} if line else set()
    elif kind == ".fcm":
        found.add(path.read_bytes()[32:48].hex())
    elif kind == ".bk2":
        with zipfile.ZipFile(path) as movie:
            head = bk2_header(movie)
        found |= {head[k].split(":")[-1].lower() for k in ("SHA1", "MD5") if head.get(k)}
    elif kind == ".chimeraproject":
        raw = path.read_bytes()
        if raw.startswith(b"PK"):
            with zipfile.ZipFile(path) as movie:
                raw = movie.read("project.json")
        found |= {file["sha1"].lower() for file in json.loads(raw).get("files", []) if file.get("sha1")}
    return found


def read_game(path):
    """A game, from its file or from a ZIP with one game in it."""
    if path.suffix.lower() == ".nes":
        return path.read_bytes()
    with zipfile.ZipFile(path) as archive:
        names = [name for name in archive.namelist() if name.lower().endswith(".nes")]
        return archive.read(names[0]) if len(names) == 1 else b""


def old_headers(game):
    """The headers that older sets can have for this data: other bits for name tables, the battery
    and the mapper, and other splits into program and patterns. A header changes no data."""
    mapper, size = game[6] >> 4 | game[7] & 0xF0, len(game) - 16
    splits = {(game[4], game[5])}
    for patterns in (0, 1, 2, 4, 8, 16, 32, 64):
        program, rest = divmod(size - patterns * 0x2000, 0x4000)
        if rest == 0 and 0 < program < 256:
            splits.add((program, patterns))
    for number in {mapper, 0, 1, 2, 3, 4, 7, 66, 206}:
        for program, patterns in splits if number == mapper else {(game[4], game[5])}:
            for flags in (0, 1, 2, 3, 8, 9, 10, 11):
                start = b"NES\x1a" + bytes([program, patterns, (number & 15) << 4 | flags])
                yield start + bytes([number & 0xF0]) + bytes(8)
                yield start + b"DiskDude!"


def find(path, wanted):
    """The hashes of this game that movies have, and whether each is of it with an older header."""
    try:
        game = read_game(path)
    except (OSError, zipfile.BadZipFile):
        return []
    if game[:4] != b"NES\x1a" or len(game) <= 16:
        return []
    after = 16 + (512 if game[6] & 4 else 0)
    found = []

    def look(parts, old):
        for kind in (hashlib.sha1, hashlib.md5):
            state = kind()
            for part in parts:
                state.update(part)
            if state.hexdigest() in wanted:
                found.append((state.hexdigest(), str(path), old))

    look([game], False)
    look([game[after:]], False)
    if after == 16:
        for header in old_headers(game):
            look([header, game[16:]], True)
    return found


def match(options):
    """Finds the game of each movie, and converts the movie."""
    movies = sorted(path for path in options.movies.rglob("*") if path.suffix.lower() in KINDS)
    says, left = {}, []
    for path in movies:
        try:
            says[path] = hashes_of(path)
        except (ValueError, KeyError, OSError, zipfile.BadZipFile) as error:
            left.append({"movie": str(path), "why": f"it is damaged: {error}"})
    games = [path for folder in options.games for path in sorted(folder.rglob("*"))]
    games = [path for path in games if path.suffix.lower() in (".zip", ".nes")]
    wanted, where = frozenset().union(*says.values()), {}
    with ProcessPoolExecutor(options.jobs) as pool:
        for found in pool.map(find, games, [wanted] * len(games), chunksize=16):
            for digest, game, old in found:
                # A file that is the same is better than one with another header.
                if digest not in where or where[digest][1] and not old:
                    where[digest] = (game, old)
    options.out.mkdir(parents=True, exist_ok=True)
    cases, total, opposite = [], 0, 0
    for number, (path, hashes) in enumerate(says.items()):
        game = min((where[h] for h in hashes if h in where), key=lambda g: g[1], default=None)
        try:
            if game is None:
                raise Refused("no game has its hash" if hashes else "it has no hash of its game")
            frames, pal = convert(path)
        except Refused as error:
            left.append({"movie": str(path), "why": str(error)})
            continue
        out = options.out / f"{number:04}-{path.stem}.inp"
        out.write_bytes(b"".join(frame.pack() for frame in frames))
        held = any(pad & 0x30 == 0x30 or pad & 0xC0 == 0xC0 for f in frames for pad in f.pads)
        total, opposite = total + len(frames), opposite + held
        args = [game[0], "--movie", str(out.resolve()), "--after", "600"]
        args += ["--region", "pal"] if pal else []
        cases.append({"name": f"{path.stem} {Path(game[0]).stem}", "args": args})
    (options.out / "cases.json").write_text(json.dumps(cases, indent=1), encoding="utf-8")
    (options.out / "left-out.json").write_text(json.dumps(left, indent=1), encoding="utf-8")
    print(f"{len(movies)} movies and {len(games)} games: {len(cases)} movies have their game ({total} frames)")
    print(f"{opposite} of them hold opposite directions. {len(left)} are left out (left-out.json)")
    return bool(cases)


def main(arguments):
    """Runs a command."""
    form = argparse.RawDescriptionHelpFormatter
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=form)
    commands = parser.add_subparsers(dest="command", required=True)
    one = commands.add_parser("convert")
    one.add_argument("movie", type=Path)
    one.add_argument("out", type=Path)
    many = commands.add_parser("match")
    many.add_argument("--movies", type=Path, required=True)
    many.add_argument("--games", type=Path, nargs="+", required=True)
    many.add_argument("--out", type=Path, required=True)
    many.add_argument("--jobs", type=int, default=max(1, (os.cpu_count() or 2) // 2))
    options = parser.parse_args(arguments)
    if options.command == "match":
        return 0 if match(options) else 1
    try:
        frames, pal = convert(options.movie)
    except Refused as error:
        sys.exit(f"{options.movie}: {error}")
    options.out.write_bytes(b"".join(frame.pack() for frame in frames))
    print(f"{len(frames)} frames{', for PAL' if pal else ''}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
