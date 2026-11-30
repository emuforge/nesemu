//! Boards of unlicensed games that have MMC3's registers with something changed: mappers 74, 115,
//! 176, 189, 192, 208, 224, 249, 250, 258, 262, 268, 334, 512 and 516.
//!
//! Ported from Nestopia's `NstBoardMmc3`, `NstBoardWaixing`, `NstBoardWaixingSecurity`,
//! `NstBoardKasing`, `NstBoardTxcTw`, `NstBoardGouder`, `NstBoardNitra`, `NstBoardUnl158b`,
//! `NstBoardSachenStreetHeroes` and `NstBoardSachenDaheng` (`ATTRIBUTION.md`). It does not have
//! mappers 268, 334 and 516, which are as in the hardware documentation. Where the others differ
//! from the base, they are as in the documentation that each kind names.

use super::counters::names;
use super::mmc3_outer::{Aa6023, C8025};
use super::{HORIZONTAL, Lines, Mapper, Memory, VERTICAL};
use crate::board::{Cartridge, NAMES_AT_POWER_ON};
use crate::cpu::{Clock, IrqSource, Wires};
use forge_state::{StateIo, Stateful};

/// What a board has besides MMC3's registers.
#[derive(Clone, Copy, Debug)]
enum Kind {
    /// Waixing's, mappers 74 and 192: banks of patterns from 8 on are memory. The other memory is
    /// always on, and two more values choose one name table. Both are the base's, and not
    /// documented: <https://www.nesdev.org/wiki/INES_Mapper_074>.
    Waixing,
    /// Kasheng's, mapper 115: a register can choose the program, and another has one more bit for
    /// the patterns. The base always has 32 KiB of program then. It has neither the program's
    /// highest bit nor the read: <https://www.nesdev.org/wiki/INES_Mapper_115>.
    Kasheng { mode: u8, high: u8 },
    /// TXC's, mapper 189: all 32 KiB of program change:
    /// <https://www.nesdev.org/wiki/INES_Mapper_189>.
    Txc { bank: u8 },
    /// Waixing's with a T9552, mapper 249, which puts the address lines in another order. The base
    /// has only the one that games choose: <https://www.nesdev.org/wiki/T9552>.
    T9552 { order: u8 },
    /// Gouder's, mapper 208: all 32 KiB of program change. Four values are written through a
    /// table, and the program runs what they give:
    /// <https://www.nesdev.org/wiki/INES_Mapper_208>.
    Gouder { banks: u8, index: u8, values: [u8; 4] },
    /// Submapper 1 of 208: all 32 KiB of program change with one of MMC3's own banks.
    Gouder1,
    /// Nitra's, mapper 250: what is written is the address:
    /// <https://www.nesdev.org/wiki/INES_Mapper_250>.
    Nitra,
    /// 158B, mapper 258: a register can choose the program, and eight values can be read.
    M158b { mode: u8 },
    /// Sachen's *Street Heroes*, mapper 262: one more bit for each 2 KiB of patterns, or memory:
    /// <https://www.nesdev.org/wiki/NES_2.0_Mapper_262>.
    StreetHeroes { chosen: u8 },
    /// Sachen's *Zhongguo Daheng*, mapper 512: memory for patterns, or four name tables besides
    /// the console's two: <https://www.nesdev.org/wiki/NES_2.0_Mapper_512>.
    Daheng { mode: u8 },
    /// *Cocoma Pack*'s, mapper 516: some addresses choose the 128 KiB of each ROM:
    /// <https://www.nesdev.org/wiki/NES_2.0_Mapper_516>.
    Cocoma { part: u8 },
    /// Mapper 334: all 32 KiB of program change, by a register that is there when memory would
    /// be. Its jumper shows the menu without repeated games:
    /// <https://www.nesdev.org/wiki/NES_2.0_Mapper_334>.
    M334 { bank: u8 },
    /// Mapper 176.
    C8025(C8025),
    /// Mappers 224 and 268.
    Aa6023(Aa6023),
}

/// What reads of `$5000-$5FFF` give in the low bits on mapper 258.
const VALUES_158B: [u8; 8] = [0, 0, 0, 1, 2, 4, 0xf, 0];

/// What changes a value that Gouder's board is given. Bit 5 of its index does nothing.
const GOUDER: [[u8; 16]; 8] = [
    [89, 89, 89, 89, 89, 89, 89, 89, 89, 73, 25, 9, 89, 73, 25, 9],
    [89, 89, 89, 89, 89, 89, 89, 89, 81, 65, 17, 1, 81, 65, 17, 1],
    [0, 16, 64, 80, 0, 16, 64, 80, 0, 0, 0, 0, 0, 0, 0, 0],
    [8, 24, 72, 88, 8, 24, 72, 88, 0, 0, 0, 0, 0, 0, 0, 0],
    [89, 89, 89, 89, 89, 89, 89, 89, 88, 72, 24, 8, 88, 72, 24, 8],
    [89, 89, 89, 89, 89, 89, 89, 89, 80, 64, 16, 0, 80, 64, 16, 0],
    [1, 17, 65, 81, 1, 17, 65, 81, 0, 0, 0, 0, 0, 0, 0, 0],
    [9, 25, 73, 89, 9, 25, 73, 89, 0, 0, 0, 0, 0, 0, 0, 0],
];

/// For each order of a T9552, address lines of the program, from 13 as 0. Those of one place in
/// all orders are one line of the chip. A file has the first order.
const PROGRAM_LINES: [[u8; 4]; 4] = [[3, 4, 2, 1], [4, 3, 1, 2], [1, 2, 3, 4], [2, 1, 4, 3]];

/// The same for the patterns, from address line 10 as 0.
const PATTERN_LINES: [[u8; 6]; 8] = [
    [5, 2, 6, 7, 4, 3],
    [4, 5, 3, 2, 7, 6],
    [2, 3, 4, 5, 6, 7],
    [6, 4, 2, 3, 7, 5],
    [5, 3, 7, 6, 2, 4],
    [4, 2, 5, 6, 7, 3],
    [3, 6, 4, 5, 2, 7],
    [2, 5, 6, 7, 3, 4],
];

/// A bank with its lines put where the file has them.
fn reorder<const N: usize>(bank: u8, lines: [u8; N], file: [u8; N]) -> usize {
    let moved = lines.iter().fold(0, |moved, line| moved | 1 << line);
    let bank = usize::from(bank);
    lines.iter().zip(file).fold(bank & !moved, |all, (from, to)| all | (bank >> from & 1) << to)
}

/// MMC3, revision B if nothing else is said, on one of these boards.
#[derive(Clone, Copy, Debug)]
pub struct Mmc3Like {
    control: u8,
    /// Registers 0 to 5 are banks of patterns, and 6 and 7 of the program. Only the 8025 has the
    /// other four: two more for the program, and two for patterns.
    banks: [u8; 12],
    /// What was last written to `$A000` and `$A001`.
    arranged: u8,
    protect: u8,
    lines: Lines,
    kind: Kind,
    /// How much memory for patterns there is beside the ROM. It never changes.
    pattern_ram: usize,
}

impl Mmc3Like {
    /// This cartridge's board when it is turned on, if it is one of these.
    pub fn of(c: &Cartridge) -> Option<Self> {
        let kind = match (c.mapper, c.submapper) {
            (74 | 192, _) => Kind::Waixing,
            (115, _) => Kind::Kasheng { mode: 0, high: 0 },
            (176, submapper) => Kind::C8025(C8025::of(submapper, c.is_nes2, c.program.len())?),
            (189, _) => Kind::Txc { bank: 0 },
            (208, 1) => Kind::Gouder1,
            (208, _) => Kind::Gouder { banks: 0x11, index: 0, values: [0; 4] },
            (224, _) => Kind::Aa6023(Aa6023::of(1)?),
            (249, _) => Kind::T9552 { order: 0 },
            (250, _) => Kind::Nitra,
            (258, _) => Kind::M158b { mode: 0 },
            (262, _) => Kind::StreetHeroes { chosen: 0 },
            (268, submapper) => Kind::Aa6023(Aa6023::of(submapper)?),
            (334, _) => Kind::M334 { bank: 0 },
            (512, _) => Kind::Daheng { mode: 0 },
            (516, _) => Kind::Cocoma { part: 0 },
            _ => return None,
        };
        // The old format cannot say that there is memory for patterns beside the ROM.
        let pattern_ram = match c.mapper {
            _ if c.is_nes2 => c.pattern_ram,
            74 => 0x800,
            192 => 0x1000,
            262 | 512 => 0x2000,
            _ => 0,
        };
        // The AA6023 does not interrupt again when it counts from 0 to 0.
        let repeats = !matches!(kind, Kind::Aa6023(_));
        Some(Self {
            control: 0,
            banks: [0, 2, 4, 5, 6, 7, 0, 1, 0xfe, 0xff, 0xff, 0xff],
            arranged: 0,
            protect: 0,
            lines: Lines { repeats, ..Lines::NEW },
            kind,
            pattern_ram,
        })
    }

    /// Whether the 8025's four more registers are there.
    fn is_extended(&self) -> bool {
        matches!(self.kind, Kind::C8025(chip) if chip.is_extended())
    }

    /// Which 8 KiB of the program is here, when MMC3 chooses this one.
    fn program(&self, slot: usize, bank: u8) -> usize {
        let narrow = usize::from(bank & 0x3f);
        match self.kind {
            Kind::Kasheng { mode, .. } => {
                let mode = usize::from(mode);
                let bank = match mode & 0xa0 {
                    0xa0 => (mode & 0x0e) << 1 | slot,
                    0x80 => (mode & 0x0f) << 1 | slot & 1,
                    _ => narrow & 0x1f,
                };
                mode >> 1 & 0x20 | bank
            }
            Kind::Txc { bank } => usize::from(bank) << 2 | slot,
            Kind::T9552 { order } => {
                reorder(bank & 0x3f, PROGRAM_LINES[usize::from(order & 3)], PROGRAM_LINES[0])
            }
            Kind::Gouder { banks, .. } => usize::from(banks >> 3 & 2 | banks & 1) << 2 | slot,
            Kind::Gouder1 => usize::from(self.banks[6] & 0x3f) & !3 | slot,
            Kind::M158b { mode } => {
                let mode = usize::from(mode);
                match mode & 0xa0 {
                    0xa0 => (mode & 0x06) << 1 | slot,
                    0x80 => (mode & 0x07) << 1 | slot & 1,
                    _ => narrow & 0x0f,
                }
            }
            Kind::Cocoma { part } => usize::from(part & 3) << 4 | narrow & 0x0f,
            Kind::M334 { bank } => usize::from(bank >> 1 & 3) << 2 | slot,
            Kind::C8025(chip) => chip.program(slot, bank),
            Kind::Aa6023(chip) => chip.program(slot, bank),
            Kind::Waixing | Kind::Nitra | Kind::StreetHeroes { .. } | Kind::Daheng { .. } => narrow,
        }
    }

    /// Which KiB of the patterns is here, when MMC3 chooses this one, and whether that is of the
    /// memory beside the ROM.
    fn pattern(&self, slot: usize, bank: u8) -> (bool, usize) {
        let whole = usize::from(bank);
        match self.kind {
            Kind::Waixing => {
                let memory = whole.wrapping_sub(8) < self.pattern_ram / 0x400;
                (memory, if memory { whole - 8 } else { whole })
            }
            Kind::Kasheng { high, .. } => (false, usize::from(high & 1) << 8 | whole),
            Kind::T9552 { order } => {
                let lines = PATTERN_LINES[usize::from(order & 7)];
                (false, reorder(bank, lines, PATTERN_LINES[0]))
            }
            Kind::StreetHeroes { chosen } if chosen & 0x40 != 0 => (true, slot),
            Kind::StreetHeroes { chosen } => {
                let bit = [3, 2, 0, 1][slot / 2];
                (false, usize::from(chosen >> bit & 1) << 8 | whole)
            }
            Kind::Daheng { mode } => (mode & 2 != 0, whole),
            Kind::Cocoma { part } => (false, usize::from(part >> 2 & 3) << 7 | whole & 0x7f),
            Kind::C8025(chip) => chip.pattern(self.protect, slot, bank),
            Kind::Aa6023(chip) => chip.pattern(slot, bank),
            Kind::Txc { .. }
            | Kind::Gouder { .. }
            | Kind::Gouder1
            | Kind::Nitra
            | Kind::M158b { .. }
            | Kind::M334 { .. } => (false, whole),
        }
    }

    /// Shows all that the registers choose.
    fn update(&self, memory: &mut Memory) {
        let extended = self.is_extended();
        let swapped = usize::from(self.control >> 5 & 2);
        for slot in 0..4 {
            let bank = match if slot & 1 == 0 { slot ^ swapped } else { slot } {
                i if i < 2 || extended => self.banks[6 + i],
                i => 0xfc | i as u8,
            };
            memory.map_program(slot, 1, self.program(slot, bank));
        }
        let mut banks = [0, 1, 2, 3].map(|i| self.banks[i / 2] & 0xfe | i as u8 & 1);
        if extended {
            banks = [0, 10, 1, 11].map(|i| self.banks[i]);
        }
        let swapped = usize::from(self.control >> 5 & 4);
        for (i, &bank) in banks.iter().chain(&self.banks[2..6]).enumerate() {
            let slot = i ^ swapped;
            let (ram, bank) = self.pattern(slot, bank);
            if ram && memory.pattern_ram < memory.patterns.len() && memory.pattern_ram != 0 {
                memory.map_pattern_ram(slot, bank);
            } else {
                memory.map_patterns(slot, 1, bank);
            }
        }
        self.update_names(memory);
        self.update_work(memory);
    }

    fn update_names(&self, memory: &mut Memory) {
        if memory.four_screens {
            return;
        }
        let more = match self.kind {
            Kind::Waixing => true,
            Kind::C8025(chip) => chip.has_one_screen(self.protect),
            _ => false,
        };
        let arranged = if more { self.arranged } else { self.arranged & 1 };
        memory.name_banks = match self.kind {
            Kind::Gouder { banks, .. } => names(banks >> 5 & 1, [VERTICAL, HORIZONTAL]),
            // The first two are the console's.
            Kind::Daheng { mode } if mode & 3 == 1 => [2, 3, 4, 5],
            Kind::Aa6023(chip) if let Some(table) = chip.one_screen() => [table; 4],
            _ => names(arranged, [VERTICAL, HORIZONTAL]),
        };
    }

    fn update_work(&self, memory: &mut Memory) {
        let (mut on, mut protected) = (self.protect & 0x80 != 0, self.protect & 0x40 != 0);
        match self.kind {
            Kind::Waixing | Kind::Daheng { .. } => (on, protected) = (true, false),
            Kind::C8025(chip) if !memory.work.is_empty() => {
                protected = chip.is_protected(self.protect);
                memory.work_bank = chip.work_bank(self.protect) * 0x2000 % memory.work.len();
            }
            _ => {}
        }
        memory.work_readable = on && !memory.work.is_empty();
        memory.work_writable = memory.work_readable && !protected;
    }

    /// What a write to the program does to MMC3's registers: which one gets which value, if any.
    fn decode(&self, address: u16, data: u8) -> Option<(u16, u8)> {
        match self.kind {
            Kind::Nitra => Some((address & 0xe000 | address >> 10 & 1, address as u8)),
            Kind::Cocoma { .. } if address & 0x10 != 0 => None,
            // It has one more address line than MMC3.
            Kind::C8025(chip) if chip.has_latch() || address & 2 != 0 => None,
            _ => Some((address & 0xe001, data)),
        }
    }

    /// Writes a register of the board below the program, and says whether there is one.
    fn set(&mut self, address: u16, data: u8) -> bool {
        match (&mut self.kind, address) {
            (Kind::Kasheng { mode, .. }, _) if address & 0xe003 == 0x6000 => *mode = data,
            (Kind::Kasheng { high, .. }, _) if address & 0xe003 == 0x6001 => *high = data,
            (Kind::Txc { bank }, 0x4120..) => *bank = data >> 4 | data,
            (Kind::T9552 { order }, 0x5000..0x6000) => *order = data,
            (Kind::Gouder { banks, .. }, 0x4800..0x5000 | 0x6800..0x7000) => *banks = data,
            (Kind::Gouder { index, .. }, 0x5000..0x5800) => *index = data,
            (Kind::Gouder { index, values, .. }, 0x5800..0x6000) => {
                let row = usize::from(*index >> 1 & 0x60 | *index & 0x1f);
                values[usize::from(address & 3)] = data ^ GOUDER[row >> 4][row & 0xf];
            }
            (Kind::M158b { mode }, 0x5000..0x6000) if address & 7 == 0 => *mode = data,
            // Which lines these two need is not known.
            (Kind::StreetHeroes { chosen }, _) if address & 0xe100 == 0x4100 => *chosen = data,
            (Kind::Daheng { mode }, _) if address & 0xe100 == 0x4100 => *mode = data,
            (Kind::M334 { bank }, _)
                if address & 0xe003 == 0x6000 && self.protect & 0xc0 == 0x80 =>
            {
                *bank = data;
            }
            (Kind::C8025(chip), _) => return chip.write(self.protect, address, data),
            (Kind::Aa6023(chip), _) => return chip.write(address, data),
            _ => return false,
        }
        true
    }
}

impl Mapper for Mmc3Like {
    const WATCHES: bool = true;
    const LINES: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        if memory.pattern_ram != 0 && self.pattern_ram != 0 {
            memory.add_pattern_ram(self.pattern_ram);
        }
        if let Kind::Daheng { .. } = self.kind {
            // As on the base, what the cartridge has starts with zeros.
            let mut tables = vec![0; 0x1800];
            tables[..0x800].fill(NAMES_AT_POWER_ON);
            memory.names = tables.into();
            memory.four_screens = false;
        }
        self.update(memory);
    }
    fn read(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16) -> Option<u8> {
        match (self.kind, address) {
            (Kind::Kasheng { .. }, _) if address & 0xe003 == 0x6002 => Some(wires.bus & 0xf8),
            (Kind::Gouder { values, .. }, 0x5800..0x6000) => Some(values[usize::from(address & 3)]),
            // What is above these values is what was on the bus. The base always has `$50`.
            (Kind::M158b { .. }, 0x5000..0x6000) => {
                Some(wires.bus & 0xf0 | VALUES_158B[usize::from(address & 7)])
            }
            // The jumper for the name in English.
            (Kind::StreetHeroes { .. }, _) if address & 0xe100 == 0x4100 => Some(0),
            (Kind::M334 { .. }, _) if address & 0xe003 == 0x6002 && self.protect & 0x80 != 0 => {
                Some(wires.bus | 1)
            }
            (Kind::C8025(chip), _) if let Some(at) = chip.memory_at(self.protect, address) => {
                memory.work.get(at).copied().filter(|_| memory.work_readable)
            }
            _ => memory.read_work(address),
        }
    }
    fn before_write_low(&self, address: u16) -> Option<Clock> {
        let shown = match self.kind {
            Kind::Txc { .. } | Kind::M158b { .. } | Kind::M334 { .. } => return None,
            Kind::Gouder { .. } => matches!(address, 0x4800..0x5000 | 0x6800..0x7000).then_some(1),
            Kind::Daheng { .. } | Kind::Aa6023(_) => Some(1),
            _ => Some(0),
        };
        shown.filter(|_| Self::clone(self).set(address, 0))
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        if let Kind::C8025(chip) = self.kind
            && let Some(at) = chip.memory_at(self.protect, address)
        {
            if memory.work_writable
                && let Some(byte) = memory.work.get_mut(at)
            {
                *byte = data;
            }
            return;
        }
        if self.set(address, data) {
            self.update(memory);
        }
        // Only the memory of an AA6023 has registers over it.
        memory.write_work(address, data);
    }
    fn before_write(&self, _now: Clock, address: u16, data: u8) -> Option<Clock> {
        let Some((register, data)) = self.decode(address, data) else {
            // It is for the board, or for nothing.
            let latched = match self.kind {
                Kind::C8025(chip) => chip.has_latch(),
                _ => true,
            };
            return latched.then_some(0);
        };
        match register {
            0x8000 => ((self.control ^ data) & 0x80 != 0).then_some(0),
            0x8001 if self.is_extended() => (!(6..10).contains(&(self.control & 0xf))).then_some(0),
            0x8001 => (self.control & 7 < 6).then_some(0),
            0xa000 => Some(1),
            // It can show other patterns, and one name table.
            0xa001 => {
                matches!(self.kind, Kind::C8025(chip) if chip.has_one_screen(self.protect | data))
                    .then_some(1)
            }
            _ => Some(0),
        }
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        let Some((register, data)) = self.decode(address, data) else {
            match &mut self.kind {
                Kind::Cocoma { part } => *part = address as u8,
                Kind::C8025(chip) if chip.has_latch() => chip.write_latch(data),
                _ => return,
            }
            return self.update(memory);
        };
        match register {
            0x8000 => self.control = data,
            0x8001 => {
                let number = self.control & if self.is_extended() { 0xf } else { 7 };
                if let Some(bank) = self.banks.get_mut(usize::from(number)) {
                    *bank = data;
                }
            }
            0xa000 => self.arranged = data,
            0xa001 => self.protect = data,
            0xc000 => self.lines.latch = data,
            0xc001 => self.lines.reload = true,
            0xe000 => {
                self.lines.enabled = false;
                wires.clear_irq(IrqSource::Cartridge);
            }
            _ => self.lines.enabled = true,
        }
        if register < 0xc000 {
            self.update(memory);
        }
    }
    #[inline(always)]
    fn address_changed(&mut self, _: &mut Memory, wires: &mut Wires, address: u16, at: Clock) {
        self.lines.address_changed(wires, address, at);
    }
    #[inline(always)]
    fn rose_again(&mut self, wires: &Wires, at: Clock) {
        self.lines.rose_again(wires, at);
    }
    #[inline(always)]
    fn rises_left(&self) -> u32 {
        self.lines.rises_left()
    }
    fn end_frame(&mut self, frame: Clock) {
        self.lines.end_frame(frame);
    }
    fn reset(&mut self, memory: &mut Memory) {
        self.lines.reset();
        match &mut self.kind {
            Kind::C8025(chip) => {
                chip.reset();
                self.protect = 0;
            }
            Kind::Aa6023(chip) => chip.reset(),
            _ => return,
        }
        self.update(memory);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
        match &mut self.kind {
            Kind::Waixing | Kind::Gouder1 | Kind::Nitra => {}
            Kind::Kasheng { mode, high } => {
                io.io(mode);
                io.io(high);
            }
            Kind::Gouder { banks, index, values } => {
                io.io(banks);
                io.io(index);
                io.io(values);
            }
            Kind::Txc { bank: register }
            | Kind::T9552 { order: register }
            | Kind::M158b { mode: register }
            | Kind::StreetHeroes { chosen: register }
            | Kind::Daheng { mode: register }
            | Kind::Cocoma { part: register }
            | Kind::M334 { bank: register } => io.io(register),
            Kind::C8025(chip) => io.io(chip),
            Kind::Aa6023(chip) => io.io(chip),
        }
    }
}

forge_state::state_fields!(Mmc3Like { control, banks, arranged, protect, lines });

#[cfg(test)]
mod tests {
    use super::super::Banked;
    use super::super::tests::{cartridge, programs, wires};
    use super::*;
    use crate::board::Board;

    /// A board with 512 KiB of program and 256 KiB of patterns, whose banks are full of their numbers.
    fn board(mapper: u16, submapper: u8) -> Banked<Mmc3Like> {
        with(Cartridge { mapper, submapper, ..cartridge(64, 256) })
    }

    fn with(c: Cartridge) -> Banked<Mmc3Like> {
        Banked::new(&c, Mmc3Like::of(&c).unwrap()).unwrap()
    }

    fn write(board: &mut Banked<Mmc3Like>, writes: &[(u16, u8)]) {
        for &(address, data) in writes {
            board.write(&mut wires(), address, data);
        }
    }

    #[test]
    fn they_start_with_mmc3s_banks() {
        for (mapper, submapper) in [(74, 0), (176, 2), (192, 0), (224, 0), (250, 0), (268, 0)] {
            let mut board = board(mapper, submapper);
            assert_eq!(programs(&mut board), [0, 1, 62, 63], "{mapper}");
            assert_eq!([0, 0x400, 0x800, 0x1c00].map(|a| board.pattern(a)), [0, 1, 2, 7]);
        }
    }

    #[test]
    fn waixings_memory_takes_the_place_of_banks_from_8_on() {
        for (mapper, size, last) in [(74, 0x800, 9), (192, 0x1000, 11)] {
            let c = Cartridge { mapper, pattern_ram: size, ..cartridge(64, 256) };
            let mut board = with(c);
            for (bank, memory) in [(7, false), (8, true), (last, true), (last + 1, false)] {
                write(&mut board, &[(0x8000, 2), (0x8001, bank)]);
                board.write_pattern(0x1000, 0x99);
                assert_eq!(board.pattern(0x1000) == 0x99, memory, "{mapper}: {bank}");
            }
            write(&mut board, &[(0xa000, 3)]);
            assert_eq!(board.memory.name_banks, [1; 4]);
            assert!(board.memory.work_writable);
        }
    }

    #[test]
    fn kasheng_can_choose_16_or_32_kib_of_program_and_more_patterns() {
        let mut board = board(115, 0);
        for (mode, seen) in [
            (0x00, [0, 1, 30, 31]),
            (0x83, [6, 7, 6, 7]),
            (0xa3, [4, 5, 6, 7]),
            (0xc0, [32, 33, 32, 33]),
        ] {
            write(&mut board, &[(0x6000, mode)]);
            assert_eq!(programs(&mut board), seen, "{mode:02x}");
        }
        assert_eq!(board.mapper.pattern(0, 5), (false, 5));
        write(&mut board, &[(0x6001, 1)]);
        assert_eq!(board.mapper.pattern(0, 5), (false, 0x105));
    }

    #[test]
    fn txc_gouder_and_334_change_all_of_the_program() {
        let mut txc = board(189, 0);
        write(&mut txc, &[(0x4120, 0x20)]);
        assert_eq!(programs(&mut txc), [8, 9, 10, 11]);
        let mut gouder = board(208, 0);
        assert_eq!(programs(&mut gouder), [12, 13, 14, 15]);
        write(&mut gouder, &[(0x4800, 0x21)]);
        assert_eq!((programs(&mut gouder), gouder.memory.name_banks), ([4, 5, 6, 7], HORIZONTAL));
        let mut multicart = board(334, 0);
        write(&mut multicart, &[(0x6000, 4)]);
        assert_eq!(programs(&mut multicart), [0, 1, 2, 3], "its register is not on yet");
        write(&mut multicart, &[(0xa001, 0x80), (0x6000, 4)]);
        assert_eq!(programs(&mut multicart), [8, 9, 10, 11]);
        assert_eq!(multicart.read(&mut wires(), 0x6002).map(|data| data & 1), Some(1));
    }

    #[test]
    fn gouder_gives_back_what_was_written_through_its_table() {
        let mut board = board(208, 0);
        for (index, key) in [(0x00, 0x59), (0x29, 0x49), (0x3f, 0x01), (0x43, 0x50), (0xff, 0)] {
            write(&mut board, &[(0x5000, index), (0x5802, 0xa5)]);
            assert_eq!(board.read(&mut wires(), 0x5ffe), Some(0xa5 ^ key), "{index:02x}");
        }
    }

    #[test]
    fn a_t9552_moves_address_lines() {
        let mut board = board(249, 0);
        write(&mut board, &[(0x8000, 6), (0x8001, 2), (0x5000, 2)]);
        // The page's own example: bank 2 is bank 8 of the file.
        assert_eq!(board.program(0x8000), 8);
        // The base's bits for that order, for each bank.
        for bank in 0..=255u8 {
            let b = usize::from(bank);
            let program = b & 0x21 | b >> 3 & 2 | b >> 1 & 4 | b << 2 & 0x18;
            let pattern = b & 3
                | b >> 1 & 4
                | b >> 4 & 8
                | b >> 2 & 0x10
                | b << 3 & 0x20
                | b << 2 & 0x40
                | b << 2 & 0x80;
            assert_eq!(board.mapper.program(0, bank), program);
            assert_eq!(board.mapper.pattern(0, bank), (false, pattern));
        }
    }

    #[test]
    fn nitra_takes_the_address_for_what_is_written() {
        let mut board = board(250, 0);
        write(&mut board, &[(0x8006, 0), (0x8405, 0xff)]);
        assert_eq!(programs(&mut board), [5, 1, 62, 63]);
    }

    #[test]
    fn m158b_can_choose_the_program_and_has_values_to_read() {
        let mut board = board(258, 0);
        for (mode, seen) in [(0, [0, 1, 14, 15]), (0x82, [4, 5, 4, 5]), (0xa2, [4, 5, 6, 7])] {
            write(&mut board, &[(0x5000, mode)]);
            assert_eq!(programs(&mut board), seen);
        }
        assert_eq!(board.read(&mut wires(), 0x5006).map(|data| data & 0xf), Some(0xf));
    }

    #[test]
    fn street_heroes_has_a_bit_for_each_2_kib_of_patterns_or_shows_memory() {
        let mut board = with(Cartridge { mapper: 262, ..cartridge(64, 256) });
        for (chosen, high) in [(8, 0), (4, 2), (1, 4), (2, 6)] {
            write(&mut board, &[(0x4100, chosen)]);
            for slot in 0..8 {
                let expected = if slot / 2 * 2 == high { 0x100 } else { 0 };
                assert_eq!(board.mapper.pattern(slot, 5).1, expected | 5);
            }
        }
        write(&mut board, &[(0x4100, 0x40)]);
        board.write_pattern(0x0400, 0x99);
        assert_eq!(board.pattern(0x0400), 0x99);
    }

    #[test]
    fn daheng_has_four_name_tables_besides_the_consoles_two() {
        let mut board = with(Cartridge { mapper: 512, ..cartridge(64, 256) });
        board.write_name(0, 1);
        write(&mut board, &[(0x4100, 1)]);
        assert_eq!(board.name(0), 0);
        for table in 0..4u16 {
            board.write_name(table << 10, 10 + table as u8);
        }
        write(&mut board, &[(0x4100, 2)]);
        assert_eq!(board.name(0), 1, "the console's is still there");
        board.write_pattern(0, 0x99);
        assert_eq!(board.pattern(0), 0x99);
        write(&mut board, &[(0x4100, 1)]);
        assert_eq!([0, 0x400, 0x800, 0xc00].map(|a| board.name(a)), [10, 11, 12, 13]);
    }

    #[test]
    fn cocoma_has_128_kib_of_each_rom_by_the_address() {
        let mut board = board(516, 0);
        assert_eq!(programs(&mut board), [0, 1, 14, 15]);
        write(&mut board, &[(0x8016, 0)]);
        assert_eq!((programs(&mut board), board.pattern(0)), ([32, 33, 46, 47], 128));
        write(&mut board, &[(0x8000, 6), (0x8001, 3)]);
        assert_eq!(board.program(0x8000), 35);
    }

    #[test]
    fn the_8025_has_parts_of_the_program_and_direct_banks() {
        let mut board = board(176, 2);
        for (mode, part, seen) in [
            (1, 0x10, [32, 33, 62, 63]),
            (2, 0x08, [16, 17, 30, 31]),
            (3, 5, [10, 11, 10, 11]),
            (4, 5, [8, 9, 10, 11]),
            (5, 9, [16, 17, 30, 31]),
        ] {
            write(&mut board, &[(0x5010, mode), (0x5011, part)]);
            assert_eq!(programs(&mut board), seen, "{mode}");
        }
        write(&mut board, &[(0x8000, 3)]);
        assert_eq!(programs(&mut board), [22, 23, 30, 31], "the latch");
        write(&mut board, &[(0x5010, 0x40), (0x5012, 3)]);
        assert_eq!([0, 0x1c00].map(|a| board.pattern(a)), [24, 31]);
        write(&mut board, &[(0x5000, 0)]);
        assert_eq!(board.pattern(0), 24, "this address has no register");
        board.reset();
        assert_eq!((programs(&mut board), board.pattern(0)), ([0, 1, 62, 63], 0));
    }

    #[test]
    fn the_8025_has_four_more_registers_and_needs_one_more_address_line() {
        let mut board = board(176, 2);
        write(&mut board, &[(0x5013, 2), (0x8000, 8), (0x8001, 7), (0x8000, 10), (0x8001, 9)]);
        assert_eq!((programs(&mut board), board.pattern(0x400)), ([0, 1, 7, 63], 9));
        write(&mut board, &[(0x9ffe, 6), (0x9fff, 5)]);
        assert_eq!(programs(&mut board), [0, 1, 7, 63], "nothing is there");
    }

    #[test]
    fn the_8025_of_submapper_2_can_have_32_kib_of_memory_and_patterns_in_memory() {
        let c = Cartridge { mapper: 176, submapper: 2, work: 0x8000, ..cartridge(64, 256) };
        let (mut board, mut w) = (with(c), wires());
        // Memory at $5000 is the second half of bank 2, and the registers are not there.
        write(&mut board, &[(0xa001, 0xa1), (0x5010, 4), (0x6000, 7)]);
        assert_eq!((programs(&mut board), board.read(&mut w, 0x5010)), ([0, 1, 62, 63], Some(4)));
        write(&mut board, &[(0xa001, 0xe2)]);
        assert_eq!([0x7010, 0x6000].map(|a| board.read(&mut w, a)), [Some(4), Some(0)]);
        write(&mut board, &[(0x5010, 4)]);
        assert_eq!(programs(&mut board), [0, 1, 2, 3]);
        // Without that, $A001 is MMC3's.
        write(&mut board, &[(0xa001, 0xc0), (0x6000, 9)]);
        assert_eq!((board.memory.work_bank, board.memory.work_writable), (0, false));
        write(&mut board, &[(0x5010, 0), (0xa001, 0xe4), (0xa000, 2)]);
        for address in [0, 0x1c00] {
            board.write_pattern(address, 0x99);
            assert_eq!(board.pattern(address), 0x99);
        }
        assert_eq!(board.memory.name_banks, [0; 4]);
        write(&mut board, &[(0xa001, 0x80)]);
        assert_eq!((board.pattern(0), board.memory.name_banks), (0, VERTICAL));
    }

    #[test]
    fn an_aa6023_has_parts_of_the_program_can_choose_itself_and_can_be_locked() {
        for (submapper, at) in [(0, 0x6000), (1, 0x5000), (2, 0x7000), (3, 0x5000)] {
            let mut board = board(268, submapper);
            write(&mut board, &[(at, 0x41), (at | 1, 0x80)]);
            assert_eq!(programs(&mut board), [16, 17, 30, 31], "{submapper}");
            let whole = if submapper < 2 { 0x82 } else { 0x80 };
            write(&mut board, &[(at | 1, whole), (at | 3, 0x14)]);
            assert_eq!(programs(&mut board), [20, 21, 22, 23], "{submapper}");
            write(&mut board, &[(at | 3, 0x80), (at | 3, 0), (at, 0)]);
            assert_eq!(programs(&mut board), [16, 17, 30, 31], "{submapper}: it is locked");
            board.reset();
            assert_eq!(programs(&mut board), [0, 1, 62, 63]);
        }
        assert!([6, 7, 8, 9, 12].into_iter().all(|submapper| {
            Mmc3Like::of(&Cartridge { mapper: 268, submapper, ..cartridge(64, 256) }).is_none()
        }));
    }

    #[test]
    fn an_aa6023_chooses_which_two_banks_of_patterns_are_memory() {
        let mut board = board(268, 0);
        write(&mut board, &[(0x6004, 9), (0x8000, 2), (0x8001, 9)]);
        board.write_pattern(0x1000, 0x99);
        assert_eq!(board.pattern(0x1000), 0x99);
        write(&mut board, &[(0x8001, 10)]);
        assert_eq!(board.pattern(0x1000), 10);
    }
}
