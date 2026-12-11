//! MMC5's sound: two pulses like the console's without their sweep, and a level that the program
//! writes. It has a clock of its own for envelopes and lengths, and `$4017` does nothing to it.
//!
//! Ported from Nestopia's `NstBoardMmc5` (`ATTRIBUTION.md`). **It differs from the base** where
//! <https://www.nesdev.org/wiki/MMC5_audio> says that the hardware does: lengths go down at each
//! step of the envelopes, which is twice as often, a pulse is never too short to be heard, and
//! writing 0 as the level does nothing. The chip can also take the level from reads of the
//! program, and interrupt when one is 0. No game is known to use that, and it is not here.

use crate::apu::LENGTHS;
use crate::cpu::Clock;
use crate::region::Region;
use crate::sound::{Blocker, Envelope, Played, Timing};
use forge_state::{StateIo, Stateful};

/// How loud a step of a pulse's volume is, and one of the level's.
const PULSE: i64 = 512;
const LEVEL: i64 = 128;

/// In which of its eight steps a pulse is high, for each shape.
const SHAPES: [u8; 4] = [0x02, 0x06, 0x1e, 0xf9];

/// How many cycles there are between two steps of the envelopes. This is the base's, for 240 of
/// them a second. Pictures of the chip look more like 7,424, but nobody has measured it.
const fn quarter(region: Region) -> i64 {
    match region {
        Region::Ntsc => 7457,
        Region::Pal => 6927,
        Region::Dendy => 7389,
    }
}

#[derive(Clone, Copy, Debug)]
struct Pulse {
    envelope: Envelope,
    /// How long a step is, less one, in two cycles each.
    wave: u16,
    shape: u8,
    step: u8,
    timer: i64,
    enabled: bool,
    length: u8,
}

forge_state::state_fields!(Pulse { envelope, wave, shape, step, timer, enabled, length });

impl Pulse {
    const NEW: Self = Self {
        envelope: Envelope::NEW,
        wave: 0,
        shape: 0,
        step: 0,
        timer: 0,
        enabled: false,
        length: 0,
    };

    fn write(&mut self, register: u16, data: u8) {
        match register {
            0 => {
                self.envelope.control = data;
                self.shape = data >> 6;
            }
            2 => self.wave = self.wave & 0x700 | u16::from(data),
            3 => {
                self.step = 0;
                self.envelope.restart = true;
                self.length = if self.enabled { LENGTHS[usize::from(data >> 3)] } else { 0 };
                self.wave = self.wave & 0xff | u16::from(data & 7) << 8;
            }
            // There is no sweep.
            _ => {}
        }
    }

    fn enable(&mut self, on: bool) {
        self.enabled = on;
        if !on {
            (self.length, self.timer) = (0, 0);
        }
    }

    fn step_length(&mut self) {
        if self.envelope.control & 0x20 == 0 {
            self.length = self.length.saturating_sub(1);
        }
    }

    /// Goes on by a sample, and gives its average.
    fn play(&mut self, timing: &Timing) -> i64 {
        if self.length == 0 {
            return 0;
        }
        let high = |step: u8| SHAPES[usize::from(self.shape)] >> step & 1 != 0;
        let volume = i64::from(self.envelope.volume()) * PULSE;
        let before = self.timer;
        self.timer -= timing.sample;
        if self.timer >= 0 {
            return if high(self.step) { volume } else { 0 };
        }
        let period = (i64::from(self.wave) + 1) * 2 * timing.cycle;
        let mut time = if high(self.step) { before } else { 0 };
        while self.timer < 0 {
            self.step = (self.step + 1) & 7;
            if high(self.step) {
                time += (-self.timer).min(period);
            }
            self.timer += period;
        }
        (time * volume + timing.sample / 2) / timing.sample
    }
}

/// The chip's sound, in step with the console's own. Its times are in the units of [`Timing`].
#[derive(Clone, Debug)]
pub struct Sound {
    /// These are the console's, and never change.
    region: Region,
    timing: &'static Timing,
    pulses: [Pulse; 2],
    level: u8,
    /// Whether the level is heard. It is not while the chip would take it from the program.
    level_on: bool,
    /// Up to when it has played since the frame began, and how much of this sample is done.
    at: i64,
    done: i64,
    /// When the envelopes and the lengths go on next.
    quarter_at: i64,
    blocker: Blocker,
    /// This frame's samples so far.
    samples: Vec<i64>,
    /// Master-clock cap for audio synthesis in a frame (`Clock::MAX` on stock hardware, or
    /// `region.frame()` when CPU scanline overclocking is active). Not saved.
    pub limit: Clock,
}

impl Sound {
    /// Silence, from a chip that was just turned on.
    pub fn new(region: Region) -> Self {
        Self {
            region,
            timing: Timing::of(region),
            pulses: [Pulse::NEW; 2],
            level: 0,
            level_on: true,
            at: 0,
            done: 0,
            quarter_at: 0,
            blocker: Blocker::default(),
            samples: Vec::new(),
            limit: Clock::MAX,
        }
    }

    /// Silence, where the console's sound is. It is for a reset, and for a state from before
    /// there was sound.
    pub fn restart(&mut self, played: Played) {
        let limit = self.limit;
        *self = Self::new(self.region);
        self.limit = limit;
        self.at = i64::from(played.at) * self.timing.units;
        self.done = played.done;
        self.quarter_at = self.at;
    }

    /// Writes one of `$5000-$5015`.
    pub fn write(&mut self, now: Clock, address: u16, data: u8) {
        self.run_to(now);
        match address {
            0x5000..0x5008 => self.pulses[usize::from(address >> 2 & 1)].write(address & 3, data),
            0x5010 => self.level_on = data & 1 == 0,
            // 0 is for the interrupt, and not a level.
            0x5011 if data != 0 => self.level = data,
            0x5015 => {
                self.pulses[0].enable(data & 1 != 0);
                self.pulses[1].enable(data & 2 != 0);
            }
            _ => {}
        }
    }

    /// Reads `$5015`: which pulses have some of their length left.
    pub fn status(&mut self, now: Clock) -> u8 {
        self.run_to(now);
        let [first, second] = self.pulses.map(|pulse| u8::from(pulse.length != 0));
        second << 1 | first
    }

    fn step_quarter(&mut self) {
        for pulse in &mut self.pulses {
            pulse.envelope.step();
            pulse.step_length();
        }
        self.quarter_at += quarter(self.region) * self.timing.cycle;
    }

    /// Plays up to this moment. A sample that ends when the envelopes go on is made before that.
    fn run_to(&mut self, now: Clock) {
        let now = now.min(self.limit);
        let to = i64::from(now) * self.timing.units;
        while self.at < to {
            if self.quarter_at <= self.at {
                self.step_quarter();
            }
            let edge = self.at + self.timing.sample - self.done;
            let stop = to.min(self.quarter_at);
            if stop < edge {
                self.done += stop - self.at;
                self.at = stop;
            } else {
                (self.at, self.done) = (edge, 0);
                let pulses: i64 = self.pulses.iter_mut().map(|p| p.play(self.timing)).sum();
                let level = if self.level_on { i64::from(self.level) * LEVEL } else { 0 };
                let sample = self.blocker.apply(pulses + level);
                self.samples.push(sample);
            }
        }
        if self.quarter_at <= to {
            self.step_quarter();
        }
    }

    /// Adds this frame's samples to the console's. The frame ends now.
    pub fn add_to(&mut self, now: Clock, samples: &mut [i16]) {
        self.run_to(now);
        debug_assert_eq!(samples.len(), self.samples.len());
        for (sample, more) in samples.iter_mut().zip(self.samples.drain(..)) {
            *sample = (i64::from(*sample) + more).clamp(-32768, 32767) as i16;
        }
    }

    /// Starts counting from the next frame.
    pub fn end_frame(&mut self, frame: Clock) {
        let audio_frame = frame.min(self.limit);
        let frame = i64::from(audio_frame) * self.timing.units;
        self.at = (self.at - frame).max(0);
        self.quarter_at = (self.quarter_at - frame).max(0);
    }
}

impl Stateful for Sound {
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.pulses);
        io.io(&mut self.level);
        io.io(&mut self.level_on);
        io.io(&mut self.at);
        io.io(&mut self.done);
        io.io(&mut self.quarter_at);
        io.io(&mut self.blocker);
        let quarter = quarter(self.region) * self.timing.cycle;
        let longest = 0x800 * 2 * self.timing.cycle;
        let right = |p: &Pulse| {
            p.wave < 0x800
                && p.shape < 4
                && p.step < 8
                && (0..=longest).contains(&p.timer)
                && p.envelope.is_right()
        };
        // A state is saved between two frames. The last instruction can end after its frame.
        let near = i64::from(self.region.frame()) * self.timing.units;
        if !self.pulses.iter().all(right)
            || !(0..self.timing.sample).contains(&self.done)
            || !(-near..=near).contains(&self.at)
            || !(self.at..=self.at + quarter).contains(&self.quarter_at)
        {
            io.fail("MMC5's sound cannot be like this");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Clock = 21_477_272;

    /// Plays from 0 to this moment, and gives the sample that is `at` this far into it.
    fn played(writes: &[(u16, u8)], to: Clock) -> Vec<i64> {
        let mut sound = Sound::new(Region::Ntsc);
        writes.iter().for_each(|&(address, data)| sound.write(0, address, data));
        sound.run_to(to);
        sound.samples
    }

    #[test]
    fn a_pulse_is_high_in_the_steps_of_its_shape_and_has_no_sweep() {
        for (shape, high) in [(0, 1), (1, 2), (2, 4), (3, 6)] {
            let mut pulse = Pulse::NEW;
            pulse.enable(true);
            let control = shape << 6 | 0x3f;
            for (register, data) in [(0, control), (1, 0xff), (2, 0xff), (3, 0)] {
                pulse.write(register, data);
            }
            let timing = Timing::of(Region::Ntsc);
            let levels: Vec<_> = (0..48_000).map(|_| pulse.play(timing)).collect();
            let average = levels.iter().sum::<i64>() as f64 / 48_000.0;
            let expected = f64::from(high) / 8.0 * 15.0 * PULSE as f64;
            assert!((average / expected - 1.0).abs() < 0.01, "{shape}: {average}, {expected}");
            assert_eq!(pulse.wave, 0xff);
        }
    }

    #[test]
    fn the_status_says_which_pulses_have_some_of_their_length_left() {
        let mut sound = Sound::new(Region::Ntsc);
        sound.write(0, 0x5003, 0x08);
        assert_eq!(sound.status(0), 0, "it was off");
        sound.write(0, 0x5015, 3);
        sound.write(0, 0x5007, 0x18);
        assert_eq!(sound.status(0), 2);
        assert_eq!(sound.status(SECOND / 10), 0, "its length was 2");
        for register in [0x5000, 0x5003] {
            sound.write(SECOND / 10, register, 0x28);
        }
        assert_eq!(sound.status(SECOND), 1, "it is halted");
        sound.write(SECOND, 0x5015, 2);
        assert_eq!(sound.status(SECOND), 0);
    }

    #[test]
    fn the_level_is_heard_only_while_the_program_writes_it() {
        let loud = |writes: &[(u16, u8)]| {
            played(writes, SECOND / 1000).iter().map(|s| s.abs()).max().unwrap()
        };
        assert!(loud(&[(0x5011, 0xff)]) > 30_000);
        assert_eq!(loud(&[(0x5011, 0xff), (0x5010, 1)]), 0);
        assert_eq!(loud(&[]), 0);
    }

    #[test]
    fn there_are_as_many_samples_as_the_console_makes_whenever_it_is_looked_at() {
        let writes = [(0x5015, 1), (0x5000, 0xbf), (0x5002, 0x80), (0x5003, 0)];
        let whole = played(&writes, SECOND / 10);
        assert!(whole.len().abs_diff(4800) <= 1, "{}", whole.len());
        let mut sound = Sound::new(Region::Ntsc);
        writes.iter().for_each(|&(address, data)| sound.write(0, address, data));
        (0..SECOND / 10).step_by(977).for_each(|now| _ = sound.status(now));
        sound.run_to(SECOND / 10);
        assert!(sound.samples == whole, "how often it is looked at cannot be heard");
    }

    /// The base has half as many steps of the lengths, and is silent with short waves. It also
    /// makes the level 0 when that is written.
    #[test]
    fn it_does_what_the_hardware_does_where_the_base_does_not() {
        let mut sound = Sound::new(Region::Ntsc);
        // The first step comes at once. The length is 10, and 240 steps are a second.
        for (address, data) in [(0x5015, 1), (0x5000, 0x1f), (0x5003, 0)] {
            sound.write(1, address, data);
        }
        assert_eq!(sound.status(SECOND / 240 * 9 + SECOND / 480), 1);
        assert_eq!(sound.status(SECOND / 240 * 10 + SECOND / 480), 0);

        for wave in [0, 3] {
            let mut pulse = Pulse { wave, ..Pulse::NEW };
            pulse.enable(true);
            pulse.write(0, 0xbf);
            pulse.write(3, 0);
            let timing = Timing::of(Region::Ntsc);
            assert!((0..100).any(|_| pulse.play(timing) != 0), "{wave}");
        }

        sound.write(SECOND, 0x5011, 0x80);
        sound.write(SECOND, 0x5011, 0);
        assert_eq!(sound.level, 0x80);
    }
}
