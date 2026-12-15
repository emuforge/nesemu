//! The 2A03's sound unit, as far as a program can tell: lengths, the frame counter, the delta
//! modulation channel and its DMA's schedule. What is heard is in `sound.rs`.
//!
//! Ported from Nestopia's `NstApu.cpp` and `NstApu.hpp` (`ATTRIBUTION.md`). The DMA itself reads
//! memory, so it is with the console.

use crate::cpu::{Clock, IrqSource, NEVER, Wires};
use crate::region::Region;
use crate::sound::Sound;
use forge_state::{StateIo, Stateful};

/// What is different between consoles.
#[derive(Debug)]
struct Timing {
    /// How long a cycle is, in master clocks.
    cycle: Clock,
    /// How many cycles after `$4017` is written the frame's interrupt comes. It is there for
    /// three of them.
    frame_irq: Clock,
    /// How many cycles the steps of the frame counter take, with four and with five steps.
    steps: [[Clock; 4]; 2],
    /// How many cycles each bit that the delta modulation channel plays takes.
    rates: [Clock; 16],
}

static NTSC: Timing = Timing {
    cycle: 12,
    frame_irq: 29830,
    steps: [[7458, 7456, 7458, 7458], [7458, 7456, 7458, 7458 + 7452]],
    rates: [428, 380, 340, 320, 286, 254, 226, 214, 190, 160, 142, 128, 106, 84, 72, 54],
};
/// A Dendy counts as NTSC does, in its own longer cycles.
static DENDY: Timing = Timing { cycle: 15, ..NTSC };
static PAL: Timing = Timing {
    cycle: 16,
    frame_irq: 33254,
    steps: [[8314, 8314, 8312, 8314], [8314, 8314, 8312, 8314 + 8312]],
    rates: [398, 354, 316, 298, 276, 236, 210, 198, 176, 148, 132, 118, 98, 78, 66, 50],
};
/// How long a channel plays, by the five bits that are written for it.
pub const LENGTHS: [u8; 32] = [
    10, 254, 20, 2, 40, 4, 80, 6, 160, 8, 60, 10, 14, 12, 26, 14, 12, 16, 24, 18, 48, 20, 96, 22,
    192, 24, 72, 26, 16, 28, 32, 30,
];

/// `$4017`: the frame counter's interrupt is off.
const NO_FRAME_IRQ: u8 = 0x40;
/// `$4017`: the frame counter has five steps.
const FIVE_STEPS: u8 = 0x80;
/// `$4010`: the sample starts again at its end.
const LOOP: u8 = 0x40;
/// `$4010`: the sample's end is an interrupt.
const IRQ: u8 = 0x80;

/// What makes a channel stop by itself.
#[derive(Clone, Copy, Debug, Default)]
struct Length {
    enabled: bool,
    halted: bool,
    count: u8,
}

impl Length {
    fn enable(&mut self, on: bool) {
        self.enabled = on;
        if !on {
            self.count = 0;
        }
    }

    /// A load in the same moment as the counter's own step is lost, unless it is at zero.
    fn load(&mut self, data: u8, apart: bool) {
        if apart || self.count == 0 {
            self.count = if self.enabled { LENGTHS[usize::from(data >> 3)] } else { 0 };
        }
    }

    fn step(&mut self) {
        if !self.halted {
            self.count = self.count.saturating_sub(1);
        }
    }
}

/// The delta modulation channel.
#[derive(Clone, Debug)]
pub struct Dmc {
    ctrl: u8,
    rate: Clock,
    start: u16,
    length: u16,
    /// The level it plays.
    pub level: u8,
    /// Where the next byte is read.
    pub address: u16,
    /// How many bytes are left.
    pub left: u16,
    /// The byte that was read and not yet played.
    pub byte: Option<u8>,
    playing: Option<u8>,
    bits: u8,
    /// When the first read after `$4015` was written is due, less two cycles. Zero is never.
    pub load_at: Clock,
    loaded_at: Clock,
    /// When a DMA starts that is given up a cycle later. Zero is never.
    abort_at: Clock,
    /// When the channel is on after `$4015` was written. Zero is never.
    pub enabled_at: Clock,
}

/// The sound unit.
#[derive(Clone, Debug)]
pub struct Apu {
    /// These are the console's, and never change.
    region: Region,
    timing: &'static Timing,
    ctrl: u8,
    step_at: Clock,
    step: usize,
    irq_at: Clock,
    irq_repeat: u32,
    /// Until when `$4015` still shows the interrupt that a read has cleared.
    irq_shown_until: Clock,
    /// Until when `$4015` shows an interrupt that is off.
    phantom_until: Clock,
    /// The two pulse channels, the triangle and the noise.
    lengths: [Length; 4],
    /// What is heard.
    pub sound: Sound,
    /// When the delta modulation channel next plays a bit.
    pub dmc_at: Clock,
    /// The delta modulation channel.
    pub dmc: Dmc,
}

impl Apu {
    /// A sound unit that was just turned on.
    pub fn new(region: Region) -> Self {
        let timing = match region {
            Region::Ntsc => &NTSC,
            Region::Pal => &PAL,
            Region::Dendy => &DENDY,
        };
        Self {
            region,
            timing,
            ctrl: 0,
            step_at: timing.frame_irq * timing.cycle,
            step: 0,
            irq_at: (timing.frame_irq - 1) * timing.cycle,
            irq_repeat: 0,
            irq_shown_until: 0,
            phantom_until: 0,
            lengths: [Length::default(); 4],
            sound: Sound::new(region),
            dmc_at: timing.rates[0] * timing.cycle,
            dmc: Dmc {
                ctrl: 0,
                rate: timing.rates[0] * timing.cycle,
                start: 0xc000,
                length: 1,
                level: 0,
                address: 0xc000,
                left: 0,
                byte: None,
                playing: None,
                bits: 0,
                load_at: 0,
                loaded_at: 0,
                abort_at: 0,
                enabled_at: 0,
            },
        }
    }

    /// Presses the reset button, and gives what `$4017` has, which the console writes again.
    pub fn reset(&mut self) -> u8 {
        let ctrl = self.ctrl;
        let mut sound = self.sound.clone();
        sound.reset();
        *self = Self { ctrl, sound, ..Self::new(self.region) };
        if ctrl != 0 {
            self.irq_at = NEVER;
        }
        ctrl
    }

    /// What was last written to `$4017`, which a reset writes again.
    pub fn frame_counter(&self) -> u8 {
        self.ctrl
    }

    /// Whether DMA can only write in this cycle. The delta modulation channel's clock always
    /// falls on such a cycle, and so tells one kind from the other.
    pub fn is_put_cycle(&self, at: Clock) -> bool {
        (self.dmc_at.abs_diff(at) / self.timing.cycle) & 1 == 0
    }

    /// Steps the frame counter up to this moment, without it.
    pub fn run_to(&mut self, at: Clock) {
        let at = at.max(self.sound.last_bit());
        let step_limit = at.min(self.sound.limit);
        while self.step_at < step_limit {
            self.play_to(self.step_at);
            self.step_channels(self.step & 1 != 0);
            self.step = (self.step + 1) & 3;
            self.step_at +=
                self.timing.steps[usize::from(self.ctrl >> 7)][self.step] * self.timing.cycle;
        }
        self.play_to(at);
    }

    fn play_to(&mut self, at: Clock) {
        self.sound.run_to(at, self.lengths.map(|length| length.count != 0), self.dmc.level);
    }

    fn step_channels(&mut self, half: bool) {
        self.sound.step(half);
        if half {
            self.lengths.iter_mut().for_each(Length::step);
        }
    }

    /// Whether the frame's interrupt is due.
    pub fn is_irq_due(&self, now: Clock) -> bool {
        self.irq_at <= now
    }

    /// Raises the frame's interrupt. With it off, `$4015` still shows it for two cycles.
    pub fn raise_irq(&mut self, wires: &mut Wires, now: Clock) {
        if self.ctrl & NO_FRAME_IRQ != 0 {
            if self.irq_repeat.is_multiple_of(3) {
                self.phantom_until = self.irq_at + 2 * self.timing.cycle;
            }
        } else {
            wires.irq(IrqSource::Frame, self.irq_at);
        }
        loop {
            let last_of_three = self.irq_repeat % 3 == 2;
            self.irq_at += if last_of_three {
                (self.timing.frame_irq - 2) * self.timing.cycle
            } else {
                self.timing.cycle
            };
            self.irq_repeat += 1;
            if self.irq_at > now {
                break;
            }
        }
    }

    /// Whether the delta modulation channel can do nothing on its own: no byte is playing,
    /// none is buffered, and none are left to read.
    #[inline(always)]
    pub fn dmc_is_idle(&self) -> bool {
        self.dmc.playing.is_none() && self.dmc.byte.is_none() && self.dmc.left == 0
    }

    /// Advances an idle DMC's clock and bit counter by `steps` silent shifts.
    #[inline]
    fn advance_idle_dmc(&mut self, steps: u32) {
        self.dmc_at += steps * self.dmc.rate;
        let bits = u32::from(self.dmc.bits);
        self.dmc.bits =
            if steps <= bits { (bits - steps) as u8 } else { (8 - ((steps - bits) & 7) as u8) & 7 };
    }

    /// Catches up an idle DMC until `dmc_at + 2 * cycle > to`, matching `run_dmc`.
    #[inline]
    pub fn catch_up_idle_dmc_le(&mut self, to: Clock) {
        debug_assert!(self.dmc_is_idle());
        let trigger = self.dmc_at + 2 * self.timing.cycle;
        if trigger <= to {
            let steps = (to - trigger) / self.dmc.rate + 1;
            self.advance_idle_dmc(steps);
        }
    }

    /// Catches up an idle DMC until `dmc_at >= limit`, matching `end_frame`.
    #[inline]
    pub fn catch_up_idle_dmc_lt(&mut self, limit: Clock) {
        debug_assert!(self.dmc_is_idle());
        if self.dmc_at < limit {
            let steps = (limit - self.dmc_at).div_ceil(self.dmc.rate);
            self.advance_idle_dmc(steps);
        }
    }

    /// When something here next needs the processor to look.
    pub fn next(&self) -> Clock {
        let mut next = self.irq_at;
        if !self.dmc_is_idle() {
            next = next.min(self.dmc_at + 2 * self.timing.cycle);
        }
        for at in [self.dmc.load_at, self.dmc.abort_at] {
            if at != 0 {
                next = next.min(at + 2 * self.timing.cycle);
            }
        }
        next
    }

    /// Writes `$4000-$4013`. DMA that was due is done.
    pub fn write(&mut self, wires: &mut Wires, address: u16, data: u8) {
        let now = wires.now;
        let channel = usize::from(address >> 2 & 3);
        match address {
            0x4000 | 0x4004 | 0x400c => {
                self.run_to(now + 1);
                self.lengths[channel].halted = data & 0x20 != 0;
                self.sound.write(address, data);
            }
            0x4008 => {
                self.run_to(now);
                self.lengths[channel].halted = data & 0x80 != 0;
                self.sound.write(address, data);
            }
            0x4003 | 0x4007 | 0x400b | 0x400f => {
                // A bit that was kept can be later than now. The steps before it are done.
                self.run_to(0);
                let apart = self.step_at != now;
                self.run_to(now + 1);
                self.lengths[channel].load(data, apart);
                self.sound.write(address, data);
            }
            0x4010 => {
                if self.dmc_is_idle() {
                    self.catch_up_idle_dmc_le(now);
                }
                self.dmc.ctrl = data;
                self.dmc.rate = self.timing.rates[usize::from(data & 0x0f)] * self.timing.cycle;
                if data & IRQ == 0 {
                    wires.clear_irq(IrqSource::Dmc);
                }
            }
            0x4011 => {
                self.run_to(now);
                self.dmc.level = data & 0x7f;
            }
            0x4012 => self.dmc.start = 0xc000 | u16::from(data) << 6,
            0x4013 => self.dmc.length = (u16::from(data) << 4) + 1,
            _ => {
                self.run_to(now);
                self.sound.write(address, data);
            }
        }
    }

    /// Writes `$4015`. DMA that is due by the next cycle is done.
    pub fn write_enables(&mut self, wires: &mut Wires, data: u8) {
        self.run_to(wires.now);
        for (i, length) in self.lengths.iter_mut().enumerate() {
            length.enable(data >> i & 1 != 0);
        }
        wires.clear_irq(IrqSource::Dmc);
        let soon = wires.now + self.timing.cycle;
        let dmc = &mut self.dmc;
        if data & 0x10 == 0 {
            // A DMA that has started to halt the processor still takes a cycle.
            let halting = if dmc.load_at != 0 {
                dmc.load_at <= soon
            } else {
                dmc.bits == 0 && dmc.byte.is_some() && dmc.left != 0 && self.dmc_at <= soon
            };
            if halting {
                wires.steal(self.timing.cycle);
            }
            dmc.left = 0;
            dmc.load_at = 0;
            dmc.abort_at = 0;
        } else if dmc.left == 0 {
            dmc.left = dmc.length;
            dmc.address = dmc.start;
            dmc.enabled_at = wires.now + 3 * self.timing.cycle;
            wires.wake_at(self.dmc_at + 2 * self.timing.cycle);
            if dmc.byte.is_none() {
                // The first read halts the processor three cycles after a write in a put cycle,
                // and four after one in a get cycle.
                let delay = if self.is_put_cycle(wires.now) { 1 } else { 2 };
                self.dmc.load_at = wires.now + delay * self.timing.cycle;
                wires.wake_at(self.dmc.load_at + 2 * self.timing.cycle);
            }
        }
    }

    /// Reads `$4015`. DMA that was due is done.
    pub fn read_status(&mut self, wires: &mut Wires) -> u8 {
        let now = wires.now;
        if self.is_irq_due(now) {
            self.raise_irq(wires, now);
        }
        self.run_to(now);
        let mut status = wires.irq_low() & 0xc0;
        wires.clear_irq(IrqSource::Frame);
        // It is cleared when a get cycle starts, so a read in one is followed by one more that
        // still sees it.
        let frame = IrqSource::Frame as u8;
        if status & frame != 0 {
            self.irq_shown_until =
                if self.is_put_cycle(now) { 0 } else { now + 2 * self.timing.cycle };
        } else if now < self.irq_shown_until {
            status |= frame;
            self.irq_shown_until = 0;
        } else if now < self.phantom_until {
            status |= frame;
        }
        for (i, length) in self.lengths.iter().enumerate() {
            status |= u8::from(length.count != 0) << i;
        }
        status | u8::from(self.dmc.left != 0) << 4 | wires.internal_bus & 0x20
    }

    /// Writes `$4017`. DMA that was due is done.
    pub fn write_frame_counter(&mut self, wires: &mut Wires, data: u8) {
        let mut at = wires.now;
        if !wires.total().is_multiple_of(2 * u64::from(self.timing.cycle)) {
            at += self.timing.cycle;
        }
        self.run_to(at);
        if self.is_irq_due(at) {
            self.raise_irq(wires, at);
        }
        at += self.timing.cycle;
        self.ctrl = data & (NO_FRAME_IRQ | FIVE_STEPS);
        let step_base = at.min(self.sound.limit);
        self.step_at = step_base + self.timing.steps[usize::from(data >> 7)][0] * self.timing.cycle;
        self.step = 0;
        self.irq_repeat = 0;
        if data & NO_FRAME_IRQ != 0 {
            wires.clear_irq(IrqSource::Frame);
        }
        if data & FIVE_STEPS != 0 {
            self.irq_at = NEVER;
            self.step_channels(true);
        } else {
            self.irq_at = at + self.timing.frame_irq * self.timing.cycle;
        }
    }

    /// Plays a bit. It says when that was if it took the last bit and left a byte to be read.
    pub fn play_bit(&mut self) -> Option<Clock> {
        let at = self.dmc_at;
        if self.dmc.playing.is_some() && !self.sound.keep_bit(at, self.dmc.level) {
            self.run_to(at);
        }
        self.dmc_at += self.dmc.rate;
        let dmc = &mut self.dmc;
        if let Some(byte) = &mut dmc.playing {
            let level = dmc.level.wrapping_add((*byte & 1) << 2).wrapping_sub(2);
            *byte >>= 1;
            if level <= 0x7f {
                dmc.level = level;
            }
        }
        if dmc.bits != 0 {
            dmc.bits -= 1;
            return None;
        }
        dmc.bits = 7;
        dmc.playing = dmc.byte.take();
        (dmc.playing.is_some() && dmc.left != 0).then_some(at)
    }

    /// Takes a byte that DMA read at `at`.
    pub fn take_byte(&mut self, wires: &mut Wires, byte: u8, at: Clock) {
        let dmc = &mut self.dmc;
        dmc.address = 0x8000 | dmc.address.wrapping_add(1);
        dmc.byte = Some(byte);
        dmc.left -= 1;
        if dmc.left == 0 {
            if dmc.ctrl & LOOP != 0 {
                dmc.address = dmc.start;
                dmc.left = dmc.length;
            } else if dmc.ctrl & IRQ != 0 {
                wires.irq(IrqSource::Dmc, at);
            }
        }
    }

    /// The first read is done. If it was also the last, and the shifter runs out just then, the
    /// chip starts another DMA and gives it up a cycle later.
    pub fn first_byte_read(&mut self, wires: &mut Wires, load_at: Clock) {
        let dmc = &mut self.dmc;
        dmc.loaded_at = load_at + 4 * self.timing.cycle;
        if dmc.left == 0
            && dmc.ctrl & LOOP == 0
            && dmc.bits == 0
            && (dmc.loaded_at..dmc.loaded_at + 2 * self.timing.cycle).contains(&self.dmc_at)
        {
            dmc.abort_at = self.dmc_at;
            wires.wake_at(dmc.abort_at + self.timing.cycle);
        }
    }

    /// Takes the cycle of a DMA that was given up, unless the processor was writing.
    pub fn run_abort(&mut self, wires: &mut Wires) {
        let at = self.dmc.abort_at;
        if at != 0 && at + self.timing.cycle <= wires.now {
            self.dmc.abort_at = 0;
            if !wires.is_write_cycle(at) {
                wires.steal(self.timing.cycle);
            }
        }
    }

    /// Starts counting from the next frame. Everything that was due in this one is done.
    pub fn end_frame(&mut self, frame: Clock) {
        self.sound.end_frame(frame);
        let apu_frame = frame.min(self.sound.limit);
        self.dmc_at -= frame;
        self.step_at = self.step_at.saturating_sub(apu_frame);
        if self.irq_at != NEVER {
            self.irq_at = self.irq_at.saturating_sub(frame);
        }
        for at in [
            &mut self.irq_shown_until,
            &mut self.phantom_until,
            &mut self.dmc.load_at,
            &mut self.dmc.loaded_at,
            &mut self.dmc.abort_at,
            &mut self.dmc.enabled_at,
        ] {
            *at = at.saturating_sub(frame);
        }
    }
}

forge_state::state_fields!(Length { enabled, halted, count });
forge_state::state_fields!(Dmc {
    ctrl,
    rate,
    start,
    length,
    level,
    address,
    left,
    byte,
    playing,
    bits,
    load_at,
    loaded_at,
    abort_at,
    enabled_at,
});

impl Stateful for Apu {
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.ctrl);
        io.io(&mut self.step_at);
        io.io(&mut self.step);
        io.io(&mut self.irq_at);
        io.io(&mut self.irq_repeat);
        io.io(&mut self.irq_shown_until);
        io.io(&mut self.phantom_until);
        io.io(&mut self.lengths);
        io.io(&mut self.sound);
        io.io(&mut self.dmc_at);
        io.io(&mut self.dmc);
        if self.step > 3
            || self.dmc.level > 0x7f
            || !self.timing.rates.contains(&(self.dmc.rate / self.timing.cycle))
        {
            io.fail("the sound unit cannot be like this");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(mut seed: u64) -> impl FnMut() -> u64 {
        move || {
            seed = seed.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
            seed >> 33
        }
    }

    #[test]
    fn idle_dmc_catch_up_matches_playing_each_bit_in_random_states() {
        let mut next = numbers(0x4d43_0001);
        for region in Region::ALL {
            let cycle = region.cycle();
            let frame = region.frame();
            for _ in 0..2_000 {
                let mut fast = Apu::new(region);
                let rate_idx = (next() % 16) as usize;
                fast.dmc.rate = fast.timing.rates[rate_idx] * cycle;
                fast.dmc.bits = (next() % 8) as u8;
                let base_offset = (next() as Clock) % cycle;
                fast.dmc_at = ((next() as Clock) % 600) * cycle + base_offset;
                assert!(fast.dmc_is_idle());
                assert_eq!(fast.next(), fast.irq_at);

                let mut exact = fast.clone();
                let to = ((next() as Clock) % (frame / cycle + 10)) * cycle + base_offset;
                let put_before = fast.is_put_cycle(to);
                let put_zero_before = fast.is_put_cycle(0);

                fast.catch_up_idle_dmc_le(to);
                while exact.dmc_at + 2 * cycle <= to {
                    assert_eq!(exact.play_bit(), None);
                }
                assert_eq!(
                    (fast.dmc_at, fast.dmc.bits),
                    (exact.dmc_at, exact.dmc.bits),
                    "le mismatch ({region:?}, rate_idx={rate_idx}, to={to})"
                );
                assert_eq!(fast.is_put_cycle(to), put_before, "put parity at {to}");
                assert_eq!(fast.is_put_cycle(0), put_zero_before, "put parity at 0");

                let limit = ((next() as Clock) % (frame / cycle + 10)) * cycle + base_offset;
                fast.catch_up_idle_dmc_lt(limit);
                while exact.dmc_at < limit {
                    assert_eq!(exact.play_bit(), None);
                }
                assert_eq!(
                    (fast.dmc_at, fast.dmc.bits),
                    (exact.dmc_at, exact.dmc.bits),
                    "lt mismatch ({region:?}, rate_idx={rate_idx}, limit={limit})"
                );
            }
        }
    }
}
