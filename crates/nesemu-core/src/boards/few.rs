//! Boards that only a few cartridges have, and that the base does not have: mappers 290, 299, 533,
//! 553 and 558. They are written from the hardware documentation that each one names.

use super::{HORIZONTAL, Mapper, Memory, VERTICAL};
use crate::board::Cartridge;
use crate::cpu::{Clock, Wires};
use forge_state::{StateIo, Stateful};

/// The boards that only latch a few bits, and save nothing of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Asder 20-in-1. It takes its bits from the address: see
    /// <https://www.nesdev.org/wiki/NES_2.0_Mapper_290>. Which 16 KiB are at `$C000` is not
    /// written there, and here they are the same as at `$8000`.
    Asder,
    /// TXC's MGC-023: see <https://www.nesdev.org/wiki/NES_2.0_Mapper_299>.
    Mgc023,
    /// Sachen's 3014: see [`sachen_3014`].
    Sachen3014,
}

/// One of these boards. Both multicarts start as if 0 was written: what they do is not known.
#[derive(Clone, Copy, Debug)]
pub struct Few(Kind);

impl Few {
    /// Mapper 290.
    pub const ASDER: Self = Self(Kind::Asder);
    /// Mapper 299.
    pub const MGC023: Self = Self(Kind::Mgc023);
    /// Mapper 533, with the cartridge of [`sachen_3014`].
    pub const SACHEN_3014: Self = Self(Kind::Sachen3014);

    fn set(self, memory: &mut Memory, address: u16, data: u8) {
        let (at, bank) = (usize::from(address), usize::from(data));
        match self.0 {
            Kind::Asder => {
                let program = at >> 11 & 0xf;
                if address & 0x80 != 0 {
                    let half = program << 1 | at >> 6 & 1;
                    memory.map_program(0, 2, half);
                    memory.map_program(2, 2, half);
                } else {
                    memory.map_program(0, 4, program);
                }
                memory.map_patterns(0, 8, at >> 5 & 0x18 | at & 7);
                memory.name_banks = if address & 0x400 != 0 { HORIZONTAL } else { VERTICAL };
            }
            Kind::Mgc023 => {
                memory.map_program(0, 4, bank >> 4 & 3);
                memory.map_patterns(0, 8, bank >> 2 & 0xc | bank & 3);
                memory.name_banks = if data & 0x80 != 0 { VERTICAL } else { HORIZONTAL };
            }
            Kind::Sachen3014 => {
                memory.map_patterns(0, 8, bank >> 4 & 1);
                memory.map_program(0, 4, 0);
                memory.map_program(3, 1, 4 + (bank >> 4));
            }
        }
    }
}

impl Mapper for Few {
    fn power_on(&mut self, memory: &mut Memory) {
        self.set(memory, 0x8000, 0);
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        Some(if self.0 == Kind::Sachen3014 { 0 } else { 1 })
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        let data = if self.0 == Kind::Sachen3014 { memory.conflict(address, data) } else { data };
        self.set(memory, address, data);
    }
    fn reset(&mut self, memory: &mut Memory) {
        self.set(memory, 0x8000, 0);
    }
}

/// Mapper 533, Sachen's 3014: 32 KiB of program, where four bits of what was written last are read
/// in the low bits of `$E000-$EFFF`. So the last 8 KiB are there once more for each of the 16
/// values. Which bit is read where follows from a diagram, and the program wins or loses against
/// the latch on hardware: here it always loses. See
/// <https://www.nesdev.org/wiki/NES_2.0_Mapper_533>. `None` is for any other size.
pub fn sachen_3014(c: Cartridge) -> Option<Cartridge> {
    let mut program = c.program.clone();
    if program.len() != 0x8000 {
        return None;
    }
    for latch in 0..16 {
        let mut bank = c.program[0x6000..].to_vec();
        bank[..0x1000].iter_mut().for_each(|byte| *byte = *byte & 0xf0 | latch);
        program.extend(bank);
    }
    Some(Cartridge { program, ..c })
}

/// Mapper 553, Sachen's 3013: NROM with 16 KiB at `$C000`, and `$3A` in all of `$8000-$BFFF`.
/// See <https://www.nesdev.org/wiki/NES_2.0_Mapper_553>. `None` is for any other size.
pub fn sachen_3013(c: Cartridge) -> Option<Cartridge> {
    let program = [vec![0x3a; 0x4000], c.program].concat();
    (program.len() == 0x8000).then_some(Cartridge { program, ..c })
}

/// How large a 93C66 is.
const SERIAL: usize = 0x200;
/// A command without its data: a one, two bits of what to do, and nine bits of the address.
const COMMAND: u32 = 1 << 11;

/// A 93C66, a serial memory with three wires and 512 bytes. A command is taken bit by bit, as the
/// clock rises while the memory is selected. Writing takes no time here.
#[derive(Clone, Copy, Debug)]
struct Microwire {
    clock: bool,
    /// The bits that came, from the first one that is set.
    command: u32,
    /// How many bits of data were read, from 1 on, or 0 when none are.
    read: u8,
    output: bool,
    writable: bool,
}

impl Microwire {
    const NEW: Self = Self { clock: false, command: 0, read: 0, output: true, writable: false };

    fn set(&mut self, bytes: &mut [u8], selected: bool, clock: bool, data: bool) {
        let rises = clock && !self.clock;
        self.clock = clock;
        if !selected {
            (self.command, self.read, self.output) = (0, 0, true);
        } else if rises && self.read != 0 {
            let at = self.command as usize & (SERIAL - 1);
            self.output = bytes[at] << (self.read - 1) & 0x80 != 0;
            self.read += 1;
            if self.read > 8 {
                // It goes on with the next byte.
                let next = (at + 1) as u32 & (SERIAL as u32 - 1);
                (self.command, self.read) = (COMMAND | next, 1);
            }
        } else if rises && (self.command != 0 || data) {
            self.command = self.command << 1 | u32::from(data);
            self.run(bytes);
        }
    }

    fn run(&mut self, bytes: &mut [u8]) {
        let whole = self.command >= COMMAND << 8;
        if self.command < COMMAND || (self.command >= COMMAND << 1 && !whole) {
            return;
        }
        let (command, data) =
            if whole { (self.command >> 8, self.command as u8) } else { (self.command, 0xff) };
        let at = command as usize & (SERIAL - 1);
        let done = match (command >> 9 & 3, at >> 7, whole) {
            // A bit that is 0 comes before the first byte.
            (2, _, _) => {
                (self.read, self.output) = (1, false);
                return;
            }
            (1, _, false) | (0, 1, false) => return,
            (1 | 3, _, _) => at..at + 1,
            (0, 1 | 2, _) => 0..SERIAL,
            (_, way, _) => {
                self.writable = way == 3;
                0..0
            }
        };
        if self.writable {
            bytes[done].fill(data);
        }
        self.command = 0;
    }
}

forge_state::state_fields!(Microwire { clock, command, read, output, writable });

/// Mapper 558, the board YC-03-09: 32 KiB of program at a time, and either 8 KiB of memory or a
/// 93C66. The header's size of the memory says which. See
/// <https://www.nesdev.org/wiki/NES_2.0_Mapper_558>.
#[derive(Clone, Copy, Debug)]
pub struct Yc0309 {
    /// What was written to `$5000` and `$5100`, and the last one to `$5300`.
    banks: [u8; 2],
    mode: u8,
    serial: Microwire,
    /// It never changes.
    has_serial: bool,
}

impl Yc0309 {
    /// The board in this cartridge, when it is turned on.
    pub fn new(c: &Cartridge) -> Self {
        let has_serial = c.work == SERIAL;
        Self { banks: [0; 2], mode: 0, serial: Microwire::NEW, has_serial }
    }

    fn update(self, memory: &mut Memory) {
        let [low, high] = self.banks.map(usize::from);
        let low = if self.mode & 4 == 0 { low | 3 } else { low };
        memory.map_program(0, 4, (high & 3) << 4 | low & 0xf);
    }
}

impl Mapper for Yc0309 {
    fn power_on(&mut self, memory: &mut Memory) {
        self.update(memory);
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, _: &mut Memory, _: &mut Wires, _: u16, _: u8) {}
    fn read(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16) -> Option<u8> {
        match address {
            // The other bits are not described.
            0x5500..0x5600 if self.has_serial => Some(u8::from(self.serial.output) << 2),
            0x6000.. if self.has_serial => None,
            _ => memory.read_work(address),
        }
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        // Two of the lines are the other way around at first.
        let swapped =
            if self.mode & 1 == 0 { data & !3 | data >> 1 & 1 | data << 1 & 2 } else { data };
        match address & 0xff00 {
            0x5000 => self.banks[0] = swapped,
            0x5100 | 0x5500 => self.banks[1] = swapped,
            0x5200 if self.has_serial => {
                let [clock, bit, selected] = [1, 2, 4].map(|line| swapped & line != 0);
                self.serial.set(&mut memory.work[..SERIAL], selected, clock, bit);
            }
            0x5300 => self.mode = data,
            _ if !self.has_serial => return memory.write_work(address, data),
            _ => return,
        }
        self.update(memory);
    }
    fn reset(&mut self, memory: &mut Memory) {
        *self = Self { banks: [0; 2], mode: 0, serial: Microwire::NEW, ..*self };
        self.update(memory);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
        if self.serial.read > 8 || self.serial.command >= COMMAND << 8 {
            io.fail("a serial memory cannot be like this");
        }
    }
}

forge_state::state_fields!(Yc0309 { banks, mode, serial });

#[cfg(test)]
mod tests {
    use super::super::Banked;
    use super::super::tests::{cartridge, programs, wires};
    use super::*;
    use crate::board::Board;

    #[test]
    fn the_multicarts_take_their_banks_from_the_address_or_from_what_is_written() {
        let (h, v) = (HORIZONTAL, VERTICAL);
        for (kind, address, data, program, patterns, names) in [
            (Few::ASDER, 0x8000, 0xff, [0, 1, 2, 3], 0, v),
            (Few::ASDER, 0x9b05, 0x00, [12, 13, 14, 15], 29 * 8, v),
            (Few::ASDER, 0xfcc7, 0x00, [62, 63, 62, 63], 7 * 8, h),
            (Few::ASDER, 0x8880, 0x00, [4, 5, 4, 5], 0, v),
            (Few::MGC023, 0xffff, 0x23, [8, 9, 10, 11], 11 * 8, h),
            (Few::MGC023, 0x8000, 0xd2, [4, 5, 6, 7], 6 * 8, v),
        ] {
            let mut board = Banked::new(&cartridge(64, 256), kind).unwrap();
            assert_eq!(board.before_write(0, address, data), Some(1));
            board.write(&mut wires(), address, data);
            let got = (programs(&mut board), board.pattern(0), board.memory.name_banks);
            assert_eq!(got, (program, patterns as u8, names), "{address:x}, {data:x}");
            board.reset();
            assert_eq!((programs(&mut board), board.pattern(0)), ([0, 1, 2, 3], 0));
        }
    }

    #[test]
    fn sachens_3014_reads_what_was_written_in_the_low_bits_of_4_kib() {
        let mut c = cartridge(4, 16);
        c.program.fill(0xfc);
        c.program[0x4000] = 0x77;
        assert!(sachen_3014(cartridge(8, 16)).is_none());
        let mut board = Banked::new(&sachen_3014(c).unwrap(), Few::SACHEN_3014).unwrap();
        assert_eq!((board.program(0xe000), board.program(0xf000)), (0xf0, 0xfc));
        board.write(&mut wires(), 0x8000, 0xb3);
        let read = [0xc000, 0xdfff, 0xe000, 0xefff, 0xf000].map(|at| board.program(at));
        assert_eq!((read, board.pattern(0)), ([0x77, 0xfc, 0xfb, 0xfb, 0xfc], 8));
    }

    #[test]
    fn sachens_3013_has_one_byte_in_all_of_its_first_half() {
        assert!(sachen_3013(cartridge(4, 8)).is_none());
        let c = sachen_3013(cartridge(2, 8)).unwrap();
        assert!(c.program[..0x4000].iter().all(|&byte| byte == 0x3a));
        assert_eq!(c.program[0x4000..], cartridge(2, 8).program);
    }

    #[test]
    fn yc_03_09_swaps_two_bits_until_it_is_told_not_to() {
        let mut c = cartridge(256, 0);
        (c.pattern_ram, c.work) = (0x2000, 0x2000);
        let mut board = Banked::new(&c, Yc0309::new(&c)).unwrap();
        for (address, data, bank) in [
            (0x5000, 0x04, 7),
            (0x5300, 0x04, 4),
            (0x5000, 0x05, 6),
            (0x5100, 0x01, 38),
            (0x5300, 0x05, 38),
            (0x55ff, 0x01, 22),
            (0x50ff, 0x05, 21),
        ] {
            board.write(&mut wires(), address, data);
            assert_eq!(board.memory.program_banks[0], bank * 0x8000, "{address:x}, {data:x}");
        }
        board.write(&mut wires(), 0x6001, 0x5a);
        assert_eq!(board.read(&mut wires(), 0x6001), Some(0x5a));
        board.reset();
        assert_eq!(board.memory.program_banks[0], 3 * 0x8000);
    }

    #[test]
    fn the_serial_memory_takes_commands_bit_by_bit() {
        let mut c = cartridge(32, 0);
        (c.pattern_ram, c.work) = (0x2000, SERIAL);
        let mut board = Banked::new(&c, Yc0309::new(&c)).unwrap();
        board.write(&mut wires(), 0x5300, 5);
        // Selects the memory, sends these bits, and then reads some.
        let mut send = |bits: &[u32], count: usize| -> Vec<bool> {
            board.write(&mut wires(), 0x5200, 0);
            for &bit in bits {
                let line = (bit as u8) << 1 | 4;
                board.write(&mut wires(), 0x5200, line);
                board.write(&mut wires(), 0x5200, line | 1);
            }
            let mut read = || board.read(&mut wires(), 0x5500).unwrap() & 4 != 0;
            let mut all = vec![read()];
            for _ in 0..count {
                board.write(&mut wires(), 0x5200, 4);
                board.write(&mut wires(), 0x5200, 5);
                all.push(board.read(&mut wires(), 0x5500).unwrap() & 4 != 0);
            }
            all
        };
        let bits = |value: u32, size: u32| (0..size).rev().map(move |i| value >> i & 1);
        let write = |at: u32, data: u32| -> Vec<u32> {
            bits(0b101, 3).chain(bits(at, 9)).chain(bits(data, 8)).collect()
        };
        let read = |at: u32| -> Vec<u32> { bits(0b110, 3).chain(bits(at, 9)).collect() };
        let byte = |bits: &[bool]| bits.iter().fold(0u8, |all, &bit| all << 1 | u8::from(bit));
        send(&write(0x123, 0xa5), 0);
        let got = send(&read(0x123), 8);
        assert_eq!((got[0], byte(&got[1..])), (false, 0), "it cannot be written yet");
        send(&[1, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0], 0);
        send(&write(0x123, 0xa5), 0);
        send(&write(0x124, 0x3c), 0);
        let got = send(&read(0x123), 16);
        assert_eq!((byte(&got[1..9]), byte(&got[9..])), (0xa5, 0x3c), "and then the next one");
    }
}
