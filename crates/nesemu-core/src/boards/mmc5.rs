//! MMC5, mapper 5, without its sound, which a console for the US does not play.
//!
//! It follows the picture line by line, and can give each tile of the background its own
//! patterns and colours, or show another picture beside it.
//!
//! Ported from Nestopia's `NstBoardMmc5` (`ATTRIBUTION.md`).

use super::Memory;
use super::mmc5_sound::Sound;
use crate::board::{Board, Cartridge, LoadError};
use crate::cpu::{Clock, IrqSource, NEVER, Wires};
use crate::ppu::{LINE, View};
use crate::sound::Played;
use forge_state::{StateIo, Stateful};

/// Interrupts may be asked for.
const ENABLED: u8 = 0x01;
/// Lines are being drawn.
const IN_FRAME: u8 = 0x40;
/// The line was reached.
const HIT: u8 = 0x80;

/// The lines that are counted before the first one that is drawn.
const BEFORE: u8 = 0u8.wrapping_sub(2);

/// What the PPU reads patterns for.
const NOTHING: u8 = 0;
const BACKGROUND: u8 = 1;
const SPRITES: u8 = 2;

/// Which part of the frame comes next.
const BLANK: u8 = 0;
const PRE_RENDER: u8 = 1;
const FIRST: u8 = 2;
const LINES: u8 = 3;

/// A tile's two bits of colour, for all four tiles of an attribute byte.
fn four_times(colors: u8) -> u8 {
    (colors & 3) * 0x55
}

/// What is seen in 8 KiB of the program's addresses.
#[derive(Clone, Copy, Debug)]
enum Source {
    Program,
    /// Where in the cartridge's memory it starts.
    Work(usize),
    Nothing,
}

#[derive(Clone, Debug)]
struct Registers {
    program_mode: u8,
    pattern_mode: u8,
    /// What the chip's own memory is used for.
    own_mode: u8,
    factors: [u8; 2],
    programs: [u8; 4],
    /// Both have to be right to write to the cartridge's memory.
    unlocked: [bool; 2],
    /// The memory at `$6000`, if any.
    low: Option<u8>,
    names: u8,
    /// The banks for sprites, and those for the background when sprites are tall.
    patterns_a: [u16; 8],
    patterns_b: [u16; 4],
    patterns_high: u8,
    /// Whether the last bank that was written is one of the second set.
    last_is_b: bool,
    fetch: u8,
    fill_tile: u8,
    fill_colors: u8,
    /// What the chip's own memory has for the tile that is being read.
    tile: u8,
    split: Split,
    irq: u8,
    irq_line: u8,
    /// The line, as it is counted.
    count: u8,
    phase: u8,
    line: u8,
    /// When the next part of the frame starts.
    next: Clock,
}

impl Registers {
    /// The registers after power-on and after a reset.
    fn new() -> Self {
        Registers {
            program_mode: 3,
            pattern_mode: 0,
            own_mode: 0,
            factors: [0; 2],
            programs: [0xff; 4],
            unlocked: [false; 2],
            low: None,
            names: 0,
            patterns_a: [0, 1, 2, 3, 4, 5, 6, 7],
            patterns_b: [0, 1, 2, 3],
            patterns_high: 0,
            last_is_b: false,
            fetch: NOTHING,
            fill_tile: 0,
            fill_colors: 0,
            tile: 0,
            split: Split { control: 0, tile: 0, inside: false, start: 0, bank: 0, x: 0, y: 0 },
            irq: 0,
            irq_line: 0,
            count: BEFORE,
            phase: BLANK,
            line: 240,
            next: 0,
        }
    }
}

/// The other picture, on one side of the screen.
#[derive(Clone, Debug)]
struct Split {
    control: u8,
    tile: u16,
    inside: bool,
    start: u8,
    bank: u8,
    x: u8,
    y: u8,
}

forge_state::state_fields!(Split { control, tile, inside, start, bank, x, y });
forge_state::state_fields!(Registers {
    program_mode,
    pattern_mode,
    own_mode,
    factors,
    programs,
    unlocked,
    low,
    names,
    patterns_a,
    patterns_b,
    patterns_high,
    last_is_b,
    fetch,
    fill_tile,
    fill_colors,
    tile,
    split,
    irq,
    irq_line,
    count,
    phase,
    line,
    next,
});

/// The board, with all of its sizes of memory.
#[derive(Clone, Debug)]
pub struct Mmc5 {
    memory: Memory,
    /// The chip's own memory.
    own: Box<[u8; 0x400]>,
    r: Registers,
    /// What the registers make of the program's addresses.
    sources: [Source; 4],
    /// What the PPU was like when it was last looked at.
    view: View,
    sound: Sound,
    /// How long a dot is, and when vertical blanking ends. They are the console's.
    dot: Clock,
    vblank_end: Clock,
}

impl Mmc5 {
    /// The board with this in it, as it is when it is turned on.
    pub fn new(cartridge: &Cartridge) -> Result<Self, LoadError> {
        let mut board = Self {
            memory: Memory::new(cartridge)?,
            own: Box::new([0; 0x400]),
            r: Registers::new(),
            sources: [Source::Program; 4],
            view: View::default(),
            sound: Sound::new(cartridge.region),
            dot: cartridge.region.dot(),
            vblank_end: cartridge.region.vblank_end(),
        };
        board.update_programs();
        board.show_a();
        Ok(board)
    }

    /// Which 8 KiB of the cartridge's memory a bank is. Its chips have 8 or 32 KiB each.
    fn work_bank(&self, bank: u8) -> Option<u8> {
        let bank = bank & 7;
        match self.memory.work.len() {
            0 => None,
            0x4000 => Some(bank >> 2),
            0x8000 => (bank < 4).then_some(bank),
            0xa000 => Some(bank.min(4)),
            0x1_0000 => Some(bank),
            _ => (bank < 4).then_some(0),
        }
    }

    fn show_program(&mut self, slot: usize, bank: u8) {
        self.sources[slot] = if bank & 0x80 != 0 {
            self.memory.map_program(slot, 1, usize::from(bank & 0x7f));
            Source::Program
        } else {
            match self.work_bank(bank) {
                Some(bank) => Source::Work(usize::from(bank) * 0x2000),
                None => Source::Nothing,
            }
        };
    }

    fn update_programs(&mut self) {
        let [first, second, third, last] = self.r.programs;
        self.sources = [Source::Program; 4];
        match self.r.program_mode {
            0 => self.memory.map_program(0, 4, usize::from(last >> 2)),
            1 => {
                self.show_program(0, second & 0xfe);
                self.show_program(1, second | 1);
                self.memory.map_program(2, 2, usize::from(last >> 1));
            }
            mode => {
                let [a, b] = if mode == 2 { [second & 0xfe, second | 1] } else { [first, second] };
                self.show_program(0, a);
                self.show_program(1, b);
                self.show_program(2, third);
                self.memory.map_program(3, 1, last.into());
            }
        }
    }

    fn show_a(&mut self) {
        let size = 8 >> self.r.pattern_mode;
        for slot in (0..8).step_by(size) {
            let bank = self.r.patterns_a[slot + size - 1];
            self.memory.map_patterns(slot, size, bank.into());
        }
    }

    fn show_b(&mut self) {
        let size = 8 >> self.r.pattern_mode;
        for slot in (0..8).step_by(size) {
            let bank = self.r.patterns_b[(slot + size - 1) & 3];
            self.memory.map_patterns(slot, size, bank.into());
        }
    }

    fn show_last(&mut self) {
        if self.r.last_is_b { self.show_b() } else { self.show_a() }
    }

    /// Whether one set of banks is for everything, and the last one written is seen.
    fn has_one_set(&self) -> bool {
        !self.view.tall || !self.view.on || self.view.blank
    }

    fn splits(&self) -> bool {
        self.r.split.control & 0x80 != 0 && self.r.own_mode < 2
    }

    /// Goes to the next tile, and says whether it is the other picture's.
    fn step_split(&mut self) -> bool {
        let split = &mut self.r.split;
        if self.r.fetch != BACKGROUND {
            return false;
        }
        split.x = (split.x + 1) & 0x1f;
        let left = split.x < split.control & 0x1f;
        split.inside = left != (split.control & 0x40 != 0);
        if split.inside {
            split.tile = u16::from(split.y & 0xf8) << 2 | u16::from(split.x);
        }
        split.inside
    }

    fn split_colors(&self) -> u8 {
        let tile = self.r.split.tile;
        let at = 0x3c0 | tile >> 4 & 0x38 | tile >> 2 & 7;
        four_times(self.own[usize::from(at & 0x3ff)] >> (tile >> 4 & 4 | tile & 2))
    }

    /// A byte of the patterns in this bank of 4 KiB.
    fn pattern_in(&self, bank: usize, address: u16) -> u8 {
        let at = (bank << 12) + usize::from(address & 0xfff);
        self.memory.patterns[at & (self.memory.patterns.len() - 1)]
    }

    /// Where an address from `$6000` on is in the cartridge's memory.
    fn work_at(&self, address: u16) -> Option<usize> {
        let start = if address < 0x8000 {
            usize::from(self.r.low?) * 0x2000
        } else if let Source::Work(start) = self.sources[usize::from(address >> 13 & 3)] {
            start
        } else {
            return None;
        };
        Some(start + usize::from(address & 0x1fff))
    }

    fn write_register(&mut self, wires: &mut Wires, address: u16, data: u8) {
        let high = u16::from(self.r.patterns_high) << 8;
        match address {
            0x5100 => {
                self.r.program_mode = data & 3;
                self.update_programs();
            }
            0x5101 => {
                if self.r.pattern_mode != data & 3 {
                    self.r.pattern_mode = data & 3;
                    if self.has_one_set() {
                        self.show_last();
                    }
                }
            }
            0x5102 => self.r.unlocked[0] = data == 2,
            0x5103 => self.r.unlocked[1] = data == 1,
            0x5104 => self.r.own_mode = data & 3,
            0x5105 => self.r.names = data,
            0x5106 => self.r.fill_tile = data,
            0x5107 => self.r.fill_colors = four_times(data),
            0x5113 => self.r.low = self.work_bank(data),
            0x5114..=0x5117 => {
                self.r.programs[usize::from(address - 0x5114)] = data;
                self.update_programs();
            }
            0x5120..=0x5127 if self.changes(address, data) => {
                self.r.patterns_a[usize::from(address & 7)] = high | u16::from(data);
                self.r.last_is_b = false;
                if self.has_one_set() || self.r.fetch == SPRITES {
                    self.show_a();
                }
            }
            0x5128..=0x512b if self.changes(address, data) => {
                self.r.patterns_b[usize::from(address & 3)] = high | u16::from(data);
                self.r.last_is_b = true;
                if self.has_one_set() || self.r.fetch == BACKGROUND {
                    self.show_b();
                }
            }
            0x5130 => self.r.patterns_high = data & 3,
            0x5200 => self.r.split.control = data,
            0x5201 => self.r.split.start = if data >= 240 { data - 16 } else { data },
            0x5202 => self.r.split.bank = data,
            0x5203 => self.r.irq_line = data,
            0x5204 if data & 0x80 != 0 => {
                self.r.irq |= ENABLED;
                if self.r.irq & HIT != 0 {
                    wires.irq(IrqSource::Cartridge, wires.now);
                }
            }
            0x5204 => {
                self.r.irq &= !ENABLED;
                wires.clear_irq(IrqSource::Cartridge);
            }
            0x5205 | 0x5206 => self.r.factors[usize::from(address - 0x5205)] = data,
            0x5c00.. => {
                let data = if self.r.own_mode < 2 && self.r.irq & IN_FRAME == 0 { 0 } else { data };
                if self.r.own_mode != 3 {
                    self.own[usize::from(address & 0x3ff)] = data;
                }
            }
            _ => {}
        }
    }

    /// Whether this write changes what the PPU sees.
    fn changes(&self, address: u16, data: u8) -> bool {
        let r = &self.r;
        let bank = u16::from(r.patterns_high) << 8 | u16::from(data);
        match address {
            0x5101 => r.pattern_mode != data & 3,
            0x5104 => r.own_mode != data & 3,
            0x5105 => r.names != data,
            0x5106 | 0x5107 => r.names & r.names << 1 != 0,
            0x5120..=0x5127 => r.last_is_b || r.patterns_a[usize::from(address & 7)] != bank,
            0x5128..=0x512b => !r.last_is_b || r.patterns_b[usize::from(address & 3)] != bank,
            0x5130 => r.patterns_high != data & 3,
            0x5200 => r.split.control != data,
            0x5201 => r.split.start != if data >= 240 { data - 16 } else { data },
            0x5202 => r.split.bank != data,
            0x5c00..0x6000 => r.own_mode < 2,
            _ => false,
        }
    }
}

impl Board for Mmc5 {
    const COUNTS: bool = true;
    const SEES_PPU: bool = true;

    #[inline(always)]
    fn program(&mut self, address: u16) -> u8 {
        let (slot, low) = (usize::from(address >> 13 & 3), usize::from(address & 0x1fff));
        match self.sources[slot] {
            Source::Program => self.memory.program[self.memory.program_banks[slot] + low],
            Source::Work(start) => self.memory.work[start + low],
            Source::Nothing => (address >> 8) as u8,
        }
    }
    fn read(&mut self, wires: &mut Wires, address: u16) -> Option<u8> {
        let product = u16::from(self.r.factors[0]) * u16::from(self.r.factors[1]);
        Some(match address {
            0x5015 => self.sound.status(wires.now),
            0x5204 => {
                let status = self.r.irq & (IN_FRAME | HIT);
                self.r.irq &= !HIT;
                wires.clear_irq(IrqSource::Cartridge);
                status
            }
            0x5205 => product as u8,
            0x5206 => (product >> 8) as u8,
            0x5c00..0x6000 if self.r.own_mode >= 2 => self.own[usize::from(address & 0x3ff)],
            0x6000.. => match self.work_at(address) {
                Some(at) => self.memory.work[at],
                None => (address >> 8) as u8,
            },
            0x5c00.. => (address >> 8) as u8,
            _ => return None,
        })
    }
    fn before_write(&self, _now: Clock, address: u16, data: u8) -> Option<Clock> {
        self.changes(address, data).then_some(0)
    }
    fn write(&mut self, wires: &mut Wires, address: u16, data: u8) {
        if address < 0x5100 {
            self.sound.write(wires.now, address, data);
        } else if address < 0x6000 {
            self.write_register(wires, address, data);
        } else if self.r.unlocked == [true; 2]
            && let Some(at) = self.work_at(address)
        {
            self.memory.work[at] = data;
        }
    }
    #[inline(always)]
    fn pattern(&mut self, address: u16) -> u8 {
        let r = &self.r;
        if r.split.inside && self.splits() {
            self.pattern_in(r.split.bank.into(), address)
        } else if r.own_mode == 1 && r.fetch == BACKGROUND {
            let bank = usize::from(r.tile & 0x3f) | usize::from(r.patterns_high) << 6;
            self.pattern_in(bank, address)
        } else {
            self.memory.patterns[self.memory.pattern_at(address)]
        }
    }
    fn write_pattern(&mut self, address: u16, data: u8) {
        let at = self.memory.pattern_at(address);
        if at >= self.memory.pattern_ram {
            self.memory.patterns[at] = data;
        }
    }
    fn name(&mut self, address: u16) -> u8 {
        let at = usize::from(address & 0x3ff);
        let is_tile = at < 0x3c0;
        if self.splits() {
            if is_tile && self.step_split() {
                return self.own[usize::from(self.r.split.tile & 0x3ff)];
            }
            if !is_tile && self.r.split.inside {
                return self.split_colors();
            }
        }
        if self.r.own_mode == 1 {
            if !is_tile {
                return four_times(self.r.tile >> 6);
            }
            self.r.tile = self.own[at];
        }
        match self.r.names >> (address >> 9 & 6) & 3 {
            2 if self.r.own_mode < 2 => self.own[at],
            2 => 0,
            3 if is_tile => self.r.fill_tile,
            3 => self.r.fill_colors,
            i => self.memory.names[usize::from(i) << 10 | at],
        }
    }
    fn write_name(&mut self, address: u16, data: u8) {
        let at = usize::from(address & 0x3ff);
        match self.r.names >> (address >> 9 & 6) & 3 {
            1 => self.memory.names[0x400 | at] = data,
            2 if self.r.own_mode < 2 => self.own[at] = data,
            _ => self.memory.names[at] = data,
        }
    }
    fn see_ppu(&mut self, view: View) {
        self.view = view;
    }
    fn needs_ppu(&self, now: Clock) -> bool {
        // What is left of the last line has to be drawn before the picture ends.
        self.r.phase == LINES && self.r.next <= now && {
            let lines = (now - self.r.next) / (LINE * self.dot) + 1;
            Clock::from(self.r.line) + lines >= 240
        }
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        let on = self.view.on;
        while self.r.next <= wires.now {
            let r = &mut self.r;
            match r.phase {
                BLANK => {
                    r.next = self.vblank_end;
                    r.phase = PRE_RENDER;
                    continue;
                }
                PRE_RENDER => {
                    r.count = r.count.wrapping_add(on.into());
                    r.next -= if self.view.short { self.dot } else { 0 };
                    r.phase = FIRST;
                }
                FIRST => {
                    if on {
                        r.count = r.count.wrapping_add(1);
                        r.irq = r.irq & ENABLED | IN_FRAME;
                        wires.clear_irq(IrqSource::Cartridge);
                    }
                    r.line = 0;
                    r.phase = LINES;
                }
                _ => {
                    r.line += 1;
                    if on {
                        r.count = r.count.wrapping_add(1);
                        if r.count == r.irq_line && r.irq_line != 0 {
                            r.irq |= HIT;
                        }
                        if r.irq & (HIT | ENABLED) == HIT | ENABLED {
                            wires.irq(IrqSource::Cartridge, r.next);
                        }
                    }
                    if r.line >= 240 {
                        r.count = BEFORE;
                        r.next = NEVER;
                        r.irq &= ENABLED | HIT;
                        r.fetch = NOTHING;
                        r.split.inside = false;
                        self.show_last();
                        return;
                    }
                }
            }
            self.r.next += LINE * self.dot;
        }
    }
    fn mask_written(&mut self, on: bool) {
        if !on {
            self.r.count = BEFORE;
            self.r.irq &= ENABLED | HIT;
            self.r.fetch = NOTHING;
            self.r.split.inside = false;
        }
    }
    fn sprites_start(&mut self, _wires: &mut Wires) {
        self.r.fetch = SPRITES;
        self.r.split.inside = false;
        if self.view.on {
            if self.r.last_is_b && !self.view.tall { self.show_b() } else { self.show_a() }
        }
    }
    fn sprites_end(&mut self, _wires: &mut Wires) {
        if !self.view.on {
            return;
        }
        self.r.fetch = BACKGROUND;
        let split = &mut self.r.split;
        split.x = 0x1f;
        split.y = match split.y {
            _ if !self.view.visible => split.start,
            y @ 0..239 => y + 1,
            _ => 0,
        };
        if self.r.last_is_b || self.view.tall { self.show_b() } else { self.show_a() }
    }
    fn add_sound(&mut self, now: Clock, samples: &mut [i16]) {
        self.sound.add_to(now, samples);
    }
    fn set_sound_limit(&mut self, limit: Clock) {
        self.sound.limit = limit;
    }
    fn end_frame(&mut self, frame: Clock) {
        self.r.next = 0;
        self.r.phase = BLANK;
        self.sound.end_frame(frame);
    }
    fn reset(&mut self) {
        self.r = Registers::new();
        self.sound.restart(Played::default());
        self.update_programs();
        self.show_a();
    }
    fn state(&mut self, io: &mut StateIo) {
        self.memory.state(io);
        io.io(&mut self.own);
        self.r.state(io);
        let r = &self.r;
        let banks = self.memory.work.len() / 0x2000;
        if r.program_mode > 3
            || r.pattern_mode > 3
            || r.own_mode > 3
            || r.patterns_high > 3
            || r.fetch > SPRITES
            || r.phase > LINES
            || r.line > 240
            || r.split.x > 31
            || r.split.y > 239
            || r.low.is_some_and(|bank| usize::from(bank) >= banks)
        {
            return io.fail("MMC5 has a register that it cannot have");
        }
        self.update_programs();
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
    fn battery(&self) -> Option<&[u8]> {
        (self.memory.battery && !self.memory.work.is_empty()).then_some(&self.memory.work)
    }
    fn battery_mut(&mut self) -> Option<&mut [u8]> {
        (self.memory.battery && !self.memory.work.is_empty()).then_some(&mut self.memory.work)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{cartridge, wires};
    use super::*;
    use crate::ppu::{DOT, VBLANK_END};

    const ON: View = View { on: true, tall: true, blank: false, visible: true, short: false };

    fn board() -> Mmc5 {
        Mmc5::new(&cartridge(32, 256)).unwrap()
    }

    fn write(board: &mut Mmc5, writes: &[(u16, u8)]) {
        for &(address, data) in writes {
            board.write(&mut wires(), address, data);
        }
    }

    #[test]
    fn each_mode_shows_the_program_in_banks_of_its_size() {
        let modes = [[28, 29, 30, 31], [10, 11, 30, 31], [10, 11, 7, 31], [5, 10, 7, 31]];
        for (mode, seen) in (0..).zip(modes) {
            let mut board = board();
            let banks = [(0x5114, 0x85), (0x5115, 0x8a), (0x5116, 0x87), (0x5117, 0xff)];
            write(&mut board, &banks);
            write(&mut board, &[(0x5100, mode)]);
            assert_eq!([0x8000, 0xa000, 0xc000, 0xe000].map(|a| board.program(a)), seen);
        }
    }

    #[test]
    fn memory_can_be_where_the_program_is_and_is_written_only_when_both_locks_are_open() {
        let mut board = board();
        write(&mut board, &[(0x5114, 0), (0x5113, 0), (0x8001, 7)]);
        assert_eq!(board.program(0x8001), 0);
        write(&mut board, &[(0x5102, 2), (0x5103, 1), (0x8001, 7)]);
        assert_eq!((board.program(0x8001), board.read(&mut wires(), 0x6001)), (7, Some(7)));
        write(&mut board, &[(0x5114, 4)]);
        assert_eq!(board.program(0x8001), 0x80, "there is no such memory");
    }

    #[test]
    fn it_multiplies() {
        let mut board = board();
        write(&mut board, &[(0x5205, 200), (0x5206, 201)]);
        let product = [0x5205, 0x5206].map(|a| board.read(&mut wires(), a).unwrap());
        assert_eq!(u16::from_le_bytes(product), 200 * 201);
    }

    #[test]
    fn tall_sprites_and_the_background_have_banks_of_their_own() {
        let mut board = board();
        board.see_ppu(ON);
        write(&mut board, &[(0x5101, 3), (0x5120, 9), (0x5128, 20)]);
        board.sprites_start(&mut wires());
        assert_eq!(board.pattern(0), 9);
        board.sprites_end(&mut wires());
        assert_eq!((board.pattern(0), board.pattern(0x1000)), (20, 20));
        board.see_ppu(View { tall: false, ..ON });
        write(&mut board, &[(0x5120, 11)]);
        assert_eq!(board.pattern(0), 11, "the last one that was written is for both");
    }

    #[test]
    fn its_own_memory_can_choose_the_patterns_and_colors_of_each_tile() {
        let mut board = board();
        board.see_ppu(ON);
        write(&mut board, &[(0x5127, 2), (0x5104, 2), (0x5c05, 0xc3), (0x5104, 1)]);
        board.sprites_end(&mut wires());
        board.name(0x2005);
        assert_eq!((board.name(0x23c1), board.pattern(0)), (0xff, 12));
        board.sprites_start(&mut wires());
        assert_eq!(board.pattern(0), 16, "sprites have the usual banks");
    }

    #[test]
    fn name_tables_are_the_consoles_its_own_or_filled() {
        let mut board = board();
        write(&mut board, &[(0x5105, 0b1110_0100), (0x5106, 0x12), (0x5107, 2)]);
        for (address, data) in [(0x2001, 1), (0x2401, 2), (0x2801, 3)] {
            board.write_name(address, data);
        }
        assert_eq!([0x2001, 0x2401, 0x2801, 0x2c01].map(|a| board.name(a)), [1, 2, 3, 0x12]);
        assert_eq!(board.name(0x2fc0), 0xaa);
        write(&mut board, &[(0x5104, 2)]);
        assert_eq!(board.name(0x2801), 0);
    }

    #[test]
    fn the_other_picture_is_on_the_side_that_it_was_told() {
        for (control, left) in [(0x82, true), (0xc2, false)] {
            let mut board = board();
            board.see_ppu(ON);
            write(&mut board, &[(0x5104, 2), (0x5c00, 5), (0x5c02, 5), (0x5104, 0)]);
            write(&mut board, &[(0x5200, control), (0x5202, 3)]);
            board.see_ppu(View { visible: false, ..ON });
            board.sprites_end(&mut wires());
            assert_eq!((board.name(0x2000) == 5, board.pattern(0) == 12), (left, left));
            board.name(0x2001);
            assert_eq!((board.name(0x2002) == 5, board.pattern(0) == 12), (!left, !left));
        }
    }

    #[test]
    fn it_interrupts_at_its_line_and_only_while_the_ppu_draws() {
        for on in [true, false] {
            let (mut board, mut w) = (board(), wires());
            board.see_ppu(View { on, ..ON });
            write(&mut board, &[(0x5203, 10), (0x5204, 0x80)]);
            let first = VBLANK_END + LINE * DOT;
            w.now = first + 10 * LINE * DOT - 1;
            board.count_cycles(&mut w);
            assert_eq!(w.irq_low(), 0);
            w.now += 1;
            board.count_cycles(&mut w);
            assert_eq!(w.irq_low() != 0, on);
            assert_eq!(board.read(&mut w, 0x5204), Some(if on { HIT | IN_FRAME } else { 0 }));
            assert_eq!(w.irq_low(), 0);
            assert!(!board.needs_ppu(w.now));
            w.now = first + 240 * LINE * DOT;
            assert!(board.needs_ppu(w.now));
            board.count_cycles(&mut w);
            assert_eq!(board.read(&mut w, 0x5204).unwrap() & IN_FRAME, 0);
            assert!(!board.needs_ppu(w.now));
        }
    }
}
