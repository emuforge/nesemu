//! Konami's QTa adapter, mapper 547. Its VRC5 chip has a ROM of kanji, and a second memory beside
//! the name tables that chooses the patterns of each tile of the background.
//!
//! **The base does not have this board.** It is written from the facts on
//! <https://www.nesdev.org/wiki/NES_2.0_Mapper_547>, and no emulator's code was read for it. That
//! page does not say everything: what is a guess here says so.

use super::counters::Cycles;
use crate::board::{Board, Cartridge, LoadError};
use crate::cpu::{Clock, IrqSource, Wires};
use crate::ppu::View;
use forge_state::StateIo;

/// The size of the adapter's own program. A game's cartridge, with 512 KiB, comes after it.
const INTERNAL: usize = 0x20000;
const PROGRAM: usize = INTERNAL + 0x80000;
const KANJI: usize = 0x20000;

/// What the program has written. That it is all 0 at power-on is a guess.
#[derive(Clone, Copy, Debug, Default)]
struct Registers {
    /// The banks of memory at `$6000` and `$7000`.
    work: [u8; 2],
    /// The banks of program at `$8000`, `$A000` and `$C000`.
    program: [u8; 3],
    /// The bank of patterns at `$0000`, which the background does not use.
    patterns: u8,
    latch: u16,
    count: u16,
    control: u8,
    names: u8,
    /// Which quarter of a character is wanted, and in which colours.
    place: u8,
    column: u8,
    row: u8,
    cycles: Cycles,
}

forge_state::state_fields!(Registers {
    work,
    program,
    patterns,
    latch,
    count,
    control,
    names,
    place,
    column,
    row,
    cycles,
});

impl Registers {
    /// The tile of the wanted character in the kanji ROM, and its bank, as they are put into the
    /// two memories. The character is one of JIS X 0208. What the chip does for one that there is
    /// not is not known: the boxes for a student's number ask for 0.
    ///
    /// **The page takes `$21` from the row and the column, and here it is `$20`.** Only so is a
    /// game's text what its codes say, and only so are the rows of kanji, `$30-$4F`, each at a
    /// place of their own. The page's own table is for rows from `$20` on.
    fn character(&self) -> [u8; 2] {
        let [row, column] = [self.row, self.column].map(|n| usize::from(n.wrapping_sub(0x20)));
        let [row, column] = [row & 0x7f, column & 0x7f];
        let code = column % 32 + row % 16 * 32 + column / 32 * 512 + row / 16 * 1536;
        // The ROM has no room for unused rows, so its parts are in another order.
        let part = match code >> 8 {
            0..=1 => 0,
            2..=3 => 2,
            4..=5 => 1,
            part @ 6..=17 => part - 2,
            part @ 18..=33 => part - 18,
            _ => 13,
        };
        let glyph = part << 8 | code & 0xff;
        let colors = (self.place & 4) << 5;
        [(glyph << 2) as u8 | self.place & 3, (glyph >> 6) as u8 | 0x40 | colors]
    }
}

/// The adapter with a game in it.
#[derive(Clone, Debug)]
pub struct Vrc5 {
    program: Box<[u8]>,
    /// Where each 8 KiB from `$8000` starts.
    program_banks: [usize; 4],
    kanji: Box<[u8]>,
    patterns: Box<[u8; 0x2000]>,
    names: Box<[u8; 0x800]>,
    /// The memory beside the name tables: for each tile, its bank, and whether that is of kanji.
    banks: Box<[u8; 0x800]>,
    /// The game's 8 KiB, which its battery keeps, and then the adapter's 8 KiB.
    work: Box<[u8; 0x4000]>,
    battery: bool,
    r: Registers,
    /// The bank of the tile whose name was read last.
    bank: u8,
    /// Whether the PPU is at the part of a line where it fetches sprites.
    sprites: bool,
    view: View,
}

impl Vrc5 {
    /// The adapter when it is turned on.
    pub fn new(cartridge: &Cartridge) -> Result<Self, LoadError> {
        if cartridge.program.len() != PROGRAM || cartridge.patterns.len() != KANJI {
            return Err(LoadError::Size);
        }
        let mut board = Self {
            program: cartridge.program.clone().into(),
            program_banks: [0; 4],
            kanji: cartridge.patterns.clone().into(),
            patterns: Box::new([0; 0x2000]),
            names: Box::new([0; 0x800]),
            banks: Box::new([0; 0x800]),
            work: Box::new([0; 0x4000]),
            battery: cartridge.battery,
            r: Registers::default(),
            bank: 0,
            sprites: false,
            view: View::default(),
        };
        board.update_program();
        Ok(board)
    }

    fn update_program(&mut self) {
        for (bank, register) in self.program_banks.iter_mut().zip(self.r.program) {
            let number = usize::from(register & 0x3f);
            // A number that is larger than the adapter's program starts it again: a guess.
            let (start, size) =
                if register & 0x40 != 0 { (INTERNAL, 64) } else { (0, INTERNAL / 0x2000) };
            *bank = start + number % size * 0x2000;
        }
        self.program_banks[3] = PROGRAM - 0x2000;
    }

    /// Whether the PPU fetches the background now. If not, it is sprites, or the program reads or
    /// writes through `$2007`. How the chip knows is not documented.
    fn is_background(&self) -> bool {
        self.view.on && !self.sprites
    }

    /// Where an address is in the name tables. That it is the same in the memory beside them is a
    /// guess.
    fn name_at(&self, address: u16) -> usize {
        let table = address >> if self.r.names & 2 != 0 { 11 } else { 10 } & 1;
        usize::from(table << 10 | address & 0x3ff)
    }

    /// Where an address is in the patterns that can be written, when it is not the background's.
    fn pattern_at(&self, address: u16) -> usize {
        let second = address & 0x1000 != 0 || self.r.patterns & 1 != 0;
        usize::from(second) << 12 | usize::from(address & 0xfff)
    }

    fn work_at(&self, address: u16) -> Option<usize> {
        let at = usize::from(address.checked_sub(0x6000)?);
        let bank = self.r.work.get(at >> 12)?;
        Some(usize::from(bank & 8) << 10 | usize::from(bank & 1) << 12 | at & 0xfff)
    }
}

impl Board for Vrc5 {
    const COUNTS: bool = true;
    const SEES_PPU: bool = true;

    #[inline(always)]
    fn program(&mut self, address: u16) -> u8 {
        match address >> 8 {
            0xdc => self.r.character()[0],
            0xdd => self.r.character()[1],
            0xd4..=0xdf => 0xff,
            _ => {
                let bank = self.program_banks[usize::from(address >> 13 & 3)];
                self.program[bank + usize::from(address & 0x1fff)]
            }
        }
    }
    fn read(&mut self, _wires: &mut Wires, address: u16) -> Option<u8> {
        self.work_at(address).map(|at| self.work[at])
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        match address >> 8 {
            0xd5 => Some(0),
            0xda => Some(1),
            _ => None,
        }
    }
    fn write(&mut self, wires: &mut Wires, address: u16, data: u8) {
        if let Some(at) = self.work_at(address) {
            self.work[at] = data;
            return;
        }
        match address >> 8 {
            page @ 0xd0..=0xd1 => self.r.work[usize::from(page & 1)] = data,
            page @ 0xd2..=0xd4 => {
                self.r.program[usize::from(page - 0xd2)] = data;
                self.update_program();
            }
            0xd5 => self.r.patterns = data,
            0xd6 => self.r.latch = self.r.latch & 0xff00 | u16::from(data),
            0xd7 => self.r.latch = self.r.latch & 0x00ff | u16::from(data) << 8,
            0xd8 => {
                self.count_cycles(wires);
                self.r.cycles.on = self.r.control & 1 != 0;
                wires.clear_irq(IrqSource::Cartridge);
            }
            0xd9 => {
                self.count_cycles(wires);
                self.r.control = data;
                self.r.cycles.on = data & 2 != 0;
                if self.r.cycles.on {
                    self.r.count = self.r.latch;
                }
                wires.clear_irq(IrqSource::Cartridge);
            }
            0xda => self.r.names = data,
            0xdb => self.r.place = data,
            0xdc => self.r.column = data,
            0xdd => self.r.row = data,
            _ => {}
        }
    }
    #[inline(always)]
    fn pattern(&mut self, address: u16) -> u8 {
        if !self.is_background() {
            return self.patterns[self.pattern_at(address)];
        }
        let at = usize::from(address & 0xfff);
        match (self.bank & 0x40 != 0, address & 8 != 0) {
            (false, _) => self.patterns[usize::from(self.bank & 1) << 12 | at],
            // The ROM has one bit for each dot, and the chip makes the other one. Which value of
            // this bit makes it 1 is a guess.
            (true, true) => {
                if self.bank & 0x80 != 0 {
                    0xff
                } else {
                    0
                }
            }
            // The two tiles that are side by side have each other's bytes between their own.
            (true, false) => {
                let in_bank = (at & 0xfe0) >> 1 | (at & 7) << 1 | at >> 4 & 1;
                self.kanji[usize::from(self.bank & 0x3f) << 11 | in_bank]
            }
        }
    }
    fn write_pattern(&mut self, address: u16, data: u8) {
        if !self.is_background() {
            let at = self.pattern_at(address);
            self.patterns[at] = data;
        }
    }
    #[inline(always)]
    fn name(&mut self, address: u16) -> u8 {
        let at = self.name_at(address);
        if self.is_background() {
            // Only a name has a bank. The last 64 bytes are colours.
            if at & 0x3ff < 0x3c0 {
                self.bank = self.banks[at];
            }
            self.names[at]
        } else if !self.view.on && self.r.names & 1 != 0 {
            // That the program reads what it can write is a guess.
            self.banks[at]
        } else {
            self.names[at]
        }
    }
    fn write_name(&mut self, address: u16, data: u8) {
        let at = self.name_at(address);
        let to = if self.r.names & 1 != 0 { &mut self.banks } else { &mut self.names };
        to[at] = data;
    }
    fn sprites_start(&mut self, _wires: &mut Wires) {
        self.sprites = true;
    }
    fn sprites_end(&mut self, _wires: &mut Wires) {
        self.sprites = false;
    }
    fn see_ppu(&mut self, view: View) {
        self.view = view;
    }
    fn mask_written(&mut self, on: bool) {
        if !on {
            self.sprites = false;
        }
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        let Registers { latch, count, cycles, .. } = &mut self.r;
        cycles.run(wires, || {
            let over = *count == 0xffff;
            *count = if over { *latch } else { *count + 1 };
            over
        });
    }
    fn end_frame(&mut self, frame: Clock) {
        self.r.cycles.end_frame(frame);
    }
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.r);
        io.io(&mut self.bank);
        io.io(&mut self.sprites);
        io.io(&mut self.names);
        io.io(&mut self.banks);
        io.bytes(&mut self.patterns[..]);
        io.bytes(&mut self.work[..]);
        self.update_program();
    }
    fn battery(&self) -> Option<&[u8]> {
        self.battery.then_some(&self.work[..0x2000])
    }
    fn battery_mut(&mut self) -> Option<&mut [u8]> {
        self.battery.then_some(&mut self.work[..0x2000])
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{cartridge, wires};
    use super::*;
    use crate::cpu::CYCLE;

    const ON: View = View { on: true, tall: false, blank: false, visible: true, short: false };

    fn board() -> Vrc5 {
        // Each byte of the kanji ROM says where it is.
        let kanji = (0..KANJI).map(|i| (i ^ i >> 8) as u8).collect();
        Vrc5::new(&Cartridge { patterns: kanji, ..cartridge(80, 0) }).unwrap()
    }

    fn write(board: &mut Vrc5, writes: &[(u16, u8)]) {
        let mut w = wires();
        writes.iter().for_each(|&(address, data)| board.write(&mut w, address, data));
    }

    #[test]
    fn a_file_has_the_adapters_program_first_and_the_last_bank_is_the_games() {
        let mut board = board();
        write(&mut board, &[(0xd200, 3), (0xd300, 0x43), (0xd4ff, 0x7e)]);
        assert_eq!([0x8000, 0xa000, 0xc000, 0xe000].map(|a| board.program(a)), [3, 19, 78, 79]);
        assert_eq!([0xd3ff, 0xd400, 0xdbff].map(|a| board.program(a)), [78, 0xff, 0xff]);
        let small = cartridge(64, 128);
        assert_eq!(Vrc5::new(&small).err(), Some(LoadError::Size));
    }

    #[test]
    fn it_has_the_memory_of_the_game_and_of_the_adapter_and_the_battery_keeps_one() {
        let (mut board, mut w) = (board(), wires());
        for (bank, data) in [(0, 1), (1, 2), (8, 3), (9, 4)] {
            write(&mut board, &[(0xd100, bank), (0x7005, data)]);
        }
        for (bank, data) in [(0, 1), (1, 2), (8, 3), (9, 4)] {
            write(&mut board, &[(0xd000, bank)]);
            assert_eq!(board.read(&mut w, 0x6005), Some(data));
        }
        assert_eq!(board.read(&mut w, 0x5fff), None);
        let kept = board.battery().unwrap();
        assert_eq!((kept.len(), kept[5], kept[0x1005]), (0x2000, 1, 2));
    }

    /// The first and the last kanji, and some of each part of the set that the ROM has in another
    /// order. They were worked out by hand.
    #[test]
    fn a_character_becomes_its_tile_and_its_bank() {
        for (row, column, glyph) in [
            (0x21, 0x21, 0x21),
            (0x23, 0x30, 0x70),
            (0x21, 0x41, 0x221),
            (0x21, 0x61, 0x121),
            (0x30, 0x21, 0x401),
            (0x40, 0x21, 0xa01),
            (0x4f, 0x53, 0xdf3),
        ] {
            let mut board = board();
            write(&mut board, &[(0xdc00, column), (0xdd00, row), (0xdb00, 2)]);
            let expected = [(glyph * 4) as u8 | 2, (glyph / 64) as u8 | 0x40];
            assert_eq!([0xdc00, 0xdd00].map(|a| board.program(a)), expected, "{row:x} {column:x}");
            write(&mut board, &[(0xdb00, 7)]);
            let expected = [(glyph * 4) as u8 | 3, (glyph / 64) as u8 | 0xc0];
            assert_eq!([0xdc00, 0xdd00].map(|a| board.program(a)), expected);
        }
    }

    /// The ROM has the signs, letters and kana of rows `$21-$28`, and the kanji of `$30-$4F`.
    #[test]
    fn each_character_that_the_rom_has_is_at_a_place_of_its_own() {
        let mut places = std::collections::HashSet::new();
        for row in (0x21..=0x28).chain(0x30..=0x4f) {
            for column in 0x21..=0x7e {
                let registers = Registers { row, column, ..Registers::default() };
                assert!(places.insert(registers.character()), "{row:x} {column:x}");
            }
        }
    }

    #[test]
    fn each_tile_of_the_background_has_its_own_bank_of_memory_or_kanji() {
        let mut board = board();
        board.write_pattern(0x0013, 0x11);
        board.write_pattern(0x1013, 0x22);
        for (address, name, bank) in [(0x2000, 1, 0), (0x2001, 1, 1), (0x2002, 2, 0x45)] {
            write(&mut board, &[(0xda00, 0)]);
            board.write_name(address, name);
            write(&mut board, &[(0xda00, 1)]);
            board.write_name(address, bank);
            assert_eq!(board.name(address), bank);
            write(&mut board, &[(0xda00, 0)]);
            assert_eq!(board.name(address), name);
        }
        board.see_ppu(ON);
        let mut tile = |address, pattern| {
            board.name(address);
            // Colours are fetched between a name and its patterns.
            board.name(0x23c0);
            board.pattern(pattern)
        };
        assert_eq!([tile(0x2000, 0x1013), tile(0x2001, 0x0013)], [0x11, 0x22]);
        // Bank 5 and tile 2 are from 0x2810 on, and row 3 of its left half is 6 more.
        let at = 5 << 11 | 1 << 4 | 3 << 1;
        assert_eq!(tile(0x2002, 0x0023), (at ^ at >> 8) as u8);
        let at = at + 1;
        assert_eq!(tile(0x2002, 0x0033), (at ^ at >> 8) as u8, "the tile to its right");
        assert_eq!(tile(0x2002, 0x002b), 0);
        board.banks[2] |= 0x80;
        board.name(0x2002);
        assert_eq!(board.pattern(0x002b), 0xff);
        board.sprites_start(&mut wires());
        assert_eq!([0x0013, 0x1013].map(|a| board.pattern(a)), [0x11, 0x22]);
        write(&mut board, &[(0xd500, 1)]);
        assert_eq!(board.pattern(0x0013), 0x22, "sprites and $2007 have this bank");
        board.sprites_end(&mut wires());
        assert_eq!(board.pattern(0x002b), 0xff);
    }

    #[test]
    fn name_tables_can_be_one_above_the_other() {
        for (control, address) in [(0, 0x2800), (2, 0x2400)] {
            let mut board = board();
            write(&mut board, &[(0xda00, control)]);
            board.write_name(0x2000, 5);
            assert_eq!(board.name(address), 5);
            assert_eq!(board.name(address ^ 0xc00), 0);
        }
    }

    #[test]
    fn its_counter_interrupts_when_it_wraps_and_goes_on_if_it_was_told_to() {
        for (control, again) in [(2, None), (3, Some(3))] {
            let (mut board, mut w) = (board(), wires());
            for (address, data) in [(0xd600, 0xfd), (0xd700, 0xff), (0xd900, control)] {
                board.write(&mut w, address, data);
            }
            let next = |board: &mut Vrc5, w: &mut Wires| {
                (1..100).find(|_| {
                    w.now += CYCLE;
                    board.count_cycles(w);
                    w.irq_low() != 0
                })
            };
            assert_eq!(next(&mut board, &mut w), Some(3));
            board.write(&mut w, 0xd800, 0);
            assert_eq!(w.irq_low(), 0);
            assert_eq!(next(&mut board, &mut w), again, "control {control}");
        }
    }
}
