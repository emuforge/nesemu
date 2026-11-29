//! Boards that count the processor's cycles, and can interrupt: mappers 18 and 69.
//!
//! Ported from Nestopia's `NstBoardJalecoSs88006`, `NstBoardSunsoftFme7` and `NstTimer.hpp`
//! (`ATTRIBUTION.md`).

use super::{HORIZONTAL, Mapper, Memory, Names, VERTICAL};
use crate::cpu::{Clock, IrqSource, Wires};
use forge_state::{StateIo, Stateful};

/// How many cycles after the one that it is due to an interrupt is there.
const SETUP: Clock = 2;

/// Which cycles were counted.
#[derive(Clone, Copy, Debug)]
pub struct Cycles {
    next: Clock,
    on: bool,
}

impl Cycles {
    const NEW: Self = Self { next: 0, on: false };
    /// A counter that is always on.
    pub const ON: Self = Self { next: 0, on: true };

    /// Counts each cycle until now. `count` says whether one interrupts.
    pub fn run(&mut self, wires: &mut Wires, mut count: impl FnMut() -> bool) {
        while self.next <= wires.now {
            if self.on && count() {
                wires.irq(IrqSource::Cartridge, self.next + SETUP * wires.cycle);
            }
            self.next += wires.cycle;
        }
    }

    /// Starts counting from the next frame.
    pub fn end_frame(&mut self, frame: Clock) {
        self.next = self.next.saturating_sub(frame);
    }
}

forge_state::state_fields!(Cycles { next, on });

/// One name table, or two, as a chip's two bits choose them. The chips differ in the first two.
fn names(data: u8, first: [Names; 2]) -> Names {
    match data & 3 {
        i @ 0..2 => first[usize::from(i)],
        i => [i - 2; 4],
    }
}

/// FME-7, mapper 69, without the sound that a 5B has. Memory or program is at `$6000`.
#[derive(Clone, Copy, Debug)]
pub struct Fme7 {
    command: u8,
    /// The bank at `$6000`, and whether it is the program's.
    low: u8,
    low_is_program: bool,
    count: u16,
    enabled: bool,
    cycles: Cycles,
}

impl Fme7 {
    /// The chip when it is turned on.
    pub const NEW: Self = Self {
        command: 0,
        low: 0,
        low_is_program: false,
        count: 0,
        enabled: false,
        cycles: Cycles::NEW,
    };

    /// Where in the memory, or in the program, an address from `$6000` on is.
    fn low_at(&self, memory: &[u8], address: u16) -> usize {
        (usize::from(self.low) * 0x2000 + usize::from(address & 0x1fff)) & (memory.len() - 1)
    }
}

impl Mapper for Fme7 {
    const COUNTS: bool = true;

    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        match (address, self.command & 15) {
            (0xa000..0xc000, 0..8) => Some(0),
            (0xa000..0xc000, 12) => Some(1),
            _ => None,
        }
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        match address {
            0x8000..0xa000 => self.command = data,
            0xa000..0xc000 => {
                self.count_cycles(wires);
                let command = self.command & 15;
                match command {
                    0..8 => memory.map_patterns(command.into(), 1, data.into()),
                    8 => {
                        // Memory that is chosen and off changes nothing.
                        if data & 0xc0 != 0x40 {
                            self.low = data;
                            self.low_is_program = data & 0x40 == 0;
                        }
                    }
                    9..12 => memory.map_program(usize::from(command) - 9, 1, data.into()),
                    12 => memory.name_banks = names(data, [VERTICAL, HORIZONTAL]),
                    13 => {
                        self.enabled = data & 1 != 0;
                        self.cycles.on = data & 0x80 != 0;
                        wires.clear_irq(IrqSource::Cartridge);
                    }
                    14 => self.count = self.count & 0xff00 | u16::from(data),
                    _ => self.count = self.count & 0x00ff | u16::from(data) << 8,
                }
            }
            _ => {}
        }
    }
    fn read(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16) -> Option<u8> {
        if address < 0x6000 {
            return None;
        }
        let from = if self.low_is_program || memory.work.is_empty() {
            &memory.program
        } else {
            &memory.work
        };
        Some(from[self.low_at(from, address)])
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        if address >= 0x6000 && !self.low_is_program && !memory.work.is_empty() {
            let at = self.low_at(&memory.work, address);
            memory.work[at] = data;
        }
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        let Self { count, enabled, cycles, .. } = self;
        cycles.run(wires, || {
            *count = count.wrapping_sub(1);
            *count == 0 && *enabled
        });
    }
    fn end_frame(&mut self, frame: Clock) {
        self.cycles.end_frame(frame);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
    }
}

forge_state::state_fields!(Fme7 { command, low, low_is_program, count, enabled, cycles });

/// SS88006, mapper 18, without the speech that some of its cartridges have. Each register is
/// written in halves of four bits.
#[derive(Clone, Copy, Debug)]
pub struct Ss88006 {
    programs: [u8; 3],
    patterns: [u8; 8],
    latch: u16,
    count: u16,
    /// Which of the counter's bits count.
    mask: u16,
    cycles: Cycles,
}

impl Ss88006 {
    /// The chip when it is turned on.
    pub const NEW: Self = Self {
        programs: [0, 1, 0],
        patterns: [0, 1, 2, 3, 4, 5, 6, 7],
        latch: 0,
        count: 0,
        mask: 0xffff,
        cycles: Cycles::NEW,
    };
}

/// Changes the low or the high half of a register.
fn set_half(register: &mut u8, high: bool, data: u8) {
    *register = if high { *register & 0x0f | data << 4 } else { *register & 0xf0 | data & 0x0f };
}

impl Mapper for Ss88006 {
    const COUNTS: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        memory.work_readable = false;
        memory.work_writable = false;
        self.programs[2] = (memory.program.len() / 0x2000 - 2) as u8;
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        match address & 0xf003 {
            0xa000..0xe000 => Some(0),
            0xf002 => Some(1),
            _ => None,
        }
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        let register = address & 0xf003;
        let high = register & 1 != 0;
        match register {
            0x8000..=0x8003 | 0x9000 | 0x9001 => {
                let slot = usize::from(register >> 11 & 2 | register >> 1 & 1);
                set_half(&mut self.programs[slot], high, data);
                memory.map_program(slot, 1, self.programs[slot].into());
            }
            0x9002 => {
                memory.work_readable = data & 1 != 0 && !memory.work.is_empty();
                memory.work_writable = data & 2 != 0 && !memory.work.is_empty();
            }
            0xa000..0xe000 => {
                let slot = usize::from(((register >> 12) - 10) << 1 | register >> 1 & 1);
                set_half(&mut self.patterns[slot], high, data);
                memory.map_patterns(slot, 1, self.patterns[slot].into());
            }
            0xe000..=0xe003 => {
                let shift = 4 * (register & 3);
                self.latch = self.latch & !(15 << shift) | u16::from(data & 15) << shift;
            }
            0xf000 => {
                self.count_cycles(wires);
                self.count = self.latch;
                wires.clear_irq(IrqSource::Cartridge);
            }
            0xf001 => {
                self.count_cycles(wires);
                self.mask = match data {
                    _ if data & 8 != 0 => 0x000f,
                    _ if data & 4 != 0 => 0x00ff,
                    _ if data & 2 != 0 => 0x0fff,
                    _ => 0xffff,
                };
                self.cycles.on = data & 1 != 0;
                wires.clear_irq(IrqSource::Cartridge);
            }
            0xf002 => memory.name_banks = names(data, [HORIZONTAL, VERTICAL]),
            _ => {}
        }
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        let Self { count, mask, cycles, .. } = self;
        cycles.run(wires, || {
            if *count & *mask == 0 {
                return false;
            }
            *count -= 1;
            *count & *mask == 0
        });
    }
    fn end_frame(&mut self, frame: Clock) {
        self.cycles.end_frame(frame);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
    }
}

forge_state::state_fields!(Ss88006 { programs, patterns, latch, count, mask, cycles });

#[cfg(test)]
mod tests {
    use super::super::tests::{cartridge, programs, wires};
    use super::super::{Banked, Board};
    use super::*;
    use crate::cpu::CYCLE;

    /// How many cycles after now the board interrupts.
    fn interrupts_after<M: Mapper>(board: &mut Banked<M>, w: &mut Wires) -> u32 {
        (0..100)
            .find(|_| {
                w.now += CYCLE;
                board.count_cycles(w);
                w.irq_low() != 0
            })
            .expect("it interrupts")
            + 1
    }

    #[test]
    fn fme7_interrupts_when_its_counter_gets_to_zero_and_only_if_it_may() {
        for (control, after) in [(0x81, Some(5)), (0x80, None), (0x01, None)] {
            let (mut board, mut w) = (Banked::new(&cartridge(16, 16), Fme7::NEW).unwrap(), wires());
            for (command, data) in [(14, 5), (15, 0), (13, control)] {
                board.write(&mut w, 0x8000, command);
                board.write(&mut w, 0xa000, data);
            }
            if after.is_some() {
                assert_eq!(Some(interrupts_after(&mut board, &mut w)), after);
                board.write(&mut w, 0xa000, 0);
            } else {
                w.now += 100 * CYCLE;
                board.count_cycles(&mut w);
            }
            assert_eq!(w.irq_low(), 0);
        }
    }

    #[test]
    fn fme7_has_memory_or_a_bank_of_the_program_at_6000() {
        let (mut board, mut w) = (Banked::new(&cartridge(16, 16), Fme7::NEW).unwrap(), wires());
        board.write(&mut w, 0x8000, 8);
        board.write(&mut w, 0xa000, 0xc0);
        board.write(&mut w, 0x6001, 0x77);
        assert_eq!(board.read(&mut w, 0x6001), Some(0x77));
        board.write(&mut w, 0xa000, 5);
        board.write(&mut w, 0x6001, 0x99);
        assert_eq!(board.read(&mut w, 0x6001), Some(5));
        board.write(&mut w, 0xa000, 0xc0);
        assert_eq!(board.read(&mut w, 0x6001), Some(0x77), "the program cannot be written");
    }

    #[test]
    fn ss88006_takes_its_banks_in_halves() {
        let (mut board, mut w) = (Banked::new(&cartridge(64, 256), Ss88006::NEW).unwrap(), wires());
        assert_eq!(programs(&mut board), [0, 1, 62, 63]);
        let writes = [(0x8000, 3), (0x8001, 1), (0x8002, 4), (0x9000, 5), (0x9001, 2)];
        for (address, data) in writes.into_iter().chain([(0xa002, 9), (0xd003, 0xf)]) {
            board.write(&mut w, address, data);
        }
        assert_eq!(programs(&mut board), [0x13, 4, 0x25, 63]);
        assert_eq!((board.pattern(0x400), board.pattern(0x1c00)), (9, 0xf7));
    }

    #[test]
    fn ss88006_counts_only_the_bits_that_it_was_told_to_and_stops_at_zero() {
        for (control, after) in [(0x01, 0x23), (0x09, 3)] {
            let (mut board, mut w) =
                (Banked::new(&cartridge(16, 16), Ss88006::NEW).unwrap(), wires());
            for (address, data) in [(0xe000, 3), (0xe001, 2), (0xf000, 0), (0xf001, control)] {
                board.write(&mut w, address, data);
            }
            assert_eq!(interrupts_after(&mut board, &mut w), after);
            board.write(&mut w, 0xf001, control);
            w.now += 100 * CYCLE;
            board.count_cycles(&mut w);
            assert_eq!(w.irq_low(), 0);
        }
    }
}
