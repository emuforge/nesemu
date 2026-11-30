//! Codemasters' boards, which Camerica sold: mappers 71, 104 and 232. Nothing but the program's banks
//! and, on one of them, the name table can change.
//!
//! Ported from Nestopia's `NstBoardCamerica` (`ATTRIBUTION.md`). Where they differ, they are as on
//! <https://www.nesdev.org/wiki/INES_Mapper_071> and
//! <https://www.nesdev.org/wiki/NES_2.0_submappers>.

use super::{Mapper, Memory};
use crate::board::Cartridge;
use crate::cpu::{Clock, Wires};
use forge_state::{StateIo, Stateful};

/// The boards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// BF9093, with its name tables as they are wired.
    Wired,
    /// BF9097: a bit chooses the one name table.
    OneScreen,
    /// One of these two. An old header cannot say which, and some games for the first write 0 to
    /// the other's register, at `$8000`. Its game writes to `$9000`, so it is only there that this
    /// one has the register. Until then the name tables are the header's.
    Either,
    /// BF9096: two bits choose which 64 KiB of program there are, with the fixed bank too.
    Quattro,
    /// The same on an Aladdin cartridge, with those two bits the other way around.
    Aladdin,
}

/// One of these boards. It has nothing of its own to save: all that it changes is the banks.
#[derive(Clone, Copy, Debug)]
pub struct Camerica(Kind);

impl Camerica {
    /// The board of this cartridge, if it is one of these.
    pub fn of(cartridge: &Cartridge) -> Option<Self> {
        Some(Self(match (cartridge.mapper, cartridge.submapper) {
            (71, 1) => Kind::OneScreen,
            (71, _) if cartridge.is_nes2 => Kind::Wired,
            (71, _) => Kind::Either,
            (232, 1) => Kind::Aladdin,
            (232, _) => Kind::Quattro,
            _ => return None,
        }))
    }

    /// Whether a register for the name table is at this address.
    fn is_name_table(self, address: u16) -> bool {
        match self.0 {
            Kind::OneScreen => address < 0xa000,
            Kind::Either => (0x9000..0xa000).contains(&address),
            _ => false,
        }
    }
}

impl Mapper for Camerica {
    fn power_on(&mut self, memory: &mut Memory) {
        if self.0 == Kind::OneScreen {
            memory.name_banks = [0; 4];
        }
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        self.is_name_table(address).then_some(1)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        if self.is_name_table(address) {
            memory.name_banks = [data >> 4 & 1; 4];
            return;
        }
        let shown = memory.program_banks[0] / 0x4000;
        let bank = usize::from(data);
        match self.0 {
            Kind::Quattro | Kind::Aladdin if address < 0xc000 => {
                let outer = match self.0 {
                    Kind::Quattro => bank >> 1 & 0xc,
                    _ => bank >> 2 & 4 | bank & 8,
                };
                memory.map_program(0, 2, outer | shown & 3);
                memory.map_program(2, 2, outer | 3);
            }
            Kind::Quattro | Kind::Aladdin => memory.map_program(0, 2, shown & !3 | bank & 3),
            _ if address >= 0xc000 => memory.map_program(0, 2, bank),
            _ => {}
        }
    }
}

/// *Golden Five*'s board, mapper 104: five of Codemasters' games, and a menu in the first. Its
/// register for the game can lock itself. See <https://www.nesdev.org/wiki/PEGASUS_5_IN_1>.
#[derive(Clone, Copy, Debug)]
pub struct GoldenFive {
    game: u8,
    bank: u8,
    locked: bool,
}

impl GoldenFive {
    /// The board when it is turned on. The reset button does not change it.
    pub const NEW: Self = Self { game: 0, bank: 0, locked: false };

    fn update(self, memory: &mut Memory) {
        let game = usize::from(self.game) << 4;
        memory.map_program(0, 2, game | usize::from(self.bank));
        memory.map_program(2, 2, game | 0xf);
    }
}

impl Mapper for GoldenFive {
    fn power_on(&mut self, memory: &mut Memory) {
        self.update(memory);
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        if address >= 0xc000 {
            self.bank = data & 0xf;
        } else if !self.locked {
            (self.game, self.locked) = (data & 7, data & 8 != 0);
        }
        self.update(memory);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
        if self.game > 7 || self.bank > 0xf {
            io.fail("Golden Five has a bank that it does not have");
        }
    }
}

forge_state::state_fields!(GoldenFive { game, bank, locked });

#[cfg(test)]
mod tests {
    use super::super::tests::{cartridge, programs, wires};
    use super::super::{Banked, VERTICAL};
    use super::*;
    use crate::board::Board;

    fn board(mapper: u16, submapper: u8, is_nes2: bool) -> Banked<Camerica> {
        let c = Cartridge { mapper, submapper, is_nes2, ..cartridge(32, 0) };
        Banked::new(&c, Camerica::of(&c).unwrap()).unwrap()
    }

    #[test]
    fn mapper_71_has_its_register_in_the_upper_half_and_the_last_bank_stays() {
        let mut board = board(71, 0, true);
        assert_eq!(programs(&mut board), [0, 1, 30, 31]);
        for (address, seen) in [(0xc000, 10), (0xbfff, 10), (0xffff, 14)] {
            board.write(&mut wires(), address, if address == 0xffff { 7 } else { 5 });
            assert_eq!(programs(&mut board), [seen, seen + 1, 30, 31], "{address:x}");
        }
    }

    #[test]
    fn only_fire_hawks_board_chooses_its_name_table_and_an_old_header_leaves_it_open() {
        // At each address: what a write of 0, and then of a 1, there does to the name tables.
        for (submapper, is_nes2, address, low, high) in [
            (0, true, 0x9000, VERTICAL, VERTICAL),
            (1, true, 0x8000, [0; 4], [1; 4]),
            (1, true, 0x9fff, [0; 4], [1; 4]),
            (1, true, 0xa000, [0; 4], [0; 4]),
            (0, false, 0x8000, VERTICAL, VERTICAL),
            (0, false, 0x9000, [0; 4], [1; 4]),
        ] {
            let mut board = board(71, submapper, is_nes2);
            for (data, names) in [(0xef, low), (0x10, high)] {
                let seen = board.memory.name_banks;
                let ahead = board.before_write(0, address, data);
                board.write(&mut wires(), address, data);
                assert_eq!(board.memory.name_banks, names, "{submapper}, {address:x}");
                assert!(ahead == Some(1) || seen == names);
                assert_eq!(programs(&mut board), [0, 1, 30, 31]);
            }
        }
    }

    #[test]
    fn mapper_232_has_four_parts_and_submapper_1_has_their_bits_the_other_way_around() {
        for (submapper, part) in [(0, 8), (1, 16)] {
            let mut board = board(232, submapper, true);
            assert_eq!(programs(&mut board), [0, 1, 30, 31]);
            board.write(&mut wires(), 0xc000, 0xfe);
            assert_eq!(programs(&mut board), [4, 5, 30, 31]);
            board.write(&mut wires(), 0xbfff, 0xef);
            let shown = [part + 4, part + 5, part + 6, part + 7];
            assert_eq!(programs(&mut board), shown, "with bit 3, bank 2 stays");
            board.write(&mut wires(), 0xffff, 1);
            assert_eq!(programs(&mut board), [part + 2, part + 3, part + 6, part + 7]);
            board.write(&mut wires(), 0x8000, 0x18);
            assert_eq!(programs(&mut board), [26, 27, 30, 31]);
        }
    }

    #[test]
    fn golden_fives_register_for_the_game_can_lock_itself_until_the_console_is_turned_off() {
        let mut board = Banked::new(&cartridge(160, 0), GoldenFive::NEW).unwrap();
        assert_eq!(programs(&mut board), [0, 1, 30, 31]);
        for (address, data, program) in [
            (0xbfff, 0xf1, [32, 33, 62, 63]),
            (0xc000, 0xf2, [36, 37, 62, 63]),
            (0x8000, 0x0c, [132, 133, 158, 159]),
            (0x8000, 0x01, [132, 133, 158, 159]),
            (0xffff, 0x03, [134, 135, 158, 159]),
        ] {
            board.write(&mut wires(), address, data);
            assert_eq!(programs(&mut board), program, "{address:x}, {data:x}");
        }
        board.reset();
        assert_eq!(programs(&mut board), [134, 135, 158, 159]);
    }
}
