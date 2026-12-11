//! Boards that switch banks: mappers 1, 2, 3, 4, 7, 9, 10, 13, 34, 37, 47, 66, 76, 88, 95, 118,
//! 119, 154, 155 and 206. Those of other mappers are in modules of their own.
//!
//! Ported from Nestopia's `NstBoardMmc1`, `NstBoardUxRom`, `NstBoardCxRom`, `NstBoardMmc3`,
//! `NstBoardAxRom`, `NstBoardAcclaimMcAcc`, `NstBoardTxRom`, `NstBoardGxRom`,
//! `NstBoardNamcot34xx`, `NstBoardMmc2`, `NstBoardMmc6`, `NstBoardBxRom`, `NstBoardQj`,
//! `NstBoardMmc4`, `NstBoardZz` and `NstTimer.hpp` (`ATTRIBUTION.md`).

use crate::board::{Board, Cartridge, LoadError, NAMES_AT_POWER_ON};
use crate::cpu::{Clock, IrqSource, Wires};
use crate::sound::Played;
use forge_state::{StateIo, Stateful};

pub mod bandai;
pub mod banks;
pub mod camerica;
pub mod china;
pub mod counters;
pub mod few;
pub mod konami;
pub mod korea;
pub mod latches;
pub mod mmc3_like;
mod mmc3_outer;
pub mod mmc5;
pub mod mmc5_sound;
pub mod multicarts;
pub mod n163;
pub mod nanjing;
pub mod ntdec;
pub mod sachen;
pub mod shared;
pub mod sunsoft5b;
pub mod tengen;
pub mod vrc5;
pub mod vrc6;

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
    /// Where the patterns that can be written start. Those before are the cartridge's.
    pattern_ram: usize,
    /// Whether a header says that the program answers writes too: submapper 2 of mappers 2, 3,
    /// 7 and 11.
    conflicts: bool,
    /// Four name tables, or more when a board has its own besides the console's.
    names: Box<[u8]>,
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
        let patterns = pad(&patterns);
        let mut memory = Self {
            program: pad(&cartridge.program),
            program_banks: [0; 4],
            pattern_ram: if ram { 0 } else { patterns.len() },
            conflicts: matches!(cartridge.mapper, 2 | 3 | 7 | 11) && cartridge.submapper == 2,
            patterns,
            pattern_banks: [0; 8],
            names: vec![NAMES_AT_POWER_ON; 0x1000].into(),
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

    /// Puts the name tables side by side at power-on, for a board that chooses how they are
    /// arranged. What a header says of them means nothing then, and what the hardware starts with
    /// is not known. This is what the base does when nothing else says it: Juvei Quest reads one
    /// that it has not cleared if they are the other way around.
    fn start_side_by_side(&mut self) {
        if !self.four_screens {
            self.name_banks = VERTICAL;
        }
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
        let memory = if self.pattern_ram == 0 { self.patterns.len() } else { self.pattern_ram };
        for i in 0..size {
            self.pattern_banks[slot + i] = ((bank * size + i) * 0x400) & (memory - 1);
        }
    }

    /// Adds memory for patterns beside those of the cartridge. Its size is a power of two.
    fn add_pattern_ram(&mut self, size: usize) {
        let mut patterns = self.patterns.to_vec();
        patterns.resize(self.pattern_ram + size, 0);
        self.patterns = patterns.into();
    }

    /// Shows 1 KiB of the memory that was added.
    fn map_pattern_ram(&mut self, slot: usize, bank: usize) {
        let size = self.patterns.len() - self.pattern_ram;
        self.pattern_banks[slot] = self.pattern_ram + ((bank * 0x400) & (size - 1));
    }

    /// Adds as much again as the cartridge has patterns, to be seen while those are off. It is
    /// all `$FF`, and cannot be written.
    fn add_no_patterns(&mut self) {
        let size = self.patterns.len();
        let mut patterns = self.patterns.to_vec();
        patterns.resize(2 * size, 0xff);
        self.patterns = patterns.into();
        self.pattern_ram = 2 * size;
    }

    /// Shows the first 8 KiB of patterns, or what [`Memory::add_no_patterns`] added.
    fn show_patterns(&mut self, shown: bool) {
        self.map_patterns(0, 8, if shown { 0 } else { self.patterns.len() / 0x4000 });
    }

    /// What is on the bus when the program answers a write too: a bit is set only when both
    /// set it. Not every one of the boards that can have this does.
    fn conflict(&self, address: u16, data: u8) -> u8 {
        let bank = self.program_banks[usize::from(address >> 13 & 3)];
        data & self.program[bank + usize::from(address & 0x1fff)]
    }

    /// What is on the bus in a write, if the header says whether the program answers too.
    fn written(&self, address: u16, data: u8) -> u8 {
        if self.conflicts { self.conflict(address, data) } else { data }
    }

    fn read_work(&self, address: u16) -> Option<u8> {
        if address < 0x6000 || self.work.is_empty() {
            return None;
        }
        // Memory that is off leaves the address on the bus.
        Some(if self.work_readable {
            self.work[self.work_bank + usize::from(address & 0x1fff)]
        } else {
            (address >> 8) as u8
        })
    }

    fn write_work(&mut self, address: u16, data: u8) {
        if address >= 0x6000 && self.work_writable {
            self.work[self.work_bank + usize::from(address & 0x1fff)] = data;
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
        if let Some((four, more)) = self.names.split_first_chunk_mut::<0x1000>() {
            io.io(four);
            if !more.is_empty() {
                io.bytes(more);
            }
        }
        let mut sizes = (self.patterns.len(), self.work.len());
        io.io(&mut sizes);
        if sizes != (self.patterns.len(), self.work.len()) {
            return io.fail("the cartridge's memory has another size");
        }
        if self.pattern_ram < self.patterns.len() {
            io.bytes(&mut self.patterns[self.pattern_ram..]);
        }
        io.bytes(&mut self.work);
        // Each bank has to be in its memory, and the whole of it.
        let inside = |banks: &[usize], size: usize, memory: usize| {
            banks.iter().all(|&bank| bank % size == 0 && bank < memory)
        };
        let work = self.work.is_empty() || inside(&[self.work_bank], 0x2000, self.work.len());
        if !inside(&self.program_banks, 0x2000, self.program.len())
            || !inside(&self.pattern_banks, 0x400, self.patterns.len())
            || self.name_banks.iter().any(|&bank| usize::from(bank) >= self.names.len() / 0x400)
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
    /// See [`Board::LINES`].
    const LINES: bool = false;
    /// Whether the board counts the processor's cycles.
    const COUNTS: bool = false;
    /// Whether the board has any of what is asked at each read, and so needs code of its own:
    /// `program_read`, `program_was_read`, `before_read`, `name_in_patterns` and `pattern_read`.
    const READS: bool = false;
    /// Sets the banks that are seen when the console is turned on.
    fn power_on(&mut self, _memory: &mut Memory) {}
    /// See [`Board::before_write`].
    fn before_write(&self, now: Clock, address: u16, data: u8) -> Option<Clock>;
    /// Writes to `$8000-$FFFF`.
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8);
    /// Reads `$4020-$7FFF`.
    fn read(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16) -> Option<u8> {
        memory.read_work(address)
    }
    /// See [`Board::before_write`], for `$4020-$7FFF`.
    fn before_write_low(&self, _address: u16) -> Option<Clock> {
        None
    }
    /// Writes to `$4020-$7FFF`.
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        memory.write_work(address, data);
    }
    /// The processor is about to read this address of the program.
    #[inline(always)]
    fn program_read(&mut self, _memory: &mut Memory, _address: u16) {}
    /// This was read there.
    #[inline(always)]
    fn program_was_read(&mut self, _memory: &mut Memory, _address: u16, _data: u8) {}
    /// See [`Board::before_read`].
    #[inline(always)]
    fn before_read(&self, _address: u16) -> Option<Clock> {
        None
    }
    /// Where in the patterns this address of a name table is, if it is there.
    #[inline(always)]
    fn name_in_patterns(&self, _memory: &Memory, _address: u16) -> Option<usize> {
        None
    }
    /// The PPU has just read this address of pattern memory.
    #[inline(always)]
    fn pattern_read(&mut self, _memory: &mut Memory, _address: u16) {}
    /// See [`Board::address_changed`].
    #[inline(always)]
    fn address_changed(&mut self, _: &mut Memory, _: &mut Wires, _address: u16, _at: Clock) {}
    /// See [`Board::rose_again`].
    #[inline(always)]
    fn rose_again(&mut self, _wires: &Wires, _at: Clock) {}
    /// See [`Board::rises_left`].
    #[inline(always)]
    fn rises_left(&self) -> u32 {
        0
    }
    /// See [`Board::add_sound`].
    fn add_sound(&mut self, _now: Clock, _samples: &mut [i16]) {}
    /// See [`Board::set_sound_limit`].
    fn set_sound_limit(&mut self, _limit: Clock) {}
    /// See [`Board::count_cycles`].
    fn count_cycles(&mut self, _wires: &mut Wires) {}
    /// See [`Board::interrupts_from`].
    fn interrupts_from(&self, _cycle: Clock) -> Clock {
        0
    }
    /// See [`Board::end_frame`].
    fn end_frame(&mut self, _frame: Clock) {}
    /// See [`Board::reset`]. Time has started again.
    fn reset(&mut self, _memory: &mut Memory) {}
    /// Saves or loads the mapper's own registers.
    fn state(&mut self, _io: &mut StateIo) {}
    /// See [`Board::state_version`].
    fn state_version(&self) -> u32 {
        1
    }
    /// See [`Board::added_state`].
    fn added_state(&mut self, _io: &mut StateIo, _version: u32, _played: Played) {}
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
    const COUNTS: bool = M::COUNTS;
    const LINES: bool = M::LINES;
    const STEADY: bool = !M::READS && (!M::WATCHES || M::LINES);
    const TIMED: bool = M::COUNTS;
    const KEYED: bool = Self::STEADY;
    const PLAIN: bool = Self::STEADY;

    #[inline(always)]
    fn program(&mut self, address: u16) -> u8 {
        self.mapper.program_read(&mut self.memory, address);
        let bank = self.memory.program_banks[usize::from(address >> 13 & 3)];
        let data = self.memory.program[bank + usize::from(address & 0x1fff)];
        self.mapper.program_was_read(&mut self.memory, address, data);
        data
    }
    #[inline(always)]
    fn before_read(&self, address: u16) -> Option<Clock> {
        self.mapper.before_read(address)
    }
    #[inline(always)]
    fn program_ahead(&self, address: u16) -> Option<&[u8; 4]> {
        let at = usize::from(address & 0x1fff);
        if at > 0x2000 - 4 {
            return None;
        }
        let bank = self.memory.program_banks[usize::from(address >> 13 & 3)];
        self.memory.program.get(bank + at..)?.first_chunk()
    }
    fn read(&mut self, wires: &mut Wires, address: u16) -> Option<u8> {
        self.mapper.read(&mut self.memory, wires, address)
    }
    fn before_write(&self, now: Clock, address: u16, data: u8) -> Option<Clock> {
        if address >= 0x8000 {
            self.mapper.before_write(now, address, data)
        } else {
            self.mapper.before_write_low(address)
        }
    }
    fn write(&mut self, wires: &mut Wires, address: u16, data: u8) {
        let m = &mut self.memory;
        match address {
            0x8000.. => self.mapper.write(m, wires, address, data),
            _ => self.mapper.write_low(m, wires, address, data),
        }
    }
    #[inline(always)]
    fn pattern(&mut self, address: u16) -> u8 {
        let data = self.memory.patterns[self.memory.pattern_at(address)];
        self.mapper.pattern_read(&mut self.memory, address);
        data
    }
    #[inline(always)]
    fn places(&self, address: u16, table: u16) -> ([u8; 2], [u32; 4]) {
        let names =
            [address, address ^ 0x400].map(|a| self.memory.name_banks[usize::from(a >> 10 & 3)]);
        let first = usize::from(table >> 10 & 4);
        (names, [0, 1, 2, 3].map(|i| (self.memory.pattern_banks[first + i] >> 10) as u32))
    }
    #[inline(always)]
    fn name_table(&self, address: u16) -> &[u8; 0x400] {
        let at = self.memory.name_at(address & !0x3ff);
        self.memory.names[at..].first_chunk().expect("a whole table")
    }
    #[inline(always)]
    fn pattern_bank(&self, address: u16) -> &[u8; 0x400] {
        let at = self.memory.pattern_at(address & !0x3ff);
        self.memory.patterns[at..].first_chunk().expect("a whole bank")
    }
    fn write_pattern(&mut self, address: u16, data: u8) {
        let at = self.memory.pattern_at(address);
        if at >= self.memory.pattern_ram {
            self.memory.patterns[at] = data;
        }
    }
    #[inline(always)]
    fn name(&mut self, address: u16) -> u8 {
        match self.mapper.name_in_patterns(&self.memory, address) {
            Some(at) => self.memory.patterns[at],
            None => self.memory.names[self.memory.name_at(address)],
        }
    }
    fn write_name(&mut self, address: u16, data: u8) {
        if self.mapper.name_in_patterns(&self.memory, address).is_none() {
            let at = self.memory.name_at(address);
            self.memory.names[at] = data;
        }
    }
    #[inline(always)]
    fn address_changed(&mut self, wires: &mut Wires, address: u16, at: Clock) {
        self.mapper.address_changed(&mut self.memory, wires, address, at);
    }
    #[inline(always)]
    fn rose_again(&mut self, wires: &Wires, at: Clock) {
        self.mapper.rose_again(wires, at);
    }
    #[inline(always)]
    fn rises_left(&self) -> u32 {
        self.mapper.rises_left()
    }
    fn add_sound(&mut self, now: Clock, samples: &mut [i16]) {
        self.mapper.add_sound(now, samples);
    }
    fn set_sound_limit(&mut self, limit: Clock) {
        self.mapper.set_sound_limit(limit);
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        self.mapper.count_cycles(wires);
    }
    #[inline(always)]
    fn interrupts_from(&self, cycle: Clock) -> Clock {
        self.mapper.interrupts_from(cycle)
    }
    fn end_frame(&mut self, frame: Clock) {
        self.mapper.end_frame(frame);
    }
    fn reset(&mut self) {
        self.mapper.end_frame(Clock::MAX);
        self.mapper.reset(&mut self.memory);
    }
    fn state(&mut self, io: &mut StateIo) {
        self.memory.state(io);
        self.mapper.state(io);
    }
    fn state_version(&self) -> u32 {
        self.mapper.state_version()
    }
    fn added_state(&mut self, io: &mut StateIo, version: u32, played: Played) {
        self.mapper.added_state(io, version, played);
    }
    fn battery(&self) -> Option<&[u8]> {
        (self.memory.battery && !self.memory.work.is_empty()).then_some(&self.memory.work)
    }
    fn battery_mut(&mut self) -> Option<&mut [u8]> {
        (self.memory.battery && !self.memory.work.is_empty()).then_some(&mut self.memory.work)
    }
}

/// NROM, mapper 0, with memory on the cartridge, as Family BASIC has. Nothing changes its banks.
#[derive(Clone, Copy, Debug)]
pub struct NromWork;

impl Mapper for NromWork {
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, _: &mut Memory, _: &mut Wires, _: u16, _: u8) {}
}

/// UxROM, mapper 2: the first 16 KiB of program changes, and the last is the last bank.
#[derive(Clone, Copy, Debug)]
pub struct Uxrom;

impl Mapper for Uxrom {
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        memory.map_program(0, 2, memory.written(address, data).into());
    }
}

/// CNROM, mapper 3: all 8 KiB of patterns change.
#[derive(Clone, Copy, Debug)]
pub struct Cnrom;

impl Mapper for Cnrom {
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        Some(0)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        memory.map_patterns(0, 8, memory.written(address, data).into());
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
        Some(1)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        let data = memory.written(address, data);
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
        let data = memory.conflict(address, data);
        memory.map_patterns(0, 8, data.into());
        memory.map_program(0, 4, (data >> 4).into());
    }
}

/// BNROM, mapper 34 without patterns: all 32 KiB of program change.
#[derive(Clone, Copy, Debug)]
pub struct Bnrom;

impl Mapper for Bnrom {
    fn power_on(&mut self, memory: &mut Memory) {
        memory.map_program(0, 4, 0);
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        memory.map_program(0, 4, memory.conflict(address, data).into());
    }
}

/// CPROM, mapper 13: the second 4 KiB of patterns change. All 16 KiB of them are memory.
#[derive(Clone, Copy, Debug)]
pub struct Cprom;

impl Mapper for Cprom {
    fn power_on(&mut self, memory: &mut Memory) {
        memory.map_patterns(4, 4, 0);
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        Some(0)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        memory.map_patterns(4, 4, memory.conflict(address, data).into());
    }
}

/// MMC2, mapper 9. Two tiles in each half of the patterns choose its bank when they are read.
/// MMC4, mapper 10, is the same with larger banks of program.
#[derive(Clone, Copy, Debug)]
pub struct Mmc2 {
    /// Two banks for each half.
    banks: [u8; 4],
    /// Which of the banks each half shows.
    chosen: [u8; 2],
    /// Whether it is MMC4. It never changes.
    mmc4: bool,
}

impl Mmc2 {
    /// The chip when it is turned on.
    pub const NEW: Self = Self { banks: [0; 4], chosen: [0, 2], mmc4: false };
    /// MMC4 when it is turned on.
    pub const MMC4: Self = Self { mmc4: true, ..Self::NEW };
}

impl Mapper for Mmc2 {
    const READS: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        memory.map_program(0, 4, usize::MAX);
        memory.start_side_by_side();
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        match address {
            0xb000..0xf000 => Some(0),
            0xf000.. => Some(1),
            _ => None,
        }
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        match address {
            0xa000..0xb000 => memory.map_program(0, if self.mmc4 { 2 } else { 1 }, data.into()),
            0xb000..0xf000 => {
                self.banks[usize::from(address - 0xb000) >> 12] = data;
                for (half, chosen) in self.chosen.into_iter().enumerate() {
                    memory.map_patterns(4 * half, 4, self.banks[usize::from(chosen)].into());
                }
            }
            0xf000.. => memory.name_banks = if data & 1 != 0 { HORIZONTAL } else { VERTICAL },
            _ => {}
        }
    }
    #[inline(always)]
    fn pattern_read(&mut self, memory: &mut Memory, address: u16) {
        let second = match address & 0xff8 {
            0xfd8 => 0,
            0xfe8 => 1,
            _ => return,
        };
        let half = usize::from(address >> 12 & 1);
        let chosen = 2 * half + second;
        self.chosen[half] = chosen as u8;
        memory.map_patterns(4 * half, 4, self.banks[chosen].into());
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
        if self.chosen[0] > 1 || !(2..4).contains(&self.chosen[1]) {
            io.fail("MMC2 shows a bank that it does not have");
        }
    }
}

forge_state::state_fields!(Mmc2 { banks, chosen });

/// The boards that have this chip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Namco {
    Dxrom,
    N3446,
    N3425,
    N34xx,
}

/// DxROM, mapper 206: MMC3's banks, without its lines, its name tables or its other modes. Mapper
/// 88 is the same, with 128 KiB of patterns.
#[derive(Clone, Copy, Debug)]
pub struct Dxrom {
    control: u8,
    /// What is different. It never changes.
    board: Namco,
}

impl Dxrom {
    /// The chip when it is turned on.
    pub const NEW: Self = Self { control: 0, board: Namco::Dxrom };
    /// Namco 3446, mapper 76: only the last four pattern registers, for 2 KiB each.
    pub const N3446: Self = Self { board: Namco::N3446, ..Self::NEW };
    /// Namco 3425, mapper 95: a bit of the pattern banks chooses the name tables.
    pub const N3425: Self = Self { board: Namco::N3425, ..Self::NEW };
    /// Mapper 154: a bit of what is written to an even address chooses the one name table.
    pub const N34XX: Self = Self { board: Namco::N34xx, ..Self::NEW };
}

impl Mapper for Dxrom {
    fn power_on(&mut self, memory: &mut Memory) {
        if matches!(self.board, Namco::N3425 | Namco::N34xx) {
            memory.name_banks = [0; 4];
        }
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        if self.board == Namco::N34xx && address & 1 == 0 {
            return Some(1);
        }
        (address & 0xe001 == 0x8001 && self.control & 7 < 6).then_some(0)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        if self.board == Namco::N34xx && address & 1 == 0 {
            memory.name_banks = [data >> 6 & 1; 4];
            self.control = data;
            return;
        }
        let (register, bank) = (usize::from(self.control & 7), usize::from(data));
        match (address & 0xe001, register) {
            (0x8000, _) => self.control = data,
            (0x8001, 6..) => memory.map_program(register - 6, 1, bank),
            (0x8001, _) if self.board == Namco::N3446 => {
                if register >= 2 {
                    memory.map_patterns(2 * (register - 2), 2, bank & 0x3f);
                }
            }
            (0x8001, _) => {
                if self.board == Namco::N3425 {
                    memory.name_banks[register / 2] = data >> 5 & 1;
                }
                if register < 2 {
                    memory.map_patterns(2 * register, 2, (bank & 0x3f) >> 1);
                } else {
                    memory.map_patterns(register + 2, 1, bank & 0x3f | 0x40);
                }
            }
            _ => {}
        }
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
    }
}

forge_state::state_fields!(Dxrom { control });

/// MMC1, mapper 1, revision B2. Its registers are written one bit at a time.
///
/// MMC1A, mapper 155, always has its memory. The bit that turns a B's off has the bank's highest
/// bit choose the half of 256 KiB that all of the program is from, with the fixed bank too. The
/// base has only the first of these. See <https://www.nesdev.org/wiki/MMC1>.
#[derive(Clone, Copy, Debug)]
pub struct Mmc1 {
    /// Control, the two pattern banks, and the program bank.
    registers: [u8; 4],
    buffer: u8,
    bits: u8,
    /// Writes before this are ignored, as they come right after one that resets the buffer.
    ready_at: Clock,
    /// Whether it is MMC1A. It never changes.
    is_a: bool,
}

impl Mmc1 {
    /// The chip when it is turned on.
    pub const NEW: Self =
        Self { registers: [0x0f, 0, 0, 0], buffer: 0, bits: 0, ready_at: 0, is_a: false };
    /// MMC1A when it is turned on.
    pub const MMC1A: Self = Self { is_a: true, ..Self::NEW };

    fn update(&self, memory: &mut Memory) {
        let [control, pattern, other_pattern, program] = self.registers.map(usize::from);
        // Which of the program's 512 KiB halves is seen, on boards that large.
        let half = pattern & 0x10;
        let (first, last) = match control >> 2 & 3 {
            2 => (0, program & 0xf),
            3 => (program & 0xf, 0xf),
            _ => (program & 0xe, program & 0xf | 1),
        };
        let [first, last] = [first, last].map(|bank| {
            let direct = self.is_a && program & 0x10 != 0;
            if direct { bank & 7 | program & 8 } else { bank }
        });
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
        memory.work_readable = (self.is_a || program & 0x10 == 0) && size != 0;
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
            (self.registers[0] & 0x0c != 0x0c).then_some(1)
        } else {
            let register = usize::from(address >> 13 & 3);
            let changes =
                self.bits == 4 && self.registers[register] != self.buffer | (data & 1) << 4;
            // Only the control register changes the name tables. The last one is the program's.
            changes.then_some([Some(1), Some(0), Some(0), None][register]).flatten()
        }
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        if wires.now < self.ready_at {
            return;
        }
        if data & 0x80 != 0 {
            self.ready_at = wires.now + 2 * wires.cycle;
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

/// How many dots the PPU's address line 12 has to wait since it last rose, to count again.
const FILTER: Clock = 16;

/// MMC3's counter of lines, which other boards have too. It counts when the PPU's address line 12
/// rises, and can interrupt.
#[derive(Clone, Copy, Debug)]
pub struct Lines {
    latch: u8,
    count: u8,
    reload: bool,
    enabled: bool,
    line: bool,
    /// When a rise of the line counts again.
    counts_at: Clock,
    /// How many dots the line has to wait for that. It is the chip's, and never changes.
    filter: Clock,
    /// Whether it interrupts again each time that it counts from 0 to 0. Revision A does not.
    /// It is the chip's, and never changes.
    repeats: bool,
    /// How many cycles later its interrupt is. It is the board's, and never changes.
    delay: Clock,
}

impl Lines {
    /// MMC3's, revision B, when it is turned on.
    const NEW: Self = Self {
        latch: 0,
        count: 0,
        reload: false,
        enabled: false,
        line: false,
        counts_at: 0,
        filter: FILTER,
        repeats: true,
        delay: 0,
    };

    /// See [`Board::address_changed`].
    #[inline(always)]
    fn address_changed(&mut self, wires: &mut Wires, address: u16, at: Clock) {
        let before = std::mem::replace(&mut self.line, address & 0x1000 != 0);
        if before || !self.line {
            return;
        }
        let counts = at >= self.counts_at;
        self.counts_at = at + self.filter * wires.dot;
        if !counts {
            return;
        }
        let counted = self.count != 0 || self.reload;
        if self.count == 0 || self.reload {
            self.count = self.latch;
        } else {
            self.count -= 1;
        }
        self.reload = false;
        if (counted || self.repeats) && self.count == 0 && self.enabled {
            wires.irq(IrqSource::Cartridge, at + self.delay * wires.cycle);
        }
    }

    /// See [`Board::rose_again`].
    #[inline(always)]
    fn rose_again(&mut self, wires: &Wires, at: Clock) {
        self.line = true;
        self.counts_at = at + self.filter * wires.dot;
    }

    /// See [`Board::rises_left`]. Revision A may need more.
    #[inline(always)]
    fn rises_left(&self) -> u32 {
        match self {
            Self { enabled: false, .. } => u32::MAX,
            Self { count: 0, .. } | Self { reload: true, .. } => 1 + u32::from(self.latch),
            _ => self.count.into(),
        }
    }

    /// See [`Board::end_frame`].
    fn end_frame(&mut self, frame: Clock) {
        self.counts_at = self.counts_at.saturating_sub(frame);
    }

    /// See [`Board::reset`]. The PPU has nothing on its bus.
    fn reset(&mut self) {
        self.line = false;
    }
}

forge_state::state_fields!(Lines { latch, count, reload, enabled, line, counts_at });

/// The boards and chips that are MMC3 with something changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Mmc3,
    Txsrom,
    Tqrom,
    Qj,
    Zz,
    Mmc6,
}

/// MMC3, mapper 4, revision B. It counts lines by the PPU's address line 12, and can interrupt.
#[derive(Clone, Copy, Debug)]
pub struct Mmc3 {
    control: u8,
    programs: [u8; 2],
    patterns: [u8; 8],
    lines: Lines,
    /// What is different. It never changes.
    kind: Kind,
    /// The register that only QJ and ZZ (which game) and MMC6 (its memory's protection) have.
    extra: u8,
}

impl Mmc3 {
    /// The chip when it is turned on.
    pub const NEW: Self = Self {
        control: 0,
        programs: [0, 1],
        patterns: [0, 1, 2, 3, 4, 5, 6, 7],
        lines: Lines::NEW,
        kind: Kind::Mmc3,
        extra: 0,
    };
    /// MC-ACC, submapper 3: Acclaim's own chip. Its line has to wait longer.
    pub const MC_ACC: Self = Self { lines: Lines { filter: 39, ..Lines::NEW }, ..Self::NEW };
    /// TxSROM, mapper 118: the highest bit of a pattern bank chooses a name table.
    pub const TXSROM: Self = Self { kind: Kind::Txsrom, ..Self::NEW };
    /// TQROM, mapper 119: there is memory for patterns too, and a bit of each bank chooses it.
    pub const TQROM: Self = Self { kind: Kind::Tqrom, ..Self::NEW };
    /// QJ, mapper 47: two games, each with half of the cartridge.
    pub const QJ: Self = Self { kind: Kind::Qj, ..Self::NEW };
    /// ZZ, mapper 37: three games, of which two have a quarter of the program each.
    pub const ZZ: Self = Self { kind: Kind::Zz, ..Self::NEW };
    /// MMC6, submapper 1: a revision A with 1 KiB of memory, whose halves are protected alone.
    pub const MMC6: Self =
        Self { kind: Kind::Mmc6, lines: Lines { repeats: false, ..Lines::NEW }, ..Self::NEW };

    /// Whether MMC6 has all of these bits for the half of its memory that this address is in.
    fn allows(&self, address: u16, bits: u8) -> bool {
        self.extra >> (address >> 8 & 2) & bits == bits
    }

    fn update(&self, memory: &mut Memory) {
        let swapped = if self.control & 0x40 != 0 { 2 } else { 0 };
        let program = |bank: u8| match self.kind {
            Kind::Qj => usize::from(self.extra << 4 | bank & 0x0f),
            Kind::Zz => {
                let quarter = if self.extra & 3 == 3 { 8 } else { 0 };
                usize::from(self.extra << 2 & 0x10 | quarter | bank & (self.extra << 1 | 7))
            }
            _ => bank.into(),
        };
        memory.map_program(swapped, 1, program(self.programs[0]));
        memory.map_program(1, 1, program(self.programs[1]));
        memory.map_program(2 - swapped, 1, program(0x3e));
        memory.map_program(3, 1, program(0x3f));
        let swapped = if self.control & 0x80 != 0 { 4 } else { 0 };
        for (i, &bank) in self.patterns.iter().enumerate() {
            let slot = i ^ swapped;
            match self.kind {
                Kind::Tqrom if bank & 0x40 != 0 => memory.map_pattern_ram(slot, bank.into()),
                Kind::Qj => memory.map_patterns(slot, 1, (self.extra << 7 | bank & 0x7f).into()),
                Kind::Zz => {
                    memory.map_patterns(slot, 1, (self.extra << 5 & 0x80 | bank & 0x7f).into());
                }
                _ => memory.map_patterns(slot, 1, bank.into()),
            }
            if self.kind == Kind::Txsrom && slot < 4 {
                memory.name_banks[slot] = bank >> 7 ^ 1;
            }
        }
    }
}

impl Mapper for Mmc3 {
    const WATCHES: bool = true;
    const LINES: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        memory.work_readable = false;
        memory.work_writable = false;
        match self.kind {
            Kind::Tqrom => memory.add_pattern_ram(0x2000),
            Kind::Mmc6 => memory.work = vec![0; 0x400].into(),
            _ => {}
        }
        memory.start_side_by_side();
        // TxSROM has its name tables from its banks of patterns.
        self.update(memory);
    }
    fn read(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16) -> Option<u8> {
        if self.kind != Kind::Mmc6 || address < 0x7000 || self.extra & 0xa0 == 0 {
            return memory.read_work(address);
        }
        let readable = self.allows(address, 0x20);
        Some(if readable { memory.work[usize::from(address & 0x3ff)] } else { 0 })
    }
    fn before_write_low(&self, address: u16) -> Option<Clock> {
        (matches!(self.kind, Kind::Qj | Kind::Zz) && address >= 0x6000).then_some(0)
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        match self.kind {
            Kind::Qj if address >= 0x6000 => {
                self.extra = data & 1;
                self.update(memory);
            }
            Kind::Zz if address >= 0x6000 => {
                self.extra = data & 7;
                self.update(memory);
            }
            Kind::Mmc6 if address >= 0x7000 && self.allows(address, 0x30) => {
                memory.work[usize::from(address & 0x3ff)] = data;
            }
            _ => memory.write_work(address, data),
        }
    }
    fn before_write(&self, _now: Clock, address: u16, data: u8) -> Option<Clock> {
        match address & 0xe001 {
            0x8000 => ((self.control ^ data) & 0x80 != 0).then_some(0),
            0x8001 => (self.control & 7 < 6).then_some(0),
            0xa000 => Some(1),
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
            0xa000 if !memory.four_screens && self.kind != Kind::Txsrom => {
                memory.name_banks = if data & 1 != 0 { HORIZONTAL } else { VERTICAL };
            }
            0xa000 => {}
            0xa001 if self.kind == Kind::Mmc6 => {
                if self.extra & 1 != 0 || self.control & 0x20 != 0 {
                    self.extra = data | 1;
                }
            }
            0xa001 => {
                memory.work_readable = data & 0x80 != 0 && !memory.work.is_empty();
                memory.work_writable = memory.work_readable && data & 0x40 == 0;
            }
            0xc000 => self.lines.latch = data,
            0xc001 => self.lines.reload = true,
            0xe000 => {
                self.lines.enabled = false;
                wires.clear_irq(IrqSource::Cartridge);
            }
            _ => self.lines.enabled = true,
        }
    }
    #[inline(always)]
    fn address_changed(&mut self, _: &mut Memory, wires: &mut Wires, address: u16, at: Clock) {
        self.lines.address_changed(wires, address, at);
    }
    #[inline(always)]
    fn rose_again(&mut self, wires: &Wires, at: Clock) {
        self.lines.rose_again(wires, at);
    }
    #[inline(always)]
    fn rises_left(&self) -> u32 {
        self.lines.rises_left()
    }
    fn end_frame(&mut self, frame: Clock) {
        self.lines.end_frame(frame);
    }
    fn reset(&mut self, _: &mut Memory) {
        self.lines.reset();
        if self.kind == Kind::Mmc6 {
            self.extra = 0;
        }
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
        if matches!(self.kind, Kind::Qj | Kind::Zz | Kind::Mmc6) {
            io.io(&mut self.extra);
        }
    }
}

forge_state::state_fields!(Mmc3 { control, programs, patterns, lines });

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::CYCLE;
    use crate::ppu::DOT;

    /// A cartridge whose every 8 KiB of program, and 1 KiB of patterns, is full of its number.
    pub fn cartridge(program: usize, patterns: usize) -> Cartridge {
        let full = |n: usize, size| (0..n).flat_map(|i| vec![i as u8; size]).collect();
        Cartridge {
            mapper: 0,
            submapper: 0,
            is_nes2: true,
            side_by_side: true,
            four_screens: false,
            program: full(program, 0x2000),
            patterns: full(patterns, 0x400),
            pattern_ram: 0x2000,
            work: 0x2000,
            battery: true,
            device: 0,
            region: crate::region::Region::Ntsc,
        }
    }

    pub fn wires() -> Wires {
        crate::cpu::Cpu::new(Box::new([0; 0x800]), 1000, [CYCLE, DOT]).wires
    }

    pub fn programs<M: Mapper>(board: &mut Banked<M>) -> [u8; 4] {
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
    fn mmc1a_always_has_its_memory_and_can_move_its_fixed_bank() {
        for (chip, readable, seen) in
            [(Mmc1::NEW, false, [4, 5, 30, 31]), (Mmc1::MMC1A, true, [4, 5, 14, 15])]
        {
            let (mut board, mut w) = (Banked::new(&cartridge(32, 32), chip).unwrap(), wires());
            for bit in [0, 1, 0, 0, 1] {
                board.write(&mut w, 0xe000, bit);
            }
            assert_eq!((programs(&mut board), board.memory.work_readable), (seen, readable));
        }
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
        rise(&mut w, 1000 + FILTER * DOT - 1);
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
    fn tqrom_has_the_cartridges_patterns_and_memory_side_by_side() {
        let mut board = Banked::new(&cartridge(16, 64), Mmc3::TQROM).unwrap();
        let mut w = wires();
        for (register, bank) in [(2, 0x43), (3, 5)] {
            board.write(&mut w, 0x8000, register);
            board.write(&mut w, 0x8001, bank);
        }
        for address in [0x1000, 0x1400] {
            board.write_pattern(address, 0x99);
        }
        assert_eq!((board.pattern(0x1000), board.pattern(0x1400)), (0x99, 5));
        board.write(&mut w, 0x8001, 0x43);
        assert_eq!(board.pattern(0x1400), 0x99, "it is the same memory");
    }

    #[test]
    fn qj_shows_one_half_of_the_cartridge_at_a_time() {
        let mut board = Banked::new(&cartridge(32, 256), Mmc3::QJ).unwrap();
        assert_eq!((programs(&mut board), board.pattern(0x400)), ([0, 1, 14, 15], 1));
        board.write(&mut wires(), 0x6000, 1);
        assert_eq!((programs(&mut board), board.pattern(0x400)), ([16, 17, 30, 31], 129));
    }

    #[test]
    fn zz_gives_each_of_its_three_games_a_part_of_the_cartridge() {
        let mut board = Banked::new(&cartridge(32, 256), Mmc3::ZZ).unwrap();
        for (game, program, pattern) in
            [(0, [0, 1, 6, 7], 1), (3, [8, 9, 14, 15], 1), (4, [16, 17, 30, 31], 129)]
        {
            board.write(&mut wires(), 0x6000, game);
            assert_eq!((programs(&mut board), board.pattern(0x400)), (program, pattern), "{game}");
        }
    }

    #[test]
    fn a_board_that_chooses_its_name_tables_starts_with_them_side_by_side() {
        fn names<M: Mapper>(mapper: M, side_by_side: bool, four_screens: bool) -> Names {
            let c = Cartridge { side_by_side, four_screens, ..cartridge(16, 16) };
            Banked::new(&c, mapper).unwrap().memory.name_banks
        }
        for side_by_side in [false, true] {
            for chip in [Mmc3::NEW, Mmc3::MC_ACC, Mmc3::MMC6, Mmc3::TQROM, Mmc3::QJ, Mmc3::ZZ] {
                assert_eq!(names(chip, side_by_side, false), VERTICAL, "{:?}", chip.kind);
                assert_eq!(names(chip, side_by_side, true), [0, 1, 2, 3], "{:?}", chip.kind);
            }
            assert_eq!(names(Mmc2::NEW, side_by_side, false), VERTICAL);
            assert_eq!(
                names(counters::Fme7::new(crate::region::Region::Ntsc), side_by_side, false),
                VERTICAL
            );
            assert_eq!(names(counters::H3001::NEW, side_by_side, false), VERTICAL);
            // A board whose name tables are wired has what its header says.
            let wired = if side_by_side { VERTICAL } else { HORIZONTAL };
            assert_eq!(names(Gxrom, side_by_side, false), wired);
        }
    }

    #[test]
    fn mmc4_has_16_kib_banks_where_mmc2_has_8_kib() {
        for (chip, seen) in [(Mmc2::NEW, [3, 13, 14, 15]), (Mmc2::MMC4, [6, 7, 14, 15])] {
            let mut board = Banked::new(&cartridge(16, 8), chip).unwrap();
            board.write(&mut wires(), 0xa000, 3);
            assert_eq!(programs(&mut board), seen);
        }
    }

    #[test]
    fn namcos_boards_use_the_same_registers_for_different_things() {
        let set = |chip: Dxrom, register, bank| {
            let mut board = Banked::new(&cartridge(16, 128), chip).unwrap();
            board.write(&mut wires(), 0x8000, register);
            board.write(&mut wires(), 0x8001, bank);
            let seen = [0, 0x800, 0x1000, 0x1400].map(|address| board.pattern(address));
            (seen, board.memory.name_banks)
        };
        assert_eq!(set(Dxrom::NEW, 2, 9), ([0, 2, 73, 5], VERTICAL));
        assert_eq!(set(Dxrom::N3446, 3, 9), ([0, 18, 4, 5], VERTICAL));
        assert_eq!(set(Dxrom::N3446, 1, 9), ([0, 2, 4, 5], VERTICAL));
        assert_eq!(set(Dxrom::N3425, 5, 0x21), ([0, 2, 4, 5], [0, 0, 1, 0]));
        assert_eq!(set(Dxrom::N34XX, 0x42, 9), ([0, 2, 73, 5], [1; 4]));
    }

    #[test]
    fn mmc6_protects_each_half_of_its_memory_alone() {
        let mut board = Banked::new(&cartridge(16, 16), Mmc3::MMC6).unwrap();
        let mut w = wires();
        board.write(&mut w, 0xa001, 0xf0);
        board.write(&mut w, 0x7000, 1);
        assert_eq!(board.read(&mut w, 0x7000), Some(0x70), "it is off until $8000 turns it on");
        board.write(&mut w, 0x8000, 0x20);
        board.write(&mut w, 0xa001, 0xf0);
        board.write(&mut w, 0x7000, 1);
        board.write(&mut w, 0x7200, 2);
        assert_eq!([0x7400, 0x7600].map(|a| board.read(&mut w, a)), [Some(1), Some(2)]);
        board.write(&mut w, 0xa001, 0x20);
        board.write(&mut w, 0x7000, 3);
        assert_eq!([0x7000, 0x7200].map(|a| board.read(&mut w, a)), [Some(1), Some(0)]);
        assert_eq!(board.battery().map(<[u8]>::len), Some(0x400));
    }

    #[test]
    fn only_revision_b_interrupts_again_when_it_counts_from_0_to_0() {
        for (chip, again) in [(Mmc3::NEW, IrqSource::Cartridge as u8), (Mmc3::MMC6, 0)] {
            let (mut board, mut w) = (Banked::new(&cartridge(16, 16), chip).unwrap(), wires());
            for address in [0xc000, 0xc001, 0xe001] {
                board.write(&mut w, address, 0);
            }
            board.address_changed(&mut w, 0x1000, 1000);
            assert_eq!(w.irq_low(), IrqSource::Cartridge as u8);
            board.write(&mut w, 0xe000, 0);
            board.write(&mut w, 0xe001, 0);
            board.address_changed(&mut w, 0, 1001);
            board.address_changed(&mut w, 0x1000, 3000);
            assert_eq!(w.irq_low(), again);
        }
    }

    #[test]
    fn mmc2_changes_a_half_after_one_of_its_tiles_was_read() {
        let mut board = Banked::new(&cartridge(16, 128), Mmc2::NEW).unwrap();
        let mut w = wires();
        assert_eq!(programs(&mut board), [12, 13, 14, 15]);
        for (address, bank) in [(0xa000, 5), (0xb000, 1), (0xc000, 2), (0xd000, 3), (0xe000, 4)] {
            board.write(&mut w, address, bank);
        }
        assert_eq!(programs(&mut board), [5, 13, 14, 15]);
        assert_eq!((board.pattern(0), board.pattern(0x1000)), (4, 12));
        assert_eq!(board.pattern(0x0fe8), 7, "the tile itself is still the old bank's");
        assert_eq!((board.pattern(0), board.pattern(0x1000)), (8, 12));
        board.pattern(0x1fef);
        board.pattern(0x0fd8);
        assert_eq!((board.pattern(0), board.pattern(0x1000)), (4, 16));
    }

    #[test]
    fn uxrom_cnrom_and_axrom_have_bus_conflicts_only_if_the_header_says_so() {
        // Bank 0 of the program has only zeros at first.
        for (submapper, bank) in [(0, 3), (1, 3), (2, 1)] {
            let made = |mapper| {
                let mut made = Cartridge { mapper, submapper, ..cartridge(16, 32) };
                made.program[5] = 0x11;
                made
            };
            let mut uxrom = Banked::new(&made(2), Uxrom).unwrap();
            uxrom.write(&mut wires(), 0x8005, 3);
            assert_eq!(uxrom.program(0x8000), 2 * bank);
            let mut cnrom = Banked::new(&made(3), Cnrom).unwrap();
            cnrom.write(&mut wires(), 0x8005, 3);
            assert_eq!(cnrom.pattern(0), 8 * bank);
            let mut axrom = Banked::new(&made(7), Axrom).unwrap();
            axrom.write(&mut wires(), 0x8005, 0x13);
            assert_eq!((axrom.program(0x8000), axrom.memory.name_banks), (4 * bank, [1; 4]));
        }
    }

    #[test]
    fn bnrom_and_cprom_have_bus_conflicts() {
        let mut board = Banked::new(&cartridge(16, 8), Bnrom).unwrap();
        board.memory.program[1] = 2;
        board.write(&mut wires(), 0x8001, 3);
        assert_eq!(programs(&mut board), [8, 9, 10, 11]);
        let memory = Cartridge { pattern_ram: 0x4000, ..cartridge(4, 0) };
        let mut board = Banked::new(&memory, Cprom).unwrap();
        board.memory.program[1] = 2;
        board.write_pattern(0x1000, 7);
        board.write(&mut wires(), 0x8001, 3);
        assert_eq!((board.pattern(0), board.pattern(0x1000)), (7, 0));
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
