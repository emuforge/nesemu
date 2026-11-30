//! Boards with a small chip of Sachen's, Joy Van's or TXC's, which have nearly nothing but a few
//! bits that choose banks, and something that games check: mappers 36, 132, 136, 137, 138, 139,
//! 141, 143, 147, 150, 172 and 173. Sachen's boards without a chip are in `latches.rs`.
//!
//! Ported from Nestopia's `NstBoardSachenS8259`, `NstBoardSachen74x374`, `NstBoardSachenTca01`,
//! `NstBoardSachenTcu`, `NstBoardTxc` and `NstBoardTxcPoliceman` (`ATTRIBUTION.md`). **Most chips
//! differ from the base:** they are as on the pages of these mappers on
//! <https://www.nesdev.org/wiki/>, which `docs/hw/differences.md` links to.

use super::{HORIZONTAL, Mapper, Memory, Names, VERTICAL};
use crate::cpu::{Clock, Wires};
use forge_state::{StateIo, Stateful};

/// Three name tables are the second one, and the first is alone.
const FIRST_ALONE: Names = [0, 1, 1, 1];
/// Three name tables are the first one, and the last is alone.
const LAST_ALONE: Names = [0, 0, 0, 1];

/// The boards that have a chip with eight registers of three bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// 8259A, B and C. They differ in how many of the PPU's address lines go to the patterns
    /// beside the eleven that always do.
    Shift(u32),
    /// 8259D, with smaller banks, and the last 4 KiB of patterns in the second half.
    Small,
    /// The chip that says 74LS374N, whose registers can be read.
    Ls374,
}

/// Sachen's chips with eight registers of three bits, behind two addresses: one chooses a
/// register, and the other is for what is in it. They are mappers 137 (8259D), 138 (8259B), 139
/// (8259C), 141 (8259A) and 150 (74LS374N).
#[derive(Clone, Copy, Debug)]
pub struct Sachen {
    chosen: u8,
    registers: [u8; 8],
    /// It never changes.
    kind: Kind,
}

impl Sachen {
    /// The board of this mapper, if it is one of these, when it is turned on.
    pub fn of(mapper: u16) -> Option<Self> {
        let kind = match mapper {
            137 => Kind::Small,
            138 => Kind::Shift(0),
            139 => Kind::Shift(2),
            141 => Kind::Shift(1),
            150 => Kind::Ls374,
            _ => return None,
        };
        Some(Self { chosen: 0, registers: [0; 8], kind })
    }

    fn update(&self, memory: &mut Memory) {
        let r = self.registers.map(usize::from);
        // It takes the banks of the first register for all, and only one of the name tables'
        // arrangements.
        let simple = self.kind != Kind::Ls374 && r[7] & 1 != 0;
        let pattern = |i: usize| r[if simple { 0 } else { i }];
        memory.name_banks = match (self.kind, if simple { 0 } else { r[7] >> 1 }) {
            (Kind::Ls374, 0) => LAST_ALONE,
            (Kind::Shift(_), 0) | (Kind::Small, 1) | (Kind::Ls374, 2) => VERTICAL,
            (Kind::Small, 0) | (Kind::Shift(_) | Kind::Ls374, 1) => HORIZONTAL,
            (_, 2) => FIRST_ALONE,
            _ => [0; 4],
        };
        // Q-Boy has memory for its patterns, and it has no banks.
        let has_banks = memory.pattern_ram != 0;
        match self.kind {
            Kind::Shift(shift) if has_banks => {
                for i in 0..4 {
                    // The lowest bits of a bank are the PPU's address lines.
                    let bank = (r[4] << 3 | pattern(i)) << shift | i & ((1 << shift) - 1);
                    memory.map_patterns(2 * i, 2, bank);
                }
            }
            Kind::Small if has_banks => {
                memory.map_patterns(0, 1, pattern(0));
                memory.map_patterns(1, 1, (r[4] & 1) << 4 | pattern(1));
                memory.map_patterns(2, 1, (r[4] & 2) << 3 | pattern(2));
                memory.map_patterns(3, 1, (r[4] & 4) << 2 | (r[6] & 1) << 3 | pattern(3));
                memory.map_patterns(4, 4, memory.patterns.len() / 0x1000 - 1);
            }
            Kind::Ls374 if has_banks => {
                memory.map_patterns(0, 8, (r[4] & 1) << 2 | r[6] & 3);
            }
            _ => {}
        }
        memory.map_program(0, 4, r[5]);
    }
}

impl Mapper for Sachen {
    fn power_on(&mut self, memory: &mut Memory) {
        memory.start_side_by_side();
        memory.map_program(0, 4, 0);
        if self.kind == Kind::Small && memory.pattern_ram != 0 {
            memory.map_patterns(4, 4, memory.patterns.len() / 0x1000 - 1);
        }
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, _: &mut Memory, _: &mut Wires, _: u16, _: u8) {}
    fn read(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16) -> Option<u8> {
        if self.kind == Kind::Ls374 && address & 0xc101 == 0x4101 {
            return Some(wires.bus & 0xf8 | self.registers[usize::from(self.chosen)]);
        }
        memory.read_work(address)
    }
    fn before_write_low(&self, address: u16) -> Option<Clock> {
        match (address & 0xc101, self.chosen) {
            (0x4101, 5) => None,
            (0x4101, 7) => Some(1),
            (0x4101, _) => Some(0),
            _ => None,
        }
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        match address & 0xc101 {
            0x4100 => self.chosen = data & 7,
            0x4101 => {
                self.registers[usize::from(self.chosen)] = data & 7;
                self.update(memory);
            }
            _ => memory.write_work(address, data),
        }
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
        if self.chosen > 7 || self.registers.iter().any(|&register| register > 7) {
            io.fail("one of Sachen's registers cannot be like this");
        }
    }
}

forge_state::state_fields!(Sachen { chosen, registers });

/// The boards that have a chip which counts and inverts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wiring {
    /// TXC 01-22000-400, mapper 36, with a latch for the patterns beside the chip.
    M36,
    /// TXC 01-22003-400 and others, mapper 132.
    M132,
    /// Sachen 3011, mapper 136.
    M136,
    /// Sachen 3018, mapper 147.
    M147,
    /// Super Mega P-4070, mapper 172.
    M172,
    /// Idea-Tek's board, mapper 173.
    M173,
}

/// The chip that mappers 36, 132, 136, 147, 172 and 173 have. It takes a value, and can invert and
/// count it. A write to the program's addresses then shows it on the pins that choose banks. Games
/// check what they read back.
///
/// There are two of them. TXC's 05-00002-010 has three such bits, and one more that is
/// always there. JV001 has four, and two more that are copied with them. Each board has the bits
/// of the bus and of the banks on other pins. See the pages of these mappers, such as
/// <https://www.nesdev.org/wiki/INES_Mapper_132> and <https://www.nesdev.org/wiki/INES_Mapper_136>.
#[derive(Clone, Copy, Debug)]
pub struct Checked {
    input: u8,
    value: u8,
    output: u8,
    inverts: bool,
    counts: bool,
    /// It never changes.
    wiring: Wiring,
}

impl Checked {
    /// The board of this mapper, if it is one of these, when it is turned on.
    pub fn of(mapper: u16) -> Option<Self> {
        let wiring = match mapper {
            36 => Wiring::M36,
            132 => Wiring::M132,
            136 => Wiring::M136,
            147 => Wiring::M147,
            172 => Wiring::M172,
            173 => Wiring::M173,
            _ => return None,
        };
        // How the chip starts is not known. The Super Mega release of Venice Beach Volley draws its
        // title before it uses the chip, and the title is only there with the name tables side by
        // side from the start. That is a guess about why they are.
        let inverts = wiring == Wiring::M172;
        Some(Self { input: 0, value: 0, output: 0, inverts, counts: false, wiring })
    }

    /// Whether it is a JV001.
    fn is_jv001(self) -> bool {
        matches!(self.wiring, Wiring::M136 | Wiring::M147 | Wiring::M172)
    }

    /// The bits that the chip can count and invert.
    fn counted(self) -> u8 {
        if self.is_jv001() { 0xf } else { 7 }
    }

    /// The bits that it copies, and can show on its pins.
    fn copied(self) -> u8 {
        if self.is_jv001() { 0x3f } else { 7 }
    }

    /// What is on the chip's pins when this is on the bus.
    fn on_pins(self, data: u8) -> u8 {
        match self.wiring {
            Wiring::M36 => data >> 4 & 3,
            Wiring::M132 | Wiring::M173 => data & 0xf,
            Wiring::M136 => data & 0x3f,
            Wiring::M147 => data >> 2,
            // Its six bits are the other way around.
            Wiring::M172 => data.reverse_bits() >> 2,
        }
    }

    /// The bits of the bus that the chip answers with, and what they are.
    fn on_bus(self, pins: u8) -> (u8, u8) {
        match self.wiring {
            Wiring::M36 => (0x30, pins << 4),
            Wiring::M132 | Wiring::M173 => (0x0f, pins),
            Wiring::M136 => (0x3f, pins),
            Wiring::M147 => (0xfc, pins << 2),
            Wiring::M172 => (0x3f, (pins << 2).reverse_bits()),
        }
    }

    fn update(self, memory: &mut Memory) {
        let output = usize::from(self.output);
        let (program, patterns) = match self.wiring {
            // The latch beside the chip has chosen its patterns.
            Wiring::M36 => return memory.map_program(0, 4, output & 3),
            Wiring::M132 => (output >> 2 & 1, output & 3),
            Wiring::M136 => (output >> 4 & 1, output & 7),
            Wiring::M147 => (output >> 4 & 2 | output & 1, output >> 1 & 0xf),
            Wiring::M172 => (0, output & 3),
            Wiring::M173 => (0, output & 1 | if self.inverts { 0 } else { 2 }),
        };
        memory.map_program(0, 4, program);
        memory.map_patterns(0, 8, patterns);
    }
}

impl Mapper for Checked {
    fn power_on(&mut self, memory: &mut Memory) {
        if self.wiring == Wiring::M172 {
            memory.start_side_by_side();
        }
        self.update(memory);
    }
    fn read(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16) -> Option<u8> {
        if address & 0xe100 != 0x4100 {
            return memory.read_work(address);
        }
        let inverted = if !self.inverts { 0 } else { !self.counted() };
        let fixed = if self.is_jv001() { self.value } else { self.input } & !self.counted();
        let pins = self.value & self.counted() | fixed ^ inverted;
        let (answered, data) = self.on_bus(pins);
        Some(wires.bus & !answered | data & answered)
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        Some(if self.wiring == Wiring::M172 { 1 } else { 0 })
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, _address: u16, _data: u8) {
        self.output = self.value;
        self.update(memory);
        if self.wiring == Wiring::M172 {
            memory.name_banks = if self.inverts { VERTICAL } else { HORIZONTAL };
        }
    }
    fn before_write_low(&self, address: u16) -> Option<Clock> {
        match self.wiring {
            Wiring::M36 => (address & 0xe200 == 0x4200).then_some(0),
            Wiring::M173 => (address & 0xe103 == 0x4101).then_some(0),
            _ => None,
        }
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        if address >= 0x6000 {
            return memory.write_work(address, data);
        }
        if self.wiring == Wiring::M36 && address & 0xe200 == 0x4200 {
            memory.map_patterns(0, 8, (data & 0xf).into());
        }
        let pins = self.on_pins(data);
        let counted = self.counted();
        match address & 0xe103 {
            0x4100 if self.counts => {
                self.value = self.value & !counted | self.value.wrapping_add(1) & counted;
            }
            0x4100 => {
                let inverted = self.input ^ if self.inverts { counted } else { 0 };
                self.value = inverted & self.copied();
            }
            0x4101 => {
                self.inverts = pins & 1 != 0;
                if self.wiring == Wiring::M173 {
                    self.update(memory);
                }
            }
            0x4102 => self.input = pins,
            0x4103 => self.counts = pins & 1 != 0,
            _ => {}
        }
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
        if self.input > self.copied() | 0xf || self.value.max(self.output) > self.copied() {
            io.fail("a chip that is checked has bits that it does not have");
        }
    }
}

forge_state::state_fields!(Checked { input, value, output, inverts, counts });

/// Sachen's TC-A01, mapper 143: NROM that answers some reads with their inverted address. See
/// <https://www.nesdev.org/wiki/INES_Mapper_143>.
#[derive(Clone, Copy, Debug)]
pub struct Tca01;

impl Mapper for Tca01 {
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, _: &mut Memory, _: &mut Wires, _: u16, _: u8) {}
    fn read(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16) -> Option<u8> {
        if address & 0xe100 == 0x4100 {
            return Some(wires.bus & 0xc0 | !address as u8 & 0x3f);
        }
        memory.read_work(address)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Banked;
    use super::super::tests::{cartridge, programs, wires};
    use super::*;
    use crate::board::Board;

    fn set(board: &mut Banked<Sachen>, register: u8, data: u8) {
        board.write(&mut wires(), 0x4100, register);
        let ahead = match register {
            5 => None,
            7 => Some(1),
            _ => Some(0),
        };
        assert_eq!(board.before_write(0, 0x7f01, data), ahead);
        board.write(&mut wires(), 0x7f01, data);
    }

    fn seen<M: Mapper>(board: &mut Banked<M>) -> [u8; 8] {
        [0, 1, 2, 3, 4, 5, 6, 7].map(|i| board.pattern(i * 0x400))
    }

    #[test]
    fn each_8259_takes_other_lines_of_the_ppu_for_the_lowest_bits_of_its_banks() {
        for (mapper, banks, simple) in [
            (138, [17, 18, 19, 20], [17, 17, 17, 17]),
            (141, [34, 37, 38, 41], [34, 35, 34, 35]),
            (139, [68, 73, 78, 83], [68, 69, 70, 71]),
        ] {
            let c = cartridge(32, 256);
            let mut board = Banked::new(&c, Sachen::of(mapper).unwrap()).unwrap();
            assert_eq!(programs(&mut board), [0, 1, 2, 3]);
            for (register, data) in [(0, 0xf9), (1, 2), (2, 3), (3, 4), (4, 2), (5, 0xfa), (7, 2)] {
                set(&mut board, register, data);
            }
            assert_eq!(
                (programs(&mut board), board.memory.name_banks),
                ([8, 9, 10, 11], HORIZONTAL)
            );
            let twice = |banks: [usize; 4]| {
                [0, 1, 2, 3, 4, 5, 6, 7].map(|i| (2 * banks[i / 2] + i % 2) as u8)
            };
            assert_eq!(seen(&mut board), twice(banks), "{mapper}");
            set(&mut board, 7, 3);
            assert_eq!(seen(&mut board), twice(simple), "{mapper}");
            assert_eq!(board.memory.name_banks, VERTICAL);
            for (data, names) in [(0, VERTICAL), (4, FIRST_ALONE), (6, [0; 4])] {
                set(&mut board, 7, data);
                assert_eq!(board.memory.name_banks, names);
            }
            board.write(&mut wires(), 0x4000, 5);
            board.write(&mut wires(), 0x8101, 1);
            assert_eq!(programs(&mut board), [8, 9, 10, 11]);
        }
    }

    #[test]
    fn an_8259d_has_four_small_banks_and_the_last_ones_and_other_name_tables() {
        let mut board = Banked::new(&cartridge(16, 32), Sachen::of(137).unwrap()).unwrap();
        assert_eq!(seen(&mut board), [0, 1, 2, 3, 28, 29, 30, 31]);
        for (register, data) in [(0, 1), (1, 2), (2, 3), (3, 4), (4, 7), (6, 1), (7, 2)] {
            set(&mut board, register, data);
        }
        assert_eq!(seen(&mut board), [1, 18, 19, 28, 28, 29, 30, 31]);
        assert_eq!(board.memory.name_banks, VERTICAL);
        set(&mut board, 7, 3);
        assert_eq!(seen(&mut board), [1, 17, 17, 25, 28, 29, 30, 31]);
        assert_eq!(board.memory.name_banks, HORIZONTAL);
    }

    #[test]
    fn a_74ls374n_can_be_read_and_memory_for_patterns_has_no_banks() {
        let mut board = Banked::new(&cartridge(16, 64), Sachen::of(150).unwrap()).unwrap();
        for (register, data) in [(2, 0xff), (4, 1), (5, 1), (6, 2)] {
            set(&mut board, register, data);
            let mut wires = wires();
            wires.bus = 0x41;
            assert_eq!(board.read(&mut wires, 0x5f01), Some(0x40 | data & 7));
        }
        assert_eq!((programs(&mut board), board.pattern(0)), ([4, 5, 6, 7], 48));
        for (data, names) in [(1, LAST_ALONE), (2, HORIZONTAL), (5, VERTICAL), (6, [0; 4])] {
            set(&mut board, 7, data);
            assert_eq!(board.memory.name_banks, names);
        }
        for mapper in [137, 141, 150] {
            let mut board = Banked::new(&cartridge(16, 0), Sachen::of(mapper).unwrap()).unwrap();
            board.write_pattern(0x400, 9);
            (0..8).for_each(|register| set(&mut board, register, 5));
            assert_eq!(board.pattern(0x400), 9);
        }
    }

    /// What each board shows after the chip got 5 (or on mapper 36 the 2 that it has of it), and
    /// then the same inverted, and one more. What is read is for a bus that had `$AA`.
    #[test]
    fn each_board_has_its_bits_of_the_chip_on_other_pins() {
        for (mapper, data, one, first, then, read) in [
            (36, 0x20, 0x10, (2, 0), (2, 0), [0xaa, 0x9a, 0xaa]),
            (132, 0x0d, 0x01, (1, 1), (0, 3), [0xad, 0xa2, 0xa3]),
            (136, 0x35, 0x01, (1, 5), (1, 3), [0xb5, 0x8a, 0x8b]),
            (147, 0xd4, 0x04, (3, 10), (3, 13), [0xd6, 0x2a, 0x2e]),
            (172, 0x2b, 0x20, (0, 1), (0, 3), [0xab, 0x94, 0xb4]),
            (173, 0x0d, 0x01, (0, 3), (0, 1), [0xad, 0xa2, 0xa3]),
        ] {
            let mut board = Banked::new(&cartridge(16, 128), Checked::of(mapper).unwrap()).unwrap();
            let mut on = wires();
            on.bus = 0xaa;
            let mut reads = Vec::new();
            for (address, data) in [(0x4103, 0), (0x4101, 0), (0x5ffe, data), (0x4100, 0)] {
                board.write(&mut on, address, data);
            }
            reads.push(board.read(&mut on, 0x4100).unwrap());
            let banks = |board: &Banked<Checked>| {
                (board.memory.program_banks[0] / 0x8000, board.memory.pattern_banks[0] / 0x2000)
            };
            assert_eq!(banks(&board).0, 0, "{mapper} shows it only after a write to the program");
            assert!(board.before_write(0, 0x8000, 0).is_some());
            board.write(&mut on, 0x8000, 0);
            assert_eq!(banks(&board), first, "{mapper}");
            let names = if mapper == 172 { HORIZONTAL } else { VERTICAL };
            assert_eq!(board.memory.name_banks, names);
            for (address, data) in [(0x4101, one), (0x4100, 0)] {
                board.write(&mut on, address, data);
            }
            reads.push(board.read(&mut on, 0x4100).unwrap());
            for (address, data) in [(0x4103, one), (0x4100, 0), (0xffff, 0)] {
                board.write(&mut on, address, data);
            }
            reads.push(board.read(&mut on, 0x4100).unwrap());
            assert_eq!(banks(&board), then, "{mapper}");
            assert_eq!(reads, read, "{mapper}");
            assert_eq!(board.memory.name_banks, VERTICAL);
            assert_eq!(board.read(&mut on, 0x4000), None);
        }
    }

    #[test]
    fn mapper_36_has_a_latch_for_its_patterns_and_173_shows_others_when_it_inverts() {
        let mut board = Banked::new(&cartridge(16, 128), Checked::of(36).unwrap()).unwrap();
        assert_eq!(board.before_write(0, 0x5eff, 0), Some(0));
        board.write(&mut wires(), 0x5eff, 0xfa);
        assert_eq!(board.pattern(0), 80);
        let mut board = Banked::new(&cartridge(4, 32), Checked::of(173).unwrap()).unwrap();
        assert_eq!((board.pattern(0), board.before_write(0, 0x4101, 1)), (16, Some(0)));
        board.write(&mut wires(), 0x4101, 1);
        assert_eq!(board.pattern(0), 0);
    }

    #[test]
    fn tc_a01_answers_with_its_inverted_address() {
        let mut board = Banked::new(&cartridge(4, 8), Tca01).unwrap();
        let mut wires = wires();
        wires.bus = 0x41;
        assert_eq!(board.read(&mut wires, 0x4100), Some(0x7f));
        assert_eq!(board.read(&mut wires, 0x5fea), Some(0x55));
        assert_eq!(board.read(&mut wires, 0x4200), None);
    }
}
