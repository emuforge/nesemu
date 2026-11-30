//! Tengen's RAMBO-1: mapper 64, and 158, where the pattern banks also choose the name tables.
//!
//! Ported from Nestopia's `NstBoardTengenRambo1`, `NstBoardTengen` and `NstTimer.hpp`
//! (`ATTRIBUTION.md`).

use super::{FILTER, HORIZONTAL, Mapper, Memory, VERTICAL};
use crate::cpu::{Clock, IrqSource, NEVER, Wires};
use forge_state::{StateIo, Stateful};

/// How many cycles one step of the counter takes when it counts cycles.
const STEP: Clock = 4;
/// How many cycles after the step that it is due to an interrupt is there.
const DELAY: Clock = 2;

/// The counter. One step is a rise of the PPU's address line 12, or 4 cycles of the processor.
#[derive(Clone, Copy, Debug)]
struct Counter {
    latch: u8,
    /// This can be 256.
    count: u16,
    reload: bool,
    enabled: bool,
    /// Whether it counted cycles when the latch was last written.
    latched_for_cycles: bool,
    /// How many steps there were since this was last 0, up to 255. Only whether there were more
    /// than 16 or 48 matters.
    steps: u8,
}

impl Counter {
    const NEW: Self = Self {
        latch: 0,
        count: 0,
        reload: false,
        enabled: false,
        latched_for_cycles: false,
        steps: 0,
    };

    /// Does a step, and says whether it interrupts. What a reload does with the number of steps
    /// is the base's.
    fn step(&mut self) -> bool {
        self.steps = self.steps.saturating_add(1);
        if self.latch == 1 {
            self.count = 0;
        } else if self.reload {
            self.reload = false;
            self.count = u16::from(self.latch) | u16::from(self.latch != 0);
            if self.latched_for_cycles {
                self.count |= 2;
            }
            if self.latch == 0 && self.steps > 16 {
                self.count = 1;
            } else if self.latch != 0 && self.steps > 48 {
                self.count += 1;
            }
            self.steps = 0;
        } else if self.count == 0 {
            self.count = self.latch.into();
            if self.steps > 16 {
                self.steps = 0;
            }
        } else {
            self.count -= 1;
        }
        self.count == 0 && self.enabled
    }

    /// How many more steps it needs before it can interrupt, or `u32::MAX` when it cannot. It
    /// can be too few after a reload, which can count further than the latch, and never too many.
    #[inline(always)]
    fn left(&self) -> u32 {
        match self {
            Self { enabled: false, .. } => u32::MAX,
            Self { latch: 0 | 1, reload: true, .. } | Self { latch: 1, .. } => 1,
            Self { reload: true, .. } => 1 + u32::from(self.latch | 1),
            Self { count: 0, .. } => 1 + u32::from(self.latch),
            _ => self.count.into(),
        }
    }
}

forge_state::state_fields!(Counter { latch, count, reload, enabled, latched_for_cycles, steps });

/// RAMBO-1. It is like MMC3, with a third bank of program, patterns that can all be in 1 KiB
/// banks, and a counter that can count cycles.
#[derive(Clone, Copy, Debug)]
pub struct Rambo1 {
    control: u8,
    /// R6, R7 and RF.
    programs: [u8; 3],
    /// R0 to R5, R8 and R9.
    patterns: [u8; 8],
    counter: Counter,
    /// Whether the counter counts cycles.
    by_cycles: bool,
    /// When the next 4 cycles are over.
    next: Clock,
    /// Address line 12, and when a rise of it counts again.
    line: bool,
    counts_at: Clock,
    /// Whether the highest bit of a pattern bank chooses a name table. It never changes.
    chooses_names: bool,
}

impl Rambo1 {
    /// The chip on board 800032, mapper 64, when it is turned on.
    pub const NEW: Self = Self {
        control: 0,
        programs: [0, 1, 2],
        patterns: [0, 1, 2, 3, 4, 5, 6, 7],
        counter: Counter::NEW,
        by_cycles: false,
        next: 0,
        line: false,
        counts_at: 0,
        chooses_names: false,
    };
    /// The chip on board 800037, mapper 158.
    pub const M158: Self = Self { chooses_names: true, ..Self::NEW };

    fn update(&self, memory: &mut Memory) {
        let [first, second, third] = self.programs.map(usize::from);
        let swapped = self.control & 0x40 != 0;
        memory.map_program(0, 1, if swapped { third } else { first });
        memory.map_program(1, 1, second);
        memory.map_program(2, 1, if swapped { first } else { third });
        memory.map_program(3, 1, usize::MAX);
        let [r0, r1, r2, r3, r4, r5, r8, r9] = self.patterns;
        let large = if self.control & 0x20 != 0 {
            [r0, r8, r1, r9]
        } else {
            [r0 & !1, r0 | 1, r1 & !1, r1 | 1]
        };
        let swapped = if self.control & 0x80 != 0 { 4 } else { 0 };
        for (i, bank) in large.into_iter().chain([r2, r3, r4, r5]).enumerate() {
            let slot = i ^ swapped;
            memory.map_patterns(slot, 1, bank.into());
            if self.chooses_names && slot < 4 {
                memory.name_banks[slot] = bank >> 7 ^ 1;
            }
        }
    }

    /// Which of `patterns` a write to `$8001` changes, if any.
    fn chosen_pattern(&self) -> Option<usize> {
        match usize::from(self.control & 15) {
            i @ 0..6 => Some(i),
            i @ 8..10 => Some(i - 2),
            _ => None,
        }
    }
}

impl Mapper for Rambo1 {
    const WATCHES: bool = true;
    const LINES: bool = true;
    const COUNTS: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        memory.start_side_by_side();
        self.update(memory);
    }
    fn before_write(&self, _now: Clock, address: u16, data: u8) -> Option<Clock> {
        match address & 0xe001 {
            0x8000 => ((self.control ^ data) & 0xa0 != 0).then_some(0),
            0x8001 => self.chosen_pattern().is_some_and(|i| self.patterns[i] != data).then_some(0),
            0xa000 => (!self.chooses_names).then_some(1),
            0xa001 => None,
            _ => Some(0),
        }
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        if address >= 0xc000 {
            self.count_cycles(wires);
        }
        match address & 0xe001 {
            0x8000 => {
                self.control = data;
                self.update(memory);
            }
            0x8001 => {
                match (self.chosen_pattern(), self.control & 15) {
                    (Some(i), _) => self.patterns[i] = data,
                    (_, 6) => self.programs[0] = data,
                    (_, 7) => self.programs[1] = data,
                    (_, 15) => self.programs[2] = data,
                    _ => {}
                }
                self.update(memory);
            }
            0xa000 if !memory.four_screens && !self.chooses_names => {
                memory.name_banks = if data & 1 != 0 { HORIZONTAL } else { VERTICAL };
            }
            0xa000 | 0xa001 => {}
            0xc000 => {
                self.counter.latch = data;
                self.counter.latched_for_cycles = self.by_cycles;
            }
            0xc001 => {
                self.counter.reload = true;
                self.by_cycles = data & 1 != 0;
            }
            0xe000 => {
                self.counter.enabled = false;
                wires.clear_irq(IrqSource::Cartridge);
            }
            _ => self.counter.enabled = true,
        }
    }
    #[inline(always)]
    fn address_changed(&mut self, _: &mut Memory, wires: &mut Wires, address: u16, at: Clock) {
        let before = std::mem::replace(&mut self.line, address & 0x1000 != 0);
        if before || !self.line || self.by_cycles {
            return;
        }
        let counts = at >= self.counts_at;
        self.counts_at = at + FILTER * wires.dot;
        if counts && self.counter.step() {
            wires.irq(IrqSource::Cartridge, at + DELAY * wires.cycle);
        }
    }
    #[inline(always)]
    fn rose_again(&mut self, wires: &Wires, at: Clock) {
        self.line = true;
        if !self.by_cycles {
            self.counts_at = at + FILTER * wires.dot;
        }
    }
    #[inline(always)]
    fn rises_left(&self) -> u32 {
        if self.by_cycles { u32::MAX } else { self.counter.left() }
    }
    fn interrupts_from(&self, cycle: Clock) -> Clock {
        match self.counter.left() {
            left if self.by_cycles && left != u32::MAX => self.next + (left - 1) * STEP * cycle,
            _ => NEVER,
        }
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        if !self.by_cycles && self.next <= wires.now {
            let step = STEP * wires.cycle;
            self.next += ((wires.now - self.next) / step + 1) * step;
        }
        while self.next <= wires.now {
            if self.counter.step() {
                wires.irq(IrqSource::Cartridge, self.next + DELAY * wires.cycle);
            }
            self.next += STEP * wires.cycle;
        }
    }
    fn end_frame(&mut self, frame: Clock) {
        self.next = self.next.saturating_sub(frame);
        self.counts_at = self.counts_at.saturating_sub(frame);
    }
    /// The PPU has nothing on its bus.
    fn reset(&mut self, _: &mut Memory) {
        self.line = false;
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
        if self.counter.count > 0x100 {
            io.fail("RAMBO-1 counts more than it can");
        }
    }
}

forge_state::state_fields!(Rambo1 {
    control,
    programs,
    patterns,
    counter,
    by_cycles,
    next,
    line,
    counts_at,
});

#[cfg(test)]
mod tests {
    use super::super::tests::{cartridge, programs, wires};
    use super::super::{Banked, Names};
    use super::*;
    use crate::board::Board;
    use crate::cpu::CYCLE;
    use crate::ppu::DOT;

    const LOW: u8 = IrqSource::Cartridge as u8;

    fn set(board: &mut Banked<Rambo1>, registers: &[(u8, u8)]) {
        for &(register, bank) in registers {
            board.write(&mut wires(), 0x8000, register);
            board.write(&mut wires(), 0x8001, bank);
        }
    }

    fn patterns(board: &mut Banked<Rambo1>) -> [u8; 8] {
        [0, 1, 2, 3, 4, 5, 6, 7].map(|i| board.pattern(i * 0x400))
    }

    #[test]
    fn a_third_bank_of_program_can_change_places_with_the_first() {
        let mut board = Banked::new(&cartridge(16, 64), Rambo1::NEW).unwrap();
        assert_eq!(programs(&mut board), [0, 1, 2, 15]);
        set(&mut board, &[(6, 5), (7, 6), (15, 7)]);
        assert_eq!(programs(&mut board), [5, 6, 7, 15]);
        board.write(&mut wires(), 0x9ffe, 0x40);
        assert_eq!(programs(&mut board), [7, 6, 5, 15]);
    }

    #[test]
    fn the_large_banks_of_patterns_can_be_four_small_ones() {
        let mut board = Banked::new(&cartridge(16, 64), Rambo1::NEW).unwrap();
        let banks = [(0, 11), (1, 21), (2, 32), (3, 33), (4, 34), (5, 35), (8, 48), (9, 49)];
        set(&mut board, &banks);
        for (control, seen) in [
            (0, [10, 11, 20, 21, 32, 33, 34, 35]),
            (0x20, [11, 48, 21, 49, 32, 33, 34, 35]),
            (0x80, [32, 33, 34, 35, 10, 11, 20, 21]),
            (0xa0, [32, 33, 34, 35, 11, 48, 21, 49]),
        ] {
            board.write(&mut wires(), 0x8000, control);
            assert_eq!(patterns(&mut board), seen, "{control:x}");
        }
    }

    #[test]
    fn only_mapper_158_chooses_name_tables_with_the_patterns_that_are_seen_first() {
        let names = |chip, control, registers: &[(u8, u8)]| -> Names {
            let mut board = Banked::new(&cartridge(16, 128), chip).unwrap();
            set(&mut board, registers);
            board.write(&mut wires(), 0x8000, control);
            board.write(&mut wires(), 0xa000, 1);
            board.memory.name_banks
        };
        assert_eq!(names(Rambo1::NEW, 0, &[(0, 0x80)]), HORIZONTAL);
        assert_eq!(names(Rambo1::M158, 0, &[(0, 0x80)]), [0, 0, 1, 1]);
        assert_eq!(names(Rambo1::M158, 0x80, &[(3, 0x80)]), [1, 0, 1, 1]);
        // Each small bank chooses its own.
        assert_eq!(names(Rambo1::M158, 0x20, &[(8, 0x80)]), [1, 0, 1, 1]);
    }

    #[test]
    fn the_ppu_catches_up_only_when_what_it_sees_changes() {
        let mut board = Banked::new(&cartridge(16, 64), Rambo1::NEW).unwrap();
        let before = |b: &Banked<Rambo1>, address, data| b.before_write(0, address, data);
        assert_eq!(before(&board, 0x8000, 0x4f), None, "only the program");
        assert_eq!([0x20, 0x80].map(|data| before(&board, 0x8000, data)), [Some(0); 2]);
        set(&mut board, &[(9, 3)]);
        assert_eq!([3, 4].map(|data| before(&board, 0x8001, data)), [None, Some(0)]);
        set(&mut board, &[(15, 3)]);
        assert_eq!(before(&board, 0x8001, 4), None);
        assert_eq!([0xa000, 0xa001].map(|a| before(&board, a, 0)), [Some(1), None]);
        let other = Banked::new(&cartridge(16, 64), Rambo1::M158).unwrap();
        assert_eq!(before(&other, 0xa000, 0), None);
    }

    #[test]
    fn lines_interrupt_two_cycles_later_and_short_rises_do_not_count() {
        let (mut board, mut w) = (Banked::new(&cartridge(16, 16), Rambo1::NEW).unwrap(), wires());
        (w.masked, w.now) = (false, 0);
        for (address, data) in [(0xc000, 2), (0xc001, 0), (0xe001, 0)] {
            board.write(&mut w, address, data);
        }
        let mut rise = |w: &mut Wires, at| {
            board.address_changed(w, 0x1000, at);
            board.address_changed(w, 0, at + 1);
            w.irq_low()
        };
        // It is reloaded with 3, and then counts that down.
        for at in [1000, 1000 + FILTER * DOT - 1, 2000, 3000] {
            assert_eq!(rise(&mut w, at), 0);
        }
        assert_eq!(rise(&mut w, 4000), LOW);
        assert_eq!(w.irq_at, 4000 + DELAY * CYCLE + CYCLE + CYCLE / 2);
        board.write(&mut w, 0xe000, 0);
        assert_eq!(w.irq_low(), 0);
    }

    #[test]
    fn it_counts_each_fourth_cycle_or_rises_but_never_both() {
        let (mut board, mut w) = (Banked::new(&cartridge(16, 16), Rambo1::NEW).unwrap(), wires());
        for (address, data) in [(0xc001, 1), (0xc000, 4), (0xe001, 0)] {
            board.write(&mut w, address, data);
        }
        // The step at 0 was before the write. The next one reloads it with 4 | 1 | 2.
        board.address_changed(&mut w, 0x1000, 10);
        assert_eq!((board.mapper.counts_at, board.rises_left()), (0, u32::MAX));
        board.rose_again(&w, 10);
        assert_eq!(board.mapper.counts_at, 0, "the filter sees nothing either");
        w.now = 8 * STEP * CYCLE - 1;
        board.count_cycles(&mut w);
        assert_eq!((w.irq_low(), board.interrupts_from(CYCLE)), (0, w.now + 1));
        w.now += 1;
        board.count_cycles(&mut w);
        assert_eq!(w.irq_low(), LOW);
        // And back.
        board.write(&mut w, 0xe000, 0);
        board.write(&mut w, 0xc001, 0);
        board.write(&mut w, 0xe001, 0);
        w.now += 1000 * CYCLE;
        board.count_cycles(&mut w);
        assert_eq!((w.irq_low(), board.interrupts_from(CYCLE)), (0, NEVER));
        assert!(board.mapper.next > w.now && board.mapper.next <= w.now + STEP * CYCLE);
    }

    /// The PPU and the processor run ahead by this, so it must not be more than it takes.
    #[test]
    fn it_never_interrupts_sooner_than_it_says() {
        let (mut exact, mut all) = (0, 0);
        for latch in 0..=255 {
            for count in [0, 1, 2, 3, 4, 99, 254, 255, 256] {
                for steps in [0, 15, 16, 17, 47, 48, 49, 255] {
                    for flags in 0..4 {
                        let (reload, latched_for_cycles) = (flags & 1 != 0, flags & 2 != 0);
                        let enabled = true;
                        let mut c =
                            Counter { latch, count, reload, enabled, latched_for_cycles, steps };
                        let off = Counter { enabled: false, ..c };
                        assert_eq!(off.left(), u32::MAX);
                        let (start, mut said) = (c, c.left());
                        assert!(said > 0);
                        let mut took = 0;
                        // What it says on the way has to be right too.
                        loop {
                            took += 1;
                            let due = c.step();
                            assert!(!due || said <= 1, "{start:?}, after {took}");
                            if due {
                                break;
                            }
                            assert!(c.left() + 1 >= said, "{start:?}, after {took}");
                            said = c.left();
                        }
                        assert!(start.left() <= took, "{start:?} took {took}");
                        exact += u32::from(start.left() == took);
                        all += 1;
                    }
                }
            }
        }
        assert!(exact > all / 2, "{exact} of {all}");
    }

    #[test]
    fn a_state_with_a_count_that_cannot_be_is_refused() {
        for (count, fails) in [(0x100, false), (0x101, true)] {
            let mut chip = Rambo1::NEW;
            chip.counter.count = count;
            let mut io = StateIo::save();
            Mapper::state(&mut chip, &mut io);
            let mut io = StateIo::load(io.into_bytes());
            Mapper::state(&mut chip, &mut io);
            assert_eq!(io.failed().is_some(), fails);
        }
    }
}
