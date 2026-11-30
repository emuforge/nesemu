//! Konami's VRC2, VRC3 and VRC4: mappers 21, 22, 23, 25 and 73.
//!
//! Ported from Nestopia's `NstBoardKonamiVrc2`, `NstBoardKonamiVrc3` and `NstBoardKonamiVrc4`
//! (`ATTRIBUTION.md`).

use super::counters::{Cycles, names, set_half};
use super::{HORIZONTAL, Mapper, Memory, VERTICAL};
use crate::cpu::{Clock, IrqSource, Wires};
use forge_state::{StateIo, Stateful};

/// The counter that VRC4 and Konami's later chips have. It counts cycles, or lines, which it
/// takes to be 341 dots of a third of a cycle each.
#[derive(Clone, Copy, Debug)]
pub struct VrcIrq {
    control: u8,
    latch: u8,
    count: u8,
    dots: u16,
    cycles: Cycles,
}

impl VrcIrq {
    /// The counter when the console is turned on.
    pub const NEW: Self = Self { control: 0, latch: 0, count: 0, dots: 0, cycles: Cycles::NEW };

    /// How many more cycles it counts until it interrupts. Each is three dots, and the counter
    /// counts one for each line of 341, or with a bit of the control for each cycle.
    fn left(&self) -> u32 {
        let counts = 0x100 - u32::from(self.count);
        if self.control & 4 != 0 { counts } else { (341 * counts - self.dots as u32).div_ceil(3) }
    }

    /// See [`Board::interrupts_from`](crate::board::Board::interrupts_from).
    pub fn interrupts_from(&self, cycle: Clock) -> Clock {
        self.cycles.interrupts_from(self.left(), cycle)
    }

    /// Counts each cycle until now.
    pub fn run(&mut self, wires: &mut Wires) {
        let passed = self.cycles.pass(wires, self.left() - 1);
        if self.control & 4 != 0 {
            self.count += passed as u8;
        } else {
            let dots = self.dots as u32 + 3 * passed;
            self.count += (dots / 341) as u8;
            self.dots = (dots % 341) as _;
        }
        let Self { control, latch, count, dots, cycles } = self;
        cycles.run(wires, || {
            if *control & 4 == 0 {
                if *dots < 341 - 3 {
                    *dots += 3;
                    return false;
                }
                *dots -= 341 - 3;
            }
            let over = *count == 0xff;
            *count = if over { *latch } else { *count + 1 };
            over
        });
    }

    /// Sets what it counts from.
    pub fn set_latch(&mut self, wires: &mut Wires, latch: impl FnOnce(u8) -> u8) {
        self.run(wires);
        self.latch = latch(self.latch);
    }

    /// Turns it on or off. When it is turned on, it starts again.
    pub fn set_control(&mut self, wires: &mut Wires, data: u8) {
        self.run(wires);
        self.control = data & 5;
        self.cycles.on = data & 2 != 0;
        if self.cycles.on {
            self.dots = 0;
            self.count = self.latch;
        }
        wires.clear_irq(IrqSource::Cartridge);
    }

    /// Ends its interrupt. A bit of the control says whether it goes on.
    pub fn acknowledge(&mut self, wires: &mut Wires) {
        self.run(wires);
        self.cycles.on = self.control & 1 != 0;
        wires.clear_irq(IrqSource::Cartridge);
    }

    /// Starts counting from the next frame.
    pub fn end_frame(&mut self, frame: Clock) {
        self.cycles.end_frame(frame);
    }
}

impl Stateful for VrcIrq {
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.control);
        io.io(&mut self.latch);
        io.io(&mut self.count);
        io.io(&mut self.dots);
        io.io(&mut self.cycles);
        if self.dots > 340 {
            io.fail("a line of the VRC's counter is too long");
        }
    }
}

/// VRC4, and with `FOUR` off VRC2, which has no counter: mappers 21, 22, 23 and 25. They differ
/// in which of the processor's address lines choose a register.
#[derive(Clone, Copy, Debug)]
pub struct Vrc24<const FOUR: bool> {
    patterns: [u8; 8],
    /// Whether the banks at `$8000` and `$C000` have changed places.
    swapped: bool,
    /// The bit of memory that VRC2 has at `$6000`.
    bit: u8,
    irq: VrcIrq,
    /// The address lines that are the higher and the lower bit of a register's number. These and
    /// those below never change.
    lines: [u16; 2],
    /// Whether the lowest bit of a pattern bank is not connected.
    halved: bool,
    /// How much memory is at `$6000`.
    work: usize,
}

impl<const FOUR: bool> Vrc24<FOUR> {
    const fn new(lines: [u16; 2], halved: bool, work: usize) -> Self {
        let patterns = [0, 1, 2, 3, 4, 5, 6, 7];
        Self { patterns, swapped: false, bit: 0, irq: VrcIrq::NEW, lines, halved, work }
    }

    /// The number of the register at an address, of the four that there are in 4 KiB.
    fn register(&self, address: u16) -> usize {
        let [high, low] = self.lines.map(|lines| usize::from(address & lines != 0));
        high << 1 | low
    }
}

impl Vrc24<false> {
    /// The VRC2 of mapper 22.
    pub const VRC2A: Self = Self::new([1, 2], true, 0);
    /// The VRC2 of mapper 23.
    pub const VRC2B: Self = Self::new([2, 1], false, 0);
}

impl Vrc24<true> {
    /// The VRC4 of these mappers. VRC2C is one here too, as in the base. A header without a
    /// submapper has the lines of all of them, and the most memory.
    pub fn of(mapper: u16, submapper: u8) -> Option<Self> {
        let (lines, work) = match (mapper, submapper) {
            (21, 1) => ([1 << 2, 1 << 1], 0),
            (21, 2) => ([1 << 7, 1 << 6], 0x2000),
            (21, _) => ([1 << 2 | 1 << 7, 1 << 1 | 1 << 6], 0x2000),
            (23, 1) => ([1 << 1, 1 << 0], 0),
            (23, 2) => ([1 << 3, 1 << 2], 0x800),
            (25, 1) => ([1 << 0, 1 << 1], 0x800),
            (25, 2) => ([1 << 2, 1 << 3], 0),
            (25, 3) => ([1 << 0, 1 << 1], 0x2000),
            (25, _) => ([1 << 0 | 1 << 2, 1 << 1 | 1 << 3], 0x2000),
            _ => return None,
        };
        Some(Self::new(lines, false, work))
    }
}

impl<const FOUR: bool> Mapper for Vrc24<FOUR> {
    const COUNTS: bool = FOUR;

    fn power_on(&mut self, memory: &mut Memory) {
        memory.work = vec![0; self.work].into();
        memory.work_readable = self.work != 0;
        memory.work_writable = self.work != 0;
        memory.name_banks = VERTICAL;
    }
    fn read(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16) -> Option<u8> {
        match usize::from(address).checked_sub(0x6000)? {
            0 if !FOUR => Some(self.bit),
            at => memory.work.get(at).copied(),
        }
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        if !FOUR && address == 0x6000 {
            self.bit = data & 1;
        } else if let Some(at) = usize::from(address).checked_sub(0x6000)
            && let Some(byte) = memory.work.get_mut(at)
        {
            *byte = data;
        }
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        match address >> 12 {
            9 => (!FOUR || self.register(address) < 2).then_some(1),
            0xb..=0xe => Some(0),
            _ => None,
        }
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        let register = self.register(address);
        match (address >> 12, register) {
            (8, _) => memory.map_program(if self.swapped { 2 } else { 0 }, 1, data.into()),
            (9, _) if !FOUR => {
                memory.name_banks = if data & 1 != 0 { HORIZONTAL } else { VERTICAL };
            }
            (9, 0..2) => memory.name_banks = names(data, [VERTICAL, HORIZONTAL]),
            (9, _) => {
                if self.swapped != (data & 2 != 0) {
                    self.swapped = !self.swapped;
                    memory.program_banks.swap(0, 2);
                }
            }
            (0xa, _) => memory.map_program(1, 1, data.into()),
            (page @ 0xb..=0xe, _) => {
                let slot = usize::from(page - 0xb) * 2 + (register >> 1);
                let (bank, high) = (&mut self.patterns[slot], register & 1 != 0);
                match (self.halved, high) {
                    (false, _) => set_half(bank, high, data),
                    (true, false) => *bank = *bank & 0xf8 | data >> 1 & 7,
                    (true, true) => *bank = *bank & 7 | (data & 0xf) << 3,
                }
                memory.map_patterns(slot, 1, (*bank).into());
            }
            (0xf, 0) if FOUR => self.irq.set_latch(wires, |old| old & 0xf0 | data & 0xf),
            (0xf, 1) if FOUR => self.irq.set_latch(wires, |old| old & 0xf | data << 4),
            (0xf, 2) if FOUR => self.irq.set_control(wires, data),
            (0xf, 3) if FOUR => self.irq.acknowledge(wires),
            _ => {}
        }
    }
    fn interrupts_from(&self, cycle: Clock) -> Clock {
        self.irq.interrupts_from(cycle)
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        self.irq.run(wires);
    }
    fn end_frame(&mut self, frame: Clock) {
        self.irq.end_frame(frame);
    }
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.patterns);
        if FOUR {
            io.io(&mut self.swapped);
            io.io(&mut self.irq);
        } else {
            io.io(&mut self.bit);
        }
    }
}

/// VRC3, mapper 73. Its counter of cycles has 16 bits, which are written four at a time.
#[derive(Clone, Copy, Debug)]
pub struct Vrc3 {
    count: u16,
    enabled: bool,
    cycles: Cycles,
}

impl Vrc3 {
    /// The chip when it is turned on.
    pub const NEW: Self = Self { count: 0, enabled: false, cycles: Cycles::ON };

    /// How many more cycles it counts until it interrupts.
    fn left(&self) -> u32 {
        if self.enabled { 0x1_0000 - u32::from(self.count) } else { u32::MAX }
    }
}

impl Mapper for Vrc3 {
    const COUNTS: bool = true;

    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        self.count_cycles(wires);
        match address >> 12 {
            page @ 8..=0xb => {
                let shift = 4 * (page - 8);
                self.count = self.count & !(0xf << shift) | u16::from(data & 0xf) << shift;
            }
            page @ 0xc..=0xd => {
                self.enabled = page == 0xc && data & 2 != 0;
                wires.clear_irq(IrqSource::Cartridge);
            }
            0xf => memory.map_program(0, 2, data.into()),
            _ => {}
        }
    }
    fn interrupts_from(&self, cycle: Clock) -> Clock {
        self.cycles.interrupts_from(self.left(), cycle)
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        let passed = self.cycles.pass(wires, self.left() - 1);
        if self.enabled {
            self.count += passed as u16;
        }
        let Self { count, enabled, cycles } = self;
        cycles.run(wires, || {
            if !*enabled {
                return false;
            }
            *count = count.wrapping_add(1);
            *enabled = *count != 0;
            !*enabled
        });
    }
    fn end_frame(&mut self, frame: Clock) {
        self.cycles.end_frame(frame);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
    }
}

forge_state::state_fields!(Vrc3 { count, enabled, cycles });

#[cfg(test)]
mod tests {
    use super::super::Banked;
    use super::super::tests::{cartridge, programs, wires};
    use super::*;
    use crate::board::Board;
    use crate::cpu::CYCLE;

    #[test]
    fn each_vrc_has_its_registers_at_its_own_addresses() {
        for (mapper, submapper, high, low) in
            [(21, 1, 4, 2), (21, 2, 0x80, 0x40), (23, 2, 8, 4), (25, 1, 1, 2), (25, 2, 4, 8)]
        {
            for submapper in [submapper, if mapper == 23 { submapper } else { 0 }] {
                let chip = Vrc24::<true>::of(mapper, submapper).unwrap();
                let mut board = Banked::new(&cartridge(16, 256), chip).unwrap();
                for (address, data) in [(0xc000 | high, 5), (0xc000 | high | low, 1)] {
                    board.write(&mut wires(), address, data);
                }
                assert_eq!(board.pattern(0xc00), 0x15, "{mapper}.{submapper}");
            }
        }
    }

    #[test]
    fn vrc4_swaps_its_first_and_third_banks_and_has_the_memory_of_its_board() {
        let chip = Vrc24::<true>::of(23, 2).unwrap();
        let (mut board, mut w) = (Banked::new(&cartridge(16, 8), chip).unwrap(), wires());
        for (address, data) in [(0x8000, 3), (0x9008, 2), (0x8000, 5), (0x9000, 3), (0x67ff, 9)] {
            board.write(&mut w, address, data);
        }
        assert_eq!(programs(&mut board), [14, 1, 5, 15]);
        assert_eq!(board.memory.name_banks, [1; 4]);
        assert_eq!([0x67ff, 0x6800].map(|a| board.read(&mut w, a)), [Some(9), None]);
    }

    #[test]
    fn vrc2_has_a_bit_of_memory_and_mapper_22_lacks_the_lowest_bit_of_a_pattern_bank() {
        let (mut a, mut w) = (Banked::new(&cartridge(16, 128), Vrc24::VRC2A).unwrap(), wires());
        for (address, data) in [(0xb000, 6), (0xb002, 1), (0x6000, 0xff), (0x6001, 0xff)] {
            a.write(&mut w, address, data);
        }
        assert_eq!(a.pattern(0), 11);
        assert_eq!([0x6000, 0x6001].map(|address| a.read(&mut w, address)), [Some(1), None]);
        let mut b = Banked::new(&cartridge(16, 128), Vrc24::VRC2B).unwrap();
        for (address, data) in [(0xb000, 6), (0xb001, 1)] {
            b.write(&mut w, address, data);
        }
        assert_eq!(b.pattern(0), 22);
    }

    /// Runs a board until it interrupts, and says in which cycle that is.
    fn interrupts_in<M: Mapper>(board: &mut Banked<M>, w: &mut Wires) -> Option<Clock> {
        (0..2000).find(|_| {
            w.now += CYCLE;
            board.count_cycles(w);
            w.irq_low() != 0
        })
    }

    #[test]
    fn vrc4_counts_cycles_or_lines_and_goes_on_only_when_it_was_told_to() {
        // It counts three times from $FD, and a line is 341 dots, or 113 and two thirds cycles.
        for (control, after) in [(6, 2), (2, 340)] {
            let chip = Vrc24::<true>::of(21, 1).unwrap();
            let (mut board, mut w) = (Banked::new(&cartridge(16, 8), chip).unwrap(), wires());
            w.now = 1000 * CYCLE;
            for (address, data) in [(0xf000, 0xd), (0xf002, 0xf), (0xf004, control)] {
                board.write(&mut w, address, data);
            }
            assert_eq!(interrupts_in(&mut board, &mut w), Some(after), "{control}");
            board.write(&mut w, 0xf006, 0);
            assert_eq!(w.irq_low(), 0);
            assert_eq!(interrupts_in(&mut board, &mut w), None, "it was not told to go on");
        }
    }

    #[test]
    fn vrc3_takes_its_count_in_four_parts_and_interrupts_once() {
        let (mut board, mut w) = (Banked::new(&cartridge(16, 8), Vrc3::NEW).unwrap(), wires());
        for (address, data) in
            [(0x8000, 0xd), (0x9000, 0xf), (0xa000, 0xf), (0xb000, 0xf), (0xf000, 2), (0xc000, 2)]
        {
            board.write(&mut w, address, data);
        }
        assert_eq!(programs(&mut board), [4, 5, 14, 15]);
        assert_eq!(interrupts_in(&mut board, &mut w), Some(2));
        board.write(&mut w, 0xd000, 0);
        assert_eq!(interrupts_in(&mut board, &mut w), None);
    }
}
