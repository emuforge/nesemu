//! Namco 163, mapper 19: a counter, name tables in the cartridge's patterns, and up to eight
//! channels of sound that play waves from the chip's own memory.
//!
//! Ported from Nestopia's `NstBoardNamcot163` and `NstTimer.hpp` (`ATTRIBUTION.md`).

use super::Memory;
use super::counters::Cycles;
use crate::board::{Board, Cartridge, LoadError};
use crate::cpu::{Clock, IrqSource, Wires};
use crate::region::Region;
use crate::sound::{Player, RATE};
use forge_state::{StateIo, Stateful};

/// From here on, a bank of a name table is one of the console's.
const CONSOLES: u8 = 0xe0;

/// How far a sample goes, where a channel's turn is `1 << 20`. A channel has one each 15 cycles
/// of the processor. The two bits more are those that a phase has more than the chip's.
const fn step(region: Region) -> u32 {
    let [clock, divider] = match region {
        Region::Ntsc => [236_250_000, 12 * 11],
        Region::Pal => [212_813_700, 16 * 8],
        Region::Dendy => [212_813_700, 15 * 8],
    };
    ((clock << 22) / (RATE as u64 * 15 * divider)) as u32
}

#[derive(Clone, Copy, Debug, Default)]
struct Channel {
    timer: u32,
    phase: u32,
}

forge_state::state_fields!(Channel { timer, phase });

/// The chip's memory, and what it plays.
#[derive(Clone, Debug)]
struct Waves {
    /// It is the console's, and never changes.
    step: u32,
    /// Waves, and then eight registers for each channel.
    memory: [u8; 0x80],
    address: u8,
    /// Whether the address goes on after each use.
    steps: bool,
    off: bool,
    channels: [Channel; 8],
    player: Player,
}

forge_state::state_fields!(Waves { memory, address, steps, off, channels, player });

/// How long a channel's wave is, as its register has it.
fn wave_length(register: u8) -> u32 {
    (0x100 - u32::from(register & 0xfc)) << 18
}

impl Waves {
    fn new(region: Region) -> Self {
        Self {
            step: step(region),
            memory: [0; 0x80],
            address: 0,
            steps: true,
            off: false,
            channels: [Channel::default(); 8],
            player: Player::new(region),
        }
    }

    /// Where the address is, before it goes on.
    fn next(&mut self) -> usize {
        let at = self.address;
        self.address = (at + u8::from(self.steps)) & 0x7f;
        usize::from(at & 0x7f)
    }

    fn write(&mut self, data: u8) {
        let at = self.next();
        if at >= 0x40 && at & 7 == 4 && wave_length(self.memory[at]) != wave_length(data) {
            self.channels[(at - 0x40) >> 3].phase = 0;
        }
        self.memory[at] = data;
    }

    /// Plays up to this moment.
    fn run_to(&mut self, at: Clock) {
        for _ in 0..self.player.due(at) {
            let level = if self.off { 0 } else { self.level() };
            self.player.push(level);
        }
    }

    fn level(&mut self) -> i64 {
        let playing = usize::from(self.memory[0x7f] >> 4 & 7) + 1;
        let turns = (playing as u32) << 20;
        let mut sum = 0;
        for i in 8 - playing..8 {
            let registers = &self.memory[0x40 + 8 * i..][..8];
            let frequency = u32::from(registers[0])
                | u32::from(registers[2]) << 8
                | u32::from(registers[4] & 3) << 16;
            let volume = u32::from(registers[7] & 15) * 16;
            if frequency == 0 || volume == 0 || registers[4] >> 5 == 0 {
                continue;
            }
            let channel = &mut self.channels[i];
            let time = channel.timer + self.step;
            channel.phase = (channel.phase + time / turns * frequency) % wave_length(registers[4]);
            channel.timer = time % turns;
            let at = (u32::from(registers[6]) + (channel.phase >> 18)) as u8;
            let two = self.memory[usize::from(at >> 1)];
            let one = if at & 1 == 0 { two & 15 } else { two >> 4 };
            sum += u32::from(one) * 4 * volume;
        }
        // The base's volume for it.
        i64::from(sum * 68 / 85)
    }
}

/// The board.
#[derive(Clone, Debug)]
pub struct N163 {
    memory: Memory,
    /// The bank of each name table: one of the console's, or of the patterns.
    names: [u8; 4],
    /// Its highest bit is whether it counts.
    count: u16,
    cycles: Cycles,
    waves: Waves,
}

impl N163 {
    /// The board with this in it, as it is when it is turned on.
    pub fn new(cartridge: &Cartridge) -> Result<Self, LoadError> {
        let mut memory = Memory::new(cartridge)?;
        memory.start_side_by_side();
        let names = memory.name_banks.map(|bank| CONSOLES | bank & 1);
        Ok(Self {
            memory,
            names,
            count: 0,
            cycles: Cycles::ON,
            waves: Waves::new(cartridge.region),
        })
    }

    /// How many more cycles it counts until it interrupts.
    fn left(&self) -> u32 {
        if (0x8000..0xffff).contains(&self.count) {
            0xffff - u32::from(self.count)
        } else {
            u32::MAX
        }
    }

    /// Where an address is in the patterns, if this name table is there.
    fn name_in_patterns(&self, address: u16) -> Option<usize> {
        let bank = self.names[usize::from(address >> 10 & 3)];
        let at = usize::from(bank) << 10 | usize::from(address & 0x3ff);
        (bank < CONSOLES).then_some(at & (self.memory.patterns.len() - 1))
    }

    fn name_at(&self, address: u16) -> usize {
        let bank = self.names[usize::from(address >> 10 & 3)];
        usize::from(bank & 1) << 10 | usize::from(address & 0x3ff)
    }
}

impl Board for N163 {
    const COUNTS: bool = true;
    const TIMED: bool = true;
    const STEADY: bool = true;
    const PLAIN: bool = true;

    #[inline(always)]
    fn name_table(&self, address: u16) -> &[u8; 0x400] {
        let address = address & !0x3ff;
        let names = match self.name_in_patterns(address) {
            Some(at) => &self.memory.patterns[at..],
            None => &self.memory.names[self.name_at(address)..],
        };
        names.first_chunk().expect("a whole table")
    }
    #[inline(always)]
    fn pattern_bank(&self, address: u16) -> &[u8; 0x400] {
        let at = self.memory.pattern_at(address & !0x3ff);
        self.memory.patterns[at..].first_chunk().expect("a whole bank")
    }

    #[inline(always)]
    fn program(&mut self, address: u16) -> u8 {
        let bank = self.memory.program_banks[usize::from(address >> 13 & 3)];
        self.memory.program[bank + usize::from(address & 0x1fff)]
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
        match address {
            0x4800..0x5000 => {
                let at = self.waves.next();
                Some(self.waves.memory[at])
            }
            0x5000..0x6000 => {
                self.count_cycles(wires);
                Some(self.count.to_le_bytes()[usize::from(address >= 0x5800)])
            }
            _ => self.memory.read_work(address),
        }
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        (0x8000..0xe000).contains(&address).then_some(0)
    }
    fn write(&mut self, wires: &mut Wires, address: u16, data: u8) {
        let slot = usize::from(address >> 11 & 15);
        match address {
            0x4800..0x5000 => {
                self.waves.run_to(wires.now);
                self.waves.write(data);
            }
            0x5000..0x6000 => {
                self.count_cycles(wires);
                let mut count = self.count.to_le_bytes();
                count[usize::from(address >= 0x5800)] = data;
                self.count = u16::from_le_bytes(count);
                wires.clear_irq(IrqSource::Cartridge);
            }
            0x8000..0xc000 => self.memory.map_patterns(slot, 1, data.into()),
            0xc000..0xe000 => self.names[slot & 3] = data,
            0xe000..0xe800 => {
                self.memory.map_program(0, 1, (data & 0x3f).into());
                self.waves.run_to(wires.now);
                self.waves.off = data & 0x40 != 0;
            }
            0xe800..0xf000 => self.memory.map_program(1, 1, (data & 0x3f).into()),
            0xf000..0xf800 => self.memory.map_program(2, 1, (data & 0x3f).into()),
            0xf800.. => {
                self.waves.address = data & 0x7f;
                self.waves.steps = data & 0x80 != 0;
            }
            _ => self.memory.write_work(address, data),
        }
    }
    #[inline(always)]
    fn pattern(&mut self, address: u16) -> u8 {
        self.memory.patterns[self.memory.pattern_at(address)]
    }
    fn write_pattern(&mut self, address: u16, data: u8) {
        let at = self.memory.pattern_at(address);
        if at >= self.memory.pattern_ram {
            self.memory.patterns[at] = data;
        }
    }
    #[inline(always)]
    fn name(&mut self, address: u16) -> u8 {
        match self.name_in_patterns(address) {
            Some(at) => self.memory.patterns[at],
            None => self.memory.names[self.name_at(address)],
        }
    }
    fn write_name(&mut self, address: u16, data: u8) {
        match self.name_in_patterns(address) {
            Some(at) if at >= self.memory.pattern_ram => self.memory.patterns[at] = data,
            Some(_) => {}
            None => {
                let at = self.name_at(address);
                self.memory.names[at] = data;
            }
        }
    }
    fn interrupts_from(&self, cycle: Clock) -> Clock {
        self.cycles.interrupts_from(self.left(), cycle)
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        let left = self.left();
        let passed = self.cycles.pass(wires, left - 1);
        if left != u32::MAX {
            self.count += passed as u16;
        }
        let Self { count, cycles, .. } = self;
        cycles.run(wires, || {
            if !(0x8000..0xffff).contains(count) {
                return false;
            }
            *count += 1;
            *count == 0xffff
        });
    }
    fn add_sound(&mut self, now: Clock, samples: &mut [i16]) {
        self.waves.run_to(now);
        self.waves.player.add_to(samples);
    }
    fn set_sound_limit(&mut self, limit: Clock) {
        self.waves.player.limit = limit;
    }
    fn end_frame(&mut self, frame: Clock) {
        self.cycles.end_frame(frame);
        self.waves.player.end_frame(frame);
    }
    fn reset(&mut self) {
        self.cycles = Cycles::ON;
        let Waves { memory, off, .. } = self.waves;
        self.waves = Waves { memory, off, ..Waves::new(self.waves.player.region()) };
    }
    fn state(&mut self, io: &mut StateIo) {
        self.memory.state(io);
        io.io(&mut self.names);
        io.io(&mut self.count);
        io.io(&mut self.cycles);
        self.waves.state(io);
        let waves = &self.waves;
        let channels = waves.channels.iter().all(|c| c.timer < 8 << 20 && c.phase < wave_length(0));
        if !channels || waves.address > 0x7f || !waves.player.is_right() {
            io.fail("the Namco 163 cannot be like this");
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
    use crate::cpu::CYCLE;

    fn board() -> N163 {
        N163::new(&cartridge(16, 256)).unwrap()
    }

    #[test]
    fn it_interrupts_at_the_end_of_its_counter_and_stays_there() {
        let (mut board, mut w) = (board(), wires());
        board.write(&mut w, 0x5000, 0xf9);
        board.write(&mut w, 0x5800, 0xff);
        for left in (0..6).rev() {
            assert_eq!(w.irq_low(), 0);
            w.now += CYCLE;
            board.count_cycles(&mut w);
            assert_eq!(board.read(&mut w, 0x5000), Some(0xff - left));
        }
        assert_eq!(w.irq_low(), IrqSource::Cartridge as u8);
        w.now += 10 * CYCLE;
        assert_eq!([0x5000, 0x5800].map(|a| board.read(&mut w, a)), [Some(0xff); 2]);
        board.write(&mut w, 0x5800, 0x7f);
        assert_eq!(w.irq_low(), 0);
    }

    #[test]
    fn a_name_table_is_the_consoles_or_one_of_the_patterns() {
        let (mut board, mut w) = (board(), wires());
        for (address, bank) in [(0xc000, 0xe0), (0xc800, 0xe1), (0xd000, 9), (0xd800, 0xe0)] {
            board.write(&mut w, address, bank);
        }
        for (address, data) in [(0x2001, 1), (0x2401, 2), (0x2801, 3)] {
            board.write_name(address, data);
        }
        assert_eq!([0x2001, 0x2401, 0x2801, 0x2c01].map(|a| board.name(a)), [1, 2, 9, 1]);
    }

    #[test]
    fn the_address_of_its_memory_goes_on_only_if_it_was_told_to() {
        let (mut board, mut w) = (board(), wires());
        for (address, data) in [(0xf800, 0xff), (0x4800, 5), (0x4800, 6), (0xf800, 0x7f)] {
            board.write(&mut w, address, data);
        }
        assert_eq!([(); 2].map(|()| board.read(&mut w, 0x4800)), [Some(5); 2]);
        board.write(&mut w, 0xf800, 0);
        assert_eq!(board.read(&mut w, 0x4800), Some(6), "after the last comes the first");
    }

    #[test]
    fn a_wave_has_its_frequency_and_the_steps_that_time_is_played_in_change_nothing() {
        let play = |steps: u32| {
            let (mut board, mut w) = (board(), wires());
            // A square of 32 steps, for the last channel alone.
            let wave = (0..16).map(|i| (i, if i < 8 { 0xff } else { 0 }));
            let registers = [(0x78, 0), (0x7a, 0x40), (0x7c, 0xe0), (0x7e, 0), (0x7f, 0x0f)];
            for (at, data) in wave.chain(registers) {
                board.write(&mut w, 0xf800, at);
                board.write(&mut w, 0x4800, data);
            }
            let length = 1_789_773 / 10 * CYCLE / steps;
            (1..=steps).for_each(|i| board.waves.run_to(i * length));
            board.waves.player.samples().to_vec()
        };
        let samples = play(1);
        assert_eq!(samples, play(10));
        let rises = samples.windows(2).filter(|s| s[0] < 0 && s[1] >= 0).count();
        // 16384 of 65536 steps, 1789773 / 15 times a second, for 32 of them: 932 a second.
        assert!((92..=94).contains(&rises), "{rises} in a tenth of a second");
        let off = samples.iter().all(|&s| s == 0);
        assert!(!off);
    }

    #[test]
    fn its_name_tables_are_the_consoles_side_by_side_at_first() {
        for side_by_side in [false, true] {
            let c = Cartridge { side_by_side, ..cartridge(16, 256) };
            assert_eq!(N163::new(&c).unwrap().names, [0xe0, 0xe1, 0xe0, 0xe1]);
        }
    }
}
