//! The sound of Sunsoft's 5B, which is FME-7 with a YM2149F: three tones, noise and an envelope.
//!
//! Ported from Nestopia's `NstBoardSunsoft5b` (`ATTRIBUTION.md`). **It differs from the base**
//! where <https://www.nesdev.org/wiki/Sunsoft_5B_audio> says that the hardware does: a register's
//! number with any of its high bits set turns writes off, a period of 0 is 1 for the envelope
//! too, and there is a new bit of noise every 32 cycles for each step of its period, where the
//! base has one every 16. Gimmick! is the only game that plays it, and it has no noise and no
//! envelope: only the tests here are for those.

use crate::cpu::Clock;
use crate::region::Region;
use crate::sound::{Played, Player, Timing};
use forge_state::{StateIo, Stateful};

/// How loud each of the 32 levels is. A step is 1.5 dB.
const LEVELS: [u16; 32] = [
    0, 89, 106, 127, 152, 181, 216, 257, 306, 364, 433, 515, 613, 729, 867, 1031, 1226, 1458, 1733,
    2060, 2449, 2911, 3460, 4113, 4889, 5811, 6907, 8209, 9757, 11597, 13784, 16383,
];

/// Changes how long something takes, while its timer runs.
fn change(timer: &mut i64, before: i64, after: i64) {
    *timer = (*timer + after - before).max(0);
}

#[derive(Clone, Copy, Debug)]
struct Tone {
    period: u16,
    /// Bit 0 turns the tone off, and bit 3 the noise.
    off: u8,
    /// The volume, and in bit 4 whether it is the envelope's.
    volume: u8,
    timer: i64,
    high: bool,
}

forge_state::state_fields!(Tone { period, off, volume, timer, high });

impl Tone {
    const NEW: Self = Self { period: 0, off: 0, volume: 0, timer: 0, high: false };

    fn time(&self, timing: &Timing) -> i64 {
        i64::from(self.period.max(1)) * 16 * timing.cycle
    }

    fn set_period(&mut self, period: u16, timing: &Timing) {
        let before = self.time(timing);
        self.period = period;
        let after = self.time(timing);
        change(&mut self.timer, before, after);
    }

    fn set_off(&mut self, off: u8) {
        self.off = off & 9;
        // Without its tone, a channel has the steady level of its volume.
        self.high |= off & 1 != 0;
    }

    /// Goes on by a sample, and gives its average.
    fn play(&mut self, timing: &Timing, envelope: u16, noise: bool) -> i64 {
        let time = self.time(timing);
        let volume = match self.volume {
            16.. => envelope,
            0 => 0,
            volume => LEVELS[usize::from(volume) * 2 + 1],
        };
        let mut sum = if self.high { self.timer } else { 0 };
        self.timer -= timing.sample;
        let heard = (noise || self.off & 8 != 0) && volume != 0;
        if self.timer >= 0 {
            return if heard && self.high { volume.into() } else { 0 };
        }
        while self.timer < 0 {
            self.high ^= self.off & 1 == 0;
            if self.high {
                sum += (-self.timer).min(time);
            }
            self.timer += time;
        }
        if heard { (sum * i64::from(volume) + timing.sample / 2) / timing.sample } else { 0 }
    }
}

#[derive(Clone, Copy, Debug)]
struct Noise {
    period: u8,
    timer: i64,
    bits: u32,
    high: bool,
}

forge_state::state_fields!(Noise { period, timer, bits, high });

impl Noise {
    const NEW: Self = Self { period: 0, timer: 0, bits: 1, high: false };

    fn time(&self, timing: &Timing) -> i64 {
        i64::from(self.period.max(1)) * 32 * timing.cycle
    }

    fn set_period(&mut self, period: u8, timing: &Timing) {
        let before = self.time(timing);
        self.period = period & 31;
        let after = self.time(timing);
        change(&mut self.timer, before, after);
    }

    fn step(&mut self) {
        self.high ^= (self.bits + 1) & 2 != 0;
        if self.bits & 1 != 0 {
            self.bits ^= 0x2_4000;
        }
        self.bits >>= 1;
    }

    /// Goes on by a sample, and says what it is then.
    fn play(&mut self, timing: &Timing) -> bool {
        let time = self.time(timing);
        self.timer -= timing.sample;
        while self.timer < 0 {
            self.step();
            self.timer += time;
        }
        self.high
    }
}

#[derive(Clone, Copy, Debug)]
struct Envelope {
    period: u16,
    timer: i64,
    /// Its step, from 31 down. One that is past the last is the end of a ramp.
    count: i32,
    /// All ones while it goes up.
    attack: u8,
    hold: bool,
    alternate: bool,
    holding: bool,
}

forge_state::state_fields!(Envelope { period, timer, count, attack, hold, alternate, holding });

impl Envelope {
    const NEW: Self = Self {
        period: 0,
        timer: 0,
        count: 0,
        attack: 0,
        hold: false,
        alternate: false,
        holding: false,
    };

    fn time(&self, timing: &Timing) -> i64 {
        i64::from(self.period.max(1)) * 16 * timing.cycle
    }

    fn set_period(&mut self, period: u16, timing: &Timing) {
        let before = self.time(timing);
        self.period = period;
        let after = self.time(timing);
        change(&mut self.timer, before, after);
    }

    /// Chooses its shape, and starts it again.
    fn set_shape(&mut self, shape: u8, timing: &Timing) {
        self.attack = if shape & 4 != 0 { 31 } else { 0 };
        // Without bit 3 there is one ramp, and then silence.
        (self.hold, self.alternate) =
            if shape & 8 != 0 { (shape & 1 != 0, shape & 2 != 0) } else { (true, shape & 4 != 0) };
        self.holding = false;
        self.count = 31;
        self.timer = self.time(timing);
    }

    fn level(&self) -> u8 {
        self.count as u8 & 31 ^ self.attack
    }

    /// Goes on by a sample, and gives how loud it is then.
    fn play(&mut self, timing: &Timing) -> u16 {
        if !self.holding {
            let time = self.time(timing);
            self.timer -= timing.sample;
            while self.timer < 0 && !self.holding {
                self.timer += time;
                self.count -= 1;
                if self.count < 0 {
                    if self.alternate {
                        self.attack ^= 31;
                    }
                    self.holding = self.hold;
                    self.count = if self.hold { 0 } else { 31 };
                }
            }
            self.timer = self.timer.max(0);
        }
        LEVELS[usize::from(self.level())]
    }
}

/// The chip's sound.
#[derive(Clone, Debug)]
pub struct Sound {
    register: u8,
    /// Whether anything was ever written. Until then, nothing goes on.
    active: bool,
    tones: [Tone; 3],
    noise: Noise,
    envelope: Envelope,
    player: Player,
}

impl Sound {
    /// Silence, from a chip that was just turned on.
    pub fn new(region: Region) -> Self {
        Self {
            register: 0,
            active: false,
            tones: [Tone::NEW; 3],
            noise: Noise::NEW,
            envelope: Envelope::NEW,
            player: Player::new(region),
        }
    }

    /// Silence, where the console's sound is.
    pub fn restart(&mut self, played: Played) {
        *self = Self::new(self.player.region());
        self.player.restart(played);
    }

    /// Chooses the register that is written.
    pub fn select(&mut self, register: u8) {
        self.register = register;
    }

    /// Writes the register that was chosen, if there is such a one.
    pub fn write(&mut self, now: Clock, data: u8) {
        self.run_to(now);
        let timing = self.player.timing();
        let low = |old: u16| old & 0xff00 | u16::from(data);
        let high = |old: u16, bits: u8| old & 0xff | u16::from(data & bits) << 8;
        let register = usize::from(self.register);
        match register {
            0..6 => {
                let tone = &mut self.tones[register / 2];
                let old = tone.period;
                let period = if register & 1 == 0 { low(old) } else { high(old, 15) };
                tone.set_period(period, timing);
            }
            6 => self.noise.set_period(data, timing),
            7 => self.tones.iter_mut().enumerate().for_each(|(i, tone)| tone.set_off(data >> i)),
            8..11 => self.tones[register - 8].volume = data & 31,
            11 => self.envelope.set_period(low(self.envelope.period), timing),
            12 => self.envelope.set_period(high(self.envelope.period, 0xff), timing),
            13 => self.envelope.set_shape(data, timing),
            14 | 15 => {}
            // Any of the high bits turns writes off.
            _ => return,
        }
        self.active = true;
    }

    fn run_to(&mut self, now: Clock) {
        for _ in 0..self.player.due(now) {
            let mut level = 0;
            if self.active {
                let timing = self.player.timing();
                let envelope = self.envelope.play(timing);
                let noise = self.noise.play(timing);
                let tones = self.tones.iter_mut();
                level = tones.map(|tone| tone.play(timing, envelope, noise)).sum();
            }
            // The base's volume for it.
            self.player.push(level * 94 / 85);
        }
    }

    /// Adds this frame's samples to the console's. The frame ends now.
    pub fn add_to(&mut self, now: Clock, samples: &mut [i16]) {
        self.run_to(now);
        self.player.add_to(samples);
    }

    /// Caps expansion audio synthesis to the real-time frame boundary during CPU overclock.
    pub fn set_sound_limit(&mut self, limit: Clock) {
        self.player.limit = limit;
    }

    /// Starts counting from the next frame.
    pub fn end_frame(&mut self, frame: Clock) {
        self.player.end_frame(frame);
    }
}

impl Stateful for Sound {
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.register);
        io.io(&mut self.active);
        io.io(&mut self.tones);
        io.io(&mut self.noise);
        io.io(&mut self.envelope);
        io.io(&mut self.player);
        let timing = self.player.timing();
        let tone = |t: &Tone| {
            t.period < 0x1000 && t.volume < 32 && (0..=t.time(timing)).contains(&t.timer)
        };
        let (noise, envelope) = (&self.noise, &self.envelope);
        if !self.tones.iter().all(tone)
            || noise.period > 31
            || noise.bits >= 1 << 18
            || !(0..=noise.time(timing)).contains(&noise.timer)
            || !(0..32).contains(&envelope.count)
            || !matches!(envelope.attack, 0 | 31)
            || !(0..=envelope.time(timing)).contains(&envelope.timer)
            || !self.player.is_right()
        {
            io.fail("the 5B's sound cannot be like this");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Clock = 21_477_272;

    fn chip(writes: &[(u8, u8)]) -> Sound {
        let mut sound = Sound::new(Region::Ntsc);
        for &(register, data) in writes {
            sound.select(register);
            sound.write(0, data);
        }
        sound
    }

    #[test]
    fn a_tone_changes_every_16_cycles_for_each_step_of_its_period() {
        for (period, time) in [(0, 16), (1, 16), (0x123, 0x1230)] {
            let mut sound =
                chip(&[(2, period as u8), (3, (period >> 8) as u8), (9, 15), (7, 0x3d)]);
            let (timing, mut changes, mut high) = (Timing::of(Region::Ntsc), 0, false);
            assert_eq!(sound.tones[1].time(timing), time * timing.cycle);
            for _ in 0..48_000 {
                sound.tones[1].play(timing, 0, false);
                changes += u32::from(sound.tones[1].high != high);
                high = sound.tones[1].high;
            }
            if period > 1 {
                assert!(changes.abs_diff(1_789_773 / time as u32) <= 1, "{period}: {changes}");
            }
        }
    }

    #[test]
    fn the_mixer_can_leave_a_steady_level_or_need_both() {
        let timing = Timing::of(Region::Ntsc);
        for (off, noise, expected) in [(9, false, 16383), (8, true, 8191), (1, false, 0)] {
            let mut tone = Tone { period: 0x40, volume: 15, ..Tone::NEW };
            tone.set_off(off);
            let levels = (0..4800).map(|_| tone.play(timing, 0, noise)).sum::<i64>();
            assert!((levels / 4800 - expected).abs() < 60, "{off}: {}", levels / 4800);
        }
    }

    #[test]
    fn volumes_are_every_second_level_and_0_is_silent() {
        let timing = Timing::of(Region::Ntsc);
        let level = |volume| {
            let mut tone = Tone { volume, ..Tone::NEW };
            tone.set_off(9);
            tone.play(timing, 1234, false)
        };
        assert_eq!([0, 1, 2, 15, 16].map(level), [0, 127, 181, 16383, 1234]);
    }

    #[test]
    fn each_shape_of_the_envelope_goes_as_its_bits_say() {
        // Its first level, the end of its first ramp, and where it is after that.
        for (shapes, first, end, after) in [
            (0..4, 31, 0, [0, 0]),
            (4..8, 0, 31, [0, 0]),
            (8..9, 31, 0, [31, 30]),
            (9..10, 31, 0, [0, 0]),
            (10..11, 31, 0, [0, 1]),
            (11..12, 31, 0, [31, 31]),
            (12..13, 0, 31, [0, 1]),
            (13..14, 0, 31, [31, 31]),
            (14..15, 0, 31, [31, 30]),
            (15..16, 0, 31, [0, 0]),
        ] {
            for shape in shapes {
                // A sample and a step of it are as long as each other.
                let timing = &Timing { sample: 16, units: 1, cycle: 1, noise: [0; 16] };
                let mut envelope = Envelope { period: 1, ..Envelope::NEW };
                envelope.set_shape(shape, timing);
                assert_eq!(envelope.level(), first, "shape {shape}");
                envelope.timer = 15;
                let levels: Vec<_> = (0..33)
                    .map(|_| {
                        envelope.play(timing);
                        envelope.level()
                    })
                    .collect();
                assert_eq!((levels[30], [levels[31], levels[32]]), (end, after), "shape {shape}");
            }
        }
    }

    #[test]
    fn noise_has_a_new_bit_every_32_cycles_and_repeats_after_all_of_its_states() {
        let timing = Timing::of(Region::Ntsc);
        assert_eq!(Noise { period: 3, ..Noise::NEW }.time(timing), 96 * timing.cycle);
        let mut noise = Noise::NEW;
        let steps = (1..=1 << 17).find(|_| {
            noise.step();
            noise.bits == 1
        });
        assert_eq!(steps, Some((1 << 17) - 1));
    }

    /// The base has another register, or none, for a number with high bits. Its envelope is twice
    /// as fast with a period of 0.
    #[test]
    fn high_bits_turn_writes_off_and_a_period_of_0_is_1() {
        let mut sound = chip(&[(8, 15), (0x18, 3), (0xf8, 4)]);
        assert_eq!(sound.tones[0].volume, 15);
        sound.select(8);
        sound.write(0, 5);
        assert_eq!(sound.tones[0].volume, 5);
        let timing = Timing::of(Region::Ntsc);
        let time = |period| Envelope { period, ..Envelope::NEW }.time(timing);
        assert_eq!((time(0), time(2)), (time(1), 2 * time(1)));
    }

    #[test]
    fn how_often_it_is_looked_at_cannot_be_heard() {
        let writes = [(0, 0x80), (8, 15), (9, 16), (2, 0x33), (6, 5), (11, 9), (13, 14), (7, 0x20)];
        let (mut whole, mut parts) = (chip(&writes), chip(&writes));
        let len = whole.player.due(SECOND / 10);
        let mut whole_out = vec![0; len];
        whole = chip(&writes);
        whole.add_to(SECOND / 10, &mut whole_out);
        (0..SECOND / 10).step_by(977).for_each(|now| parts.run_to(now));
        let mut parts_out = vec![0; len];
        parts.add_to(SECOND / 10, &mut parts_out);
        assert!(whole_out == parts_out && whole_out.iter().any(|&sample| sample != 0));
    }
}
