//! Boards that switch banks: mappers 1, 2, 3, 4, 7, 66, 118 and 206.
//!
//! Ported from Nestopia's `NstBoardMmc1`, `NstBoardUxRom`, `NstBoardCxRom`, `NstBoardMmc3`,
//! `NstBoardAxRom`, `NstBoardAcclaimMcAcc`, `NstBoardTxRom`, `NstBoardGxRom`,
//! `NstBoardNamcot34xx` and `NstTimer.hpp` (`ATTRIBUTION.md`).

use crate::board::{Board, Cartridge, LoadError, NAMES_AT_POWER_ON};
use crate::cpu::{CYCLE, Clock, IrqSource, Wires};
use crate::ppu::DOT;
use forge_state::{StateIo, Stateful};

/// Which of the cartridge's name tables is seen at each of the four addresses.
type Names = [u8; 4];
const HORIZONTAL: Names = [0, 0, 1, 1];
const VERTICAL: Names = [0, 1, 0, 1];

/// A cartridge's memory, and the banks of it that are seen.
#[derive(Clone, Debug)]
pub struct Memory {
    program: Box<[u8]>,
    /// Where each 8 KiB from `$8000` starts.
    program_banks: [usize; 4],
    patterns: Box<[u8]>,
    /// Where each 1 KiB of pattern memory starts.
    pattern_banks: [usize; 8],
    patterns_are_ram: bool,
    names: Box<[u8; 0x1000]>,
    name_banks: Names,
    four_screens: bool,
    work: Box<[u8]>,
    work_bank: usize,
    work_readable: bool,
    work_writable: bool,
    battery: bool,
}

/// Repeats the end of a memory until its size is a power of two, as the address lines that are
/// not connected do.
fn pad(data: &[u8]) -> Box<[u8]> {
    let mut data = data.to_vec();
    while !data.len().is_power_of_two() {
        let odd = 1 << data.len().trailing_zeros();
        data.extend_from_within(data.len() - odd..);
    }
    data.into()
}

impl Memory {
    fn new(cartridge: &Cartridge) -> Result<Self, LoadError> {
        let ram = cartridge.patterns.is_empty();
        let patterns =
            if ram { vec![0; cartridge.pattern_ram] } else { cartridge.patterns.clone() };
        if cartridge.program.len() < 0x4000 || patterns.len() < 0x2000 {
            return Err(LoadError::Size);
        }
        let mut memory = Self {
            program: pad(&cartridge.program),
            program_banks: [0; 4],
            patterns: pad(&patterns),
            pattern_banks: [0; 8],
            patterns_are_ram: ram,
            names: Box::new([NAMES_AT_POWER_ON; 0x1000]),
            name_banks: if cartridge.side_by_side { VERTICAL } else { HORIZONTAL },
            four_screens: cartridge.four_screens,
            work: vec![0; cartridge.work.next_multiple_of(0x2000)].into(),
            work_bank: 0,
            work_readable: cartridge.work != 0,
            work_writable: cartridge.work != 0,
            battery: cartridge.battery,
        };
        if memory.four_screens {
            memory.name_banks = [0, 1, 2, 3];
        }
        memory.map_program(0, 2, 0);
        memory.map_program(2, 2, usize::MAX);
        memory.map_patterns(0, 8, 0);
        Ok(memory)
    }

    /// Shows a bank of this many 8 KiB, from this 8 KiB after `$8000` on.
    fn map_program(&mut self, slot: usize, size: usize, bank: usize) {
        for i in 0..size {
            let at = bank.wrapping_mul(size).wrapping_add(i).wrapping_mul(0x2000);
            self.program_banks[slot + i] = at & (self.program.len() - 1);
        }
    }

    /// Shows a bank of this many 1 KiB, from this 1 KiB of pattern memory on.
    fn map_patterns(&mut self, slot: usize, size: usize, bank: usize) {
        for i in 0..size {
            self.pattern_banks[slot + i] = ((bank * size + i) * 0x400) & (self.patterns.len() - 1);
        }
    }

    /// Saves or loads all that can change. The sizes have to be the same: they are the
    /// cartridge's.
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.program_banks);
        io.io(&mut self.pattern_banks);
        io.io(&mut self.name_banks);
        io.io(&mut self.work_bank);
        io.io(&mut self.work_readable);
        io.io(&mut self.work_writable);
        io.io(&mut self.names);
        let mut sizes = (self.patterns.len(), self.work.len());
        io.io(&mut sizes);
        if sizes != (self.patterns.len(), self.work.len()) {
            return io.fail("the cartridge's memory has another size");
        }
        if self.patterns_are_ram {
            io.bytes(&mut self.patterns);
        }
        io.bytes(&mut self.work);
        // Each bank has to be in its memory, and the whole of it.
        let inside = |banks: &[usize], size: usize, memory: usize| {
            banks.iter().all(|&bank| bank % size == 0 && bank < memory)
        };
        let work = self.work.is_empty() || inside(&[self.work_bank], 0x2000, self.work.len());
        if !inside(&self.program_banks, 0x2000, self.program.len())
            || !inside(&self.pattern_banks, 0x400, self.patterns.len())
            || self.name_banks.iter().any(|&bank| bank > 3)
            || !work
            || self.work.is_empty() && (self.work_readable || self.work_writable)
        {
            io.fail("a bank is outside of the cartridge");
        }
    }

    #[inline(always)]
    fn name_at(&self, address: u16) -> usize {
        usize::from(self.name_banks[usize::from(address >> 10 & 3)]) << 10
            | usize::from(address & 0x3ff)
    }

    #[inline(always)]
    fn pattern_at(&self, address: u16) -> usize {
        self.pattern_banks[usize::from(address >> 10 & 7)] + usize::from(address & 0x3ff)
    }
}

/// What is different from one banked board to another.
pub trait Mapper: Clone + Send + 'static {
    /// Whether the board has to see each address of the PPU as soon as it is there.
    const WATCHES: bool = false;
    /// Sets the banks that are seen when the console is turned on.
    fn power_on(&mut self, _memory: &mut Memory) {}
    /// See [`Board::before_write`].
    fn before_write(&self, now: Clock, address: u16, data: u8) -> Option<Clock>;
    /// Writes to `$8000-$FFFF`.
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8);
    /// See [`Board::address_changed`].
    #[inline(always)]
    fn address_changed(&mut self, _wires: &mut Wires, _address: u16, _at: Clock) {}
    /// See [`Board::end_frame`].
    fn end_frame(&mut self, _frame: Clock) {}
    /// Saves or loads the mapper's own registers.
    fn state(&mut self, _io: &mut StateIo) {}
}

/// A board whose banks a mapper chooses.
#[derive(Clone, Debug)]
pub struct Banked<M> {
    memory: Memory,
    mapper: M,
}

impl<M: Mapper> Banked<M> {
    /// The board with this in it, as it is when it is turned on.
    pub fn new(cartridge: &Cartridge, mut mapper: M) -> Result<Self, LoadError> {
        let mut memory = Memory::new(cartridge)?;
        mapper.power_on(&mut memory);
        Ok(Self { memory, mapper })
    }
}

impl<M: Mapper> Board for Banked<M> {
    const WATCHES: bool = M::WATCHES;

    #[inline(always)]
    fn program(&mut self, address: u16) -> u8 {
        let bank = self.memory.program_banks[usize::from(address >> 13 & 3)];
        self.memory.program[bank + usize::from(address & 0x1fff)]
    }
    fn read(&mut self, _wires: &mut Wires, address: u16) -> Option<u8> {
        let m = &self.memory;
        if address < 0x6000 || m.work.is_empty() {
            return None;
        }
        // Memory that is off leaves the address on the bus.
        Some(if m.work_readable {
            m.work[m.work_bank + usize::from(address & 0x1fff)]
        } else {
            (address >> 8) as u8
        })
    }
    fn before_write(&self, now: Clock, address: u16, data: u8) -> Option<Clock> {
        if address >= 0x8000 { self.mapper.before_write(now, address, data) } else { None }
    }
    fn write(&mut self, wires: &mut Wires, address: u16, data: u8) {
        let m = &mut self.memory;
        match address {
            0x8000.. => self.mapper.write(m, wires, address, data),
            0x6000.. if m.work_writable => {
                m.work[m.work_bank + usize::from(address & 0x1fff)] = data;
            }
            _ => {}
        }
    }
    #[inline(always)]
    fn pattern(&mut self, address: u16) -> u8 {
        self.memory.patterns[self.memory.pattern_at(address)]
    }
    fn write_pattern(&mut self, address: u16, data: u8) {
        if self.memory.patterns_are_ram {
            let at = self.memory.pattern_at(address);
            self.memory.patterns[at] = data;
        }
    }
    #[inline(always)]
    fn name(&mut self, address: u16) -> u8 {
        self.memory.names[self.memory.name_at(address)]
    }
    fn write_name(&mut self, address: u16, data: u8) {
        let at = self.memory.name_at(address);
        self.memory.names[at] = data;
    }
    #[inline(always)]
    fn address_changed(&mut self, wires: &mut Wires, address: u16, at: Clock) {
        self.mapper.address_changed(wires, address, at);
    }
    fn end_frame(&mut self, frame: Clock) {
        self.mapper.end_frame(frame);
    }
    fn state(&mut self, io: &mut StateIo) {
        self.memory.state(io);
        self.mapper.state(io);
    }
    fn battery(&self) -> Option<&[u8]> {
        (self.memory.battery && !self.memory.work.is_empty()).then_some(&self.memory.work)
    }
    fn battery_mut(&mut self) -> Option<&mut [u8]> {
        (self.memory.battery && !self.memory.work.is_empty()).then_some(&mut self.memory.work)
    }
}

/// UxROM, mapper 2: the first 16 KiB of program changes, and the last is the last bank.
#[derive(Clone, Copy, Debug)]
pub struct Uxrom;

impl Mapper for Uxrom {
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, _address: u16, data: u8) {
        memory.map_program(0, 2, data.into());
    }
}

/// CNROM, mapper 3: all 8 KiB of patterns change.
#[derive(Clone, Copy, Debug)]
pub struct Cnrom;

impl Mapper for Cnrom {
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        Some(0)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, _address: u16, data: u8) {
        memory.map_patterns(0, 8, data.into());
    }
}

/// AxROM, mapper 7: all 32 KiB of program change, with one name table for the whole screen.
#[derive(Clone, Copy, Debug)]
pub struct Axrom;

impl Mapper for Axrom {
    fn power_on(&mut self, memory: &mut Memory) {
        memory.map_program(0, 4, 0);
        memory.name_banks = [0; 4];
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        Some(DOT)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, _address: u16, data: u8) {
        memory.map_program(0, 4, data.into());
        memory.name_banks = [data >> 4 & 1; 4];
    }
}

/// GxROM, mapper 66: all 32 KiB of program and all 8 KiB of patterns change.
#[derive(Clone, Copy, Debug)]
pub struct Gxrom;

impl Mapper for Gxrom {
    fn power_on(&mut self, memory: &mut Memory) {
        memory.map_program(0, 4, 0);
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        Some(0)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        // The program answers too, and a bit is set only when both set it.
        let bank = memory.program_banks[usize::from(address >> 13 & 3)];
        let data = data & memory.program[bank + usize::from(address & 0x1fff)];
        memory.map_patterns(0, 8, data.into());
        memory.map_program(0, 4, (data >> 4).into());
    }
}

/// DxROM, mapper 206: MMC3's banks, without its lines, its name tables or its other modes.
#[derive(Clone, Copy, Debug)]
pub struct Dxrom {
    control: u8,
}

impl Dxrom {
    /// The chip when it is turned on.
    pub const NEW: Self = Self { control: 0 };
}

impl Mapper for Dxrom {
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        (address & 0xe001 == 0x8001 && self.control & 7 < 6).then_some(0)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        let bank = usize::from(data);
        match (address & 0xe001, usize::from(self.control & 7)) {
            (0x8000, _) => self.control = data,
            (0x8001, i @ 0..2) => memory.map_patterns(2 * i, 2, (bank & 0x3f) >> 1),
            (0x8001, i @ 2..6) => memory.map_patterns(i + 2, 1, bank & 0x3f | 0x40),
            (0x8001, i) => memory.map_program(i - 6, 1, bank),
            _ => {}
        }
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
    }
}

forge_state::state_fields!(Dxrom { control });

/// MMC1, mapper 1, revision B2. Its registers are written one bit at a time.
#[derive(Clone, Copy, Debug)]
pub struct Mmc1 {
    /// Control, the two pattern banks, and the program bank.
    registers: [u8; 4],
    buffer: u8,
    bits: u8,
    /// Writes before this are ignored, as they come right after one that resets the buffer.
    ready_at: Clock,
}

impl Mmc1 {
    /// The chip when it is turned on.
    pub const NEW: Self = Self { registers: [0x0f, 0, 0, 0], buffer: 0, bits: 0, ready_at: 0 };

    fn update(&self, memory: &mut Memory) {
        let [control, pattern, other_pattern, program] = self.registers.map(usize::from);
        // Which of the program's 512 KiB halves is seen, on boards that large.
        let half = pattern & 0x10;
        let (first, last) = match control >> 2 & 3 {
            2 => (0, program & 0xf),
            3 => (program & 0xf, 0xf),
            _ => (program & 0xe, program & 0xf | 1),
        };
        memory.map_program(0, 2, half | first);
        memory.map_program(2, 2, half | last);
        if control & 0x10 != 0 {
            memory.map_patterns(0, 4, pattern & 0x1f);
            memory.map_patterns(4, 4, other_pattern & 0x1f);
        } else {
            memory.map_patterns(0, 4, pattern & 0x1e);
            memory.map_patterns(4, 4, pattern & 0x1f | 1);
        }
        memory.name_banks = match control & 3 {
            0 => [0; 4],
            1 => [1; 4],
            2 => VERTICAL,
            _ => HORIZONTAL,
        };
        let size = memory.work.len();
        memory.work_readable = program & 0x10 == 0 && size != 0;
        memory.work_writable = memory.work_readable;
        if size >= 0x4000 {
            let bank = pattern >> if size == 0x4000 { 3 } else { 2 };
            memory.work_bank = (bank * 0x2000) & (size - 1);
        }
    }
}

impl Mapper for Mmc1 {
    fn power_on(&mut self, memory: &mut Memory) {
        self.update(memory);
    }
    fn before_write(&self, now: Clock, address: u16, data: u8) -> Option<Clock> {
        if now < self.ready_at {
            None
        } else if data & 0x80 != 0 {
            (self.registers[0] & 0x0c != 0x0c).then_some(DOT)
        } else {
            let register = usize::from(address >> 13 & 3);
            let changes =
                self.bits == 4 && self.registers[register] != self.buffer | (data & 1) << 4;
            // Only the control register changes the name tables. The last one is the program's.
            changes.then_some([Some(DOT), Some(0), Some(0), None][register]).flatten()
        }
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        if wires.now < self.ready_at {
            return;
        }
        if data & 0x80 != 0 {
            self.ready_at = wires.now + 2 * CYCLE;
            self.buffer = 0;
            self.bits = 0;
            self.registers[0] |= 0x0c;
            self.update(memory);
            return;
        }
        self.buffer |= (data & 1) << self.bits;
        self.bits += 1;
        if self.bits == 5 {
            self.registers[usize::from(address >> 13 & 3)] = self.buffer;
            self.buffer = 0;
            self.bits = 0;
            self.update(memory);
        }
    }
    fn end_frame(&mut self, frame: Clock) {
        self.ready_at = self.ready_at.saturating_sub(frame);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
        if self.bits > 4 {
            io.fail("MMC1 has too many bits");
        }
    }
}

forge_state::state_fields!(Mmc1 { registers, buffer, bits, ready_at });

/// How long the PPU's address line 12 has to wait since it last rose, to count again.
const FILTER: Clock = 16 * DOT;

/// MMC3, mapper 4, revision B. It counts lines by the PPU's address line 12, and can interrupt.
#[derive(Clone, Copy, Debug)]
pub struct Mmc3 {
    control: u8,
    programs: [u8; 2],
    patterns: [u8; 8],
    latch: u8,
    count: u8,
    reload: bool,
    enabled: bool,
    line: bool,
    /// When a rise of the line counts again.
    counts_at: Clock,
    /// How long the line has to wait for that. It is the chip's, and never changes.
    filter: Clock,
    /// Whether the pattern banks choose the name tables too. It is the board's, and never changes.
    names_by_pattern: bool,
}

impl Mmc3 {
    /// The chip when it is turned on.
    pub const NEW: Self = Self {
        control: 0,
        programs: [0, 1],
        patterns: [0, 1, 2, 3, 4, 5, 6, 7],
        latch: 0,
        count: 0,
        reload: false,
        enabled: false,
        line: false,
        counts_at: 0,
        filter: FILTER,
        names_by_pattern: false,
    };
    /// MC-ACC, submapper 3: Acclaim's own chip. Its line has to wait longer.
    pub const MC_ACC: Self = Self { filter: 39 * DOT, ..Self::NEW };
    /// TxSROM, mapper 118: the highest bit of a pattern bank chooses a name table.
    pub const TXSROM: Self = Self { names_by_pattern: true, ..Self::NEW };

    fn update(&self, memory: &mut Memory) {
        let swapped = if self.control & 0x40 != 0 { 2 } else { 0 };
        memory.map_program(swapped, 1, self.programs[0].into());
        memory.map_program(1, 1, self.programs[1].into());
        memory.map_program(2 - swapped, 1, 0x3e);
        memory.map_program(3, 1, 0x3f);
        let swapped = if self.control & 0x80 != 0 { 4 } else { 0 };
        for (i, &bank) in self.patterns.iter().enumerate() {
            memory.map_patterns(i ^ swapped, 1, bank.into());
            if self.names_by_pattern && i ^ swapped < 4 {
                memory.name_banks[i ^ swapped] = bank >> 7 ^ 1;
            }
        }
    }
}

impl Mapper for Mmc3 {
    const WATCHES: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        memory.work_readable = false;
        memory.work_writable = false;
        self.update(memory);
    }
    fn before_write(&self, _now: Clock, address: u16, data: u8) -> Option<Clock> {
        match address & 0xe001 {
            0x8000 => ((self.control ^ data) & 0x80 != 0).then_some(0),
            0x8001 => (self.control & 7 < 6).then_some(0),
            0xa000 => Some(DOT),
            0xa001 => None,
            _ => Some(0),
        }
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        match address & 0xe001 {
            0x8000 => {
                self.control = data;
                self.update(memory);
            }
            0x8001 => {
                match usize::from(self.control & 7) {
                    i @ 0..2 => {
                        self.patterns[2 * i] = data & 0xfe;
                        self.patterns[2 * i + 1] = data | 1;
                    }
                    i @ 2..6 => self.patterns[i + 2] = data,
                    i => self.programs[i - 6] = data & 0x3f,
                }
                self.update(memory);
            }
            0xa000 if !memory.four_screens && !self.names_by_pattern => {
                memory.name_banks = if data & 1 != 0 { HORIZONTAL } else { VERTICAL };
            }
            0xa000 => {}
            0xa001 => {
                memory.work_readable = data & 0x80 != 0 && !memory.work.is_empty();
                memory.work_writable = memory.work_readable && data & 0x40 == 0;
            }
            0xc000 => self.latch = data,
            0xc001 => self.reload = true,
            0xe000 => {
                self.enabled = false;
                wires.clear_irq(IrqSource::Cartridge);
            }
            _ => self.enabled = true,
        }
    }
    #[inline(always)]
    fn address_changed(&mut self, wires: &mut Wires, address: u16, at: Clock) {
        let before = std::mem::replace(&mut self.line, address & 0x1000 != 0);
        if before || !self.line {
            return;
        }
        let counts = at >= self.counts_at;
        self.counts_at = at + self.filter;
        if !counts {
            return;
        }
        if self.count == 0 || self.reload {
            self.count = self.latch;
        } else {
            self.count -= 1;
        }
        self.reload = false;
        if self.count == 0 && self.enabled {
            wires.irq(IrqSource::Cartridge, at);
        }
    }
    fn end_frame(&mut self, frame: Clock) {
        self.counts_at = self.counts_at.saturating_sub(frame);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
    }
}

forge_state::state_fields!(Mmc3 {
    control,
    programs,
    patterns,
    latch,
    count,
    reload,
    enabled,
    line,
    counts_at,
});

#[cfg(test)]
mod tests {
    use super::*;

    /// A cartridge whose every 8 KiB of program, and 1 KiB of patterns, is full of its number.
    fn cartridge(program: usize, patterns: usize) -> Cartridge {
        let full = |n: usize, size| (0..n).flat_map(|i| vec![i as u8; size]).collect();
        Cartridge {
            mapper: 0,
            submapper: 0,
            side_by_side: true,
            four_screens: false,
            program: full(program, 0x2000),
            patterns: full(patterns, 0x400),
            pattern_ram: 0x2000,
            work: 0x2000,
            battery: true,
        }
    }

    fn wires() -> Wires {
        crate::cpu::Cpu::new(Box::new([0; 0x800]), 1000).wires
    }

    fn programs<M: Mapper>(board: &mut Banked<M>) -> [u8; 4] {
        [0x8000, 0xa000, 0xc000, 0xe000].map(|a| board.program(a))
    }

    #[test]
    fn the_last_bank_is_the_end_of_a_program_of_any_size() {
        let mut board = Banked::new(&cartridge(48, 8), Mmc3::NEW).unwrap();
        assert_eq!(programs(&mut board), [0, 1, 46, 47]);
        let mut board = Banked::new(&cartridge(16, 8), Uxrom).unwrap();
        board.write(&mut wires(), 0x8000, 3);
        assert_eq!(programs(&mut board), [6, 7, 14, 15]);
    }

    #[test]
    fn mmc1_takes_five_bits_and_ignores_a_write_right_after_a_reset() {
        let (mut board, mut w) = (Banked::new(&cartridge(16, 32), Mmc1::NEW).unwrap(), wires());
        assert_eq!(programs(&mut board), [0, 1, 14, 15]);
        w.now = 100;
        board.write(&mut w, 0x8000, 0x80);
        w.now += CYCLE;
        board.write(&mut w, 0xe000, 1);
        for bit in [1, 0, 1, 0, 0] {
            w.now += 2 * CYCLE;
            board.write(&mut w, 0xe000, bit);
        }
        assert_eq!(programs(&mut board), [10, 11, 14, 15], "bank 5, and not a bit more");
    }

    #[test]
    fn mmc3_swaps_its_halves_and_keeps_the_last_bank() {
        let (mut board, mut w) = (Banked::new(&cartridge(16, 16), Mmc3::NEW).unwrap(), wires());
        board.write(&mut w, 0x8000, 0xc6);
        board.write(&mut w, 0x8001, 5);
        assert_eq!(programs(&mut board), [14, 1, 5, 15]);
        assert_eq!((board.pattern(0x1000), board.pattern(0)), (0, 4));
    }

    #[test]
    fn mmc3_interrupts_after_the_lines_it_was_told_and_filters_short_rises() {
        let (mut board, mut w) = (Banked::new(&cartridge(16, 16), Mmc3::NEW).unwrap(), wires());
        for (address, data) in [(0xc000, 2), (0xc001, 0), (0xe001, 0)] {
            board.write(&mut w, address, data);
        }
        let mut rise = |w: &mut Wires, at| {
            board.address_changed(w, 0x1000, at);
            board.address_changed(w, 0, at + 1);
        };
        rise(&mut w, 1000);
        rise(&mut w, 1000 + FILTER - 1);
        rise(&mut w, 3000);
        assert_eq!(w.irq_low(), 0);
        rise(&mut w, 5000);
        assert_eq!(w.irq_low(), IrqSource::Cartridge as u8);
        board.write(&mut w, 0xe000, 0);
        assert_eq!(w.irq_low(), 0);
    }

    #[test]
    fn mc_acc_waits_longer_than_mmc3_before_a_rise_counts_again() {
        let lines = |chip: Mmc3| {
            let (mut board, mut w) = (Banked::new(&cartridge(16, 16), chip).unwrap(), wires());
            for (address, data) in [(0xc000, 1), (0xc001, 0), (0xe001, 0)] {
                board.write(&mut w, address, data);
            }
            for at in [1000, 1000 + 20 * DOT] {
                board.address_changed(&mut w, 0x1000, at);
                board.address_changed(&mut w, 0, at + 1);
            }
            w.irq_low()
        };
        assert_eq!(lines(Mmc3::NEW), IrqSource::Cartridge as u8);
        assert_eq!(lines(Mmc3::MC_ACC), 0);
    }

    #[test]
    fn txsrom_chooses_name_tables_with_the_pattern_banks_that_are_seen_first() {
        let mut board = Banked::new(&cartridge(16, 128), Mmc3::TXSROM).unwrap();
        let mut w = wires();
        let mut set = |board: &mut Banked<Mmc3>, control: u8, bank| {
            board.write(&mut w, 0x8000, control);
            board.write(&mut w, 0x8001, bank);
        };
        set(&mut board, 0, 0x80);
        assert_eq!(board.memory.name_banks, [0, 0, 1, 1]);
        set(&mut board, 0x82, 0x80);
        assert_eq!(board.memory.name_banks, [0, 1, 1, 1]);
        board.write(&mut wires(), 0xa000, 1);
        assert_eq!(board.memory.name_banks, [0, 1, 1, 1], "this board has no such register");
    }

    #[test]
    fn gxrom_takes_only_the_bits_that_its_program_also_has() {
        let mut board = Banked::new(&cartridge(16, 32), Gxrom).unwrap();
        assert_eq!(programs(&mut board), [0, 1, 2, 3]);
        // Bank 3 has only threes there.
        board.write(&mut wires(), 0xe000, 0x32);
        assert_eq!((programs(&mut board), board.pattern(0)), ([0, 1, 2, 3], 16));
        board.memory.program[0x10] = 0xff;
        board.write(&mut wires(), 0x8010, 0x31);
        assert_eq!((programs(&mut board), board.pattern(0)), ([12, 13, 14, 15], 8));
    }

    #[test]
    fn dxrom_has_small_patterns_in_the_second_half_and_two_program_banks() {
        let (mut board, mut w) = (Banked::new(&cartridge(16, 128), Dxrom::NEW).unwrap(), wires());
        for (register, bank) in [(0, 5), (2, 3), (6, 9), (7, 4)] {
            board.write(&mut w, 0x8000, register);
            board.write(&mut w, 0x8001, bank);
        }
        assert_eq!(programs(&mut board), [9, 4, 14, 15]);
        assert_eq!([0, 0x400, 0x1000].map(|a| board.pattern(a)), [4, 5, 0x43]);
        // Nothing but the first 8 KiB has registers.
        board.write(&mut w, 0xa000, 1);
        assert_eq!(board.memory.name_banks, VERTICAL);
    }

    #[test]
    fn work_memory_is_kept_only_with_a_battery_and_mmc3_can_protect_it() {
        let (mut board, mut w) = (Banked::new(&cartridge(16, 16), Mmc3::NEW).unwrap(), wires());
        for (control, kept) in [(0, 0), (0x80, 7), (0xc0, 7)] {
            board.write(&mut w, 0xa001, control);
            board.write(&mut w, 0x6005, if control == 0xc0 { 9 } else { 7 });
            assert_eq!(board.battery().unwrap()[5], kept);
        }
        let no_battery = Cartridge { battery: false, ..cartridge(16, 16) };
        assert!(Banked::new(&no_battery, Uxrom).unwrap().battery().is_none());
    }
}
