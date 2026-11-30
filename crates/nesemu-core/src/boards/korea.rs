//! Boards of Korean games: mappers 156, 190 and 521.
//!
//! Ported from Nestopia's `NstBoardOpenCorp`, `NstBoardMagicKidGoogoo` and `NstBoardDreamtech`
//! (`ATTRIBUTION.md`). Where they differ, they are as on the pages that each type names.

use super::{HORIZONTAL, Mapper, Memory, VERTICAL};
use crate::cpu::{Clock, Wires};
use forge_state::{StateIo, Stateful};

/// Daou's DIS23C01, mapper 156: a bank for each 1 KiB of patterns. It has one name table until its
/// register for them is written, as on *Koko Adventure*, whose board does not use that register.
/// The base takes one register too many, and shows other name tables only when a bank of patterns
/// changes. See <https://www.nesdev.org/wiki/INES_Mapper_156>.
#[derive(Clone, Copy, Debug)]
pub struct Daou {
    patterns: [u16; 8],
}

impl Daou {
    /// The chip when it is turned on.
    pub const NEW: Self = Self { patterns: [0; 8] };
}

impl Mapper for Daou {
    fn power_on(&mut self, memory: &mut Memory) {
        memory.name_banks = [0; 4];
        (0..8).for_each(|slot| memory.map_patterns(slot, 1, 0));
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        match address & 0xc01f {
            0xc000..=0xc00f => Some(0),
            0xc014 => Some(1),
            _ => None,
        }
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        match address & 0xc01f {
            register @ 0xc000..=0xc00f => {
                let slot = usize::from(register >> 1 & 4 | register & 3);
                let bank = &mut self.patterns[slot];
                *bank = if register & 4 != 0 {
                    u16::from(data & 3) << 8 | *bank & 0xff
                } else {
                    *bank & 0x300 | u16::from(data)
                };
                memory.map_patterns(slot, 1, (*bank).into());
            }
            0xc010 => memory.map_program(0, 2, data.into()),
            0xc014 => memory.name_banks = if data & 1 != 0 { HORIZONTAL } else { VERTICAL },
            _ => {}
        }
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
        if self.patterns.iter().any(|&bank| bank > 0x3ff) {
            io.fail("mapper 156 has a bank that it does not have");
        }
    }
}

forge_state::state_fields!(Daou { patterns });

/// Zemina's board of *Magic Kid Googoo*, mapper 190. The second half of its program is always the
/// first bank. See <https://www.nesdev.org/wiki/INES_Mapper_190>.
#[derive(Clone, Copy, Debug)]
pub struct Googoo;

impl Mapper for Googoo {
    fn power_on(&mut self, memory: &mut Memory) {
        memory.map_program(2, 2, 0);
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        (address & 0xe000 == 0xa000).then_some(0)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        match address & 0xe000 {
            0xa000 => memory.map_patterns(usize::from(address & 3) * 2, 2, data.into()),
            0x8000 | 0xc000 => {
                memory.map_program(0, 2, usize::from(address >> 11 & 8 | u16::from(data & 7)));
            }
            _ => {}
        }
    }
}

/// *Korean Igo*'s board, mapper 521. The last bank of its program is a ROM of its own, so it is not
/// one of those that can be chosen. See <https://www.nesdev.org/wiki/NES_2.0_Mapper_521>.
#[derive(Clone, Copy, Debug)]
pub struct Igo;

impl Mapper for Igo {
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, _: &mut Memory, _: &mut Wires, _: u16, _: u8) {}
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        if address & 0xf030 == 0x5020 {
            memory.map_program(0, 2, (data & 0xf).into());
        } else {
            memory.write_work(address, data);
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
    fn daous_chip_has_eight_banks_in_two_parts_and_one_name_table_until_it_is_told() {
        let mut board = Banked::new(&cartridge(16, 1024), Daou::NEW).unwrap();
        assert_eq!((board.memory.name_banks, board.pattern(0x1fff)), ([0; 4], 0));
        for i in 0..8 {
            let low = 0xc000 | (i & 4) << 1 | i & 3;
            for (address, data) in [(low, 0x10 + i as u8), (low | 0x3fe4, (i >> 1) as u8 | 0xfc)] {
                assert_eq!(board.before_write(0, address, data), Some(0));
                board.write(&mut wires(), address, data);
            }
        }
        let banks = board.memory.pattern_banks.map(|at| at >> 10);
        assert_eq!(banks, [0x10, 0x11, 0x112, 0x113, 0x214, 0x215, 0x316, 0x317]);
        board.write(&mut wires(), 0xc010, 3);
        assert_eq!(programs(&mut board), [6, 7, 14, 15]);
        for (data, names) in [(0, VERTICAL), (1, HORIZONTAL)] {
            assert_eq!(board.before_write(0, 0xc014, data), Some(1));
            board.write(&mut wires(), 0xc014, data);
            assert_eq!(board.memory.name_banks, names);
        }
        board.write(&mut wires(), 0x8010, 0);
        assert_eq!(programs(&mut board), [6, 7, 14, 15]);
    }

    #[test]
    fn magic_kid_googoo_has_a_bit_of_its_bank_in_the_address_and_the_first_bank_is_fixed() {
        let mut board = Banked::new(&cartridge(32, 128), Googoo).unwrap();
        assert_eq!(programs(&mut board), [0, 1, 0, 1]);
        for (address, first) in [(0x9fff, 10), (0xc000, 26), (0xe000, 26)] {
            board.write(&mut wires(), address, 0xfd);
            assert_eq!(programs(&mut board), [first, first + 1, 0, 1]);
            assert_eq!(board.before_write(0, address, 0), None);
        }
        for i in 0..4 {
            assert_eq!(board.before_write(0, 0xbffc, 0), Some(0));
            board.write(&mut wires(), 0xbffc + i, 0x10 + i as u8);
        }
        let seen = [0, 1, 2, 3, 4, 5, 6, 7].map(|i| board.pattern(i * 0x400));
        assert_eq!(seen, [32, 33, 34, 35, 36, 37, 38, 39]);
    }

    #[test]
    fn korean_igo_has_a_rom_of_its_own_for_the_last_bank() {
        let mut board = Banked::new(&cartridge(18, 0), Igo).unwrap();
        assert_eq!(programs(&mut board), [0, 1, 16, 17]);
        for (address, first) in [(0x5020, 6), (0x5fef, 6), (0x5030, 6), (0x6020, 6)] {
            let data = if address == 0x5fef { 0xf3 } else { 3 };
            board.write(
                &mut wires(),
                address,
                if first == 6 && address > 0x5fef { 5 } else { data },
            );
            assert_eq!(programs(&mut board), [first, first + 1, 16, 17], "{address:x}");
        }
    }
}
