//! Chips that choose each bank with a register of its own: mappers 32, 33, 48, 68, 75,
//! 80, 82, 85, 207, 210 and 552.
//!
//! Ported from Nestopia's `NstBoardIremG101`, `NstBoardTaitoTc0190fmc`,
//! `NstBoardTaitoTc0190fmcPal16r4`, `NstBoardKonamiVrc1`, `NstBoardSunsoft4`,
//! `NstBoardSunsoftDcs`, `NstBoardNamcot175`, `NstBoardNamcot340`, `NstBoardTaitoX1005`,
//! `NstBoardTaitoX1017` and `NstBoardKonamiVrc7` (`ATTRIBUTION.md`).

use super::counters::names;
use super::konami::VrcIrq;
use super::{HORIZONTAL, Lines, Mapper, Memory, VERTICAL};
use crate::cpu::{Clock, IrqSource, Wires};
use crate::region::Region;
use crate::sound::{Played, Player};
use forge_state::{StateIo, Stateful};
use forge_ym2413::{Opll, mute};

/// G-101, mapper 32. Submapper 1 has one name table for the whole screen.
#[derive(Clone, Copy, Debug)]
pub struct G101 {
    program: u8,
    mode: u8,
    /// It never changes.
    one_screen: bool,
}

impl G101 {
    /// The chip when it is turned on.
    pub const NEW: Self = Self { program: 0, mode: 0, one_screen: false };
    /// The same on the board of submapper 1.
    pub const ONE_SCREEN: Self = Self { one_screen: true, ..Self::NEW };

    fn update(self, memory: &mut Memory) {
        let fixed = if self.mode & 2 != 0 { 0 } else { 2 };
        memory.map_program(fixed, 1, usize::MAX - 1);
        memory.map_program(2 - fixed, 1, self.program.into());
    }
}

impl Mapper for G101 {
    fn power_on(&mut self, memory: &mut Memory) {
        memory.map_program(1, 1, usize::MAX);
        memory.name_banks = if self.one_screen { [0; 4] } else { VERTICAL };
        self.update(memory);
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        match address {
            0x9000..0xa000 => Some(1),
            0xb000..0xc000 => Some(0),
            _ => None,
        }
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        match address {
            0x8000..0x9000 => {
                self.program = data;
                self.update(memory);
            }
            0x9000..0xa000 => {
                self.mode = data;
                self.update(memory);
                if !self.one_screen {
                    memory.name_banks = if data & 1 != 0 { HORIZONTAL } else { VERTICAL };
                }
            }
            0xa000..0xb000 => memory.map_program(1, 1, data.into()),
            0xb000..0xc000 => memory.map_patterns(usize::from(address & 7), 1, data.into()),
            _ => {}
        }
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
    }
}

forge_state::state_fields!(G101 { program, mode });

/// TC0190FMC, mapper 33, and with `LINES` the board of mapper 48, which also counts lines as a
/// revision A of MMC3 does. Its interrupt is two cycles later.
#[derive(Clone, Copy, Debug)]
pub struct Tc0190<const LINES: bool> {
    lines: Lines,
}

impl<const LINES: bool> Tc0190<LINES> {
    /// The chip when it is turned on.
    pub const NEW: Self = Self { lines: Lines { repeats: false, delay: 2, ..Lines::NEW } };
}

impl<const LINES: bool> Mapper for Tc0190<LINES> {
    const WATCHES: bool = LINES;
    const LINES: bool = LINES;

    fn power_on(&mut self, memory: &mut Memory) {
        memory.name_banks = VERTICAL;
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        match address & 0xf003 {
            0x8000 if !LINES => Some(1),
            0xe000 if LINES => Some(1),
            0xc000..=0xc003 if LINES => Some(0),
            0x8002 | 0x8003 | 0xa000..=0xa003 => Some(0),
            _ => None,
        }
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        let bank = usize::from(data);
        let names = if data & 0x40 != 0 { HORIZONTAL } else { VERTICAL };
        match address & 0xf003 {
            0x8000 => {
                memory.map_program(0, 1, bank);
                if !LINES {
                    memory.name_banks = names;
                }
            }
            0x8001 => memory.map_program(1, 1, bank),
            0x8002 => memory.map_patterns(0, 2, bank),
            0x8003 => memory.map_patterns(2, 2, bank),
            at @ 0xa000..=0xa003 => memory.map_patterns(4 + usize::from(at & 3), 1, bank),
            0xc000 if LINES => self.lines.latch = data.wrapping_neg(),
            0xc001 if LINES => self.lines.reload = true,
            0xc002 if LINES => self.lines.enabled = true,
            0xc003 if LINES => {
                self.lines.enabled = false;
                wires.clear_irq(IrqSource::Cartridge);
            }
            0xe000 if LINES => memory.name_banks = names,
            _ => {}
        }
    }
    #[inline(always)]
    fn address_changed(&mut self, _: &mut Memory, wires: &mut Wires, address: u16, at: Clock) {
        if LINES {
            self.lines.address_changed(wires, address, at);
        }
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
    }
    fn state(&mut self, io: &mut StateIo) {
        if LINES {
            io.io(&mut self.lines);
        }
    }
}

/// VRC1, mapper 75.
#[derive(Clone, Copy, Debug)]
pub struct Vrc1 {
    patterns: [u8; 2],
}

impl Vrc1 {
    /// The chip when it is turned on.
    pub const NEW: Self = Self { patterns: [0; 2] };
}

impl Mapper for Vrc1 {
    fn power_on(&mut self, memory: &mut Memory) {
        memory.name_banks = VERTICAL;
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        match address {
            0x9000..0xa000 => Some(1),
            0xe000.. => Some(0),
            _ => None,
        }
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        let [first, second] = &mut self.patterns;
        match address >> 12 {
            8 => return memory.map_program(0, 1, data.into()),
            0xa => return memory.map_program(1, 1, data.into()),
            0xc => return memory.map_program(2, 1, data.into()),
            9 => {
                memory.name_banks = if data & 1 != 0 { HORIZONTAL } else { VERTICAL };
                *first = data << 3 & 0x10 | *first & 0xf;
                *second = data << 2 & 0x10 | *second & 0xf;
            }
            0xe => *first = *first & 0x10 | data & 0xf,
            0xf => *second = *second & 0x10 | data & 0xf,
            _ => return,
        }
        for (half, bank) in self.patterns.into_iter().enumerate() {
            memory.map_patterns(4 * half, 4, bank.into());
        }
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
    }
}

forge_state::state_fields!(Vrc1 { patterns });

/// X1-005, mapper 80. Its registers and its 128 bytes of memory are below `$8000`.
///
/// On the board of mapper 207 the highest bit of a pattern bank chooses a name table instead. The
/// chip takes a name table for patterns at the same place, so the bank at `$0000` has the two
/// upper ones and the bank at `$0800` the two lower ones. This differs
/// from the base, and follows <https://www.nesdev.org/wiki/INES_Mapper_207>.
#[derive(Clone, Copy, Debug)]
pub struct X1005 {
    /// The memory is there only while this is [`UNLOCKED`].
    lock: u8,
    /// Whether this is mapper 207. It never changes.
    banks_names: bool,
}

const UNLOCKED: u8 = 0xa3;

impl X1005 {
    /// The chip when it is turned on.
    pub const NEW: Self = Self { lock: 0, banks_names: false };
    /// The same on the board of mapper 207.
    pub const BANKS_NAMES: Self = Self { banks_names: true, ..Self::NEW };
}

impl Mapper for X1005 {
    fn power_on(&mut self, memory: &mut Memory) {
        memory.work = vec![0; 0x80].into();
        memory.work_readable = false;
        memory.work_writable = false;
        memory.name_banks = if self.banks_names { [0; 4] } else { HORIZONTAL };
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, _: &mut Memory, _: &mut Wires, _: u16, _: u8) {}
    fn read(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16) -> Option<u8> {
        match address {
            0x7ef8 | 0x7ef9 => Some(self.lock),
            0x7f00..0x8000 if self.lock == UNLOCKED => {
                Some(memory.work[usize::from(address & 0x7f)])
            }
            0x7f00..0x8000 => Some((address >> 8) as u8),
            _ => None,
        }
    }
    fn before_write_low(&self, address: u16) -> Option<Clock> {
        match address {
            0x7ef0 | 0x7ef1 => Some(self.banks_names.into()),
            0x7ef2..0x7ef6 => Some(0),
            0x7ef6 | 0x7ef7 if !self.banks_names => Some(1),
            _ => None,
        }
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        let bank = usize::from(data);
        match address {
            0x7ef0..0x7ef6 => match usize::from(address - 0x7ef0) {
                i @ 0..2 => {
                    memory.map_patterns(2 * i, 2, bank >> 1);
                    if self.banks_names {
                        memory.name_banks[2 * i..][..2].fill(data >> 7);
                    }
                }
                i => memory.map_patterns(i + 2, 1, bank),
            },
            0x7ef6 | 0x7ef7 if !self.banks_names => {
                memory.name_banks = if data & 1 != 0 { VERTICAL } else { HORIZONTAL };
            }
            0x7ef8 | 0x7ef9 => self.lock = data,
            0x7efa..0x7f00 => {
                memory.map_program(usize::from(address - 0x7efa) / 2, 1, bank);
            }
            0x7f00..0x8000 if self.lock == UNLOCKED => {
                memory.work[usize::from(address & 0x7f)] = data;
            }
            _ => {}
        }
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
    }
}

forge_state::state_fields!(X1005 { lock });

/// Sunsoft-4, mapper 68. Name tables can be in the cartridge's patterns. With `DCS` it is the
/// board of submapper 1, where a smaller cartridge is plugged in, whose program is there only for
/// a while after it was asked for.
#[derive(Clone, Copy, Debug)]
pub struct Sunsoft4<const DCS: bool> {
    control: u8,
    names: [u8; 2],
    /// The bank at `$8000` when it was last chosen. Those from 8 on are the smaller cartridge's.
    bank: u8,
    /// How many reads ago the smaller cartridge was asked for.
    reads: u16,
}

/// After this many reads the smaller cartridge is gone.
const DCS_READS: u16 = 1784;

impl<const DCS: bool> Sunsoft4<DCS> {
    /// The chip when it is turned on.
    pub const NEW: Self = Self { control: 0, names: [0x80; 2], bank: 0, reads: DCS_READS };
}

impl<const DCS: bool> Mapper for Sunsoft4<DCS> {
    const READS: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        memory.name_banks = VERTICAL;
        if DCS {
            memory.map_program(2, 2, 7);
        }
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        (address < 0xf000).then_some(0)
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        match address >> 12 {
            page @ 8..=0xb => memory.map_patterns(usize::from(page & 3) * 2, 2, data.into()),
            page @ 0xc..=0xd => self.names[usize::from(page & 1)] = data | 0x80,
            0xe => {
                self.control = data;
                memory.name_banks = names(data, [VERTICAL, HORIZONTAL]);
            }
            _ if DCS => {
                self.bank = data & 7 | !data & 8;
                memory.map_program(0, 2, self.bank.into());
            }
            _ => memory.map_program(0, 2, data.into()),
        }
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        if !DCS || address != 0x6000 {
            memory.write_work(address, data);
        } else if data == 0 {
            self.reads = 0;
            memory.map_program(0, 2, self.bank.into());
        }
    }
    #[inline(always)]
    fn program_read(&mut self, memory: &mut Memory, address: u16) {
        if DCS && address < 0xc000 && self.bank & 8 != 0 && self.reads < DCS_READS {
            self.reads += 1;
            if self.reads == DCS_READS {
                memory.map_program(0, 2, (self.bank & 7).into());
            }
        }
    }
    #[inline(always)]
    fn name_in_patterns(&self, memory: &Memory, address: u16) -> Option<usize> {
        (self.control & 0x10 != 0).then(|| {
            let table = memory.name_banks[usize::from(address >> 10 & 3)];
            let bank = usize::from(self.names[usize::from(table & 1)]);
            (bank * 0x400 + usize::from(address & 0x3ff)) & (memory.patterns.len() - 1)
        })
    }
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.control);
        io.io(&mut self.names);
        if DCS {
            io.io(&mut self.bank);
            io.io(&mut self.reads);
        }
    }
}

/// Namco 340, mapper 210, and Namco 175, its submapper 1, which has memory and no register for
/// its name tables.
#[derive(Clone, Copy, Debug)]
pub struct Namco340 {
    /// Whether it is a 175. It never changes.
    is_175: bool,
}

impl Namco340 {
    /// The 340.
    pub const NEW: Self = Self { is_175: false };
    /// The 175.
    pub const N175: Self = Self { is_175: true };
}

impl Mapper for Namco340 {
    fn power_on(&mut self, memory: &mut Memory) {
        if self.is_175 {
            memory.work = vec![0; 0x800].into();
            (memory.work_readable, memory.work_writable) = (true, true);
            memory.name_banks = VERTICAL;
        }
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        match address {
            0x8000..0xc000 => Some(0),
            0xe000..0xe800 if !self.is_175 => Some(1),
            _ => None,
        }
    }
    fn write(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        match address {
            0x8000..0xc000 => {
                memory.map_patterns(usize::from(address >> 11 & 7), 1, data.into());
            }
            0xc000..0xc800 if self.is_175 => {
                memory.work_readable = data & 1 != 0;
                memory.work_writable = memory.work_readable;
            }
            0xe000..0xe800 if !self.is_175 => {
                memory.map_program(0, 1, (data & 0x3f).into());
                memory.name_banks = [[0; 4], VERTICAL, [1; 4], HORIZONTAL][usize::from(data >> 6)];
            }
            0xe000..0xf800 => {
                memory.map_program(usize::from(address >> 11 & 3), 1, data.into());
            }
            _ => {}
        }
    }
    fn read(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16) -> Option<u8> {
        if !self.is_175 {
            return memory.read_work(address);
        }
        let byte = memory.work[usize::from(address & 0x7ff)];
        let on = memory.work_readable;
        (address >= 0x6000).then_some(if on { byte } else { (address >> 8) as u8 })
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        if !self.is_175 {
            memory.write_work(address, data);
        } else if address >= 0x6000 && memory.work_writable {
            memory.work[usize::from(address & 0x7ff)] = data;
        }
    }
}

/// X1-017: mapper 552, and mapper 82, which has the bits of a program bank in the order that was
/// thought to be right once. It has 5 KiB of memory in three parts, and each has a key.
///
/// **It follows <https://www.nesdev.org/wiki/Taito_X1-017>, and differs from the base,** which has
/// neither the keys nor mapper 552. No game uses its counter, so it is not here.
#[derive(Clone, Copy, Debug)]
pub struct X1017 {
    patterns: [u8; 6],
    control: u8,
    keys: [u8; 3],
    /// Whether this is mapper 552. It never changes.
    reversed: bool,
}

impl X1017 {
    /// The chip of mapper 552 when it is turned on.
    pub const M552: Self =
        Self { patterns: [0, 2, 4, 5, 6, 7], control: 0, keys: [0; 3], reversed: true };
    /// The same with the program banks of mapper 82.
    pub const M82: Self = Self { reversed: false, ..Self::M552 };

    /// Where in the memory an address is, if it is there at all, and if its key is in place.
    fn work_at(&self, address: u16) -> Option<(usize, bool)> {
        let at = usize::from(address.checked_sub(0x6000)?);
        let part = at / 0x800;
        (at < 0x1400).then(|| (at, self.keys[part] == [0xca, 0x69, 0x84][part]))
    }

    fn update(&self, memory: &mut Memory) {
        let swapped = if self.control & 2 != 0 { 4 } else { 0 };
        for (i, &bank) in self.patterns.iter().enumerate() {
            match i {
                0..2 => memory.map_patterns((2 * i) ^ swapped, 2, usize::from(bank >> 1)),
                _ => memory.map_patterns((i + 2) ^ swapped, 1, bank.into()),
            }
        }
        memory.name_banks = if self.control & 1 != 0 { VERTICAL } else { HORIZONTAL };
    }
}

impl Mapper for X1017 {
    fn power_on(&mut self, memory: &mut Memory) {
        memory.work = vec![0; 0x1400].into();
        (memory.work_readable, memory.work_writable) = (false, false);
        self.update(memory);
    }
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    fn write(&mut self, _: &mut Memory, _: &mut Wires, _: u16, _: u8) {}
    fn read(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16) -> Option<u8> {
        // The chip pulls the bus down, so what is not there is 0.
        (address >= 0x6000).then(|| match self.work_at(address) {
            Some((at, true)) => memory.work[at],
            _ => 0,
        })
    }
    fn before_write_low(&self, address: u16) -> Option<Clock> {
        match address {
            0x7ef0..0x7ef6 => Some(0),
            0x7ef6 => Some(1),
            _ => None,
        }
    }
    fn write_low(&mut self, memory: &mut Memory, _wires: &mut Wires, address: u16, data: u8) {
        match address {
            0x7ef0..0x7ef6 => self.patterns[usize::from(address - 0x7ef0)] = data,
            0x7ef6 => self.control = data & 3,
            0x7ef7..0x7efa => return self.keys[usize::from(address - 0x7ef7)] = data,
            0x7efa..0x7efd => {
                let bank = if self.reversed { (data & 0x3f).reverse_bits() } else { data };
                return memory.map_program(usize::from(address - 0x7efa), 1, (bank >> 2).into());
            }
            _ => {
                if let Some((at, true)) = self.work_at(address) {
                    memory.work[at] = data;
                }
                return;
            }
        }
        self.update(memory);
    }
    fn state(&mut self, io: &mut StateIo) {
        Stateful::state(self, io);
    }
}

forge_state::state_fields!(X1017 { patterns, control, keys });

/// Channels 6–8 and all five rhythm sounds do not exist on the VRC7 and stay muted.
const VRC7_MUTE_MASK: u16 = (1 << 6)
    | (1 << 7)
    | (1 << 8)
    | mute::BASS_DRUM
    | mute::HIGH_HAT
    | mute::SNARE_DRUM
    | mute::TOM_TOM
    | mute::TOP_CYMBAL;

/// Exact rational OPLL input clocks per 48 kHz sample:
/// `(236_250_000 / 11 / 6) / 48_000 = 13_125 / 176` (~74.5739 clocks per sample).
const VRC7_CLOCK_NUM: u32 = 13_125;
const VRC7_CLOCK_DEN: u32 = 176;

/// VRC7 6-channel FM expansion sound, backed by `forge-ym2413` with clean-room YM2413 patches
/// (`forge-opll-patches::YM2413`; no Konami instrument ROM dump is used).
#[derive(Clone, Debug)]
struct Vrc7Sound {
    opll: Opll,
    player: Player,
    opll_at: u64,
    opll_rem: u32,
    last_sample: i32,
    silenced: bool,
    address: u8,
}

impl Vrc7Sound {
    fn new(region: Region) -> Self {
        let mut opll = Opll::new(&forge_opll_patches::YM2413);
        opll.set_muted(VRC7_MUTE_MASK);
        Self {
            opll,
            player: Player::new(region),
            opll_at: 0,
            opll_rem: 0,
            last_sample: 0,
            silenced: false,
            address: 0,
        }
    }

    fn restart(&mut self, played: Played) {
        let region = self.player.region();
        *self = Self::new(region);
        self.player.restart(played);
    }

    fn run_to(&mut self, at: Clock) {
        for _ in 0..self.player.due(at) {
            let num = self.opll_rem + VRC7_CLOCK_NUM;
            self.opll_at += u64::from(num / VRC7_CLOCK_DEN);
            self.opll_rem = num % VRC7_CLOCK_DEN;
            self.opll.run_to(self.opll_at);
            let samples = self.opll.samples();
            if !samples.is_empty() {
                let sum: i64 = samples.iter().map(|&s| i64::from(s)).sum();
                self.last_sample = (sum / samples.len() as i64) as i32;
                self.opll.clear();
            }
            let level = if self.silenced { 0 } else { i64::from(self.last_sample) * 2 };
            self.player.push(level);
        }
    }

    fn write_address(&mut self, at: Clock, data: u8) {
        self.run_to(at);
        if self.silenced {
            return;
        }
        self.address = data;
        self.opll.write_address(data, self.opll_at);
    }

    fn write_data(&mut self, at: Clock, data: u8) {
        self.run_to(at);
        if self.silenced {
            return;
        }
        // VRC7 has 6 melodic channels (0..=5) and no rhythm mode ($0E).
        let addr = self.address;
        if addr == 0x0e || ((0x10..=0x3f).contains(&addr) && (addr & 0x0f) >= 6) {
            return;
        }
        self.opll.write_data(data, self.opll_at);
    }

    fn set_silenced(&mut self, at: Clock, silenced: bool) {
        self.run_to(at);
        self.silenced = silenced;
        if silenced {
            self.address = 0;
            self.last_sample = 0;
            self.opll.clear_registers(self.opll_at);
            self.opll.clear();
        }
    }
}

impl Stateful for Vrc7Sound {
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.opll);
        io.io(&mut self.player);
        io.io(&mut self.opll_at);
        io.io(&mut self.opll_rem);
        io.io(&mut self.last_sample);
        io.io(&mut self.silenced);
        io.io(&mut self.address);
        self.opll.set_muted(VRC7_MUTE_MASK);
        if self.opll_rem >= VRC7_CLOCK_DEN || !self.player.is_right() {
            io.fail("the VRC7 sound cannot be like this");
        }
    }
}

/// VRC7, mapper 85, with 6-channel FM expansion sound via `forge-ym2413`. Address line 3 or 4
/// chooses the second of two registers; `$9010` / `$9030` drive the FM registers and `$E000` bit 6
/// silences and resets the FM unit.
#[derive(Clone, Debug)]
pub struct Vrc7 {
    irq: VrcIrq,
    sound: Vrc7Sound,
}

impl Vrc7 {
    /// The chip when it is turned on, in this kind of console.
    pub fn new(region: Region) -> Self {
        Self { irq: VrcIrq::NEW, sound: Vrc7Sound::new(region) }
    }
}

impl Mapper for Vrc7 {
    const COUNTS: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        (0..3).for_each(|slot| memory.map_program(slot, 1, 0));
        memory.name_banks = VERTICAL;
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        match address {
            0xa000..0xe000 => Some(0),
            0xe000..0xf000 if address & 0x38 == 0 => Some(1),
            _ => None,
        }
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        // VRC7 audio data register sits at $9030 (A5=1, A4=1, A3=0).
        if address & 0xf038 == 0x9030 {
            self.sound.write_data(wires.now, data);
            return;
        }
        let second = match address & 0x38 {
            0 => false,
            8 | 0x10 => true,
            _ => return,
        };
        let bank = usize::from(data);
        match (address >> 12, second) {
            (8, _) => memory.map_program(second.into(), 1, bank),
            (9, false) => memory.map_program(2, 1, bank),
            (9, true) if address & 0x38 == 0x10 => self.sound.write_address(wires.now, data),
            (page @ 0xa..=0xd, _) => {
                memory.map_patterns(usize::from(page - 0xa) * 2 + usize::from(second), 1, bank);
            }
            (0xe, false) => {
                memory.name_banks = names(data, [VERTICAL, HORIZONTAL]);
                self.sound.set_silenced(wires.now, data & 0x40 != 0);
            }
            (0xe, true) => self.irq.set_latch(wires, |_| data),
            (0xf, false) => self.irq.set_control(wires, data),
            (0xf, true) => self.irq.acknowledge(wires),
            _ => {}
        }
    }
    fn interrupts_from(&self, cycle: Clock) -> Clock {
        self.irq.interrupts_from(cycle)
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        self.irq.run(wires);
    }
    fn add_sound(&mut self, now: Clock, samples: &mut [i16]) {
        self.sound.run_to(now);
        self.sound.player.add_to(samples);
    }
    fn set_sound_limit(&mut self, limit: Clock) {
        self.sound.player.limit = limit;
    }
    fn end_frame(&mut self, frame: Clock) {
        self.irq.end_frame(frame);
        self.sound.player.end_frame(frame);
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
            self.sound.restart(played);
        }
    }
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.irq);
    }
}

#[cfg(test)]
mod tests {
    use super::super::Banked;
    use super::super::tests::{cartridge, programs, wires};
    use super::*;
    use crate::board::Board;
    use crate::cpu::CYCLE;

    fn patterns<M: Mapper>(board: &mut Banked<M>) -> [u8; 8] {
        std::array::from_fn(|i| board.pattern(i as u16 * 0x400))
    }

    fn write<M: Mapper>(board: &mut Banked<M>, writes: &[(u16, u8)]) {
        let mut w = wires();
        writes.iter().for_each(|&(address, data)| board.write(&mut w, address, data));
    }

    #[test]
    fn g101_moves_the_bank_that_is_fixed() {
        let mut board = Banked::new(&cartridge(16, 16), G101::NEW).unwrap();
        assert_eq!(programs(&mut board), [0, 15, 14, 15]);
        write(&mut board, &[(0x8000, 3), (0xa000, 4), (0xb007, 9)]);
        assert_eq!(programs(&mut board), [3, 4, 14, 15]);
        assert_eq!(patterns(&mut board), [0, 1, 2, 3, 4, 5, 6, 9]);
        write(&mut board, &[(0x9000, 3)]);
        assert_eq!(programs(&mut board), [14, 4, 3, 15]);
        assert_eq!(board.memory.name_banks, HORIZONTAL);
        let mut board = Banked::new(&cartridge(16, 16), G101::ONE_SCREEN).unwrap();
        write(&mut board, &[(0x9000, 1)]);
        assert_eq!(board.memory.name_banks, [0; 4]);
    }

    #[test]
    fn tc0190_has_its_name_tables_in_another_register_when_it_counts_lines() {
        let writes = [(0x8000, 0x42), (0x8001, 5), (0x8003, 3), (0xa001, 9)];
        let mut board = Banked::new(&cartridge(16, 16), Tc0190::<false>::NEW).unwrap();
        write(&mut board, &writes);
        assert_eq!(programs(&mut board), [2, 5, 14, 15]);
        assert_eq!(patterns(&mut board), [0, 1, 6, 7, 4, 9, 6, 7]);
        assert_eq!(board.memory.name_banks, HORIZONTAL);
        let mut board = Banked::new(&cartridge(16, 16), Tc0190::<true>::NEW).unwrap();
        write(&mut board, &writes);
        assert_eq!(board.memory.name_banks, VERTICAL);
        write(&mut board, &[(0xe000, 0x40)]);
        assert_eq!(board.memory.name_banks, HORIZONTAL);
    }

    #[test]
    fn tc0190s_board_interrupts_two_cycles_after_the_line_and_not_again_at_0() {
        let mut board = Banked::new(&cartridge(16, 16), Tc0190::<true>::NEW).unwrap();
        let mut w = wires();
        w.frame = 1_000_000;
        w.masked = false;
        for (address, data) in [(0xc000, 0xff), (0xc001, 0), (0xc002, 0)] {
            board.write(&mut w, address, data);
        }
        let mut rise = |w: &mut Wires, at| {
            board.address_changed(w, 0x1000, at);
            board.address_changed(w, 0, at + 1);
        };
        rise(&mut w, 1000);
        assert_eq!(w.irq_low(), 0);
        rise(&mut w, 3000);
        assert_eq!(w.irq_low(), IrqSource::Cartridge as u8);
        assert_eq!(w.irq_at, 3000 + 2 * CYCLE + CYCLE + CYCLE / 2);
        board.write(&mut w, 0xc003, 0);
        for (address, data) in [(0xc000, 0), (0xc001, 0), (0xc002, 0)] {
            board.write(&mut w, address, data);
        }
        let mut rise = |w: &mut Wires, at| {
            board.address_changed(w, 0x1000, at);
            board.address_changed(w, 0, at + 1);
        };
        rise(&mut w, 5000);
        assert_ne!(w.irq_low(), 0, "it was told to load 0");
        w.clear_irq(IrqSource::Cartridge);
        rise(&mut w, 7000);
        assert_eq!(w.irq_low(), 0, "it was at 0 already");
    }

    #[test]
    fn vrc1_has_the_high_bits_of_both_pattern_banks_in_one_register() {
        let mut board = Banked::new(&cartridge(16, 128), Vrc1::NEW).unwrap();
        write(&mut board, &[(0x8000, 1), (0xa000, 2), (0xc000, 3), (0xe000, 2), (0xf000, 3)]);
        assert_eq!(programs(&mut board), [1, 2, 3, 15]);
        assert_eq!((board.pattern(0), board.pattern(0x1000)), (8, 12));
        write(&mut board, &[(0x9000, 5)]);
        assert_eq!((board.pattern(0), board.pattern(0x1000)), (8, 76));
        assert_eq!(board.memory.name_banks, HORIZONTAL);
    }

    #[test]
    fn x1005_has_memory_only_while_it_is_unlocked() {
        let mut board = Banked::new(&cartridge(16, 16), X1005::NEW).unwrap();
        let mut w = wires();
        write(&mut board, &[(0x7f05, 1), (0x7ef8, UNLOCKED), (0x7f06, 2)]);
        let read = |board: &mut Banked<X1005>, w: &mut Wires| {
            [0x7f05, 0x7f86, 0x7ef9].map(|address| board.read(w, address))
        };
        assert_eq!(read(&mut board, &mut w), [Some(0), Some(2), Some(UNLOCKED)]);
        assert_eq!(board.battery().map(<[u8]>::len), Some(0x80));
        write(&mut board, &[(0x7ef8, 0)]);
        assert_eq!(read(&mut board, &mut w), [Some(0x7f), Some(0x7f), Some(0)]);
        write(&mut board, &[(0x7ef1, 8), (0x7ef5, 9), (0x7efa, 3), (0x7eff, 4), (0x7ef6, 1)]);
        assert_eq!(patterns(&mut board), [0, 1, 8, 9, 4, 5, 6, 9]);
        assert_eq!(programs(&mut board), [3, 1, 4, 15]);
        assert_eq!(board.memory.name_banks, VERTICAL);
    }

    #[test]
    fn sunsoft4_can_have_its_name_tables_in_the_patterns() {
        let mut board = Banked::new(&cartridge(16, 256), Sunsoft4::<false>::NEW).unwrap();
        write(&mut board, &[(0x9000, 5), (0xc000, 3), (0xd000, 4), (0xf000, 2)]);
        board.write_name(0x400, 0x77);
        assert_eq!((board.name(0x400), board.pattern(0x800), board.program(0x8000)), (0x77, 10, 4));
        write(&mut board, &[(0xe000, 0x10)]);
        assert_eq!([0, 0x400, 0x800].map(|at| board.name(at)), [0x83, 0x84, 0x83]);
        board.write_name(0x400, 0x55);
        write(&mut board, &[(0xe000, 1)]);
        assert_eq!(board.name(0x800), 0x77, "what was written went nowhere");
    }

    #[test]
    fn the_smaller_cartridge_of_dcs_is_gone_after_a_while() {
        let mut board = Banked::new(&cartridge(32, 8), Sunsoft4::<true>::NEW).unwrap();
        assert_eq!(programs(&mut board), [0, 1, 14, 15]);
        write(&mut board, &[(0xf000, 1), (0x6000, 0)]);
        for _ in 1..DCS_READS {
            assert_eq!(board.program(0x8000), 18);
            assert_eq!(board.program(0xe000), 15, "these reads do not count");
        }
        assert_eq!(board.program(0x8000), 2);
        write(&mut board, &[(0x6000, 0)]);
        assert_eq!(board.program(0x8000), 18);
        write(&mut board, &[(0xf000, 9)]);
        assert_eq!(board.program(0x8000), 2, "this is the larger cartridge's");
    }

    #[test]
    fn namcos_175_has_memory_and_its_340_chooses_its_name_tables() {
        let mut w = wires();
        let mut board = Banked::new(&cartridge(16, 16), Namco340::NEW).unwrap();
        write(&mut board, &[(0xe000, 0x83), (0xe800, 4), (0xf000, 5), (0x9800, 9)]);
        assert_eq!((programs(&mut board), board.pattern(0xc00)), ([3, 4, 5, 15], 9));
        assert_eq!(board.memory.name_banks, [1; 4]);
        let mut board = Banked::new(&cartridge(16, 16), Namco340::N175).unwrap();
        write(&mut board, &[(0xe000, 0x83), (0x6001, 7)]);
        assert_eq!((board.program(0x8000), board.memory.name_banks), (3, VERTICAL));
        assert_eq!(board.read(&mut w, 0x7801), Some(7));
        write(&mut board, &[(0xc000, 0), (0x6001, 8)]);
        assert_eq!(board.read(&mut w, 0x7801), Some(0x78), "it is off");
        write(&mut board, &[(0xc000, 1)]);
        assert_eq!(board.read(&mut w, 0x7801), Some(7));
    }

    /// This is the hardware's, and differs from the base.
    #[test]
    fn each_large_pattern_bank_of_mapper_207_has_one_half_of_the_name_tables() {
        let mut board = Banked::new(&cartridge(16, 16), X1005::BANKS_NAMES).unwrap();
        for (address, data, names) in [
            (0x7ef0, 0x80, [1, 1, 0, 0]),
            (0x7ef1, 0x80, [1, 1, 1, 1]),
            (0x7ef0, 0x00, [0, 0, 1, 1]),
            (0x7ef2, 0x80, [0, 0, 1, 1]),
            (0x7ef6, 0x01, [0, 0, 1, 1]),
        ] {
            write(&mut board, &[(address, data)]);
            assert_eq!(board.memory.name_banks, names, "{address:x}");
        }
    }

    #[test]
    fn x1017_has_a_key_for_each_part_of_its_memory_and_two_orders_of_bank_bits() {
        let mut w = wires();
        let mut board = Banked::new(&cartridge(16, 16), X1017::M552).unwrap();
        for (key, number, at) in
            [(0xca, 0x7ef7, 0x67ff), (0x69, 0x7ef8, 0x6800), (0x84, 0x7ef9, 0x73ff)]
        {
            write(&mut board, &[(at, 5)]);
            assert_eq!(board.read(&mut w, at), Some(0), "{at:x} is locked");
            write(&mut board, &[(number, key), (at, 6)]);
            assert_eq!(board.read(&mut w, at), Some(6));
            write(&mut board, &[(number, key + 1)]);
            assert_eq!(board.read(&mut w, at), Some(0), "and locked again");
            write(&mut board, &[(number, key)]);
            assert_eq!(board.read(&mut w, at), Some(6));
        }
        assert_eq!((board.read(&mut w, 0x7400), board.read(&mut w, 0x5fff)), (Some(0), None));
        write(&mut board, &[(0x7efa, 0x30), (0x7efb, 0x08), (0x7efc, 0x04)]);
        assert_eq!(programs(&mut board), [3, 4, 8, 15]);
        let mut board = Banked::new(&cartridge(16, 16), X1017::M82).unwrap();
        write(&mut board, &[(0x7efa, 0x0c), (0x7efb, 0x10), (0x7efc, 0x20)]);
        assert_eq!(programs(&mut board), [3, 4, 8, 15]);
    }

    #[test]
    fn x1017_can_swap_the_halves_of_its_patterns() {
        let mut board = Banked::new(&cartridge(16, 16), X1017::M552).unwrap();
        assert_eq!(patterns(&mut board), [0, 1, 2, 3, 4, 5, 6, 7]);
        write(&mut board, &[(0x7ef1, 0x0b), (0x7ef5, 9)]);
        assert_eq!(patterns(&mut board), [0, 1, 10, 11, 4, 5, 6, 9]);
        assert_eq!(board.memory.name_banks, HORIZONTAL);
        write(&mut board, &[(0x7ef6, 3)]);
        assert_eq!(patterns(&mut board), [4, 5, 6, 9, 0, 1, 10, 11]);
        assert_eq!(board.memory.name_banks, VERTICAL);
    }

    #[test]
    fn vrc7_has_its_second_registers_behind_either_of_two_address_lines() {
        for line in [8, 0x10] {
            let mut board = Banked::new(&cartridge(16, 16), Vrc7::new(Region::Ntsc)).unwrap();
            assert_eq!(programs(&mut board), [0, 0, 0, 15]);
            write(&mut board, &[(0x8000, 1), (0x8000 | line, 2), (0x9000, 3), (0xd000 | line, 9)]);
            write(&mut board, &[(0x9030, 7), (0x9010, 7), (0xe000, 3)]);
            assert_eq!((programs(&mut board), board.pattern(0x1c00)), ([1, 2, 3, 15], 9));
            assert_eq!(board.memory.name_banks, [1; 4]);
        }
    }

    #[test]
    fn vrc7_plays_fm_audio_on_six_channels_and_silences_on_e000_bit_6() {
        let mut board = Banked::new(&cartridge(16, 16), Vrc7::new(Region::Ntsc)).unwrap();
        let mut w = wires();
        // Select instrument 1 (violin), volume 0 (loudest), F-num + key-on on channel 0.
        for &(reg, val) in &[(0x30u8, 0x10u8), (0x10, 0xac), (0x20, 0x18)] {
            board.write(&mut w, 0x9010, reg);
            board.write(&mut w, 0x9030, val);
        }
        let mut samples = vec![0i16; 798];
        board.add_sound(357_368, &mut samples);
        assert!(samples.iter().any(|&s| s != 0), "VRC7 channel 0 should produce FM audio");

        // Writing $E000 with bit 6 set silences and resets the FM unit; the DC blocker decays
        // smoothly with no further oscillation.
        board.end_frame(357_368);
        w.now = 0;
        board.write(&mut w, 0xe000, 0x40);
        let mut silenced = vec![0i16; 799];
        board.add_sound(357_368, &mut silenced);
        assert!(
            silenced[2..].windows(2).all(|w| w[0].abs_diff(w[1]) <= 1),
            "VRC7 should stay silent after $E000 bit 6"
        );
    }
}
