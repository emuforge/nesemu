//! Boards that only latch a few bits, nearly all of them in one register: mappers 11, 27, 38,
//! 70, 72, 77, 78, 79, 81, 86, 87, 89, 92, 93, 94, 97, 113, 133, 140, 144, 145, 148, 152, 180,
//! 184, 185, 216, 240 and 244, and 34's NINA-001. They are one type, so that this rarely used code is there only once for each
//! kind of console.
//!
//! Ported from Nestopia's `NstBoardDiscrete`, `NstBoardJalecoJf11`, `NstBoardJalecoJf13`,
//! `NstBoardJalecoJf16`, `NstBoardJalecoJf17`, `NstBoardJalecoJf19`, `NstBoardIremHolyDiver`,
//! `NstBoardIremKaiketsu`, `NstBoardIremLrog017`, `NstBoardSunsoft1`, `NstBoardSunsoft2`,
//! `NstBoardNihon`, `NstBoardUxRom`, `NstBoardCxRom`, `NstBoardAgci`, `NstBoardAveNina`,
//! `NstBoardHes`, `NstBoardSachenSa0037`, `NstBoardSachenSa72008`,
//! `NstBoardSachenSa72007`, `NstBoardNtdec`, `NstBoardUnlCc21`, `NstBoardRcm`,
//! `NstBoardCneShlz` and `NstBoardCneDecathlon` (`ATTRIBUTION.md`).

use super::{HORIZONTAL, Mapper, Memory, VERTICAL};
use crate::cpu::{Clock, Wires};

/// The boards. Those that can speak are silent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Ic161,
    Ic161OneScreen,
    Jf17,
    Lrog017,
    Jf16,
    HolyDiver,
    Jf13,
    Ic139,
    Sunsoft2b,
    Jf19,
    Sunsoft2a,
    Un1rom,
    Kaiketsu,
    Jf11,
    UnromM5,
    Sunsoft1,
    /// CNROM whose patterns are there only while the two lowest bits have this value.
    Protected(u8),
    /// Color Dreams' board. Its program answers a write too only when the header says so: see
    /// [`Memory::written`]. What an unknown one does is not known, and a prototype needs that it
    /// does not. See <https://www.nesdev.org/wiki/Color_Dreams>.
    ColorDreams,
    /// The same, where the program's lowest bit always wins.
    Agci,
    BitCorp,
    Nina1,
    Nina3,
    Hes,
    Sa72008,
    Sa0037,
    Sa72007,
    /// One bit of the address chooses the patterns of both halves, and the one name table.
    MiHunChe,
    /// Here and on the next, the address is what is latched.
    SuperGun,
    Gs2015,
    Shlz,
    /// Two ranges of 64 addresses, one for each of its banks. It is as on the base, and not
    /// documented.
    Decathlon,
}

/// One of these boards. It has nothing of its own to save: all that it changes is the banks.
#[derive(Clone, Copy, Debug)]
pub struct Latch(Kind);

impl Latch {
    /// The board of this mapper, if it is one of these.
    pub fn of(mapper: u16, submapper: u8) -> Option<Self> {
        Some(Self(match (mapper, submapper) {
            (11, _) => Kind::ColorDreams,
            (27, _) => Kind::MiHunChe,
            (34, _) => Kind::Nina1,
            (38, _) => Kind::BitCorp,
            (79, _) => Kind::Nina3,
            (81, _) => Kind::SuperGun,
            (113, _) => Kind::Hes,
            (133, _) => Kind::Sa72008,
            (144, _) => Kind::Agci,
            (145, _) => Kind::Sa72007,
            (148, _) => Kind::Sa0037,
            (70, _) => Kind::Ic161,
            (72, _) => Kind::Jf17,
            (77, _) => Kind::Lrog017,
            (78, 3) => Kind::HolyDiver,
            (78, _) => Kind::Jf16,
            (86, _) => Kind::Jf13,
            (87, _) => Kind::Ic139,
            (89, _) => Kind::Sunsoft2b,
            (92, _) => Kind::Jf19,
            (93, _) => Kind::Sunsoft2a,
            (94, _) => Kind::Un1rom,
            (97, _) => Kind::Kaiketsu,
            (140, _) => Kind::Jf11,
            (152, _) => Kind::Ic161OneScreen,
            (180, _) => Kind::UnromM5,
            (184, _) => Kind::Sunsoft1,
            (216, _) => Kind::Gs2015,
            (240, _) => Kind::Shlz,
            (244, _) => Kind::Decathlon,
            // Nothing but the submapper says which value it is.
            (185, 4..=7) => Kind::Protected(submapper - 4),
            _ => return None,
        }))
    }

    /// Whether the register is at this address, for the boards that have it below `$8000`.
    fn is_low(self, address: u16) -> bool {
        match self.0 {
            Kind::Jf13 => address == 0x6000,
            Kind::Jf11 | Kind::Ic139 | Kind::Sunsoft1 => address >= 0x6000,
            Kind::Nina1 => address >= 0x7ffd,
            Kind::BitCorp => address >= 0x7000,
            Kind::Shlz => address < 0x6000,
            Kind::Nina3 | Kind::Hes | Kind::Sa72008 | Kind::Sa72007 => address & 0xe100 == 0x4100,
            _ => false,
        }
    }

    /// Whether the board has nothing from `$8000` on.
    fn is_only_low(self) -> bool {
        self.is_low(0x7fff) || self.is_low(0x6000) || self.is_low(0x4100)
    }
}

impl Mapper for Latch {
    fn power_on(&mut self, memory: &mut Memory) {
        match self.0 {
            Kind::Jf11 | Kind::Jf13 | Kind::ColorDreams | Kind::Agci | Kind::BitCorp => {
                memory.map_program(0, 4, 0);
            }
            Kind::Nina1 | Kind::Nina3 | Kind::Sa72008 | Kind::Sa0037 => {
                memory.map_program(0, 4, 0);
            }
            Kind::Gs2015 | Kind::Decathlon => memory.map_program(0, 4, 0),
            Kind::Hes => {
                memory.map_program(0, 4, 0);
                memory.name_banks = HORIZONTAL;
            }
            Kind::Ic161OneScreen | Kind::Sunsoft2b | Kind::Jf16 | Kind::MiHunChe => {
                memory.name_banks = [0; 4];
            }
            Kind::HolyDiver => memory.name_banks = HORIZONTAL,
            Kind::Kaiketsu => {
                memory.map_program(0, 2, usize::MAX);
                memory.map_program(2, 2, 0);
                memory.name_banks = HORIZONTAL;
            }
            Kind::Lrog017 => {
                memory.map_program(0, 4, 0);
                memory.add_pattern_ram(0x2000);
                (2..8).for_each(|slot| memory.map_pattern_ram(slot, slot - 2));
                memory.name_banks = [0, 1, 2, 3];
            }
            Kind::Protected(_) => memory.add_no_patterns(),
            _ => {}
        }
    }
    fn before_write(&self, _now: Clock, address: u16, data: u8) -> Option<Clock> {
        match self.0 {
            Kind::Jf17 | Kind::Jf19 => (data & 0x40 != 0).then_some(0),
            Kind::Un1rom | Kind::UnromM5 => None,
            _ if self.is_only_low() => None,
            Kind::Kaiketsu => (address < 0xc000).then_some(1),
            Kind::Ic161OneScreen | Kind::Sunsoft2b | Kind::Jf16 | Kind::HolyDiver => Some(1),
            Kind::MiHunChe => Some(1),
            Kind::Decathlon => (0x80a5..0x80e5).contains(&address).then_some(0),
            _ => Some(0),
        }
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        if self.is_only_low() {
            return;
        }
        // The program answers a write too, but for these.
        let data = match self.0 {
            Kind::UnromM5 => data,
            Kind::ColorDreams => memory.written(address, data),
            Kind::Agci => memory.conflict(address, data | 1),
            _ => memory.conflict(address, data),
        };
        let bank = usize::from(data);
        let at = usize::from(address);
        match self.0 {
            Kind::MiHunChe => {
                memory.map_patterns(0, 4, at & 1);
                memory.map_patterns(4, 4, at & 1);
                memory.name_banks = [(address & 1) as u8; 4];
            }
            Kind::SuperGun => {
                memory.map_program(0, 2, at >> 2 & 3);
                memory.map_patterns(0, 8, at & 3);
            }
            Kind::Gs2015 => {
                memory.map_program(0, 4, at);
                memory.map_patterns(0, 8, at >> 1);
            }
            Kind::Decathlon => match at {
                0x8065..0x80a5 => memory.map_program(0, 4, (at - 0x8065) & 3),
                0x80a5..0x80e5 => memory.map_patterns(0, 8, (at - 0x80a5) & 7),
                _ => {}
            },
            Kind::Ic161 | Kind::Ic161OneScreen => {
                memory.map_patterns(0, 8, bank);
                memory.map_program(0, 2, bank >> 4);
                if self.0 == Kind::Ic161OneScreen {
                    memory.name_banks = [data >> 7; 4];
                }
            }
            Kind::Jf17 | Kind::Jf19 => {
                if data & 0x40 != 0 {
                    memory.map_patterns(0, 8, bank & 0xf);
                }
                if data & 0x80 != 0 {
                    let slot = if self.0 == Kind::Jf17 { 0 } else { 2 };
                    memory.map_program(slot, 2, bank & 0xf);
                }
            }
            Kind::Lrog017 => {
                memory.map_program(0, 4, bank);
                memory.map_patterns(0, 2, bank >> 4);
            }
            Kind::Jf16 | Kind::HolyDiver => {
                memory.map_program(0, 2, bank);
                memory.map_patterns(0, 8, bank >> 4);
                memory.name_banks = match (self.0, data & 8 != 0) {
                    (Kind::Jf16, second) => [second.into(); 4],
                    (_, true) => VERTICAL,
                    (_, false) => HORIZONTAL,
                };
            }
            Kind::Sunsoft2a | Kind::Sunsoft2b => {
                memory.map_program(0, 2, bank >> 4);
                memory.map_patterns(0, 8, bank >> 4 & 8 | bank & 7);
                if self.0 == Kind::Sunsoft2b {
                    memory.name_banks = [data >> 3 & 1; 4];
                }
            }
            Kind::Un1rom => memory.map_program(0, 2, bank >> 2),
            Kind::UnromM5 => memory.map_program(2, 2, bank),
            Kind::Kaiketsu if address < 0xc000 => {
                memory.map_program(2, 2, bank);
                memory.name_banks = if data & 0x80 != 0 { VERTICAL } else { HORIZONTAL };
            }
            Kind::Protected(value) => memory.show_patterns(data & 3 == value),
            // Two of these bits are for the lockout chip. Larger games of today have them too.
            Kind::ColorDreams | Kind::Agci => {
                memory.map_program(0, 4, bank & 0xf);
                memory.map_patterns(0, 8, bank >> 4);
            }
            Kind::Sa0037 => {
                memory.map_program(0, 4, bank >> 3 & 1);
                memory.map_patterns(0, 8, bank & 7);
            }
            _ => {}
        }
    }
    fn before_write_low(&self, address: u16) -> Option<Clock> {
        match self.0 {
            // Its first register is the program's.
            Kind::Nina1 if address == 0x7ffd => None,
            Kind::Hes => self.is_low(address).then_some(1),
            _ => self.is_low(address).then_some(0),
        }
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        if !self.is_low(address) {
            return memory.write_work(address, data);
        }
        let bank = usize::from(data);
        match self.0 {
            Kind::Jf13 => {
                memory.map_program(0, 4, bank >> 4 & 3);
                memory.map_patterns(0, 8, bank >> 4 & 4 | bank & 3);
            }
            Kind::Jf11 => {
                memory.map_program(0, 4, bank >> 4);
                memory.map_patterns(0, 8, bank);
            }
            Kind::Ic139 => memory.map_patterns(0, 8, bank >> 1 & 1 | bank << 1 & 2),
            Kind::BitCorp => {
                memory.map_program(0, 4, bank & 3);
                memory.map_patterns(0, 8, bank >> 2 & 3);
            }
            Kind::Nina1 => {
                // The memory there is written too, which the base does not do. See
                // <https://www.nesdev.org/wiki/INES_Mapper_034>.
                memory.write_work(address, data);
                match address {
                    0x7ffd => memory.map_program(0, 4, bank & 1),
                    0x7ffe => memory.map_patterns(0, 4, bank & 0xf),
                    _ => memory.map_patterns(4, 4, bank & 0xf),
                }
            }
            Kind::Nina3 => {
                memory.map_program(0, 4, bank >> 3 & 1);
                memory.map_patterns(0, 8, bank & 7);
            }
            Kind::Hes => {
                memory.map_program(0, 4, bank >> 3 & 7);
                memory.map_patterns(0, 8, bank >> 3 & 8 | bank & 7);
                memory.name_banks = if data & 0x80 != 0 { VERTICAL } else { HORIZONTAL };
            }
            Kind::Sa72007 => memory.map_patterns(0, 8, bank >> 7),
            Kind::Shlz => {
                memory.map_program(0, 4, bank >> 4);
                memory.map_patterns(0, 8, bank & 0xf);
            }
            Kind::Sa72008 => {
                memory.map_program(0, 4, bank >> 2 & 1);
                memory.map_patterns(0, 8, bank & 3);
            }
            _ => {
                memory.map_patterns(0, 4, bank);
                memory.map_patterns(4, 4, bank >> 4);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Banked;
    use super::super::tests::{cartridge, programs, wires};
    use super::*;
    use crate::board::Board;

    /// What each board shows after one write: its program, the first and the last of its
    /// patterns, and its name tables. Every bank is full of its number, so a write there of a
    /// number with its bits set is what is on the bus too.
    #[test]
    fn each_board_takes_its_bits_from_one_write() {
        let h = HORIZONTAL;
        let v = VERTICAL;
        for (mapper, submapper, address, data, program, patterns, names) in [
            (11, 0, 0x8000, 0x32, [8, 9, 10, 11], [24, 31], v),
            (38, 0, 0x7000, 0x0b, [12, 13, 14, 15], [16, 23], v),
            (38, 0, 0x6fff, 0x0b, [0, 1, 2, 3], [0, 7], v),
            (79, 0, 0x5fff, 0x0d, [4, 5, 6, 7], [40, 47], v),
            (79, 0, 0x5e00, 0x0d, [0, 1, 2, 3], [0, 7], v),
            (79, 0, 0x8100, 0x0d, [0, 1, 2, 3], [0, 7], v),
            (113, 0, 0x4100, 0x9d, [12, 13, 14, 15], [40, 47], v),
            (113, 0, 0x4100, 0x1d, [12, 13, 14, 15], [40, 47], h),
            (133, 0, 0x4100, 0x06, [4, 5, 6, 7], [16, 23], v),
            (144, 0, 0xffff, 0x32, [12, 13, 14, 15], [24, 31], v),
            (148, 0, 0xffff, 0x0d, [4, 5, 6, 7], [40, 47], v),
            (70, 0, 0xffff, 0x13, [2, 3, 14, 15], [24, 31], v),
            (152, 0, 0xffff, 0x93, [2, 3, 14, 15], [24, 31], [1; 4]),
            (72, 0, 0xffff, 0x83, [6, 7, 14, 15], [0, 7], v),
            (72, 0, 0xffff, 0x43, [0, 1, 14, 15], [24, 31], v),
            (92, 0, 0xffff, 0x83, [0, 1, 6, 7], [0, 7], v),
            (78, 1, 0xffff, 0x2a, [4, 5, 14, 15], [16, 23], [1; 4]),
            (78, 3, 0xffff, 0x22, [4, 5, 14, 15], [16, 23], h),
            (78, 3, 0xffff, 0x2a, [4, 5, 14, 15], [16, 23], v),
            (86, 0, 0x6000, 0x52, [4, 5, 6, 7], [48, 55], v),
            (86, 0, 0x6001, 0x52, [0, 1, 2, 3], [0, 7], v),
            (87, 0, 0x7fff, 0x01, [0, 1, 14, 15], [16, 23], v),
            (89, 0, 0xffff, 0x1a, [2, 3, 14, 15], [16, 23], [1; 4]),
            (93, 0, 0xffff, 0x12, [2, 3, 14, 15], [16, 23], v),
            (94, 0, 0xffff, 0x0c, [6, 7, 14, 15], [0, 7], v),
            (97, 0, 0xbfff, 0x83, [14, 15, 6, 7], [0, 7], v),
            (97, 0, 0xffff, 0x83, [14, 15, 0, 1], [0, 7], h),
            (140, 0, 0x6000, 0x12, [4, 5, 6, 7], [16, 23], v),
            (148, 0, 0xffff, 0x1a, [4, 5, 6, 7], [16, 23], v),
            (180, 0, 0xffff, 0x03, [0, 1, 6, 7], [0, 7], v),
            (184, 0, 0x6000, 0x21, [0, 1, 14, 15], [4, 11], v),
            (27, 0, 0x8001, 0x00, [0, 1, 14, 15], [4, 7], [1; 4]),
            (27, 0, 0xfffe, 0xff, [0, 1, 14, 15], [0, 3], [0; 4]),
            (81, 0, 0xfffe, 0x00, [6, 7, 14, 15], [16, 23], v),
            (145, 0, 0x5f00, 0x80, [0, 1, 14, 15], [8, 15], v),
            (216, 0, 0x8007, 0x00, [12, 13, 14, 15], [24, 31], v),
            (240, 0, 0x4020, 0x25, [8, 9, 10, 11], [40, 47], v),
            (240, 0, 0x6000, 0x25, [0, 1, 14, 15], [0, 7], v),
            (244, 0, 0x8068, 0x00, [12, 13, 14, 15], [0, 7], v),
            (244, 0, 0x80ab, 0x00, [0, 1, 2, 3], [48, 55], v),
            (244, 0, 0x80e5, 0xff, [0, 1, 2, 3], [0, 7], v),
        ] {
            let mut c = cartridge(16, 64);
            // Nothing on the bus is lost here. The test below is for that.
            (c.mapper, c.submapper) = (mapper, submapper);
            let mut board = Banked::new(&c, Latch::of(mapper, submapper).unwrap()).unwrap();
            let shown = board.memory.program.clone();
            board.memory.program.fill(0xff);
            board.write(&mut wires(), address, data);
            board.memory.program = shown;
            let seen = [board.pattern(0), board.pattern(0x1fff)];
            let got = (programs(&mut board), seen, board.memory.name_banks);
            assert_eq!(got, (program, patterns, names), "{mapper}.{submapper}, {data:x}");
        }
    }

    /// When the PPU catches up can be seen by a game: Juudou Warriors, Pro Soccer and Pro
    /// Yakyuu '88 differed from the base when it did so at each write.
    #[test]
    fn jf17_and_jf19_are_seen_by_the_ppu_only_when_the_patterns_change() {
        for mapper in [72, 92] {
            let latch = Latch::of(mapper, 0).unwrap();
            assert_eq!(latch.before_write(0, 0x8000, 0x83), None);
            assert_eq!(latch.before_write(0, 0x8000, 0x43), Some(0));
        }
    }

    #[test]
    fn the_program_answers_a_write_too_except_on_unrom_m5() {
        for (mapper, bank) in [(94, 0), (180, 6)] {
            let mut board = Banked::new(&cartridge(16, 8), Latch::of(mapper, 0).unwrap()).unwrap();
            board.write(&mut wires(), 0x8000, if mapper == 180 { 3 } else { 0xc });
            let at = if mapper == 180 { 0xc000 } else { 0x8000 };
            assert_eq!(board.program(at), bank, "bank 0 is on the bus as well");
        }
    }

    #[test]
    fn color_dreams_programs_answer_only_if_the_header_says_so_and_agcis_keep_their_lowest_bit() {
        for (mapper, submapper, rom, data, bank) in
            [(11, 0, 1, 2, 2), (11, 2, 1, 2, 0), (144, 0, 1, 2, 1), (144, 0, 2, 3, 2)]
        {
            let c = crate::board::Cartridge { mapper, submapper, ..cartridge(16, 8) };
            let mut board = Banked::new(&c, Latch::of(mapper, submapper).unwrap()).unwrap();
            board.memory.program[5] = rom;
            board.write(&mut wires(), 0x8005, data);
            assert_eq!(board.program(0xe000), 4 * bank + 3, "{mapper}.{submapper}, {rom}, {data}");
        }
    }

    #[test]
    fn hes_has_the_highest_bit_of_its_patterns_apart() {
        let mut board = Banked::new(&cartridge(32, 128), Latch::of(113, 0).unwrap()).unwrap();
        assert_eq!(board.memory.name_banks, HORIZONTAL);
        board.write(&mut wires(), 0x4100, 0x41);
        assert_eq!((programs(&mut board), board.pattern(0)), ([0, 1, 2, 3], 72));
    }

    #[test]
    fn nina_001_has_its_registers_in_its_memory() {
        let mut board = Banked::new(&cartridge(8, 64), Latch::of(34, 1).unwrap()).unwrap();
        assert_eq!(programs(&mut board), [0, 1, 2, 3]);
        for (address, data) in [(0x7ffd, 0xff), (0x7ffe, 0xf3), (0x7fff, 0xf2), (0x7ffc, 9)] {
            board.write(&mut wires(), address, data);
            assert_eq!(board.read(&mut wires(), address), Some(data));
        }
        assert_eq!(programs(&mut board), [4, 5, 6, 7]);
        assert_eq!([0, 0x0fff, 0x1000, 0x1fff].map(|a| board.pattern(a)), [12, 15, 8, 11]);
    }

    #[test]
    fn lrog017_has_2_kib_of_the_cartridges_patterns_and_the_rest_is_memory() {
        let mut board = Banked::new(&cartridge(16, 32), Latch::of(77, 0).unwrap()).unwrap();
        board.memory.program.fill(0xff);
        board.write(&mut wires(), 0x8000, 0x30);
        for address in (0..0x2000).step_by(0x400) {
            board.write_pattern(address, 0x90 | (address >> 10) as u8);
        }
        let seen: Vec<_> = (0..8).map(|i| board.pattern(i * 0x400)).collect();
        assert_eq!(seen, [6, 7, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97]);
        assert_eq!(board.memory.name_banks, [0, 1, 2, 3]);
    }

    #[test]
    fn a_protected_cnrom_has_patterns_only_with_the_value_of_its_submapper() {
        assert!(Latch::of(185, 0).is_none(), "nothing says which value it is");
        for submapper in 4..8 {
            let mut board =
                Banked::new(&cartridge(4, 8), Latch::of(185, submapper).unwrap()).unwrap();
            board.memory.program.fill(0xff);
            assert_eq!(board.pattern(0x400), 1, "they are there at first");
            for data in 0x10..0x14 {
                board.write(&mut wires(), 0x8000, data);
                let there = data & 3 == submapper - 4;
                assert_eq!(board.pattern(0x400), if there { 1 } else { 0xff });
                board.write_pattern(0x400, 0);
            }
        }
    }
}
