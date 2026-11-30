//! NTDEC's boards: mappers 112 and 193. *Super Gun*'s, mapper 81, is in `latches.rs`.
//!
//! Ported from Nestopia's `NstBoardNtdec` (`ATTRIBUTION.md`).

use super::{HORIZONTAL, Mapper, Memory, VERTICAL};
use crate::cpu::{Clock, Wires};
use forge_state::{StateIo, Stateful};

/// Mapper 112, which Asder's games have too: eight banks behind two addresses, as on DxROM. The
/// highest bits of the pattern banks are the base's. Only a game with 512 KiB can use them all.
#[derive(Clone, Copy, Debug)]
pub struct Asder {
    chosen: u8,
    /// What was written for each of the six banks of patterns.
    patterns: [u8; 6],
    /// Their highest bits, and whether those are there.
    high: u8,
    has_high: bool,
}

impl Asder {
    /// The board when it is turned on.
    pub const NEW: Self = Self { chosen: 0, patterns: [0; 6], high: 0, has_high: false };

    fn update(&self, memory: &mut Memory) {
        let high = if self.has_high { usize::from(self.high) } else { 0 };
        // Bits 2 to 7 are the six banks' ninth bits.
        let bank = |i: usize| (high >> (i + 2) & 1) << 8 | usize::from(self.patterns[i]);
        for i in 0..2 {
            memory.map_patterns(2 * i, 2, bank(i) >> 1);
        }
        for i in 2..6 {
            memory.map_patterns(2 + i, 1, bank(i));
        }
    }
}

impl Mapper for Asder {
    fn power_on(&mut self, memory: &mut Memory) {
        memory.start_side_by_side();
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        match address & 0xe001 {
            0xa000 => (self.chosen >= 2).then_some(0),
            0xc000 => Some(0),
            0xe000 => Some(1),
            _ => None,
        }
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        match address & 0xe001 {
            0x8000 => self.chosen = data & 7,
            0xa000 if self.chosen < 2 => memory.map_program(self.chosen.into(), 1, data.into()),
            0xa000 => {
                self.patterns[usize::from(self.chosen) - 2] = data;
                self.update(memory);
            }
            0xc000 => {
                self.high = data;
                self.update(memory);
            }
            0xe000 => {
                self.has_high = data & 2 != 0;
                self.update(memory);
                memory.name_banks = if data & 1 != 0 { HORIZONTAL } else { VERTICAL };
            }
            _ => {}
        }
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
        if self.chosen > 7 {
            io.fail("mapper 112 chooses a bank that it does not have");
        }
    }
}

forge_state::state_fields!(Asder { chosen, patterns, high, has_high });

/// TC-112, mapper 193, with its registers from `$6000` on. Its register for the name tables is
/// not on the base. See <https://www.nesdev.org/wiki/INES_Mapper_193>.
#[derive(Clone, Copy, Debug)]
pub struct Tc112;

impl Mapper for Tc112 {
    fn power_on(&mut self, memory: &mut Memory) {
        memory.map_program(0, 4, usize::MAX);
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, _: &mut Memory, _: &mut Wires, _: u16, _: u8) {}
    fn read(&mut self, _: &mut Memory, _: &mut Wires, _: u16) -> Option<u8> {
        None
    }
    fn before_write_low(&self, address: u16) -> Option<Clock> {
        match address & 0xe007 {
            0x6000..=0x6002 => Some(0),
            0x6004 => Some(1),
            _ => None,
        }
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        let bank = usize::from(data);
        match address & 0xe007 {
            0x6000 => memory.map_patterns(0, 4, bank >> 2),
            0x6001 => memory.map_patterns(4, 2, bank >> 1),
            0x6002 => memory.map_patterns(6, 2, bank >> 1),
            0x6003 => memory.map_program(0, 1, bank),
            0x6004 => memory.name_banks = if data & 1 != 0 { HORIZONTAL } else { VERTICAL },
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Banked;
    use super::super::tests::{cartridge, programs, wires};
    use super::*;
    use crate::board::Board;

    #[test]
    fn mapper_112_has_eight_banks_and_the_highest_bits_of_six_apart() {
        let mut board = Banked::new(&cartridge(32, 512), Asder::NEW).unwrap();
        for i in 0..8 {
            board.write(&mut wires(), 0x9ffe, 0xf8 | i);
            assert_eq!(board.before_write(0, 0xa000, 0), (i >= 2).then_some(0));
            board.write(&mut wires(), 0xbffe, 0x11 + i);
            board.write(&mut wires(), 0xbfff, 0);
        }
        assert_eq!(programs(&mut board), [17, 18, 30, 31]);
        let low = [18, 19, 20, 21, 21, 22, 23, 24];
        board.write(&mut wires(), 0xc000, 0xa4);
        assert_eq!(board.memory.pattern_banks.map(|at| at >> 10), low);
        assert_eq!(board.before_write(0, 0xfffe, 2), Some(1));
        board.write(&mut wires(), 0xfffe, 3);
        let banks = [18 + 256, 19 + 256, 20, 21, 21, 22 + 256, 23, 24 + 256];
        assert_eq!(board.memory.pattern_banks.map(|at| at >> 10), banks);
        assert_eq!(board.memory.name_banks, HORIZONTAL);
        board.write(&mut wires(), 0xe000, 0);
        assert_eq!(board.memory.pattern_banks.map(|at| at >> 10), low);
        assert_eq!(board.memory.name_banks, VERTICAL);
    }

    #[test]
    fn tc_112_has_its_registers_where_memory_would_be() {
        let mut board = Banked::new(&cartridge(16, 128), Tc112).unwrap();
        assert_eq!(programs(&mut board), [12, 13, 14, 15]);
        for (address, data, ahead) in [
            (0x7ff8, 0x23, Some(0)),
            (0x6001, 0x31, Some(0)),
            (0x6002, 0x42, Some(0)),
            (0x6003, 0x05, None),
            (0x6004, 0x01, Some(1)),
            (0x6005, 0xff, None),
        ] {
            assert_eq!(board.before_write(0, address, data), ahead);
            board.write(&mut wires(), address, data);
        }
        let seen = [0, 1, 2, 3, 4, 5, 6, 7].map(|i| board.pattern(i * 0x400));
        assert_eq!(seen, [32, 33, 34, 35, 48, 49, 66, 67]);
        assert_eq!((programs(&mut board), board.memory.name_banks), ([5, 13, 14, 15], HORIZONTAL));
        assert_eq!(board.read(&mut wires(), 0x6000), None);
    }
}
