# nesemu

A Nintendo Entertainment System, Famicom and Famicom Disk System emulator in Rust, part of
[emuforge](https://emuforge.org). It is a port of Nestopia, which
[ATTRIBUTION.md](../ATTRIBUTION.md) credits, with changes where the hardware is
known to do something else, and its own [clean-room 6502 FDS BIOS](hw/fds-bios.md).

**To play,** start with [Using nesemu](using.md). [Status](status.md) says what works
and what does not, and the
[compatibility pages](https://emuforge.org/emulators/nesemu/compatibility/) say what
each game did.

**To build it or work on it:**

- [Development](development.md): build, run and check it
- [Testing](testing.md): what each test can show, and what it cannot
- [Architecture](architecture.md): how the core keeps time, and how boards fit in
- [Performance](performance.md): how it uses little of the CPU, and stays exact
- [Adding a board](adding-a-board.md): from its documentation to its games
- [Cartridges by mapper](hw/mappers.md): every board that is here, and what it lacks
- [Famicom Disk System](hw/fds.md) and [Clean-room FDS BIOS](hw/fds-bios.md): disk hardware, wavetable sound, and how our clean-room 6502 BIOS was built and verified

You need your own games. None are here, and no BIOS or other file of the
console's maker is needed.
