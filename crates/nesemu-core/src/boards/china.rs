//! Boards of games from China and Taiwan, most of which have memory with a battery: mappers 177,
//! 178, 227, 241, 242 and 246. Mappers 163 and 164 are in `nanjing.rs`, and 240 in `latches.rs`.
//!
//! Ported from Nestopia's `NstBoardHenggedianzi`, `NstBoardWaixingSgzlz`,
//! `NstBoardBmc1200in1`, `NstBoardTxcMxmdhtwo`, `NstBoardWaixingZs` and
//! `NstBoardCnePsb` (`ATTRIBUTION.md`). **Most differ from the base:** they are as on the pages of
//! these mappers on <https://www.nesdev.org/wiki/>, which `docs/hw/differences.md` links to.

use super::{HORIZONTAL, Mapper, Memory, VERTICAL};
use crate::cpu::{Clock, Wires};
use forge_state::{StateIo, Stateful};

/// Which way the two name tables are put: one above the other, or side by side.
fn stacked(yes: bool) -> super::Names {
    if yes { HORIZONTAL } else { VERTICAL }
}

/// Shows 8 KiB of the memory with a battery.
fn show_work(memory: &mut Memory, bank: usize) {
    if !memory.work.is_empty() {
        memory.work_bank = (bank * 0x2000) & (memory.work.len() - 1);
    }
}

/// The boards with a latch and nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Hengge Dianzi's: what is written is latched.
    M177,
    /// The same without a bit for the name tables, which are wired, and without banks of memory.
    M241,
    /// The address is latched, as on cartridges with many games. Those have UNROM's modes too, and
    /// a game with a battery does not.
    M227,
    /// The same with half as much program, and one bit at another place.
    M242,
}

/// Mappers 177, 227, 241 and 242. They have nothing of their own to save: all that changes is the
/// banks. The speech chip that some of their cartridges have is not here, nor are the solder pads
/// and the protected memory for patterns on cartridges with many games.
#[derive(Clone, Copy, Debug)]
pub struct Latched(Kind);

impl Latched {
    /// The board of this mapper, if it is one of these.
    pub fn of(mapper: u16, submapper: u8) -> Option<Self> {
        Some(Self(match (mapper, submapper) {
            (177, 0) => Kind::M177,
            (227, 0) => Kind::M227,
            (241, _) => Kind::M241,
            (242, _) => Kind::M242,
            _ => return None,
        }))
    }

    fn set_address(self, memory: &mut Memory, address: u16) {
        let at = usize::from(address);
        let highest = if self.0 == Kind::M227 { at >> 3 & 0x20 } else { 0 };
        let bank = highest | at >> 2 & 0x1f;
        if at & 1 != 0 {
            memory.map_program(0, 4, bank >> 1);
        } else {
            memory.map_program(0, 2, bank);
            memory.map_program(2, 2, bank);
        }
        if at & 0x80 == 0 && !memory.battery {
            let last = if at & 0x200 != 0 { 7 } else { 0 };
            memory.map_program(2, 2, bank & !7 | last);
        }
        memory.name_banks = stacked(at & 2 != 0);
    }
}

impl Mapper for Latched {
    fn power_on(&mut self, memory: &mut Memory) {
        match self.0 {
            Kind::M241 => memory.map_program(0, 4, 0),
            Kind::M177 => {
                memory.start_side_by_side();
                memory.map_program(0, 4, 0);
            }
            Kind::M227 | Kind::M242 => self.set_address(memory, 0x8000),
        }
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        (self.0 != Kind::M241).then_some(1)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        let bank = usize::from(data);
        match self.0 {
            Kind::M241 => memory.map_program(0, 4, bank),
            Kind::M177 => {
                memory.map_program(0, 4, bank & 0x1f);
                memory.name_banks = stacked(data & 0x20 != 0);
                show_work(memory, bank >> 6);
            }
            Kind::M227 | Kind::M242 => self.set_address(memory, address),
        }
    }
    fn reset(&mut self, memory: &mut Memory) {
        // A cartridge with many games goes back to its menu.
        if matches!(self.0, Kind::M227 | Kind::M242) {
            self.set_address(memory, 0x8000);
        }
    }
}

/// Mapper 178, as on Waixing's FS305. It has the base's one mode, and three more. Submapper 1 has
/// a sensor, which is not here: it never sees anything, and so never interrupts. See
/// <https://www.nesdev.org/wiki/INES_Mapper_178>.
#[derive(Clone, Copy, Debug)]
pub struct Fs305 {
    mode: u8,
    low: u8,
    high: u8,
}

impl Fs305 {
    /// The board when it is turned on.
    pub const NEW: Self = Self { mode: 0, low: 0, high: 0 };

    fn update(self, memory: &mut Memory) {
        let bank = usize::from(self.high) << 3 | usize::from(self.low);
        let [first, second] = match self.mode >> 1 {
            0 => [bank & !1, bank | 1],
            1 => [bank, bank | 7],
            2 => [bank, bank],
            _ => [bank, bank | 6],
        };
        memory.map_program(0, 2, first);
        memory.map_program(2, 2, second);
        memory.name_banks = stacked(self.mode & 1 != 0);
    }
}

impl Mapper for Fs305 {
    fn power_on(&mut self, memory: &mut Memory) {
        self.update(memory);
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, _: &mut Memory, _: &mut Wires, _: u16, _: u8) {}
    fn before_write_low(&self, address: u16) -> Option<Clock> {
        (address == 0x4800).then_some(1)
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        match address {
            0x4800 => self.mode = data & 7,
            0x4801 => self.low = data & 7,
            0x4802 => self.high = data,
            0x4803 => return show_work(memory, data.into()),
            _ => return memory.write_work(address, data),
        }
        self.update(memory);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
        if self.mode > 7 || self.low > 7 {
            io.fail("mapper 178 has bits that it does not have");
        }
    }
}

forge_state::state_fields!(Fs305 { mode, low, high });

/// C&E's G0151-1, mapper 246, which has *Fengshenbang* only. Reads of some of the last bytes of
/// the program, where the vectors are, have the bank's fifth bit set. Its memory is at
/// `$6800-$6FFF`. The base has neither. See <https://www.nesdev.org/wiki/INES_Mapper_246>.
#[derive(Clone, Copy, Debug)]
pub struct G0151 {
    /// The bank at `$E000`.
    last: u8,
}

impl G0151 {
    /// The board when it is turned on.
    pub const NEW: Self = Self { last: 0xff };

    /// Where in its memory an address is.
    fn work_at(address: u16) -> Option<usize> {
        (0x6800..0x7000).contains(&address).then_some(usize::from(address & 0x7ff))
    }

    /// Whether a read here has the other bank.
    fn is_other(address: u16) -> bool {
        address & 0xffe4 == 0xffe4
    }
}

impl Mapper for G0151 {
    const READS: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        memory.work = vec![0; 0x800].into();
        memory.map_program(3, 1, self.last.into());
    }
    #[inline(always)]
    fn program_read(&mut self, memory: &mut Memory, address: u16) {
        if Self::is_other(address) {
            memory.map_program(3, 1, (self.last | 0x10).into());
        }
    }
    #[inline(always)]
    fn program_was_read(&mut self, memory: &mut Memory, address: u16, _data: u8) {
        if Self::is_other(address) {
            memory.map_program(3, 1, self.last.into());
        }
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, _: &mut Memory, _: &mut Wires, _: u16, _: u8) {}
    fn read(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16) -> Option<u8> {
        Some(memory.work[Self::work_at(address)?])
    }
    fn before_write_low(&self, address: u16) -> Option<Clock> {
        (address & 0xffe4 == 0x6004).then_some(0)
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        let slot = usize::from(address & 3);
        match address & 0xffe4 {
            0x6000 => {
                memory.map_program(slot, 1, data.into());
                if slot == 3 {
                    self.last = data;
                }
            }
            0x6004 => memory.map_patterns(2 * slot, 2, data.into()),
            _ => {
                if let Some(at) = Self::work_at(address) {
                    memory.work[at] = data;
                }
            }
        }
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
    }
}

forge_state::state_fields!(G0151 { last });

#[cfg(test)]
mod tests {
    use super::super::Banked;
    use super::super::tests::{cartridge, programs, wires};
    use super::*;
    use crate::board::{Board, Cartridge};

    #[test]
    fn mappers_177_and_241_latch_what_is_written() {
        for (mapper, names, work) in [(177, HORIZONTAL, 0x4000), (241, VERTICAL, 0)] {
            let c = Cartridge { work: 0x8000, ..cartridge(64, 0) };
            let mut board = Banked::new(&c, Latched::of(mapper, 0).unwrap()).unwrap();
            assert_eq!(programs(&mut board), [0, 1, 2, 3]);
            board.write(&mut wires(), 0xffff, 0xa3);
            assert_eq!(programs(&mut board), [12, 13, 14, 15]);
            assert_eq!((board.memory.name_banks, board.memory.work_bank), (names, work));
        }
        assert!(Latched::of(177, 1).is_none(), "it has other memory for patterns");
    }

    #[test]
    fn mappers_227_and_242_latch_the_address_and_only_those_without_a_battery_have_unroms_modes() {
        for (address, program, unrom, names) in [
            (0x8081, [0, 1, 2, 3], None, VERTICAL),
            (0x80f7, [56, 57, 58, 59], None, HORIZONTAL),
            (0x80f4, [58, 59, 58, 59], None, VERTICAL),
            (0x8074, [58, 59, 58, 59], Some([58, 59, 48, 49]), VERTICAL),
            (0x8276, [58, 59, 58, 59], Some([58, 59, 62, 63]), HORIZONTAL),
        ] {
            for (mapper, battery) in [(227, true), (227, false), (242, true), (242, false)] {
                let c = Cartridge { battery, ..cartridge(128, 0) };
                let mut board = Banked::new(&c, Latched::of(mapper, 0).unwrap()).unwrap();
                assert_eq!(programs(&mut board), [0, 1, 0, 1]);
                board.write(&mut wires(), address, 0);
                let expected = if battery { program } else { unrom.unwrap_or(program) };
                assert_eq!(programs(&mut board), expected, "{mapper}, {address:x}");
                assert_eq!(board.memory.name_banks, names);
                board.write(&mut wires(), 0x8181, 0);
                let first = if mapper == 227 { 64 } else { 0 };
                assert_eq!(programs(&mut board)[0], first);
                board.reset();
                assert_eq!(programs(&mut board), [0, 1, 0, 1]);
            }
        }
    }

    #[test]
    fn mapper_178_has_four_modes_and_banks_of_memory() {
        let c = Cartridge { work: 0x8000, ..cartridge(64, 0) };
        let mut board = Banked::new(&c, Fs305::NEW).unwrap();
        assert_eq!(programs(&mut board), [0, 1, 2, 3]);
        board.write(&mut wires(), 0x4802, 2);
        board.write(&mut wires(), 0x4801, 0xfb);
        for (mode, program) in [
            (0, [36, 37, 38, 39]),
            (2, [38, 39, 46, 47]),
            (4, [38, 39, 38, 39]),
            (6, [38, 39, 46, 47]),
        ] {
            assert_eq!(board.before_write(0, 0x4800, mode), Some(1));
            board.write(&mut wires(), 0x4800, mode | 0xf8);
            assert_eq!((programs(&mut board), board.memory.name_banks), (program, VERTICAL));
        }
        board.write(&mut wires(), 0x4801, 2);
        assert_eq!(programs(&mut board), [36, 37, 44, 45], "the last mode takes the lowest bit");
        board.write(&mut wires(), 0x4800, 1);
        assert_eq!(board.memory.name_banks, HORIZONTAL);
        board.write(&mut wires(), 0x4803, 6);
        board.write(&mut wires(), 0x6000, 9);
        assert_eq!(board.memory.work[0x4000], 9);
    }

    #[test]
    fn mapper_246_has_2_kib_of_memory_and_reads_its_vectors_from_another_bank() {
        let mut board = Banked::new(&cartridge(64, 256), G0151::NEW).unwrap();
        assert_eq!(programs(&mut board)[3], 63);
        for i in 0..8 {
            let ahead = (i >= 4).then_some(0);
            assert_eq!(board.before_write(0, 0x6018 + i, 0), ahead);
            board.write(&mut wires(), 0x6018 + i, 0x20 + i as u8);
            board.write(&mut wires(), 0x6020 + i, 0);
        }
        assert_eq!(programs(&mut board), [32, 33, 34, 35]);
        for (address, bank) in [(0xfffc, 51), (0xffe7, 51), (0xfff3, 35), (0xffdc, 35)] {
            assert_eq!(board.program(address), bank, "{address:x}");
            assert_eq!(board.program(0xe000), 35);
        }
        let seen = [0, 1, 2, 3, 4, 5, 6, 7].map(|i| board.pattern(i * 0x400));
        assert_eq!(seen, [72, 73, 74, 75, 76, 77, 78, 79]);
        for (address, read) in
            [(0x6800, Some(7)), (0x6fff, Some(7)), (0x67ff, None), (0x7000, None)]
        {
            board.write(&mut wires(), address, 7);
            assert_eq!(board.read(&mut wires(), address), read);
        }
        assert_eq!(board.battery().map(<[u8]>::len), Some(0x800));
    }
}
