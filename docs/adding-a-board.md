# Adding a board

## 1. Find out what it does

- **The license comes first.** The base's code can be ported. Any other code needs
  its license checked before a line is ported. Facts from hardware documentation
  can be used: link to their page.
- **Read the documentation and the base, and compare them.** The base can be wrong,
  and so can a page. When they differ, look for what shows which is right: a test, or
  what games need. If nothing does, keep what the base does, and say that it is not
  known.
- **A page can be wrong about one number.** For [QTa](hw/mappers.md#547), the page
  takes `$21` from a character's code. The games' text is right only with `$20`, and
  Python's decoder for Japanese text reads the same from their codes.

Write down what was a guess, in the code and in [the differences](hw/differences.md).

## 2. Write it

| The board | Where it goes |
|---|---|
| has one register of latched bits | a `Kind` in `boards/latches.rs` |
| only switches banks | a `Mapper` in `boards/banks.rs` |
| counts cycles | `boards/counters.rs`, with `Cycles` |
| counts lines as MMC3 does | `Lines` from `boards.rs` |
| has VRC4's counter | `VrcIrq` from `boards/konami.rs` |
| does more than a `Mapper` can | a `Board` of its own, as `boards/n163.rs` is |

- **`before_write` has to say what the base does:** nothing, `Some(0)` when the
  patterns that the PPU sees can change, or `Some(1)` when its name tables can. To
  always say `Some(0)` is not safe ([Architecture](architecture.md#time)).
- **A board that chooses its name tables starts with them side by side,** unless it
  has four screens or starts with something else
  (`Memory::start_side_by_side`). What its header says of them means nothing. A
  board whose name tables are wired has what its header says.
- A bus conflict (`Memory::conflict`) is there only on boards that have one.
- **Count in `wires.cycle` and `wires.dot`,** and not in NTSC's numbers.
- Refuse states that cannot be, so that no bank is ever outside of its memory.

Then add it in four places: `load()` and the test's `games()` list in `console.rs`,
`Cartridge::board()` in `board.rs`, and its number in `RECORDED`
([Savestates](savestates.md#changing-what-is-saved)). In `load()`, use `rare` unless
it [needs code of its own](architecture.md#which-boards-share-code).

Last, add it to [the mappers](hw/mappers.md), and to `ATTRIBUTION.md` what it was
ported from or which documentation it rests on.

## 3. Test it

1. **Write tests for its registers.** Make each one fail once, by breaking what it
   is for: a test that cannot fail shows nothing.
2. `games()` makes every board run in the tests for savestates, reset and damage, and most of those
   for savestates on PAL and Dendy too.
3. **Run its games.** Compare them with the base if the base runs them
   ([compare with the base](https://github.com/emuforge/harness/blob/main/guides/playbooks/compare-with-base.md)).
   To agree with the base is no proof that both are right. If the base does not run
   them, look at what they show, and read their text.
4. **Find the cause of each difference,** by logging what both do. Say what is
   proven and what is only likely.
5. When it has sound, compare that too. A front end can set the volume of a
   cartridge's sound differently from its core.
6. When you change code that popular boards use, measure its speed before and after.
