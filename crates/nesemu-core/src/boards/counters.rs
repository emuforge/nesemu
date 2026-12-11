//! Boards that count the processor's cycles, and can interrupt: mappers 18, 65, 67 and 69.
//! Konami's are in `konami.rs`.
//!
//! Ported from Nestopia's `NstBoardJalecoSs88006`, `NstBoardIremH3001`, `NstBoardSunsoft3`,
//! `NstBoardSunsoftFme7` and `NstTimer.hpp` (`ATTRIBUTION.md`).

use super::sunsoft5b::Sound;
use super::{HORIZONTAL, Mapper, Memory, Names, VERTICAL};
use crate::cpu::{Clock, IrqSource, NEVER, Wires};
use crate::region::Region;
use crate::sound::Played;
use forge_state::{StateIo, Stateful};

/// How many cycles after the one that it is due to an interrupt is there.
const SETUP: Clock = 2;

/// Which cycles were counted.
#[derive(Clone, Copy, Debug)]
pub struct Cycles {
    next: Clock,
    /// Whether they count for anything.
    pub on: bool,
}

impl Cycles {
    /// A counter that is off.
    pub const NEW: Self = Self { next: 0, on: false };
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

    /// Passes cycles until now, but no more that count than this, and says how many counted. What
    /// is left to interrupt is for [`Cycles::run`].
    pub fn pass(&mut self, wires: &Wires, most: u32) -> u32 {
        if self.next > wires.now {
            return 0;
        }
        let due = (wires.now - self.next) / wires.cycle + 1;
        let passed = if self.on { due.min(most) } else { due };
        self.next += passed * wires.cycle;
        if self.on { passed } else { 0 }
    }

    /// See [`Board::interrupts_from`](crate::board::Board::interrupts_from). The last of this
    /// many cycles interrupts. With `u32::MAX`, none does.
    pub fn interrupts_from(&self, left: u32, cycle: Clock) -> Clock {
        if self.on && left != u32::MAX { self.next + (left - 1) * cycle } else { NEVER }
    }

    /// Starts counting from the next frame.
    pub fn end_frame(&mut self, frame: Clock) {
        self.next = self.next.saturating_sub(frame);
    }
}

impl Default for Cycles {
    fn default() -> Self {
        Self::NEW
    }
}

forge_state::state_fields!(Cycles { next, on });

/// One name table, or two, as a chip's two bits choose them. The chips differ in the first two.
pub fn names(data: u8, first: [Names; 2]) -> Names {
    match data & 3 {
        i @ 0..2 => first[usize::from(i)],
        i => [i - 2; 4],
    }
}

/// FME-7, mapper 69, and 5B, which is the same with sound. No header says which one a game has,
/// and a game for FME-7 does not write where the sound is. Memory or program is at `$6000`.
#[derive(Clone, Debug)]
pub struct Fme7 {
    command: u8,
    /// The bank at `$6000`, and whether it is the program's.
    low: u8,
    low_is_program: bool,
    count: u16,
    enabled: bool,
    cycles: Cycles,
    sound: Sound,
}

impl Fme7 {
    /// The chip when it is turned on, in this kind of console.
    pub fn new(region: Region) -> Self {
        Self {
            command: 0,
            low: 0,
            low_is_program: false,
            count: 0,
            enabled: false,
            cycles: Cycles::NEW,
            sound: Sound::new(region),
        }
    }

    /// How many more cycles it counts until it interrupts.
    fn left(&self) -> u32 {
        match self.count {
            _ if !self.enabled => u32::MAX,
            0 => 0x1_0000,
            count => count.into(),
        }
    }

    /// Where in the memory, or in the program, an address from `$6000` on is.
    fn low_at(&self, memory: &[u8], address: u16) -> usize {
        (usize::from(self.low) * 0x2000 + usize::from(address & 0x1fff)) & (memory.len() - 1)
    }
}

impl Mapper for Fme7 {
    const COUNTS: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        memory.start_side_by_side();
    }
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
            0xc000..0xe000 => self.sound.select(data),
            0xe000.. => self.sound.write(wires.now, data),
            _ => {}
        }
    }
    fn add_sound(&mut self, now: Clock, samples: &mut [i16]) {
        self.sound.add_to(now, samples);
    }
    fn set_sound_limit(&mut self, limit: Clock) {
        self.sound.set_sound_limit(limit);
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
    fn interrupts_from(&self, cycle: Clock) -> Clock {
        self.cycles.interrupts_from(self.left(), cycle)
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        let passed = self.cycles.pass(wires, self.left() - 1);
        self.count = self.count.wrapping_sub(passed as u16);
        let Self { count, enabled, cycles, .. } = self;
        cycles.run(wires, || {
            *count = count.wrapping_sub(1);
            *count == 0 && *enabled
        });
    }
    fn end_frame(&mut self, frame: Clock) {
        self.cycles.end_frame(frame);
        self.sound.end_frame(frame);
    }
    fn reset(&mut self, _: &mut Memory) {
        self.sound.restart(Played::default());
    }
    fn state_version(&self) -> u32 {
        2
    }
    fn added_state(&mut self, io: &mut StateIo, version: u32, played: Played) {
        if version >= 2 {
            io.io(&mut self.sound);
        } else {
            // There was no sound.
            self.sound.restart(played);
        }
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
pub fn set_half(register: &mut u8, high: bool, data: u8) {
    *register = if high { *register & 0x0f | data << 4 } else { *register & 0xf0 | data & 0x0f };
}

impl Ss88006 {
    /// How many more cycles it counts until it interrupts.
    fn left(&self) -> u32 {
        match self.count & self.mask {
            0 => u32::MAX,
            count => count.into(),
        }
    }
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
    fn interrupts_from(&self, cycle: Clock) -> Clock {
        self.cycles.interrupts_from(self.left(), cycle)
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        let left = self.left();
        let passed = self.cycles.pass(wires, left - 1);
        if left != u32::MAX {
            self.count -= passed as u16;
        }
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

/// Counts down to 0 once, as Sunsoft-3 and H3001 do, and says whether it just got there.
fn down_to_0(count: &mut u16, enabled: &mut bool) -> bool {
    if !*enabled || *count == 0 {
        return false;
    }
    *count -= 1;
    *enabled = *count != 0;
    !*enabled
}

/// How many more cycles that takes.
fn left_to_0(count: u16, enabled: bool) -> u32 {
    if enabled && count != 0 { count.into() } else { u32::MAX }
}

/// Passes cycles, but not the one that interrupts.
fn pass_to_0(cycles: &mut Cycles, wires: &Wires, count: &mut u16, enabled: bool) {
    let left = left_to_0(*count, enabled);
    let passed = cycles.pass(wires, left - 1);
    if left != u32::MAX {
        *count -= passed as u16;
    }
}

/// Sunsoft-3, mapper 67.
#[derive(Clone, Copy, Debug)]
pub struct Sunsoft3 {
    count: u16,
    enabled: bool,
    /// Whether the low half of the count is written next.
    second: bool,
    cycles: Cycles,
}

impl Sunsoft3 {
    /// The chip when it is turned on.
    pub const NEW: Self = Self { count: 0, enabled: false, second: false, cycles: Cycles::ON };
}

impl Mapper for Sunsoft3 {
    const COUNTS: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        memory.name_banks = VERTICAL;
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        match address & 0xf800 {
            0x8800 | 0x9800 | 0xa800 | 0xb800 => Some(0),
            0xe800 => Some(1),
            _ => None,
        }
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        match address & 0xf800 {
            at @ (0x8800 | 0x9800 | 0xa800 | 0xb800) => {
                memory.map_patterns(usize::from(at >> 12 & 3) * 2, 2, data.into());
            }
            0xc000 | 0xc800 => {
                self.count_cycles(wires);
                self.second = !self.second;
                self.count = if self.second {
                    self.count & 0x00ff | u16::from(data) << 8
                } else {
                    self.count & 0xff00 | u16::from(data)
                };
            }
            0xd800 => {
                self.count_cycles(wires);
                self.second = false;
                self.enabled = data & 0x10 != 0;
                wires.clear_irq(IrqSource::Cartridge);
            }
            0xe800 => memory.name_banks = names(data, [VERTICAL, HORIZONTAL]),
            0xf800 => memory.map_program(0, 2, data.into()),
            _ => {}
        }
    }
    fn interrupts_from(&self, cycle: Clock) -> Clock {
        self.cycles.interrupts_from(left_to_0(self.count, self.enabled), cycle)
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        let Self { count, enabled, cycles, .. } = self;
        pass_to_0(cycles, wires, count, *enabled);
        cycles.run(wires, || {
            let over = down_to_0(count, enabled);
            if over {
                *count = 0xffff;
            }
            over
        });
    }
    fn end_frame(&mut self, frame: Clock) {
        self.cycles.end_frame(frame);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
    }
}

forge_state::state_fields!(Sunsoft3 { count, enabled, second, cycles });

/// H3001, mapper 65.
#[derive(Clone, Copy, Debug)]
pub struct H3001 {
    latch: u16,
    count: u16,
    enabled: bool,
    cycles: Cycles,
}

impl H3001 {
    /// The chip when it is turned on.
    pub const NEW: Self = Self { latch: 0, count: 0, enabled: false, cycles: Cycles::ON };
}

impl Mapper for H3001 {
    const COUNTS: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        memory.start_side_by_side();
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        match address {
            0x9001 => Some(1),
            0xb000..0xb008 => Some(0),
            _ => None,
        }
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        match address {
            0x8000 | 0xa000 | 0xc000 => {
                memory.map_program(usize::from(address >> 13 & 3), 1, data.into());
            }
            0x9001 => memory.name_banks = if data & 0x80 != 0 { HORIZONTAL } else { VERTICAL },
            0x9003 | 0x9004 => {
                self.count_cycles(wires);
                if address == 0x9003 {
                    self.enabled = data & 0x80 != 0;
                } else {
                    self.count = self.latch;
                }
                wires.clear_irq(IrqSource::Cartridge);
            }
            0x9005 => self.latch = self.latch & 0x00ff | u16::from(data) << 8,
            0x9006 => self.latch = self.latch & 0xff00 | u16::from(data),
            0xb000..0xb008 => memory.map_patterns(usize::from(address & 7), 1, data.into()),
            _ => {}
        }
    }
    fn interrupts_from(&self, cycle: Clock) -> Clock {
        self.cycles.interrupts_from(left_to_0(self.count, self.enabled), cycle)
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        let Self { count, enabled, cycles, .. } = self;
        pass_to_0(cycles, wires, count, *enabled);
        cycles.run(wires, || down_to_0(count, enabled));
    }
    fn end_frame(&mut self, frame: Clock) {
        self.cycles.end_frame(frame);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
    }
}

forge_state::state_fields!(H3001 { latch, count, enabled, cycles });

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
            let (mut board, mut w) =
                (Banked::new(&cartridge(16, 16), Fme7::new(Region::Ntsc)).unwrap(), wires());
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
        let (mut board, mut w) =
            (Banked::new(&cartridge(16, 16), Fme7::new(Region::Ntsc)).unwrap(), wires());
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

    /// How many cycles pass before it interrupts, if it does.
    fn interrupts_in<M: Mapper>(board: &mut Banked<M>, w: &mut Wires) -> Option<Clock> {
        (0..1000).find(|_| {
            w.now += CYCLE;
            board.count_cycles(w);
            w.irq_low() != 0
        })
    }

    #[test]
    fn sunsoft3_takes_the_high_half_of_its_count_first_and_interrupts_once() {
        let (mut board, mut w) = (Banked::new(&cartridge(16, 32), Sunsoft3::NEW).unwrap(), wires());
        for (address, data) in [(0x9800, 5), (0xe800, 3), (0xf800, 2), (0xc000, 9)] {
            board.write(&mut w, address, data);
        }
        for (address, data) in [(0xd800, 0), (0xc000, 0), (0xc000, 3), (0xd800, 0x10)] {
            board.write(&mut w, address, data);
        }
        assert_eq!((board.program(0x8000), board.pattern(0x800)), (4, 10));
        assert_eq!(board.memory.name_banks, [1; 4]);
        assert_eq!(interrupts_in(&mut board, &mut w), Some(2));
        board.write(&mut w, 0xd800, 0);
        assert_eq!(interrupts_in(&mut board, &mut w), None);
    }

    #[test]
    fn h3001_counts_down_from_its_latch_once() {
        let (mut board, mut w) = (Banked::new(&cartridge(16, 32), H3001::NEW).unwrap(), wires());
        for (address, data) in [(0xb005, 9), (0xc000, 3), (0x9001, 0x80), (0x9006, 3)] {
            board.write(&mut w, address, data);
        }
        for (address, data) in [(0x9005, 0), (0x9004, 0), (0x9003, 0x80)] {
            board.write(&mut w, address, data);
        }
        assert_eq!((board.program(0xc000), board.pattern(0x1400)), (3, 9));
        assert_eq!(board.memory.name_banks, HORIZONTAL);
        assert_eq!(interrupts_in(&mut board, &mut w), Some(2));
        board.write(&mut w, 0x9003, 0x80);
        assert_eq!(interrupts_in(&mut board, &mut w), None, "it is at 0 until it is loaded");
    }
}
