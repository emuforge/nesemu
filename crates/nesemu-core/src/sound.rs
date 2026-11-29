//! What the sound unit plays: its channels, how they are mixed, and the samples made of them.
//!
//! Ported from Nestopia's `NstApu.cpp` and `NstApu.hpp` (`ATTRIBUTION.md`). The channels are
//! mixed at each change, as the mixer is not linear, and then averaged for each sample. Times
//! are whole numbers, so every machine makes the same samples.

use crate::cpu::Clock;
use crate::region::Region;
use forge_state::{StateIo, Stateful};

/// Samples a second.
pub const RATE: u32 = 48_000;
/// What is different between consoles. The unit of time here is a part of a master clock, so that
/// a sample is a whole number of them. An NTSC console has 236.25 MHz / 11 master clocks a second,
/// and PAL and Dendy have 26.6017125 million.
#[derive(Debug)]
pub struct Timing {
    /// How many units a master clock has.
    pub units: i64,
    /// How many units a sample takes.
    pub sample: i64,
    /// How many units a cycle takes.
    pub cycle: i64,
    /// How many cycles each of the noise's steps takes.
    pub noise: [i64; 16],
}

static NTSC: Timing = Timing {
    units: 88,
    sample: 39_375,
    cycle: 12 * 88,
    noise: [4, 8, 16, 32, 64, 96, 128, 160, 202, 254, 380, 508, 762, 1016, 2034, 4068],
};
/// A Dendy's noise is NTSC's, in its own longer cycles.
static DENDY: Timing = Timing { units: PAL.units, sample: PAL.sample, cycle: 15 * 1280, ..NTSC };
static PAL: Timing = Timing {
    units: 1280,
    sample: 709_379,
    cycle: 16 * 1280,
    noise: [4, 7, 14, 30, 60, 88, 118, 148, 188, 236, 354, 472, 708, 944, 1890, 3778],
};

impl Timing {
    /// This console's.
    pub fn of(region: Region) -> &'static Self {
        match region {
            Region::Ntsc => &NTSC,
            Region::Pal => &PAL,
            Region::Dendy => &DENDY,
        }
    }

    /// When the pulses and the noise first step after the console is turned on.
    fn first(&self) -> i64 {
        2048 * self.cycle
    }

    /// No channel waits longer than this for its next step.
    fn longest(&self) -> i64 {
        4096 * 2 * self.cycle
    }
}

const DUTY: [u8; 4] = [0b0000_0010, 0b0000_0110, 0b0001_1110, 0b1111_1001];
/// What the triangle plays, as an average, when it is too high to hear.
const TRIANGLE_AVERAGE: u8 = 7;

/// What keeps the average of a sound at zero.
#[derive(Clone, Copy, Debug, Default)]
pub struct Blocker([i64; 3]);

impl Blocker {
    /// The next sample, around zero.
    pub fn apply(&mut self, level: i64) -> i64 {
        let [sum, before, out] = &mut self.0;
        *sum -= *before;
        *before = level << 15;
        *sum += *before - *out * 3;
        *out = *sum >> 15;
        *out
    }
}

impl Stateful for Blocker {
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.0);
    }
}

/// The volume of a pulse or of the noise, which can go down by itself.
#[derive(Clone, Copy, Debug)]
pub struct Envelope {
    /// The register that it is written with.
    pub control: u8,
    decay: u8,
    count: u8,
    /// Whether it starts again when it goes on next.
    pub restart: bool,
}

impl Envelope {
    /// It when the console is turned on.
    pub const NEW: Self = Self { control: 0x10, decay: 0, count: 0, restart: false };

    /// Whether it can be like this.
    pub fn is_right(&self) -> bool {
        self.decay < 16
    }

    /// The volume now, from 0 to 15.
    pub fn volume(&self) -> u8 {
        if self.control & 0x10 != 0 { self.control & 15 } else { self.decay }
    }

    /// Goes on by a quarter of a frame.
    pub fn step(&mut self) {
        if std::mem::take(&mut self.restart) {
            self.decay = 15;
        } else if self.count != 0 {
            self.count -= 1;
            return;
        } else if self.decay != 0 || self.control & 0x20 != 0 {
            self.decay = self.decay.wrapping_sub(1) & 15;
        }
        self.count = self.control & 15;
    }
}

/// Makes the samples of a cartridge's sound, in step with the console's.
#[derive(Clone, Debug)]
pub struct Player {
    /// These are the console's, and never change.
    region: Region,
    timing: &'static Timing,
    blocker: Blocker,
    /// Up to when it has played, and how much of the next sample is done.
    at: Clock,
    done: i64,
    /// This frame's samples so far.
    samples: Vec<i64>,
}

// All but the samples, which are the last frame's.
forge_state::state_fields!(Player { blocker, at, done });

impl Player {
    /// It when the console is turned on.
    pub fn new(region: Region) -> Self {
        Self {
            region,
            timing: Timing::of(region),
            blocker: Blocker::default(),
            at: 0,
            done: 0,
            samples: Vec::new(),
        }
    }

    /// Starts again where the console's sound is.
    pub fn restart(&mut self, played: Played) {
        *self = Self { at: played.at, done: played.done, ..Self::new(self.region) };
    }

    /// The console's kind.
    pub fn region(&self) -> Region {
        self.region
    }

    /// What is different between consoles.
    pub fn timing(&self) -> &'static Timing {
        self.timing
    }

    /// Goes on to this moment, and says how many samples end until then. Each of them has to be
    /// given to [`Player::push`] before anything changes.
    pub fn due(&mut self, at: Clock) -> usize {
        if at > self.at {
            self.done += i64::from(at - self.at) * self.timing.units;
            self.at = at;
        }
        let samples = self.done / self.timing.sample;
        self.done %= self.timing.sample;
        samples as usize
    }

    /// Adds the next sample.
    pub fn push(&mut self, level: i64) {
        let sample = self.blocker.apply(level);
        self.samples.push(sample);
    }

    /// This frame's samples so far.
    #[cfg(test)]
    pub fn samples(&self) -> &[i64] {
        &self.samples
    }

    /// Adds this frame's samples to the console's. All that are due were pushed.
    pub fn add_to(&mut self, samples: &mut [i16]) {
        debug_assert_eq!(samples.len(), self.samples.len());
        for (sample, more) in samples.iter_mut().zip(self.samples.drain(..)) {
            *sample = (i64::from(*sample) + more).clamp(-32768, 32767) as i16;
        }
    }

    /// Starts counting from the next frame.
    pub fn end_frame(&mut self, frame: Clock) {
        self.at = self.at.saturating_sub(frame);
    }

    /// Whether it can be like this.
    pub fn is_right(&self) -> bool {
        (0..self.timing.sample).contains(&self.done)
    }
}

#[derive(Clone, Copy, Debug)]
struct Pulse {
    /// How long a cycle of the processor is. It is the console's, and never changes.
    cycle: i64,
    envelope: Envelope,
    wave: u16,
    period: i64,
    timer: i64,
    step: u8,
    duty: u8,
    valid: bool,
    active: bool,
    sweep_rate: u8,
    sweep_count: u8,
    sweep_reload: bool,
    sweep_down: bool,
    sweep_shift: u8,
}

impl Pulse {
    fn new(timing: &Timing) -> Self {
        Self {
            cycle: timing.cycle,
            envelope: Envelope::NEW,
            wave: 0,
            period: 2 * timing.cycle,
            timer: timing.first(),
            step: 0,
            duty: 0,
            valid: false,
            active: false,
            sweep_rate: 0,
            sweep_count: 1,
            sweep_reload: false,
            sweep_down: false,
            sweep_shift: 0,
        }
    }

    fn update(&mut self) {
        self.period = (i64::from(self.wave) + 1) * 2 * self.cycle;
        let up = if self.sweep_down { 0 } else { self.wave >> self.sweep_shift };
        self.valid = self.wave >= 8 && self.wave + up <= 0x7ff;
    }

    fn write(&mut self, register: u16, data: u8) {
        match register {
            0 => {
                self.envelope.control = data;
                self.duty = data >> 6;
            }
            1 => {
                self.sweep_down = data & 8 != 0;
                self.sweep_shift = data & 7;
                self.sweep_rate = 0;
                if data & 0x80 != 0 && data & 7 != 0 {
                    self.sweep_rate = (data >> 4 & 7) + 1;
                    self.sweep_reload = true;
                }
            }
            2 => self.wave = self.wave & 0x700 | u16::from(data),
            _ => {
                self.step = 0;
                self.envelope.restart = true;
                self.wave = self.wave & 0xff | u16::from(data & 7) << 8;
            }
        }
        self.update();
    }

    /// `less` is 1 for the first pulse channel, which subtracts one more than the second.
    fn step_sweep(&mut self, less: u16) {
        if self.sweep_rate != 0 {
            self.sweep_count = self.sweep_count.wrapping_sub(1);
            if self.sweep_count == 0 {
                self.sweep_count = self.sweep_rate;
                let by = self.wave >> self.sweep_shift;
                if self.wave >= 8 {
                    if self.sweep_down {
                        // With a shift, this is never below zero for a wave of 8 or more.
                        self.wave = self.wave.saturating_sub(by + less);
                        self.update();
                    } else if self.wave + by <= 0x7ff {
                        self.wave += by;
                        self.update();
                    }
                }
            }
        }
        if std::mem::take(&mut self.sweep_reload) {
            self.sweep_count = self.sweep_rate;
        }
    }

    fn level(&self) -> u8 {
        let high = DUTY[usize::from(self.duty)] >> self.step & 1 != 0;
        if self.active && high { self.envelope.volume() } else { 0 }
    }

    fn advance(&mut self, span: i64) {
        self.timer -= span;
        if self.timer <= 0 {
            let steps = -self.timer / self.period + 1;
            self.step = ((i64::from(self.step) + steps) & 7) as u8;
            self.timer += steps * self.period;
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Triangle {
    /// How long a cycle of the processor is. It is the console's, and never changes.
    cycle: i64,
    control: u8,
    wave: u16,
    timer: i64,
    step: u8,
    level: u8,
    linear: u8,
    reload: bool,
    gate: bool,
}

impl Triangle {
    fn new(timing: &Timing) -> Self {
        Self {
            cycle: timing.cycle,
            control: 0,
            wave: 0,
            timer: timing.cycle,
            step: 16,
            level: 15,
            linear: 0,
            reload: false,
            gate: false,
        }
    }

    fn period(&self) -> i64 {
        (i64::from(self.wave) + 1) * self.cycle
    }

    fn step_linear(&mut self) {
        if self.reload {
            self.reload = self.control & 0x80 != 0;
            self.linear = self.control & 0x7f;
        } else {
            self.linear = self.linear.saturating_sub(1);
        }
    }

    fn level(&self) -> u8 {
        if self.gate && self.wave < 2 { TRIANGLE_AVERAGE } else { self.level }
    }

    fn advance(&mut self, span: i64) {
        self.timer -= span;
        if self.timer <= 0 {
            let steps = -self.timer / self.period() + 1;
            if self.gate {
                self.step = ((i64::from(self.step) + steps) & 31) as u8;
                self.level = if self.step < 16 { self.step } else { 31 - self.step };
            }
            self.timer += steps * self.period();
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Noise {
    envelope: Envelope,
    period: i64,
    timer: i64,
    bits: u16,
    tap: u8,
    active: bool,
}

impl Noise {
    fn new(timing: &Timing) -> Self {
        Self {
            envelope: Envelope::NEW,
            period: timing.noise[0] * timing.cycle,
            timer: timing.first(),
            bits: 1,
            tap: 13,
            active: false,
        }
    }

    fn level(&self) -> u8 {
        if self.active && self.bits & 0x4000 == 0 { self.envelope.volume() } else { 0 }
    }

    fn advance(&mut self, span: i64) {
        self.timer -= span;
        while self.timer <= 0 {
            self.bits = self.bits << 1 | (self.bits >> 14 ^ self.bits >> self.tap) & 1;
            self.timer += self.period;
        }
    }
}

/// The channels, the mixer and the samples of this frame.
#[derive(Clone, Debug)]
pub struct Sound {
    region: Region,
    timing: &'static Timing,
    pulses: [Pulse; 2],
    triangle: Triangle,
    noise: Noise,
    /// Up to when it has played, in master clocks since the frame began.
    at: Clock,
    /// How much of this sample is done, and the sums for it and the next one.
    done: i64,
    sum: i64,
    next_sum: i64,
    blocker: Blocker,
    pulse_levels: [i64; 31],
    other_levels: [i64; 203],
    samples: Vec<i16>,
}

/// How far the console's sound has played. A cartridge's has to be as far, so that both end each
/// sample together.
#[derive(Clone, Copy, Debug, Default)]
pub struct Played {
    /// Up to when, since the frame began.
    pub at: Clock,
    /// How much of the next sample is done, in the units of [`Timing`].
    pub done: i64,
}

impl Sound {
    /// How far it has played.
    pub fn played(&self) -> Played {
        Played { at: self.at, done: self.done }
    }

    /// Silence, from a console that was just turned on.
    pub fn new(region: Region) -> Self {
        let timing = Timing::of(region);
        let level = |i: usize, scale: i64, a: i64, f: i64| {
            let dac = i as i64 * 256;
            if dac == 0 { 0 } else { scale * 256 * 192 * (f / 100) / (a * 256 * f / dac + f * 100) }
        };
        let other_levels = std::array::from_fn(|i| level(i, 16367, 24329, 500));
        Self {
            region,
            timing,
            pulses: [Pulse::new(timing); 2],
            triangle: Triangle::new(timing),
            noise: Noise::new(timing),
            at: 0,
            done: 0,
            sum: 0,
            next_sum: 0,
            // It starts settled on what the triangle's first level gives.
            blocker: Blocker([0, other_levels[45] << 15, 0]),
            pulse_levels: std::array::from_fn(|i| level(i, 9552, 8128, 900)),
            other_levels,
            samples: Vec::with_capacity(1024),
        }
    }

    /// Presses the reset button. Only the register of the triangle's linear counter stays.
    pub fn reset(&mut self) {
        let control = self.triangle.control;
        *self = Self::new(self.region);
        self.triangle.control = control;
    }

    /// The samples since [`Sound::begin_frame`].
    pub fn samples(&self) -> &[i16] {
        &self.samples
    }

    /// The same, for a cartridge to add its own.
    pub fn samples_mut(&mut self) -> &mut [i16] {
        &mut self.samples
    }

    /// Forgets the last frame's samples.
    pub fn begin_frame(&mut self) {
        self.samples.clear();
    }

    /// Starts counting from the next frame.
    pub fn end_frame(&mut self, frame: Clock) {
        self.at = self.at.saturating_sub(frame);
    }

    /// Writes `$4000-$400F`. It has played up to this moment.
    pub fn write(&mut self, address: u16, data: u8) {
        let register = address & 3;
        match address >> 2 & 3 {
            i @ (0 | 1) => self.pulses[usize::from(i)].write(register, data),
            2 => {
                let t = &mut self.triangle;
                match register {
                    0 => t.control = data,
                    2 => t.wave = t.wave & 0x700 | u16::from(data),
                    3 => {
                        t.wave = t.wave & 0xff | u16::from(data & 7) << 8;
                        t.reload = true;
                    }
                    _ => {}
                }
            }
            _ => match register {
                0 => self.noise.envelope.control = data,
                2 => {
                    self.noise.period =
                        self.timing.noise[usize::from(data & 15)] * self.timing.cycle;
                    self.noise.tap = if data & 0x80 != 0 { 8 } else { 13 };
                }
                3 => self.noise.envelope.restart = true,
                _ => {}
            },
        }
    }

    /// The frame counter steps: each time the envelopes, and each second time the sweeps.
    pub fn step(&mut self, half: bool) {
        for pulse in &mut self.pulses {
            pulse.envelope.step();
        }
        self.triangle.step_linear();
        self.noise.envelope.step();
        if half {
            self.pulses[0].step_sweep(1);
            self.pulses[1].step_sweep(0);
        }
    }

    /// Plays up to this moment, with what does not change until then: whether each channel's
    /// length is above zero, and the delta modulation channel's level.
    pub fn run_to(&mut self, at: Clock, on: [bool; 4], delta: u8) {
        if at <= self.at {
            return;
        }
        let mut span = i64::from(at - self.at) * self.timing.units;
        self.at = at;
        for (pulse, on) in self.pulses.iter_mut().zip(on) {
            pulse.active = on && pulse.valid && pulse.envelope.volume() != 0;
        }
        self.triangle.gate = on[2] && self.triangle.linear != 0;
        self.noise.active = on[3] && self.noise.envelope.volume() != 0;
        while span > 0 {
            let part = span.min(self.timing.sample - self.done);
            self.play(part, delta);
            span -= part;
            if self.done == self.timing.sample {
                self.finish_sample();
            }
        }
    }

    fn play(&mut self, mut span: i64, delta: u8) {
        while span > 0 {
            let mut step = span;
            for pulse in &self.pulses {
                if pulse.active {
                    step = step.min(pulse.timer);
                }
            }
            if self.triangle.gate && self.triangle.wave >= 2 {
                step = step.min(self.triangle.timer);
            }
            if self.noise.active {
                step = step.min(self.noise.timer);
            }
            // Each moment counts for the sample it is in and the one after it, less and less for
            // the first and more and more for the second.
            let level = self.level(delta);
            let rise = step * (2 * self.done + step);
            self.sum += level * (step * 2 * self.timing.sample - rise);
            self.next_sum += level * rise;
            self.done += step;
            self.pulses.iter_mut().for_each(|pulse| pulse.advance(step));
            self.triangle.advance(step);
            self.noise.advance(step);
            span -= step;
        }
    }

    fn level(&self, delta: u8) -> i64 {
        let pulses = self.pulses[0].level() + self.pulses[1].level();
        let others = usize::from(self.triangle.level()) * 3
            + usize::from(self.noise.level()) * 2
            + usize::from(delta);
        self.pulse_levels[usize::from(pulses)] + self.other_levels[others]
    }

    fn finish_sample(&mut self) {
        let level = self.sum / (2 * self.timing.sample * self.timing.sample);
        self.sum = std::mem::take(&mut self.next_sum);
        self.done = 0;
        self.samples.push(self.blocker.apply(level).clamp(-32768, 32767) as i16);
    }
}

forge_state::state_fields!(Envelope { control, decay, count, restart });
forge_state::state_fields!(Pulse {
    envelope,
    wave,
    period,
    timer,
    step,
    duty,
    valid,
    active,
    sweep_rate,
    sweep_count,
    sweep_reload,
    sweep_down,
    sweep_shift,
});
forge_state::state_fields!(Triangle { control, wave, timer, step, level, linear, reload, gate });
forge_state::state_fields!(Noise { envelope, period, timer, bits, tap, active });

/// All but the tables, which are always the same, and the samples, which are the last frame's.
impl Stateful for Sound {
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.pulses);
        io.io(&mut self.triangle);
        io.io(&mut self.noise);
        io.io(&mut self.at);
        io.io(&mut self.done);
        io.io(&mut self.sum);
        io.io(&mut self.next_sum);
        io.io(&mut self.blocker);
        // What is here is used to find its place in tables, and to count time that has to pass.
        let Timing { cycle, sample, noise: periods, .. } = self.timing;
        let longest = self.timing.longest();
        let time = |timer: i64, period: i64| period > 0 && (0..=period).contains(&timer);
        let pulses = self.pulses.iter().all(|p| {
            let period = (i64::from(p.wave) + 1) * 2 * cycle;
            let timer = (0..=longest).contains(&p.timer);
            let shape = p.wave <= 0x7ff && p.duty < 4 && p.step < 8 && p.sweep_shift < 8;
            (p.period == period || p.period == 2 * cycle) && timer && shape
        });
        let t = &self.triangle;
        let triangle = t.wave <= 0x7ff && t.level < 16 && (0..=longest).contains(&t.timer);
        let n = &self.noise;
        let noise = periods.contains(&(n.period / cycle))
            && (0..=longest).contains(&n.timer)
            && (n.tap == 8 || n.tap == 13);
        let envelopes =
            [&self.pulses[0].envelope, &self.pulses[1].envelope, &n.envelope].map(|e| e.decay < 16);
        let all = pulses && triangle && noise && envelopes == [true; 3];
        if !all || !time(self.done, sample - 1) {
            io.fail("the sound cannot be like this");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [bool; 4] = [true; 4];

    /// Plays this many samples, and some more to be sure of it.
    fn play(sound: &mut Sound, samples: usize) -> Vec<i16> {
        sound.begin_frame();
        let clocks = (samples as i64 * NTSC.sample / NTSC.units) as Clock + 448;
        sound.run_to(sound.at + clocks, ALL, 0);
        sound.samples()[..samples].to_vec()
    }

    fn crossings(samples: &[i16]) -> usize {
        samples.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count()
    }

    #[test]
    fn a_console_that_was_just_turned_on_is_silent() {
        let mut sound = Sound::new(Region::Ntsc);
        let samples = play(&mut sound, 2000);
        assert!(samples[2..].iter().all(|s| s.abs() <= 400), "{:?}", &samples[..8]);
        assert!(samples[1500..].windows(2).all(|w| w[0].abs_diff(w[1]) <= 1));
    }

    #[test]
    fn a_pulse_has_the_frequency_that_its_period_gives() {
        let mut sound = Sound::new(Region::Ntsc);
        for (address, data) in [(0x4000, 0xbf), (0x4002, 0xfd), (0x4003, 0)] {
            sound.write(address, data);
        }
        play(&mut sound, 48_000);
        // 1.789773 MHz / (16 * 254) is 440.4 Hz.
        let heard = crossings(&play(&mut sound, 48_000));
        assert!((439..=442).contains(&heard), "{heard}");
    }

    #[test]
    fn a_triangle_is_an_octave_below_a_pulse_of_the_same_period() {
        let mut sound = Sound::new(Region::Ntsc);
        for (address, data) in [(0x4008, 0xff), (0x400a, 0xfd), (0x400b, 0)] {
            sound.write(address, data);
        }
        sound.step(false);
        play(&mut sound, 48_000);
        let heard = crossings(&play(&mut sound, 48_000));
        assert!((219..=222).contains(&heard), "{heard}");
    }

    #[test]
    fn the_steps_that_time_is_played_in_change_nothing() {
        let (mut whole, mut parts) = (Sound::new(Region::Ntsc), Sound::new(Region::Ntsc));
        for sound in [&mut whole, &mut parts] {
            for (address, data) in [
                (0x4000, 0x7f),
                (0x4002, 0x40),
                (0x4003, 1),
                (0x400c, 0x3a),
                (0x400e, 3),
                (0x4008, 0xff),
                (0x400a, 0x33),
                (0x400b, 1),
            ] {
                sound.write(address, data);
            }
            sound.step(true);
        }
        whole.run_to(300_000, ALL, 20);
        for at in (0..=300_000).step_by(1234).chain([300_000]) {
            parts.run_to(at, ALL, 20);
        }
        assert!(whole.samples().len() > 600);
        assert_eq!(whole.samples(), parts.samples());
    }

    #[test]
    fn a_sweep_down_never_goes_below_zero() {
        let mut pulse = Pulse::new(&NTSC);
        for (register, data) in [(2, 9), (3, 0), (1, 0x89)] {
            pulse.write(register, data);
        }
        for _ in 0..20 {
            pulse.step_sweep(1);
        }
        assert!(pulse.wave < 8 && !pulse.valid);
    }

    #[test]
    fn an_envelope_fades_to_zero_and_stays_there_unless_it_loops() {
        for (control, last) in [(0x00, 0), (0x20, 15)] {
            let mut envelope = Envelope { control, restart: true, ..Envelope::NEW };
            (0..16).for_each(|_| envelope.step());
            assert_eq!(envelope.volume(), 0);
            envelope.step();
            assert_eq!(envelope.volume(), last);
        }
    }
}
