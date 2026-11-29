//! VRC6, mappers 24 and 26: VRC4's counter, and two pulses and a sawtooth of its own.
//!
//! Ported from Nestopia's `NstBoardKonamiVrc6` (`ATTRIBUTION.md`).

use super::counters::names;
use super::konami::VrcIrq;
use super::{HORIZONTAL, Mapper, Memory, VERTICAL};
use crate::cpu::{Clock, Wires};
use crate::sound::{Blocker, Timing};
use forge_state::StateIo;

/// How loud a step of a channel is.
const VOLUME: i64 = 512;

/// One of the three channels.
#[derive(Clone, Copy, Debug)]
struct Channel {
    control: u8,
    /// How long a step is, less one. Its highest bit is whether the channel is on.
    length: u16,
    timer: i64,
    step: u8,
    /// What the sawtooth has added up.
    level: u8,
}

forge_state::state_fields!(Channel { control, length, timer, step, level });

impl Channel {
    const NEW: Self = Self { control: 0, length: 0, timer: 0, step: 0, level: 0 };

    fn write(&mut self, register: usize, data: u8) {
        match register {
            0 => self.control = data,
            1 => self.length = self.length & 0xff00 | u16::from(data),
            _ => self.length = self.length & 0x00ff | u16::from(data & 0x8f) << 8,
        }
    }

    /// How long a step is, in cycles, if the channel can be heard.
    fn period(&self, volume: u8) -> Option<i64> {
        let length = i64::from(self.length & 0xfff);
        (self.length & 0x8000 != 0 && volume != 0 && length >= 4).then_some(length + 1)
    }

    /// Goes on by a sample, and gives the average of what `step` says each step's level is.
    fn play(&mut self, period: i64, sample: i64, step: impl Fn(&mut Self) -> i64, now: i64) -> i64 {
        let before = self.timer;
        self.timer -= sample;
        if self.timer >= 0 {
            return now * VOLUME;
        }
        let mut sum = before * now;
        while self.timer < 0 {
            let level = step(self);
            sum += (-self.timer).min(period) * level;
            self.timer += period;
        }
        (sum * VOLUME + sample / 2) / sample
    }

    fn pulse(&mut self, timing: &Timing) -> i64 {
        // With its highest bit, it would be a steady level.
        let volume = if self.control & 0x80 != 0 { 0 } else { self.control & 15 };
        let Some(period) = self.period(volume) else { return 0 };
        let level =
            move |c: &Self| if c.step <= c.control >> 4 & 7 { i64::from(volume) } else { 0 };
        let now = level(self);
        let step = |c: &mut Self| {
            c.step = (c.step + 1) & 15;
            level(c)
        };
        self.play(period * timing.cycle, timing.sample, step, now)
    }

    fn sawtooth(&mut self, timing: &Timing) -> i64 {
        let add = self.control & 0x3f;
        let Some(period) = self.period(add) else { return 0 };
        let now = i64::from(self.level >> 3);
        let step = |c: &mut Self| {
            c.step += 1;
            if c.step >= 7 {
                (c.step, c.level) = (0, 0);
            }
            c.level = c.level.wrapping_add(add);
            i64::from(c.level >> 3)
        };
        self.play(period * 2 * timing.cycle, timing.sample, step, now)
    }
}

/// The chip's sound, in step with the console's own.
#[derive(Clone, Debug)]
struct Sound {
    /// It is the console's, and never changes.
    timing: &'static Timing,
    channels: [Channel; 3],
    blocker: Blocker,
    /// Up to when it has played, and how much of this sample is done.
    at: Clock,
    done: i64,
    /// This frame's samples so far.
    samples: Vec<i64>,
}

// All but the samples, which are the last frame's.
forge_state::state_fields!(Sound { channels, blocker, at, done });

impl Sound {
    fn new(timing: &'static Timing) -> Self {
        Self {
            timing,
            channels: [Channel::NEW; 3],
            blocker: Blocker::default(),
            at: 0,
            done: 0,
            samples: Vec::new(),
        }
    }

    fn run_to(&mut self, at: Clock) {
        if at > self.at {
            self.done += i64::from(at - self.at) * self.timing.units;
            self.at = at;
            while self.done >= self.timing.sample {
                self.done -= self.timing.sample;
                let [first, second, saw] = &mut self.channels;
                let level = first.pulse(self.timing) + second.pulse(self.timing);
                let level = level + saw.sawtooth(self.timing);
                let sample = self.blocker.apply(level);
                self.samples.push(sample);
            }
        }
    }
}

/// The board.
#[derive(Clone, Debug)]
pub struct Vrc6 {
    irq: VrcIrq,
    sound: Sound,
    /// The address lines that are the higher and the lower bit of a register's number. They
    /// never change.
    lines: [u16; 2],
}

impl Vrc6 {
    /// The chip of mapper 24, or 26, in an NTSC or a PAL console.
    pub fn new(mapper: u16, pal: bool) -> Self {
        let lines = if mapper == 24 { [2, 1] } else { [1, 2] };
        Self { irq: VrcIrq::NEW, sound: Sound::new(Timing::of(pal)), lines }
    }

    fn register(&self, address: u16) -> usize {
        let [high, low] = self.lines.map(|line| usize::from(address & line != 0));
        high << 1 | low
    }
}

impl Mapper for Vrc6 {
    const COUNTS: bool = true;

    fn power_on(&mut self, memory: &mut Memory) {
        memory.name_banks = VERTICAL;
    }
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        match (address >> 12, self.register(address)) {
            (0xb, 3) => Some(1),
            (0xd | 0xe, _) => Some(0),
            _ => None,
        }
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        let register = self.register(address);
        match (address >> 12, register) {
            (8, _) => memory.map_program(0, 2, data.into()),
            (0xb, 3) => memory.name_banks = names(data >> 2, [VERTICAL, HORIZONTAL]),
            (page @ 9..=0xb, 0..3) => {
                self.sound.run_to(wires.now);
                self.sound.channels[usize::from(page - 9)].write(register, data);
            }
            (0xc, _) => memory.map_program(2, 1, data.into()),
            (page @ 0xd..=0xe, _) => {
                memory.map_patterns(usize::from(page - 0xd) * 4 + register, 1, data.into());
            }
            (0xf, 0) => self.irq.set_latch(wires, |_| data),
            (0xf, 1) => self.irq.set_control(wires, data),
            (0xf, 2) => self.irq.acknowledge(wires),
            _ => {}
        }
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        self.irq.run(wires);
    }
    fn add_sound(&mut self, now: Clock, samples: &mut [i16]) {
        self.sound.run_to(now);
        debug_assert_eq!(samples.len(), self.sound.samples.len());
        for (sample, more) in samples.iter_mut().zip(self.sound.samples.drain(..)) {
            *sample = (i64::from(*sample) + more).clamp(-32768, 32767) as i16;
        }
    }
    fn end_frame(&mut self, frame: Clock) {
        self.irq.end_frame(frame);
        self.sound.at = self.sound.at.saturating_sub(frame);
    }
    fn reset(&mut self) {
        self.sound = Sound::new(self.sound.timing);
    }
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.irq);
        io.io(&mut self.sound);
        let Sound { timing, channels, done, .. } = &self.sound;
        // The longest step is 4096 times two cycles.
        let longest = 0x1000 * 2 * timing.cycle;
        let right = |c: &Channel| (0..=longest).contains(&c.timer) && c.step < 16;
        if !channels.iter().all(right) || !(0..timing.sample).contains(done) {
            io.fail("the VRC6 cannot be like this");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Banked;
    use super::super::tests::{cartridge, programs, wires};
    use super::*;
    use crate::board::Board;

    fn write(board: &mut Banked<Vrc6>, writes: &[(u16, u8)]) {
        let mut w = wires();
        writes.iter().for_each(|&(address, data)| board.write(&mut w, address, data));
    }

    #[test]
    fn its_two_mappers_have_two_address_lines_the_other_way_around() {
        for (mapper, first) in [(24, 1), (26, 2)] {
            let chip = Vrc6::new(mapper, false);
            let mut board = Banked::new(&cartridge(16, 16), chip).unwrap();
            write(&mut board, &[(0x8000, 2), (0xc000, 9), (0xe000 | first, 8), (0xb003, 4)]);
            assert_eq!((programs(&mut board), board.pattern(0x1400)), ([4, 5, 9, 15], 8));
            assert_eq!(board.memory.name_banks, HORIZONTAL);
        }
    }

    /// The average of each sample, before what keeps the sound around zero.
    fn levels(writes: &[(u16, u8)], play: fn(&mut Sound) -> i64) -> Vec<i64> {
        let mut board = Banked::new(&cartridge(16, 16), Vrc6::new(24, false)).unwrap();
        write(&mut board, writes);
        (0..48_000).map(|_| play(&mut board.mapper.sound)).collect()
    }

    #[test]
    fn a_pulse_is_on_for_its_part_of_sixteen_steps() {
        for duty in 0..8 {
            let writes = [(0x9000, (duty << 4 | 10) as u8), (0x9001, 0xff), (0x9002, 0x81)];
            let levels = levels(&writes, |s| s.channels[0].pulse(s.timing));
            let average = levels.iter().sum::<i64>() as f64 / levels.len() as f64;
            let expected = (duty + 1) as f64 / 16.0 * (10 * VOLUME) as f64;
            assert!((average / expected - 1.0).abs() < 0.02, "{duty}: {average}, {expected}");
            assert_eq!(levels.iter().max(), Some(&(10 * VOLUME)));
        }
        let off = levels(&[(0x9000, 0x7f), (0x9001, 0xff)], |s| s.channels[0].pulse(s.timing));
        assert!(off.iter().all(|&level| level == 0));
    }

    #[test]
    fn the_sawtooth_adds_for_seven_steps_and_starts_again() {
        let writes = [(0xb000, 0x20), (0xb001, 0xff), (0xb002, 0x8f)];
        let levels = levels(&writes, |s| s.channels[2].sawtooth(s.timing));
        // It starts each turn of seven steps at 32 and ends it at 7 times 32, and what is heard
        // is an eighth of that.
        let mut heard: Vec<_> = levels.iter().filter(|&l| l % VOLUME == 0).copied().collect();
        heard.sort_unstable();
        heard.dedup();
        let expected = [4, 8, 12, 16, 20, 24, 28].map(|level| level * VOLUME);
        assert!(expected.iter().all(|level| heard.contains(level)), "{heard:?}");
        assert_eq!(levels.iter().max(), Some(&(28 * VOLUME)));
    }
}
