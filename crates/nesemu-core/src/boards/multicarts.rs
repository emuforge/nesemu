//! Cartridges with a menu and many games, whose one or two registers choose the game and then its
//! banks: mappers 41, 46, 212, 228 and 234.
//!
//! Ported from Nestopia's `NstBoardCaltron`, `NstBoardRumbleStation`, `NstBoardAe` and
//! `NstBoardAveD1012` (`ATTRIBUTION.md`). Where they differ, they are as in the hardware documentation that each
//! type names.

use super::{HORIZONTAL, Mapper, Memory, VERTICAL};
use crate::cpu::{Clock, Wires};
use forge_state::{StateIo, Stateful};

/// The boards that have two registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Caltron,
    RumbleStation,
}

/// A board with a register that chooses the game and one for its banks. Both are 0 after a reset.
///
/// On Caltron's, the base has another bit for the name tables, and shows a new part of the patterns
/// only after the game has written its own register: see
/// <https://www.nesdev.org/wiki/INES_Mapper_041>. Rumble Station's is Color Dreams' board with
/// another register: see <https://www.nesdev.org/wiki/INES_Mapper_046>.
#[derive(Clone, Copy, Debug)]
pub struct Multicart {
    game: u8,
    banks: u8,
    /// It never changes.
    kind: Kind,
}

impl Multicart {
    /// Caltron 6-in-1, mapper 41, when it is turned on.
    pub const CALTRON: Self = Self { game: 0, banks: 0, kind: Kind::Caltron };
    /// Rumble Station, mapper 46, when it is turned on.
    pub const RUMBLE_STATION: Self = Self { kind: Kind::RumbleStation, ..Self::CALTRON };

    /// Whether the register for the game is at this address.
    fn is_game(self, address: u16) -> bool {
        match self.kind {
            Kind::Caltron => (0x6000..0x6800).contains(&address),
            Kind::RumbleStation => address >= 0x6000,
        }
    }

    fn update(self, memory: &mut Memory) {
        let (game, banks) = (usize::from(self.game), usize::from(self.banks));
        match self.kind {
            Kind::Caltron => {
                memory.map_program(0, 4, game & 7);
                memory.map_patterns(0, 8, game >> 1 & 0xc | banks & 3);
                memory.name_banks = if game & 0x20 != 0 { HORIZONTAL } else { VERTICAL };
            }
            Kind::RumbleStation => {
                memory.map_program(0, 4, game << 1 & 0x1e | banks & 1);
                memory.map_patterns(0, 8, game >> 1 & 0x78 | banks >> 4 & 7);
            }
        }
    }
}

impl Mapper for Multicart {
    fn power_on(&mut self, memory: &mut Memory) {
        self.update(memory);
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        (self.kind != Kind::Caltron || self.game & 4 != 0).then_some(0)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        if self.kind != Kind::Caltron || self.game & 4 != 0 {
            self.banks = memory.conflict(address, data);
            self.update(memory);
        }
    }
    fn before_write_low(&self, address: u16) -> Option<Clock> {
        self.is_game(address).then_some(if self.kind == Kind::Caltron { 1 } else { 0 })
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        if !self.is_game(address) {
            return memory.write_work(address, data);
        }
        // Caltron's takes the address, and not what is written.
        self.game = if self.kind == Kind::Caltron { address as u8 } else { data };
        self.update(memory);
    }
    fn reset(&mut self, memory: &mut Memory) {
        (self.game, self.banks) = (0, 0);
        self.update(memory);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
    }
}

forge_state::state_fields!(Multicart { game, banks });

/// Mapper 212: one register, of address bits. Cartridges have solder pads that choose a menu, and
/// what they are is not known: here they are 0. The base cannot read them, nor the bit beside
/// them. See <https://www.nesdev.org/wiki/INES_Mapper_212>.
#[derive(Clone, Copy, Debug)]
pub struct SuperHik;

impl SuperHik {
    fn set(memory: &mut Memory, address: u16) {
        let bank = usize::from(address & 7);
        if address & 0x4000 != 0 {
            memory.map_program(0, 4, bank >> 1);
        } else {
            memory.map_program(0, 2, bank);
            memory.map_program(2, 2, bank);
        }
        memory.map_patterns(0, 8, bank);
        memory.name_banks = if address & 8 != 0 { HORIZONTAL } else { VERTICAL };
    }
}

impl Mapper for SuperHik {
    fn power_on(&mut self, memory: &mut Memory) {
        Self::set(memory, 0xffff);
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        Some(1)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, _data: u8) {
        Self::set(memory, address);
    }
    fn read(&mut self, _: &mut Memory, wires: &mut Wires, address: u16) -> Option<u8> {
        let bit = if address & 0x10 == 0 { 0x80 } else { 0 };
        (address >= 0x6000).then_some(wires.bus & 0x70 | bit)
    }
    fn write_low(&mut self, _: &mut Memory, _: &mut Wires, _: u16, _: u8) {}
    fn reset(&mut self, memory: &mut Memory) {
        Self::set(memory, 0xffff);
    }
}

/// Action 52 and Cheetahmen II, mapper 228: one register, of address bits and two bits of what is
/// written. It starts as if 0 was written to `$8000`, and after a reset too.
///
/// Its ROMs are 0, 1 and 3. There is no ROM 2, and no game chooses it: what it then shows is the
/// base's choice. When 16 KiB of program are there twice, the base shows another bank.
/// See <https://www.nesdev.org/wiki/INES_Mapper_228>.
#[derive(Clone, Copy, Debug)]
pub struct Action52;

impl Action52 {
    fn set(memory: &mut Memory, address: u16, data: u8) {
        let address = usize::from(address);
        // In the file, ROM 3 comes right after ROM 1.
        let rom = [0, 1, 0, 2][address >> 11 & 3];
        let bank = rom << 5 | address >> 6 & 0x1f;
        if address & 0x20 != 0 {
            memory.map_program(0, 2, bank);
            memory.map_program(2, 2, bank);
        } else {
            memory.map_program(0, 4, bank >> 1);
        }
        memory.map_patterns(0, 8, address << 2 & 0x3c | usize::from(data & 3));
        memory.name_banks = if address & 0x2000 != 0 { HORIZONTAL } else { VERTICAL };
    }
}

impl Mapper for Action52 {
    fn power_on(&mut self, memory: &mut Memory) {
        Self::set(memory, 0x8000, 0);
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        Some(1)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        Self::set(memory, address, data);
    }
    fn reset(&mut self, memory: &mut Memory) {
        Self::set(memory, 0x8000, 0);
    }
}

/// D-1012, the board of the Maxi 15 cartridges, mapper 234. What the program reads at its registers
/// is what they get, and a write there has a bus conflict, so that it does the same. Once a game is
/// chosen, the first register stays as it is until a reset.
///
/// The base does not have the bit for the third and the fourth ROM, nor bus conflicts. A bit that
/// turns those two ROMs off is not here. See <https://www.nesdev.org/wiki/INES_Mapper_234>.
#[derive(Clone, Copy, Debug)]
pub struct D1012 {
    game: u8,
    banks: u8,
}

impl D1012 {
    /// The board when it is turned on.
    pub const NEW: Self = Self { game: 0, banks: 0 };

    fn update(self, memory: &mut Memory) {
        let (game, banks) = (usize::from(self.game), usize::from(self.banks));
        let roms = game >> 5 & 1;
        // A game's board is like CNROM, or like NINA-003 with twice as much.
        let (program, patterns) = if game & 0x40 == 0 {
            (game & 0xf, game << 2 & 0x3c | banks >> 4 & 3)
        } else {
            (game & 0xe | banks & 1, game << 2 & 0x38 | banks >> 4 & 7)
        };
        memory.map_program(0, 4, roms << 4 | program);
        memory.map_patterns(0, 8, roms << 6 | patterns);
        memory.name_banks = if game & 0x80 != 0 { HORIZONTAL } else { VERTICAL };
    }
}

impl Mapper for D1012 {
    const READS: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        self.update(memory);
    }
    fn before_read(&self, address: u16) -> Option<Clock> {
        match address {
            0xff80..0xffa0 if self.game & 0x3f == 0 => Some(1),
            0xffe8..0xfff8 => Some(0),
            _ => None,
        }
    }
    #[inline(always)]
    fn program_was_read(&mut self, memory: &mut Memory, address: u16, data: u8) {
        if self.before_read(address).is_some() {
            *(if address < 0xffa0 { &mut self.game } else { &mut self.banks }) = data;
            self.update(memory);
        }
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        self.before_read(address)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        self.program_was_read(memory, address, memory.conflict(address, data));
    }
    fn reset(&mut self, memory: &mut Memory) {
        *self = Self::NEW;
        self.update(memory);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
    }
}

forge_state::state_fields!(D1012 { game, banks });

#[cfg(test)]
mod tests {
    use super::super::Banked;
    use super::super::tests::{cartridge, programs, wires};
    use super::*;
    use crate::board::Board;

    #[test]
    fn caltrons_addresses_choose_a_game_and_the_last_four_can_change_their_patterns() {
        let mut board = Banked::new(&cartridge(32, 128), Multicart::CALTRON).unwrap();
        board.memory.program.fill(0xff);
        for (address, data, program, patterns, names) in [
            (0x6002, 0xff, 2, 0, VERTICAL),
            (0x8000, 0x01, 2, 0, VERTICAL),
            (0x6035, 0x00, 5, 8 * 8, HORIZONTAL),
            (0xffff, 0x32, 5, 10 * 8, HORIZONTAL),
            (0x600c, 0x00, 4, 6 * 8, VERTICAL),
            (0x6800, 0x00, 4, 6 * 8, VERTICAL),
        ] {
            board.write(&mut wires(), address, data);
            let banks = board.memory.program_banks;
            assert_eq!(banks, [0, 1, 2, 3].map(|i| (4 * program + i) * 0x2000), "{address:x}");
            assert_eq!((board.pattern(0), board.memory.name_banks), (patterns, names));
        }
        board.memory.program[0x1_0000 * 2] = 1;
        board.write(&mut wires(), 0x8000, 3);
        assert_eq!(board.pattern(0), 5 * 8, "the program answers too");
        board.reset();
        assert_eq!((board.memory.program_banks[0], board.pattern(0)), (0, 0));
    }

    #[test]
    fn rumble_station_has_a_color_dreams_board_for_each_game() {
        let mut board = Banked::new(&cartridge(128, 128), Multicart::RUMBLE_STATION).unwrap();
        assert_eq!(programs(&mut board), [0, 1, 2, 3]);
        board.write(&mut wires(), 0x7fff, 0x1a);
        assert_eq!((programs(&mut board), board.pattern(0)), ([80, 81, 82, 83], 64));
        board.memory.program.fill(0xff);
        board.write(&mut wires(), 0x8000, 0x51);
        assert_eq!((board.memory.program_banks[0], board.pattern(0)), (84 * 0x2000, 13 * 8));
        board.reset();
        assert_eq!((board.memory.program_banks[0], board.pattern(0)), (0, 0));
    }

    #[test]
    fn action_52_takes_its_banks_from_the_address_and_its_third_rom_is_number_3() {
        let mut board = Banked::new(&cartridge(192, 64), Action52).unwrap();
        assert_eq!(programs(&mut board), [0, 1, 2, 3]);
        for (address, data, program, patterns, names) in [
            (0x80c1, 0xfc, [4, 5, 6, 7], 32, VERTICAL),
            (0xa0e0, 0x01, [6, 7, 6, 7], 8, HORIZONTAL),
            (0x8840, 0x00, [64, 65, 66, 67], 0, VERTICAL),
            (0x9fe0, 0x03, [190, 191, 190, 191], 24, VERTICAL),
        ] {
            assert_eq!(board.before_write(0, address, data), Some(1));
            board.write(&mut wires(), address, data);
            assert_eq!(programs(&mut board), program, "{address:x}");
            assert_eq!((board.pattern(0), board.memory.name_banks), (patterns, names));
        }
        board.reset();
        assert_eq!((programs(&mut board), board.pattern(0)), ([0, 1, 2, 3], 0));
    }

    #[test]
    fn maxi_15_takes_what_is_read_and_keeps_its_game_until_a_reset() {
        let mut board = Banked::new(&cartridge(128, 512), D1012::NEW).unwrap();
        let mut read = |address: u16, data: u8| {
            let at = board.memory.program_banks[3] + usize::from(address & 0x1fff);
            let before = std::mem::replace(&mut board.memory.program[at], data);
            let ahead = board.before_read(address);
            assert_eq!(board.program(address), data, "what was there, and not the new bank's");
            board.memory.program[at] = before;
            let memory = &board.memory;
            let banks = (memory.program_banks[0] / 0x8000, memory.pattern_banks[0] / 0x2000);
            (ahead, banks, memory.name_banks)
        };
        let (h, v) = (HORIZONTAL, VERTICAL);
        assert_eq!(read(0xff7f, 0x85), (None, (0, 0), v));
        assert_eq!(read(0xffa0, 0x85), (None, (0, 0), v));
        assert_eq!(read(0xfff7, 0x71), (Some(0), (0, 3), v), "like CNROM");
        assert_eq!(read(0xffe8, 0x00), (Some(0), (0, 0), v));
        assert_eq!(read(0xff80, 0xc0), (Some(1), (0, 0), h), "no game is chosen yet");
        assert_eq!(read(0xff9f, 0x4b), (Some(1), (10, 40), v), "like NINA-003");
        assert_eq!(read(0xff9f, 0x85), (None, (10, 40), v), "it cannot change");
        assert_eq!(read(0xffe8, 0x71), (Some(0), (11, 47), v));
        board.reset();
        assert_eq!((board.memory.program_banks[0], board.memory.pattern_banks[0]), (0, 0));
        let at = 0x7f80;
        board.memory.program[at] = 0x25;
        assert_eq!(board.before_write(0, 0xff80, 0xff), Some(1));
        board.write(&mut wires(), 0xff80, 0xff);
        let banks = board.memory.program_banks;
        assert_eq!(banks[0] / 0x8000, 5 + 16, "the program answers a write too");
    }

    #[test]
    fn mapper_212_has_one_bank_for_all_in_its_address_and_a_bit_that_can_be_read() {
        let mut board = Banked::new(&cartridge(16, 64), SuperHik).unwrap();
        assert_eq!((programs(&mut board), board.pattern(0)), ([12, 13, 14, 15], 56));
        for (address, program, patterns, names) in
            [(0xbff5, [10, 11, 10, 11], 40, VERTICAL), (0xc00d, [8, 9, 10, 11], 40, HORIZONTAL)]
        {
            assert_eq!(board.before_write(0, address, 0), Some(1));
            board.write(&mut wires(), address, 0);
            assert_eq!((programs(&mut board), board.pattern(0)), (program, patterns));
            assert_eq!(board.memory.name_banks, names);
        }
        let mut on = wires();
        on.bus = 0x6f;
        let reads = [0x6000, 0x7fef, 0x6010, 0x5fff].map(|at| board.read(&mut on, at));
        assert_eq!(reads, [Some(0xe0), Some(0xe0), Some(0x60), None]);
        board.reset();
        assert_eq!(programs(&mut board), [12, 13, 14, 15]);
    }
}
