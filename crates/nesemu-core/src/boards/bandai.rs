//! Bandai's boards: mappers 16, 96, 153, 157, 159 and 188.
//!
//! Ported from Nestopia's `NstBoardBandaiLz93d50`, `NstBoardBandaiLz93d50ex`,
//! `NstBoardBandai24c0x`, `NstBoardBandaiDatach`, `NstBoardBandaiOekaKids` and
//! `NstBoardBandaiKaraokeStudio` (`ATTRIBUTION.md`). **They differ from the base** where the
//! pages of these mappers on <https://www.nesdev.org/wiki/> say that the hardware does:
//! `docs/status.md` has the list.

use super::counters::{Cycles, names};
use super::{HORIZONTAL, Mapper, Memory, VERTICAL};
use crate::cpu::{Clock, IrqSource, Wires};
use forge_state::{StateIo, Stateful};

/// What a serial memory does with the bits that it gets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Idle,
    /// It gets the byte that says which chip it is for. Only the larger memory has this.
    Device,
    Address,
    Read,
    Write,
    /// It says that it got a byte.
    Ack,
    /// It waits to hear whether another byte is wanted.
    AckWait,
}

impl Stateful for Mode {
    fn state(&mut self, io: &mut StateIo) {
        use Mode::{Ack, AckWait, Address, Device, Idle, Read, Write};
        let all = [Idle, Device, Address, Read, Write, Ack, AckWait];
        let mut number = all.iter().position(|mode| mode == self).unwrap_or(0) as u8;
        io.io(&mut number);
        match all.get(usize::from(number)) {
            Some(mode) => *self = *mode,
            None => io.fail("a serial memory cannot do this"),
        }
    }
}

/// A serial memory with two wires: an X24C01 with 128 bytes, or a 24C02 with 256. Both take and
/// give the highest bit first. Its bytes are in the cartridge's memory.
#[derive(Clone, Copy, Debug)]
struct Serial {
    mode: Mode,
    next: Mode,
    /// The clock and the data that it last saw.
    clock: bool,
    data: bool,
    /// The byte that it is getting or giving, and how many of its bits are done.
    byte: u8,
    bits: u8,
    address: u8,
    /// What it has on the data wire. A 1 is the same as nothing.
    output: bool,
}

forge_state::state_fields!(Serial { mode, next, clock, data, byte, bits, address, output });

impl Serial {
    const NEW: Self = Self {
        mode: Mode::Idle,
        next: Mode::Idle,
        clock: false,
        data: false,
        byte: 0,
        bits: 0,
        address: 0,
        output: true,
    };

    /// Sets both wires. `bytes` is all of its memory.
    fn set(&mut self, bytes: &mut [u8], clock: bool, data: bool) {
        if self.clock && data != self.data {
            // Data that changes while the clock is high is a start or a stop.
            let first = if bytes.len() > 128 { Mode::Device } else { Mode::Address };
            self.mode = if data { Mode::Idle } else { first };
            (self.bits, self.output) = (0, true);
        } else if clock && !self.clock {
            self.rise(bytes, data);
        } else if !clock && self.clock {
            self.fall(bytes);
        }
        (self.clock, self.data) = (clock, data);
    }

    fn rise(&mut self, bytes: &[u8], data: bool) {
        match self.mode {
            Mode::Device | Mode::Address | Mode::Write if self.bits < 8 => {
                self.byte = self.byte << 1 | u8::from(data);
                self.bits += 1;
            }
            Mode::Read if self.bits < 8 => {
                self.output = self.byte & 0x80 != 0;
                self.byte <<= 1;
                self.bits += 1;
            }
            Mode::Ack => self.output = false,
            Mode::AckWait if !data => {
                self.next = Mode::Read;
                self.byte = bytes[usize::from(self.address)];
            }
            _ => {}
        }
    }

    fn fall(&mut self, bytes: &mut [u8]) {
        if matches!(self.mode, Mode::Ack | Mode::AckWait) {
            self.mode = self.next;
            (self.bits, self.output) = (0, true);
            return;
        }
        if self.mode == Mode::Idle || self.bits < 8 {
            return;
        }
        let byte = self.byte;
        (self.next, self.output) = (Mode::Idle, true);
        match self.mode {
            Mode::Device if byte & 0xf0 != 0xa0 => {
                // It is for another chip.
                self.mode = Mode::Idle;
                return;
            }
            Mode::Device => self.next = if byte & 1 != 0 { Mode::Read } else { Mode::Address },
            Mode::Address if bytes.len() > 128 => {
                self.address = byte;
                self.next = Mode::Write;
            }
            Mode::Address => {
                self.address = byte >> 1;
                self.next = if byte & 1 != 0 { Mode::Read } else { Mode::Write };
            }
            Mode::Write => {
                bytes[usize::from(self.address)] = byte;
                self.next = Mode::Write;
            }
            _ => {}
        }
        if matches!(self.mode, Mode::Read | Mode::Write) {
            self.address = ((usize::from(self.address) + 1) & (bytes.len() - 1)) as u8;
        }
        self.mode = if self.mode == Mode::Read { Mode::AckWait } else { Mode::Ack };
        if self.next == Mode::Read {
            self.byte = bytes[usize::from(self.address)];
        }
    }

    fn check(&self, size: usize, io: &mut StateIo) {
        if self.bits > 8 || usize::from(self.address) >= size {
            io.fail("a serial memory cannot be like this");
        }
    }
}

/// The boards that have one of these chips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// FCG-1 or FCG-2, with its registers from `$6000` on, and a counter that is written itself.
    Fcg,
    /// LZ93D50, with its registers from `$8000` on, and a latch. It can have a serial memory.
    Lz93d50,
    /// A header that does not say which of those it is, so that both are there.
    Either,
    /// An LZ93D50 with 8 KiB of memory, and 512 KiB of program.
    Jump2,
    /// The Datach Joint ROM System, which has a serial memory of its own. A cartridge for it can
    /// have another. There is no barcode reader.
    Datach,
}

/// FCG-1, FCG-2 and LZ93D50: mappers 16, 153, 157 and 159.
#[derive(Clone, Copy, Debug)]
pub struct Fcg {
    latch: u16,
    count: u16,
    cycles: Cycles,
    program: u8,
    /// The first four registers, whose lowest bits are the program's highest on [`Kind::Jump2`].
    outer: [u8; 4],
    /// Whether the memory on [`Kind::Jump2`] is there.
    work: bool,
    /// The console's serial memory, or the cartridge's, and the other one on [`Kind::Datach`].
    serials: [Serial; 2],
    /// The clock of the second one, which has a register of its own.
    second_clock: bool,
    /// These never change: the board, and how large its serial memories are.
    kind: Kind,
    sizes: [usize; 2],
}

impl Fcg {
    /// The board of this mapper, if it is one of these, when it is turned on.
    pub fn of(mapper: u16, submapper: u8) -> Option<Self> {
        // Those that mapper 16 can have are here too. It depends on the header if they are there.
        let (kind, sizes) = match (mapper, submapper) {
            (16, 4) => (Kind::Fcg, [0; 2]),
            (16, 5) => (Kind::Lz93d50, [256, 0]),
            (16, _) => (Kind::Either, [256, 0]),
            (153, _) => (Kind::Jump2, [0; 2]),
            (157, _) => (Kind::Datach, [256, 128]),
            (159, _) => (Kind::Lz93d50, [128, 0]),
            _ => return None,
        };
        Some(Self {
            latch: 0,
            count: 0,
            cycles: Cycles::NEW,
            program: 0,
            outer: [0; 4],
            work: false,
            serials: [Serial::NEW; 2],
            second_clock: false,
            kind,
            sizes,
        })
    }

    /// The register at an address, if there is one, and whether it is an FCG's.
    fn register(&self, address: u16) -> Option<(u16, bool)> {
        let low = address < 0x8000;
        let there = match self.kind {
            Kind::Fcg => low,
            Kind::Either => true,
            _ => !low,
        };
        (there && address >= 0x6000).then_some((address & 15, low))
    }

    fn update_program(&self, memory: &mut Memory) {
        let outer = self.outer.iter().fold(0, |all, one| all | one & 1);
        let outer = if self.kind == Kind::Jump2 { usize::from(outer) << 4 } else { 0 };
        memory.map_program(0, 2, outer | usize::from(self.program & 15));
        memory.map_program(2, 2, outer | 15);
    }

    fn before(&self, address: u16) -> Option<Clock> {
        match self.register(address)?.0 {
            0..=7 if !matches!(self.kind, Kind::Jump2 | Kind::Datach) => Some(0),
            9 => Some(1),
            _ => None,
        }
    }

    fn set(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        let Some((register, is_fcg)) = self.register(address) else { return };
        match (register, self.kind) {
            (0..4, Kind::Jump2) => {
                self.outer[usize::from(register)] = data;
                self.update_program(memory);
            }
            (0..4, Kind::Datach) => {
                self.second_clock = data & 8 != 0;
                let data = self.serials[1].data;
                self.set_second(memory, data);
            }
            (0..8, Kind::Jump2 | Kind::Datach) => {}
            (0..8, _) => memory.map_patterns(register.into(), 1, data.into()),
            (8, _) => {
                self.program = data;
                self.update_program(memory);
            }
            (9, _) => memory.name_banks = names(data, [VERTICAL, HORIZONTAL]),
            (10, _) => {
                self.count_cycles(wires);
                if !is_fcg {
                    self.count = self.latch;
                }
                self.cycles.on = data & 1 != 0;
                wires.clear_irq(IrqSource::Cartridge);
            }
            (11 | 12, _) => {
                self.count_cycles(wires);
                let value = if is_fcg { &mut self.count } else { &mut self.latch };
                let mut halves = value.to_le_bytes();
                halves[usize::from(register - 11)] = data;
                *value = u16::from_le_bytes(halves);
            }
            (13, Kind::Jump2) => self.work = data & 0x20 != 0,
            (13, _) if self.sizes[0] != 0 && !is_fcg => {
                let (clock, data) = (data & 0x20 != 0, data & 0x40 != 0);
                self.serials[0].set(&mut memory.work[..self.sizes[0]], clock, data);
                self.set_second(memory, data);
            }
            _ => {}
        }
    }

    fn set_second(&mut self, memory: &mut Memory, data: bool) {
        if self.sizes[1] != 0 {
            let bytes = &mut memory.work[self.sizes[0]..];
            self.serials[1].set(bytes, self.second_clock, data);
        }
    }
}

impl Mapper for Fcg {
    const COUNTS: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        memory.name_banks = VERTICAL;
        // A header lists the cartridge's memory alone, and not the Datach's own.
        let listed = !memory.work.is_empty();
        match self.kind {
            Kind::Jump2 => {
                // The game does not start when this is all 0.
                memory.work = vec![0xff; 0x2000].into();
                self.update_program(memory);
            }
            Kind::Datach => {
                self.sizes[1] = if listed { 128 } else { 0 };
                memory.battery = true;
                memory.work = vec![0; self.sizes[0] + self.sizes[1]].into();
            }
            _ => {
                self.sizes[0] = if listed { self.sizes[0] } else { 0 };
                memory.work = vec![0; self.sizes[0]].into();
            }
        }
        (memory.work_readable, memory.work_writable) = (false, false);
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        self.before(address)
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        self.set(memory, wires, address, data);
    }
    fn before_write_low(&self, address: u16) -> Option<Clock> {
        self.before(address)
    }
    fn write_low(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        if self.kind != Kind::Jump2 {
            self.set(memory, wires, address, data);
        } else if self.work && address >= 0x6000 {
            memory.work[usize::from(address & 0x1fff)] = data;
        }
    }
    fn read(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16) -> Option<u8> {
        if address < 0x6000 {
            return None;
        }
        if self.kind == Kind::Jump2 {
            return self.work.then(|| memory.work[usize::from(address & 0x1fff)]);
        }
        if self.sizes[0] == 0 {
            return None;
        }
        // Each can only pull the wire down. The other bits are what was on the bus.
        let there = self.serials.iter().zip(self.sizes).filter(|(_, size)| *size != 0);
        let high = there.fold(true, |high, (serial, _)| high & serial.output);
        let bus = (address >> 8) as u8;
        Some(match self.kind {
            // Nothing is in front of the barcode reader.
            Kind::Datach => bus & 0xe7 | u8::from(high) << 4,
            _ => bus & 0xef | u8::from(high) << 4,
        })
    }
    fn interrupts_from(&self, cycle: Clock) -> Clock {
        self.cycles.interrupts_from(u32::from(self.count) + 1, cycle)
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        let Self { count, cycles, .. } = self;
        *count -= cycles.pass(wires, u32::from(*count)) as u16;
        cycles.run(wires, || {
            let over = *count == 0;
            *count = count.wrapping_sub(1);
            over
        });
    }
    fn end_frame(&mut self, frame: Clock) {
        self.cycles.end_frame(frame);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
        for (serial, size) in self.serials.iter().zip(self.sizes) {
            serial.check(size.max(1), io);
        }
    }
}

forge_state::state_fields!(Fcg {
    latch,
    count,
    cycles,
    program,
    outer,
    work,
    serials,
    second_clock,
});

/// Oeka Kids, mapper 96, without its tablet. Which quarter of a name table the PPU reads chooses
/// the bank of patterns at `$0000`.
#[derive(Clone, Copy, Debug)]
pub struct OekaKids {
    outer: u8,
    inner: u8,
    /// Whether the PPU's last address was one of a name table.
    on_names: bool,
}

impl OekaKids {
    /// The board when it is turned on.
    pub const NEW: Self = Self { outer: 0, inner: 0, on_names: false };

    fn update(self, memory: &mut Memory) {
        memory.map_patterns(0, 4, (self.outer | self.inner).into());
        memory.map_patterns(4, 4, (self.outer | 3).into());
    }
}

impl Mapper for OekaKids {
    const WATCHES: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        memory.map_program(0, 4, 0);
        memory.name_banks = VERTICAL;
        self.update(memory);
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        Some(0)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        let data = memory.conflict(address, data);
        memory.map_program(0, 4, (data & 3).into());
        self.outer = data & 4;
        self.update(memory);
    }
    #[inline(always)]
    fn address_changed(&mut self, memory: &mut Memory, _: &mut Wires, address: u16, _: Clock) {
        let on_names = address & 0x3000 == 0x2000;
        // It sees only where a name table's turn begins, so not where the colours are.
        if on_names && !self.on_names {
            self.inner = (address >> 8 & 3) as u8;
            self.update(memory);
        }
        self.on_names = on_names;
    }
    fn reset(&mut self, _: &mut Memory) {
        // The PPU has nothing on its bus.
        self.on_names = false;
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
        if self.inner > 3 || self.outer & !4 != 0 {
            io.fail("Oeka Kids shows a bank that it does not have");
        }
    }
}

forge_state::state_fields!(OekaKids { outer, inner, on_names });

/// Karaoke Studio, mapper 188, without its microphone and the two buttons on it. A cartridge with
/// more songs can be plugged into it: its program is the second half of the file.
#[derive(Clone, Copy, Debug)]
pub struct Karaoke;

/// How large the console's own part of the program is.
const KARAOKE: usize = 0x20000;

impl Mapper for Karaoke {
    fn power_on(&mut self, memory: &mut Memory) {
        if memory.program.len() == KARAOKE {
            // No cartridge is plugged in, so what is read there is the address that is left on
            // the bus.
            let nothing = (0..KARAOKE).map(|i| (0x80 | i >> 8 & 0x3f) as u8);
            memory.program = memory.program.iter().copied().chain(nothing).collect();
        }
        memory.map_program(0, 2, 0);
        memory.map_program(2, 2, 7);
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        Some(1)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        let data = memory.conflict(address, data);
        let plugged_in = if data & 0x10 != 0 { 0 } else { 8 };
        memory.map_program(0, 2, plugged_in | usize::from(data & 7));
        memory.name_banks = if data & 0x20 != 0 { HORIZONTAL } else { VERTICAL };
    }
    fn read(&mut self, _memory: &mut Memory, _wires: &mut Wires, address: u16) -> Option<u8> {
        // Neither button is held, and it is silent.
        (address >= 0x6000).then_some((address >> 8) as u8 & 0xf8 | 3)
    }
    fn write_low(&mut self, _: &mut Memory, _: &mut Wires, _: u16, _: u8) {}
}

#[cfg(test)]
mod tests {
    use super::super::Banked;
    use super::super::tests::{cartridge, programs, wires};
    use super::*;
    use crate::board::{Board, Cartridge};
    use crate::cpu::CYCLE;

    fn board(mapper: u16, submapper: u8, work: usize) -> Banked<Fcg> {
        let c = Cartridge { work, ..cartridge(16, 16) };
        Banked::new(&c, Fcg::of(mapper, submapper).unwrap()).unwrap()
    }

    fn write<M: Mapper>(board: &mut Banked<M>, writes: &[(u16, u8)]) {
        let mut w = wires();
        writes.iter().for_each(|&(address, data)| board.write(&mut w, address, data));
    }

    #[test]
    fn each_chip_has_its_registers_only_at_its_own_addresses() {
        for (mapper, submapper, low, high) in [(16, 4, true, false), (16, 5, false, true)]
            .into_iter()
            .chain([(16, 0, true, true), (159, 0, false, true)])
        {
            for (address, there) in [(0x6000, low), (0x8000, high)] {
                let mut board = board(mapper, submapper, 0);
                write(&mut board, &[(address + 8, 3), (address + 0x19, 1), (address + 0x25, 9)]);
                let seen = (board.program(0x8000), board.memory.name_banks, board.pattern(0x1400));
                let changed = if there { (6, HORIZONTAL, 9) } else { (0, VERTICAL, 5) };
                assert_eq!(seen, changed, "{mapper}.{submapper}, {address:x}");
            }
        }
    }

    #[test]
    fn an_fcg_writes_its_counter_and_an_lz93d50_its_latch() {
        for (submapper, base, copied) in [(4, 0x6000, false), (5, 0x8000, true)] {
            let (mut board, mut w) = (board(16, submapper, 0), wires());
            for (register, data) in [(11, 3), (12, 0), (10, 1), (11, 9)] {
                board.write(&mut w, base + register, data);
            }
            let expected = if copied { 3 } else { 9 };
            let cycles = (0..100).find(|_| {
                w.now += CYCLE;
                board.count_cycles(&mut w);
                w.irq_low() != 0
            });
            // The cycle that it is turned on in is counted before that.
            assert_eq!(cycles, Some(expected), "submapper {submapper}");
        }
    }

    /// What a game does with the two wires.
    struct Game<'a>(&'a mut Banked<Fcg>, u16, [u8; 2]);

    impl Game<'_> {
        /// Sets the clock and the data, where each has a register and a bit.
        fn set(&mut self, clock: bool, data: bool) {
            let Self(board, register, [clock_bit, data_bit]) = self;
            let bits = if clock { *clock_bit } else { 0 };
            if *register == 0x800d {
                let data = if data { *data_bit } else { 0 };
                write(board, &[(0x800d, bits | data)]);
            } else {
                write(board, &[(0x800d, if data { *data_bit } else { 0 }), (*register, bits)]);
            }
        }
        fn start(&mut self) {
            self.set(false, true);
            self.set(true, true);
            self.set(true, false);
            self.set(false, false);
        }
        fn stop(&mut self) {
            self.set(false, false);
            self.set(true, false);
            self.set(true, true);
        }
        fn bit(&mut self, data: bool) -> bool {
            self.set(false, data);
            self.set(true, data);
            let read = self.0.read(&mut wires(), 0x6000).unwrap() & 0x10 != 0;
            self.set(false, data);
            read
        }
        /// Sends a byte, and says whether the memory answered.
        fn send(&mut self, byte: u8) -> bool {
            (0..8).rev().for_each(|i| _ = self.bit(byte >> i & 1 != 0));
            !self.bit(true)
        }
        fn get(&mut self, more: bool) -> u8 {
            let byte = (0..8).fold(0, |byte, _| byte << 1 | u8::from(self.bit(true)));
            self.bit(!more);
            byte
        }
    }

    #[test]
    fn the_larger_serial_memory_answers_to_its_name_and_goes_on_from_byte_to_byte() {
        let mut board = board(16, 5, 0x100);
        let mut game = Game(&mut board, 0x800d, [0x20, 0x40]);
        game.start();
        assert!(!game.send(0x50), "another chip's");
        assert!(!game.send(0xa0), "and it stays quiet until the next start");
        game.start();
        assert!([0xa0, 0xfe, 0x12, 0x34, 0x56].into_iter().all(|byte| game.send(byte)));
        game.stop();
        game.start();
        assert!(game.send(0xa0) && game.send(0xfe));
        game.start();
        assert!(game.send(0xa1));
        assert_eq!([game.get(true), game.get(true), game.get(false)], [0x12, 0x34, 0x56]);
        game.stop();
        assert_eq!(board.memory.work[0xfe..], [0x12, 0x34]);
        assert_eq!(board.memory.work[0], 0x56, "after the last byte comes the first");
    }

    #[test]
    fn the_smaller_serial_memory_has_the_address_in_its_first_byte_highest_bit_first() {
        let mut board = board(159, 0, 0x80);
        let mut game = Game(&mut board, 0x800d, [0x20, 0x40]);
        game.start();
        assert!([0x13 << 1, 0xc5, 0x9a].into_iter().all(|byte| game.send(byte)));
        game.stop();
        game.start();
        assert!(game.send(0x13 << 1 | 1));
        assert_eq!([game.get(true), game.get(false)], [0xc5, 0x9a]);
        game.stop();
        assert_eq!(board.memory.work[0x13..0x15], [0xc5, 0x9a]);
        assert_eq!(board.battery().map(<[u8]>::len), Some(0x80));
    }

    #[test]
    fn datach_has_a_memory_of_its_own_and_another_only_on_a_cartridge_that_lists_it() {
        for (work, sizes) in [(0, [256, 0]), (0x80, [256, 128])] {
            let mut board = board(157, 0, work);
            assert_eq!(board.mapper.sizes, sizes);
            assert_eq!(board.battery().map(<[u8]>::len), Some(sizes[0] + sizes[1]));
            // They share the data wire, and have a clock each.
            let mut game = Game(&mut board, 0x8000, [8, 0x40]);
            game.start();
            assert_eq!(game.send(0x21 << 1) && game.send(0x77), work != 0);
            game.stop();
            assert_eq!(board.memory.work.get(0x121).copied(), (work != 0).then_some(0x77));
            assert_eq!(board.read(&mut wires(), 0x6000), Some(0x70), "and no barcode");
        }
    }

    #[test]
    fn without_a_listed_memory_nothing_is_read_and_jump_2_turns_its_own_on() {
        for (mapper, submapper) in [(16, 4), (16, 5), (159, 0)] {
            let mut board = board(mapper, submapper, 0);
            write(&mut board, &[(0x800d, 0x60)]);
            assert_eq!(board.read(&mut wires(), 0x6000), None);
            assert_eq!(board.battery(), None);
        }
        let c = Cartridge { work: 0x2000, ..cartridge(64, 8) };
        let mut board = Banked::new(&c, Fcg::of(153, 0).unwrap()).unwrap();
        write(&mut board, &[(0x6000, 1)]);
        assert_eq!(board.read(&mut wires(), 0x6000), None);
        write(&mut board, &[(0x800d, 0x20)]);
        assert_eq!(board.read(&mut wires(), 0x6000), Some(0xff), "it was off");
        write(&mut board, &[(0x6000, 1), (0x8008, 2)]);
        assert_eq!(board.read(&mut wires(), 0x6000), Some(1));
        assert_eq!(programs(&mut board), [4, 5, 30, 31]);
        write(&mut board, &[(0x8000, 1), (0x8004, 0)]);
        assert_eq!(programs(&mut board), [36, 37, 62, 63]);
    }

    #[test]
    fn oeka_kids_takes_its_patterns_from_where_a_name_table_begins_to_be_read() {
        let mut c = cartridge(16, 0);
        (c.pattern_ram, c.side_by_side) = (0x8000, false);
        let mut board = Banked::new(&c, OekaKids::NEW).unwrap();
        assert_eq!(board.memory.name_banks, VERTICAL, "whatever the header says");
        let mut w = wires();
        let mut at = |board: &mut Banked<OekaKids>, address| {
            board.address_changed(&mut w, address, 0);
            [0, 4].map(|slot| board.memory.pattern_banks[slot] / 0x1000)
        };
        assert_eq!(at(&mut board, 0x2200), [2, 3]);
        assert_eq!(at(&mut board, 0x23c0), [2, 3], "colours come after the name");
        assert_eq!(at(&mut board, 0x0000), [2, 3]);
        assert_eq!(at(&mut board, 0x2100), [1, 3]);
        board.memory.program.fill(0xff);
        write(&mut board, &[(0x8000, 6)]);
        assert_eq!(at(&mut board, 0x2100), [5, 7]);
        assert_eq!(board.memory.program_banks[0], 0x10000);
    }

    #[test]
    fn karaoke_studio_has_songs_on_another_cartridge_or_nothing_there() {
        for (banks, seen) in [(32, [20, 21, 14, 15]), (16, [0x80, 0xa0, 14, 15])] {
            let mut board = Banked::new(&cartridge(banks, 8), Karaoke).unwrap();
            assert_eq!(programs(&mut board), [0, 1, 14, 15]);
            // The last bank is full of 15, and it answers a write too.
            write(&mut board, &[(0xe000, 2)]);
            assert_eq!(programs(&mut board), seen);
            assert_eq!(board.read(&mut wires(), 0x6000), Some(0x63));
            board.memory.program.fill(0xff);
            write(&mut board, &[(0xe000, 0x32)]);
            assert_eq!(board.memory.program_banks, [0x8000, 0xa000, 0x1c000, 0x1e000]);
            assert_eq!(board.memory.name_banks, HORIZONTAL);
        }
    }
}
