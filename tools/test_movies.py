"""Tests for movies.py, with movies and games that are made here. `python3 -m unittest discover -s tools`"""

import base64
import contextlib
import hashlib
import io
import json
import struct
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import movies

HEAD = "version 3\nport0 1\nport1 1\nport2 0\n"


class Movies(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)

    def movie(self, name, data):
        path = self.folder / name
        path.write_bytes(data if isinstance(data, bytes) else data.encode())
        return path

    def bk2(self, log, settings="{}"):
        path = self.folder / "movie.bk2"
        with zipfile.ZipFile(path, "w") as archive:
            archive.writestr("Header.txt", "MovieVersion BizHawk v2.0\n")
            archive.writestr("SyncSettings.json", settings)
            archive.writestr("Input Log.txt", log)
        return path

    def pads(self, path):
        return [frame.pads[:2] for frame in movies.convert(path)[0]]

    def refused(self, path):
        with self.assertRaises(movies.Refused):
            movies.convert(path)

    def test_a_frame_has_16_bytes_in_their_order(self):
        frame = movies.Frame(1, (2, 3, 4, 5))
        frame.aim, frame.trigger, frame.mat = [6, 7], 1, 0x0208
        self.assertEqual(frame.pack(), bytes([1, 2, 3, 4, 5, 6, 7, 1, 8, 2]) + bytes(6))

    def test_fm2_has_the_buttons_from_right_to_a_and_a_reset(self):
        text = HEAD + "|0|R......A|....T...||\n|1|.....S..|........||\n"
        frames, pal = movies.convert(self.movie("a.fm2", text))
        self.assertEqual([frame.pads[:2] for frame in frames], [[0x81, 0x08], [0x04, 0]])
        self.assertEqual(([frame.command for frame in frames], pal), ([0, 1], False))

    def test_fm3_has_a_byte_for_each_pad_that_is_plugged_in(self):
        head = b"version 3\npalFlag 1\nport0 1\nport1 0\nbinary 1\nlength 2\n|"
        path = self.movie("a.fm3", head + bytes([0, 0x81, 0, 0x10]) + b"more")
        self.assertEqual((self.pads(path), movies.convert(path)[1]), ([[0x81, 0], [0x10, 0]], True))

    def test_what_cannot_be_played_as_recorded_is_refused(self):
        for text in (
            HEAD.replace("port1 1", "port1 2") + "|0|........|........||\n",
            HEAD + "|0|........|........||\n|2|........|........||\n",
            HEAD + "|0|.......|........||\n",
            HEAD + "savestate base64:AA==\n|0|........|........||\n",
        ):
            self.refused(self.movie("a.fm2", text))

    def test_bk2_follows_its_key_and_each_letter_has_to_agree_with_it(self):
        key = "[Input]\nLogKey:#Reset|Power|#P1 Up|P1 Select|P1 A|\n"
        path = self.bk2(key + "|..|U.A|\n|r.|.s.|\n[/Input]\n")
        frames = movies.convert(path)[0]
        self.assertEqual([(f.command, f.pads[0]) for f in frames], [(0, 0x11), (1, 0x04)])
        self.refused(self.bk2(key + "|..|A..|\n"))
        self.refused(self.bk2(key + "|..|U.A|........|\n"))

    def test_fcm_holds_a_button_until_it_changes_and_starts_with_the_console(self):
        def fcm(changes):
            head = b"FCM\x1a" + struct.pack("<IBxxx", 2, 2)
            head += struct.pack("<5I", 4, 0, len(changes), 0, 56) + bytes(24)
            return self.movie("a.fcm", head + changes)

        # A power-on, then A from the first frame until one after it.
        self.assertEqual(self.pads(fcm(bytes([0x82, 0x00, 0x20, 1]))), [[1, 0], [0, 0], [0, 0], [0, 0]])
        self.refused(fcm(bytes([0x00])))

    def test_fmv_has_its_buttons_from_right_to_start(self):
        head = b"FMV\x1a" + bytes([0, 0x80]) + bytes(138)
        path = self.movie("a.fmv", head + bytes([0x21, 0xC0]))
        self.assertEqual(self.pads(path), [[0x81, 0], [0x0C, 0]])

    def test_a_movies_game_is_found_by_its_data_whatever_its_header(self):
        data, games, out = bytes(range(256)) * 96, self.folder / "games", self.folder / "out"
        old = b"NES\x1a" + bytes([1, 1, 0x01, 0]) + bytes(8)
        new = b"NES\x1a" + bytes([1, 1, 0x01, 0x08]) + bytes([0] * 7 + [1])
        games.mkdir()
        with zipfile.ZipFile(games / "Game.zip", "w") as archive:
            archive.writestr("Game.nes", new + data)
        for name, game in (("old", old + data), ("other", data[::-1])):
            digest = base64.b64encode(hashlib.md5(game).digest()).decode()
            self.movie(f"{name}.fm2", HEAD + f"romChecksum base64:{digest}\n|0|R......L|........||\n")
        with contextlib.redirect_stdout(io.StringIO()):
            status = movies.main(
                ["match", "--movies", str(self.folder), "--games", str(games), "--out", str(out), "--jobs", "1"]
            )
        cases = json.loads((out / "cases.json").read_text(encoding="utf-8"))
        left = json.loads((out / "left-out.json").read_text(encoding="utf-8"))
        self.assertEqual((status, [case["name"] for case in cases]), (0, ["old Game"]))
        self.assertEqual(cases[0]["args"][:2], [str(games / "Game.zip"), "--movie"])
        self.assertEqual([movie["why"] for movie in left], ["no game has its hash"])


if __name__ == "__main__":
    unittest.main()
