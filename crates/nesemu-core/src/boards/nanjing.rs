//! Boards of Nanjing and Yancheng, with two tricks for pictures of more than 256 tiles: mappers
//! 163 and 164.
//!
//! Ported from Nestopia's `NstBoardNanjing` and `NstBoardWaixingFfv` (`ATTRIBUTION.md`). **They
//! differ from the base** where <https://www.nesdev.org/wiki/INES_Mapper_163> and
//! <https://www.nesdev.org/wiki/INES_Mapper_164> say that the hardware does.

use super::{HORIZONTAL, Mapper, Memory, VERTICAL};
use crate::cpu::{Clock, Wires};
use forge_state::{StateIo, Stateful};

/// FC-001, mapper 163. With a bit set, the tiles in the upper half of a name table come from the
/// first 4 KiB of patterns, and those in the lower half from the second. All of its registers are
/// 0 after a reset.
#[derive(Clone, Copy, Debug)]
pub struct Fc001 {
    /// The lower and the higher bits of the program's bank, and the bit for the patterns.
    banks: [u8; 2],
    mode: u8,
    /// What was written to be read back, and whether it can then be flipped.
    kept: bool,
    flips: bool,
    /// Which half of a name table the PPU last began to read, and whether its last address was
    /// one of a name table.
    half: u8,
    on_names: bool,
}

impl Fc001 {
    /// The board when it is turned on.
    pub const NEW: Self =
        Self { banks: [0; 2], mode: 0, kept: false, flips: false, half: 0, on_names: false };

    fn update(&self, memory: &mut Memory) {
        let always = if self.mode & 4 == 0 { 3 } else { 0 };
        let bank = self.banks[1] << 4 | self.banks[0] & 0xf | always;
        memory.map_program(0, 4, bank.into());
        self.show(memory);
    }

    fn show(&self, memory: &mut Memory) {
        let [first, second] = if self.banks[0] & 0x80 != 0 { [self.half; 2] } else { [0, 1] };
        memory.map_patterns(0, 4, first.into());
        memory.map_patterns(4, 4, second.into());
    }

    /// With a bit of the mode, the two lowest bits of what is written change places.
    fn swapped(&self, data: u8) -> u8 {
        if self.mode & 1 != 0 { data & !3 | data >> 1 & 1 | data << 1 & 2 } else { data }
    }
}

impl Mapper for Fc001 {
    const WATCHES: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        self.update(memory);
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, _: &mut Memory, _: &mut Wires, _: u16, _: u8) {}
    fn read(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16) -> Option<u8> {
        match address & 0xf300 {
            0x5100 => Some(wires.bus & !4 | if self.kept { 0 } else { 4 }),
            _ => memory.read_work(address),
        }
    }
    fn before_write_low(&self, address: u16) -> Option<Clock> {
        (address & 0xff00 == 0x5000).then_some(0)
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        match address & 0xff00 {
            0x5000 => self.banks[0] = self.swapped(data) & 0x8f,
            // Both bits are the same address line of a ROM of 1 MiB, so there is nothing to swap.
            0x5200 if memory.program.len() <= 0x10_0000 => self.banks[1] = data & 3,
            0x5200 => self.banks[1] = self.swapped(data) & 3,
            0x5300 => self.mode = data & 5,
            0x5100 if address & 1 == 0 => {
                let data = self.swapped(data);
                (self.kept, self.flips) = (data & 4 != 0, data & 1 != 0);
            }
            0x5100 => self.kept ^= self.flips,
            _ => memory.write_work(address, data),
        }
        self.update(memory);
    }
    #[inline(always)]
    fn address_changed(&mut self, memory: &mut Memory, _: &mut Wires, address: u16, _: Clock) {
        let on_names = address & 0x3000 == 0x2000;
        // It sees only where a name table's turn begins.
        if on_names && !self.on_names {
            self.half = (address >> 9 & 1) as u8;
            if self.banks[0] & 0x80 != 0 {
                self.show(memory);
            }
        }
        self.on_names = on_names;
    }
    fn reset(&mut self, memory: &mut Memory) {
        *self = Self::NEW;
        self.update(memory);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
        let [low, high] = self.banks;
        if low & !0x8f != 0 || high > 3 || self.mode & !5 != 0 || self.half > 1 {
            io.fail("mapper 163 has bits that it does not have");
        }
    }
}

forge_state::state_fields!(Fc001 { banks, mode, kept, flips, half, on_names });

/// A serial memory with three wires, a 93C66 with 512 bytes. After a start bit it gets two bits
/// for what to do and nine for an address, and then gives or gets bytes, the highest bit first. Its
/// bytes are in the cartridge's memory. It writes at once, and so is always ready.
#[derive(Clone, Copy, Debug)]
struct Microwire {
    /// The clock that it last saw.
    clock: bool,
    /// What it got since it was chosen, from the start bit on, or nothing yet.
    command: u32,
    /// What it still has to give, and how many bits that is.
    byte: u8,
    bits: u8,
    /// Whether it can be written. It cannot at first.
    writable: bool,
    /// What it gives. Nothing is the same as a 1.
    output: bool,
}

forge_state::state_fields!(Microwire { clock, command, byte, bits, writable, output });

impl Microwire {
    const NEW: Self =
        Self { clock: false, command: 0, byte: 0, bits: 0, writable: false, output: true };
    /// How many bits there are in a command, with its start bit.
    const COMMAND: u32 = 12;

    /// Sets its wires.
    fn set(&mut self, bytes: &mut [u8], chosen: bool, clock: bool, data: bool) {
        let rises = clock && !self.clock;
        self.clock = clock;
        if !chosen {
            (self.command, self.bits, self.output) = (0, 0, true);
        } else if rises {
            self.rise(bytes, data);
        }
    }

    fn rise(&mut self, bytes: &mut [u8], data: bool) {
        // How many bits it has, with the start bit.
        let got = 32 - self.command.leading_zeros();
        if got < Self::COMMAND {
            self.command = self.command << 1 | u32::from(data);
            if got + 1 == Self::COMMAND {
                self.begin(bytes);
            }
            return;
        }
        let at = self.command as usize & 0x1ff;
        match self.command >> 9 & 3 {
            // It goes on with the next byte.
            2 => {
                if self.bits == 0 {
                    (self.byte, self.bits) = (bytes[at], 8);
                    self.command = self.command & !0x1ff | (at as u32 + 1) & 0x1ff;
                }
                self.output = self.byte & 0x80 != 0;
                (self.byte, self.bits) = (self.byte << 1, self.bits - 1);
            }
            // Either one byte, or the same one for all.
            0 | 1 if self.bits > 0 => {
                (self.byte, self.bits) = (self.byte << 1 | u8::from(data), self.bits - 1);
                if self.bits == 0 && self.writable {
                    let all = self.command >> 9 & 3 == 0;
                    if all { bytes.fill(self.byte) } else { bytes[at] = self.byte }
                }
            }
            _ => {}
        }
    }

    /// It has a whole command.
    fn begin(&mut self, bytes: &mut [u8]) {
        let at = self.command as usize & 0x1ff;
        match (self.command >> 9 & 3, at >> 7) {
            // A 0 comes before what it gives.
            (2, _) => self.output = false,
            (1, _) | (0, 1) => self.bits = 8,
            (3, _) if self.writable => bytes[at] = 0xff,
            (0, 2) if self.writable => bytes.fill(0xff),
            (0, 3) => self.writable = true,
            (0, 0) => self.writable = false,
            _ => {}
        }
    }
}

/// Yancheng's cy2000-3, mapper 164. Its serial memory has the battery's work, and it can have more
/// memory beside that. **Its mode with one bit for each dot is not here.** All of its registers are
/// 0 after a reset.
#[derive(Clone, Copy, Debug)]
pub struct Cy2000 {
    /// The lower bits of the program's bank, with how it is shown, and the higher ones.
    banks: [u8; 2],
    /// Whether the name tables are side by side, if the first register has that chosen.
    side_by_side: bool,
    serial: Microwire,
}

impl Cy2000 {
    /// How large the serial memory is.
    const SERIAL: usize = 0x200;
    /// The board when it is turned on.
    pub const NEW: Self = Self { banks: [0; 2], side_by_side: false, serial: Microwire::NEW };

    fn update(&self, memory: &mut Memory) {
        let (low, high) = (usize::from(self.banks[0]), usize::from(self.banks[1]) << 5);
        if low & 0x10 != 0 {
            memory.map_program(0, 4, high >> 1 | low & 0xf);
        } else {
            memory.map_program(0, 2, high | low >> 1 & 0x10 | low & 0xf);
            let last = if low & 0x40 != 0 { 0x1c | low << 1 & 2 } else { 0x1f };
            memory.map_program(2, 2, high | last);
        }
        let stacked = low & 0x10 != 0 && !self.side_by_side;
        memory.name_banks = if stacked { HORIZONTAL } else { VERTICAL };
    }
}

impl Mapper for Cy2000 {
    fn power_on(&mut self, memory: &mut Memory) {
        memory.work = vec![0; Self::SERIAL].into();
        self.update(memory);
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, _: &mut Memory, _: &mut Wires, _: u16, _: u8) {}
    fn read(&mut self, _: &mut Memory, wires: &mut Wires, address: u16) -> Option<u8> {
        let bit = if self.serial.output { 0 } else { 4 };
        (address & 0xff00 == 0x5500).then_some(wires.bus & !4 | bit)
    }
    fn before_write_low(&self, address: u16) -> Option<Clock> {
        matches!(address & 0xff00, 0x5000 | 0x5300).then_some(1)
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        match address & 0xff00 {
            0x5000 => self.banks[0] = data & 0x7f,
            0x5100 => self.banks[1] = data & 3,
            0x5200 => {
                let [chosen, clock, data] = [0x10, 4, 1].map(|bit| data & bit != 0);
                self.serial.set(&mut memory.work, chosen, clock, data);
            }
            0x5300 => self.side_by_side = data & 0x80 != 0,
            _ => {}
        }
        self.update(memory);
    }
    fn reset(&mut self, memory: &mut Memory) {
        (self.banks, self.side_by_side) = ([0; 2], false);
        self.update(memory);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
        let Microwire { command, bits, .. } = self.serial;
        if self.banks[0] > 0x7f
            || self.banks[1] > 3
            || command >> Microwire::COMMAND != 0
            || bits > 8
        {
            io.fail("mapper 164 has bits that it does not have");
        }
    }
}

forge_state::state_fields!(Cy2000 { banks, side_by_side, serial });

#[cfg(test)]
mod tests {
    use super::super::Banked;
    use super::super::tests::{cartridge, programs, wires};
    use super::*;
    use crate::board::Board;

    fn write<M: Mapper>(board: &mut Banked<M>, writes: &[(u16, u8)]) {
        for &(address, data) in writes {
            board.write(&mut wires(), address, data);
        }
    }

    #[test]
    fn fc_001_starts_with_its_fourth_bank_and_can_swap_two_bits() {
        let mut board = Banked::new(&cartridge(256, 0), Fc001::NEW).unwrap();
        assert_eq!(programs(&mut board), [12, 13, 14, 15]);
        write(&mut board, &[(0x5000, 0x05), (0x5200, 1)]);
        assert_eq!(programs(&mut board)[0], 4 * 23);
        write(&mut board, &[(0x5300, 4)]);
        assert_eq!(programs(&mut board)[0], 4 * 21);
        write(&mut board, &[(0x5300, 5), (0x50ff, 0x01), (0x52ff, 1)]);
        assert_eq!(programs(&mut board)[0], 4 * 34);
        board.reset();
        assert_eq!(programs(&mut board), [12, 13, 14, 15]);
        let mut board = Banked::new(&cartridge(128, 0), Fc001::NEW).unwrap();
        write(&mut board, &[(0x5300, 5), (0x5000, 1), (0x5200, 1)]);
        assert_eq!(programs(&mut board)[0], 4 * 18, "there is nothing to swap in the second");
    }

    #[test]
    fn fc_001_gives_back_a_bit_that_it_can_flip() {
        let mut board = Banked::new(&cartridge(128, 0), Fc001::NEW).unwrap();
        let mut on = wires();
        on.bus = 0x55;
        for (address, data, read) in [
            (0x5100, 4, 0x51),
            (0x5101, 0, 0x51),
            (0x5100, 5, 0x51),
            (0x5101, 0, 0x55),
            (0x51ff, 4, 0x51),
            (0x5100, 0, 0x55),
        ] {
            write(&mut board, &[(address, data)]);
            assert_eq!(board.read(&mut on, 0x5500), Some(read), "{address:x}, {data}");
        }
        assert_eq!(board.read(&mut on, 0x5000), None);
    }

    #[test]
    fn fc_001_shows_other_patterns_in_each_half_of_a_name_table() {
        let mut board = Banked::new(&cartridge(128, 0), Fc001::NEW).unwrap();
        board.write_pattern(0x0005, 1);
        board.write_pattern(0x1005, 2);
        assert_eq!([0x0005, 0x1005].map(|at| board.pattern(at)), [1, 2]);
        assert_eq!(board.before_write(0, 0x5000, 0x80), Some(0));
        write(&mut board, &[(0x5000, 0x80)]);
        // Only the first address of a name table's turn counts, and not those of the colours.
        for (address, seen) in
            [(0x21ff, 1), (0x2200, 1), (0x0000, 1), (0x3f00, 1), (0x2fc0, 2), (0x1000, 2)]
        {
            board.address_changed(&mut wires(), address, 0);
            assert_eq!([0x0005, 0x1005].map(|at| board.pattern(at)), [seen; 2], "{address:x}");
        }
        write(&mut board, &[(0x5000, 0)]);
        assert_eq!([0x0005, 0x1005].map(|at| board.pattern(at)), [1, 2]);
    }

    #[test]
    fn cy2000_has_two_sizes_of_banks_and_name_tables_that_one_of_them_chooses() {
        let mut board = Banked::new(&cartridge(256, 0), Cy2000::NEW).unwrap();
        assert_eq!(programs(&mut board), [0, 1, 62, 63]);
        for (low, program, names) in [
            (0x05, [10, 11, 62, 63], VERTICAL),
            (0x25, [42, 43, 62, 63], VERTICAL),
            (0x45, [10, 11, 60, 61], VERTICAL),
            (0x44, [8, 9, 56, 57], VERTICAL),
            (0x55, [20, 21, 22, 23], HORIZONTAL),
        ] {
            assert_eq!(board.before_write(0, 0x50ff, low), Some(1));
            write(&mut board, &[(0x50ff, low)]);
            assert_eq!(
                (programs(&mut board), board.memory.name_banks),
                (program, names),
                "{low:x}"
            );
        }
        write(&mut board, &[(0x5100, 1), (0x5300, 0x80)]);
        assert_eq!((programs(&mut board)[0], board.memory.name_banks), (84, VERTICAL));
        board.reset();
        assert_eq!(programs(&mut board), [0, 1, 62, 63]);
    }

    /// Sends these bits, the first one first, and gives what comes back after each of them.
    fn send(board: &mut Banked<Cy2000>, bits: u32, count: u32) -> u32 {
        (0..count).rev().fold(0, |got, i| {
            let data = 0x10 | (bits >> i & 1) as u8;
            write(board, &[(0x5200, data), (0x5200, data | 4)]);
            let inverted = board.read(&mut wires(), 0x5500).unwrap() & 4 != 0;
            got << 1 | u32::from(!inverted)
        })
    }

    #[test]
    fn cy2000s_serial_memory_is_written_only_after_it_was_allowed_and_gives_byte_after_byte() {
        let mut board = Banked::new(&cartridge(16, 0), Cy2000::NEW).unwrap();
        assert_eq!(board.battery().map(<[u8]>::len), Some(512));
        let mut command = |start: u32, bits: u32, count: u32| {
            // It can wait for a start bit, and what it got before is gone when it is not chosen.
            send(&mut board, start, 16);
            let got = send(&mut board, bits, count);
            write(&mut board, &[(0x5200, 0)]);
            got
        };
        let [read, written, erased] = [0b110, 0b101, 0b111].map(|op| op << 9 | 0x1ff);
        command(written, 0x55, 8);
        assert_eq!(command(read, 0, 16), 0, "it is not written yet");
        command(0b1_0011 << 7, 0, 0);
        command(written, 0x5a, 8);
        command(0b101 << 9, 0xc3, 8);
        assert_eq!(command(read, 0, 16), 0x5ac3, "the first byte is after the last");
        command(erased, 0, 0);
        assert_eq!(command(read, 0, 8), 0xff);
        command(0b1_0001 << 7, 0x77, 8);
        assert_eq!(command(0b110 << 9 | 0x80, 0, 16), 0x7777, "all were written");
        command(0b1_0000 << 7, 0, 0);
        command(0b1_0010 << 7, 0, 0);
        assert_eq!(command(read, 0, 8), 0x77, "it is not allowed any more");
        assert_eq!(board.read(&mut wires(), 0x6000), None);
    }
}
