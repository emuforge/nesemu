//! Ricoh 2C33 FDS wavetable expansion audio (`$4040–$4092`).
//!
//! Ported from Nestopia's `NstFds.cpp` (`Sound`) and cross-checked with the NESdev Wiki's
//! *FDS audio* specification: a 64-step 6-bit wavetable channel with volume envelope, 32-entry
//! (64-step) frequency modulator with its own envelope, 4-step master volume, and 1-pole output
//! low-pass filter, mixed through [`Player`].

use crate::cpu::Clock;
use crate::region::Region;
use crate::sound::Player;
use forge_state::{StateIo, Stateful};

/// Master volume ratios (`$4089` bits 1..0): 2/2, 2/3, 2/4, 2/5 (scaled by 30).
const MASTER_VOLUME: [i64; 4] = [30, 20, 15, 12];
/// Modulator counter delta lookup (`0..=7`; index 4 resets the counter to 0).
const MOD_TABLE_STEP: [i8; 8] = [0, 1, 2, 4, 0, -4, -2, -1];
/// Output scaling factor to match the 2A03 APU mix (comparable to Nestopia's FDS mix).
const VOLUME_SCALE: i64 = 160;

/// One of the two FDS envelopes (volume `$4080` or modulator `$4084`).
#[derive(Clone, Copy, Debug)]
struct FdsEnvelope {
    /// Whether the envelope is disabled (`true` = direct gain mode, `false` = ticking).
    disabled: bool,
    /// `true` = increase gain, `false` = decrease gain.
    increase: bool,
    /// 6-bit speed (`0..=63`).
    speed: u8,
    /// Current 6-bit gain (`0..=63`, clamped to 32 at output).
    gain: u8,
    /// Countdown timer in CPU cycles.
    timer: u32,
}

impl FdsEnvelope {
    const NEW: Self = Self { disabled: true, increase: false, speed: 0, gain: 0, timer: 0 };

    fn write(&mut self, data: u8, master_speed: u8) {
        self.disabled = data & 0x80 != 0;
        self.increase = data & 0x40 != 0;
        self.speed = data & 0x3f;
        if self.disabled {
            self.gain = self.speed;
        }
        self.reset_timer(master_speed);
    }

    fn reset_timer(&mut self, master_speed: u8) {
        self.timer = 8 * (u32::from(self.speed) + 1) * (u32::from(master_speed) + 1);
    }

    fn tick(&mut self, cycles: u32, master_speed: u8) {
        if self.disabled || master_speed == 0 {
            return;
        }
        let period = 8 * (u32::from(self.speed) + 1) * (u32::from(master_speed) + 1);
        let mut left = cycles;
        while left > 0 {
            if self.timer > left {
                self.timer -= left;
                return;
            }
            left -= self.timer;
            self.timer = period;
            if self.increase {
                if self.gain < 32 {
                    self.gain += 1;
                }
            } else if self.gain > 0 {
                self.gain -= 1;
            }
        }
    }
}

forge_state::state_fields!(FdsEnvelope { disabled, increase, speed, gain, timer });

/// The Ricoh 2C33 wavetable expansion audio unit.
#[derive(Clone, Debug)]
pub struct FdsAudio {
    /// Master sound enable from `$4023` bit 1.
    enabled: bool,
    /// 64-byte 6-bit wavetable RAM (`$4040–$407F`).
    wave: [u8; 64],
    /// Wavetable RAM write enable (`$4089` bit 7).
    wave_write: bool,
    /// Master volume selector (`$4089` bits 1..0).
    master_vol: u8,
    /// 12-bit wave frequency (`$4082` / `$4083`).
    wave_freq: u16,
    /// Halt wave & envelopes (`$4083` bit 7).
    wave_halt: bool,
    /// Disable envelopes (`$4083` bit 6).
    env_disable: bool,
    /// Master envelope speed (`$408A`).
    master_speed: u8,
    /// Volume envelope (`$4080`).
    vol: FdsEnvelope,
    /// Modulator envelope (`$4084`).
    mod_env: FdsEnvelope,
    /// 7-bit signed modulator counter (`-64..=63`, `$4085`).
    mod_counter: i8,
    /// 12-bit modulator frequency (`$4086` / `$4087`).
    mod_freq: u16,
    /// Halt modulator & enable table writes (`$4087` bit 7).
    mod_halt: bool,
    /// 32-entry modulator table (`$4088`, each 3-bit value `0..=7`).
    mod_table: [u8; 32],
    /// Write index into `mod_table` (`0..=31`).
    mod_write_pos: u8,
    /// 6-bit modulator playback step (`0..=63`; each table entry plays twice).
    mod_pos: u8,
    /// 16-bit modulator phase accumulator.
    mod_accum: u32,
    /// 22-bit wave phase accumulator (top 6 bits select `wave[0..64]`).
    wave_accum: u32,
    /// Latched sample output level (held while `wave_write` is true).
    output_sample: u8,
    /// Fractional CPU cycles carried across sample steps (in timing units).
    cpu_frac: i64,
    /// 1-pole low-pass filter state (~2 kHz cutoff on real Famicom hardware).
    lpf: i64,
    /// Sample resampler synchronized with the 2A03 APU.
    player: Player,
}

impl FdsAudio {
    /// Creates a silent FDS audio unit at power-on for `region`.
    #[must_use]
    pub fn new(region: Region) -> Self {
        Self {
            enabled: false,
            wave: [0; 64],
            wave_write: false,
            master_vol: 0,
            wave_freq: 0,
            wave_halt: true,
            env_disable: true,
            master_speed: 0,
            vol: FdsEnvelope::NEW,
            mod_env: FdsEnvelope::NEW,
            mod_counter: 0,
            mod_freq: 0,
            mod_halt: true,
            mod_table: [0; 32],
            mod_write_pos: 0,
            mod_pos: 0,
            mod_accum: 0,
            wave_accum: 0,
            output_sample: 0,
            cpu_frac: 0,
            lpf: 0,
            player: Player::new(region),
        }
    }

    /// Resets the FDS audio registers on console reset.
    pub fn reset(&mut self) {
        let region = self.player.region();
        *self = Self::new(region);
    }

    /// Sets master sound enable from `$4023` bit 1.
    pub fn set_enabled(&mut self, now: Clock, enabled: bool) {
        self.run_to(now);
        self.enabled = enabled;
    }

    /// Reads an FDS audio register (`$4040–$407F`, `$4090`, `$4092`).
    pub fn read(&mut self, now: Clock, address: u16, open_bus: u8) -> Option<u8> {
        let high = open_bus & 0xc0;
        match address {
            0x4040..=0x407f => {
                self.run_to(now);
                let val = if self.wave_write {
                    self.wave[usize::from(address - 0x4040)]
                } else {
                    self.wave[((self.wave_accum >> 16) & 0x3f) as usize]
                };
                Some(high | (val & 0x3f))
            }
            0x4090 => {
                self.run_to(now);
                Some(high | (self.vol.gain & 0x3f))
            }
            0x4092 => {
                self.run_to(now);
                Some(high | (self.mod_env.gain & 0x3f))
            }
            _ => None,
        }
    }

    /// Writes an FDS audio register (`$4040–$407F`, `$4080–$408A`).
    pub fn write(&mut self, now: Clock, address: u16, data: u8) {
        self.run_to(now);
        if (0x4040..=0x407f).contains(&address) {
            if self.wave_write {
                self.wave[usize::from(address - 0x4040)] = data & 0x3f;
            }
            return;
        }
        if !self.enabled {
            return;
        }
        match address {
            0x4080 => self.vol.write(data, self.master_speed),
            0x4082 => self.wave_freq = (self.wave_freq & 0x0f00) | u16::from(data),
            0x4083 => {
                self.wave_freq = (self.wave_freq & 0x00ff) | (u16::from(data & 0x0f) << 8);
                self.wave_halt = data & 0x80 != 0;
                self.env_disable = data & 0x40 != 0;
                if self.wave_halt {
                    self.wave_accum = 0;
                }
                if self.env_disable {
                    self.vol.reset_timer(self.master_speed);
                    self.mod_env.reset_timer(self.master_speed);
                }
            }
            0x4084 => self.mod_env.write(data, self.master_speed),
            0x4085 => {
                // Sign-extend 7-bit signed value (-64..=63).
                self.mod_counter = ((data << 1) as i8) >> 1;
            }
            0x4086 => self.mod_freq = (self.mod_freq & 0x0f00) | u16::from(data),
            0x4087 => {
                self.mod_freq = (self.mod_freq & 0x00ff) | (u16::from(data & 0x0f) << 8);
                self.mod_halt = data & 0x80 != 0;
                if self.mod_halt {
                    self.mod_accum = 0;
                }
            }
            0x4088 => {
                if self.mod_halt {
                    self.mod_table[usize::from(self.mod_write_pos)] = data & 0x07;
                    self.mod_write_pos = (self.mod_write_pos + 1) & 31;
                }
            }
            0x4089 => {
                self.wave_write = data & 0x80 != 0;
                self.master_vol = data & 0x03;
            }
            0x408a => {
                self.master_speed = data;
                self.vol.reset_timer(data);
                self.mod_env.reset_timer(data);
            }
            _ => {}
        }
    }

    /// Computes the signed frequency modulation offset using the NESdev Wiki hardware formula.
    fn mod_pitch_offset(&self) -> i32 {
        let gain = i32::from(self.mod_env.gain);
        if gain == 0 || self.mod_counter == 0 {
            return 0;
        }
        let counter = i32::from(self.mod_counter);
        let mut temp = counter * gain;
        let rem = temp & 0x0f;
        temp >>= 4;
        if rem != 0 && (temp & 0x80) == 0 {
            temp += if counter < 0 { -1 } else { 2 };
        }
        if temp >= 192 {
            temp -= 256;
        } else if temp < -64 {
            temp += 256;
        }
        let prod = temp * i32::from(self.wave_freq);
        (prod + 64) >> 6
    }

    /// Steps the FDS synthesizer forward by `cycles` CPU cycles and returns the filtered sample.
    fn step_cycles(&mut self, cycles: u32) -> i64 {
        if !self.enabled {
            self.lpf += (0 - self.lpf) >> 3;
            return self.lpf;
        }

        if !self.wave_halt && !self.env_disable && self.master_speed > 0 {
            self.vol.tick(cycles, self.master_speed);
            self.mod_env.tick(cycles, self.master_speed);
        }

        // Step modulator accumulator.
        if !self.mod_halt && self.mod_freq > 0 {
            self.mod_accum += u32::from(self.mod_freq) * cycles;
            let ticks = self.mod_accum >> 16;
            self.mod_accum &= 0xffff;
            for _ in 0..ticks {
                let entry = self.mod_table[usize::from(self.mod_pos >> 1)] & 7;
                self.mod_pos = (self.mod_pos + 1) & 63;
                if entry == 4 {
                    self.mod_counter = 0;
                } else {
                    let next = self.mod_counter.wrapping_add(MOD_TABLE_STEP[usize::from(entry)]);
                    self.mod_counter = (next << 1) >> 1;
                }
            }
        }

        // Step wavetable phase accumulator.
        if !self.wave_halt && self.wave_freq > 0 {
            let eff_freq = (i32::from(self.wave_freq) + self.mod_pitch_offset()).max(0) as u32;
            self.wave_accum = (self.wave_accum + eff_freq * cycles) & 0x003f_ffff;
        }

        if !self.wave_write {
            self.output_sample = self.wave[((self.wave_accum >> 16) & 0x3f) as usize];
        }

        let gain = i64::from(self.vol.gain.min(32));
        let raw =
            i64::from(self.output_sample) * gain * MASTER_VOLUME[usize::from(self.master_vol)] / 30;
        let scaled = raw * VOLUME_SCALE / 32;
        // 1-pole low-pass filter (~2.3 kHz at 48 kHz sample rate: alpha ≈ 1/4).
        self.lpf += (scaled - self.lpf) >> 2;
        self.lpf
    }

    /// Catches audio generation up to master clock `at`.
    pub fn run_to(&mut self, at: Clock) {
        let timing = self.player.timing();
        let sample_units = timing.sample;
        let cycle_units = timing.cycle;
        for _ in 0..self.player.due(at) {
            self.cpu_frac += sample_units;
            let cpu_cycles = (self.cpu_frac / cycle_units) as u32;
            self.cpu_frac %= cycle_units;
            let level = self.step_cycles(cpu_cycles);
            self.player.push(level);
        }
    }

    /// Mixes this frame's FDS expansion audio into the APU's sample buffer.
    pub fn add_sound(&mut self, now: Clock, samples: &mut [i16]) {
        self.run_to(now);
        self.player.add_to(samples);
    }

    /// Caps expansion audio synthesis to the real-time frame boundary during CPU overclock.
    pub fn set_sound_limit(&mut self, limit: Clock) {
        self.player.limit = limit;
    }

    /// Re-bases sample timing for the next frame.
    pub fn end_frame(&mut self, frame: Clock) {
        self.player.end_frame(frame);
    }
}

impl Stateful for FdsAudio {
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.enabled);
        io.io(&mut self.wave);
        io.io(&mut self.wave_write);
        io.io(&mut self.master_vol);
        io.io(&mut self.wave_freq);
        io.io(&mut self.wave_halt);
        io.io(&mut self.env_disable);
        io.io(&mut self.master_speed);
        io.io(&mut self.vol);
        io.io(&mut self.mod_env);
        io.io(&mut self.mod_counter);
        io.io(&mut self.mod_freq);
        io.io(&mut self.mod_halt);
        io.io(&mut self.mod_table);
        io.io(&mut self.mod_write_pos);
        io.io(&mut self.mod_pos);
        io.io(&mut self.mod_accum);
        io.io(&mut self.wave_accum);
        io.io(&mut self.output_sample);
        io.io(&mut self.cpu_frac);
        io.io(&mut self.lpf);
        io.io(&mut self.player);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wavetable_produces_non_zero_audio_when_enabled() {
        let mut audio = FdsAudio::new(Region::Ntsc);
        audio.set_enabled(0, true);
        // Enable wave write and load a square wave.
        audio.write(0, 0x4089, 0x80);
        for i in 0..64u16 {
            audio.write(0, 0x4040 + i, if i < 32 { 63 } else { 0 });
        }
        // Disable wave write, max master volume.
        audio.write(0, 0x4089, 0x00);
        // Direct volume gain = 32.
        audio.write(0, 0x4080, 0x80 | 32);
        // Frequency for ~440 Hz (1031 = 0x407), unhalt.
        audio.write(0, 0x4082, 0x07);
        audio.write(0, 0x4083, 0x04);

        let mut buf = vec![0i16; 798];
        audio.add_sound(Region::Ntsc.frame(), &mut buf);
        assert!(buf.iter().any(|&s| s != 0));
    }

    #[test]
    fn volume_envelope_decays_to_zero() {
        let mut audio = FdsAudio::new(Region::Ntsc);
        audio.set_enabled(0, true);
        audio.write(0, 0x408a, 1);
        audio.write(0, 0x4080, 0x80 | 16); // gain = 16
        audio.write(0, 0x4080, 0x00); // decay, speed 0
        audio.write(0, 0x4083, 0x01); // enable envelopes & wave
        audio.step_cycles(10_000);
        assert_eq!(audio.vol.gain, 0);
    }
}
