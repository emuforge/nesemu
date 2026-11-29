//! The whole console: what the processor reaches by address, DMA, and frames.
//!
//! Ported from Nestopia (`ATTRIBUTION.md`): the PPU's registers and sprite DMA from `NstPpu.cpp`,
//! sample DMA from `NstApu.cpp`, the controllers from `NstMachine.cpp` and `NstInpPad.cpp`, and
//! reads of nothing from `NstBoard.cpp`.

use crate::{
    apu::Apu,
    board::{Board, Cartridge, LoadError, Nrom},
    boards::{Axrom, Banked, Cnrom, Mmc1, Mmc3, Uxrom},
    cpu::{Bus, CYCLE, Clock, Cpu, NEVER, Wires},
    ppu::{self, DOT, HEIGHT, LINE, Ppu, VBLANK_END, WIDTH, ctrl, mask, status},
};

/// How long the PPU's own data bus keeps a bit: about 20 frames. It differs between chips.
const DECAY: u64 = 600_000 * CYCLE as u64;

/// Sprite DMA: no transfer, or the byte that it is at.
type SpriteDma = Option<u8>;

/// A controller: its buttons are A, B, select, start, up, down, left and right, from bit 0.
#[derive(Clone, Copy, Debug)]
struct Pad {
    buttons: u8,
    strobe: bool,
    /// The buttons that are still to be read, inverted. After them come ones.
    stream: u8,
}

impl Pad {
    fn read(&mut self) -> u8 {
        if self.strobe {
            return self.buttons & 1;
        }
        let bit = !self.stream & 1;
        self.stream >>= 1;
        bit
    }

    fn strobe(&mut self, on: bool) {
        if self.strobe && !on {
            self.stream = !self.buttons;
        }
        self.strobe = on;
    }
}

/// Everything but the processor.
#[derive(Clone, Debug)]
pub struct Machine<B> {
    /// The picture.
    pub ppu: Ppu,
    /// The sound.
    pub apu: Apu,
    /// The cartridge.
    pub board: B,
    /// What the PPU's registers have on their own data bus, and when each bit was last set.
    latch: u8,
    latched_at: [u64; 8],
    /// What `$2007` returns next.
    read_buffer: u8,
    /// When `$2007` was last read.
    data_read_at: u64,
    pads: [Pad; 2],
    strobe_on: bool,
    /// Whether the controllers have seen it.
    strobe_seen: bool,
    strobe_at: Clock,
    sprite_dma: SpriteDma,
}

impl<B: Board> Bus for Machine<B> {
    #[inline(always)]
    fn read(&mut self, wires: &mut Wires, address: u16) -> u8 {
        match address {
            0..0x2000 => wires.ram[usize::from(address & 0x7ff)],
            0x8000.. => self.board.program(address),
            _ => self.read_io(wires, address),
        }
    }

    #[inline(always)]
    fn write(&mut self, wires: &mut Wires, address: u16, data: u8) {
        match address {
            0..0x2000 => wires.ram[usize::from(address & 0x7ff)] = data,
            _ => self.write_io(wires, address, data),
        }
    }

    fn run(&mut self, wires: &mut Wires) -> Clock {
        // This is between instructions, so a first read that is due halts the next one's fetch.
        self.run_first_read(wires, wires.now, wires.pc);
        if self.apu.dmc_at + 2 * CYCLE < wires.now {
            self.run_dmc(wires, wires.now, 0);
        }
        if self.apu.is_irq_due(wires.now) {
            self.apu.raise_irq(wires, wires.now);
        }
        self.apu.run_abort(wires);
        if B::WATCHES {
            self.ppu.run_to(wires, &mut self.board, wires.now);
            return wires.now + 1;
        }
        let next = self.apu.next();
        // What halts the very next cycle is left to its read.
        if next <= wires.now { wires.now + CYCLE } else { next }
    }

    #[inline(always)]
    fn dma(&mut self, wires: &mut Wires, address: u16) {
        self.run_first_read(wires, wires.now, address);
        if self.apu.dmc_at + 2 * CYCLE <= wires.now {
            self.run_dmc(wires, wires.now, address);
        }
    }
}

impl<B: Board> Machine<B> {
    fn new(board: B) -> Self {
        let pad = Pad { buttons: 0, strobe: false, stream: 0xff };
        Self {
            ppu: Ppu::new(),
            apu: Apu::new(),
            board,
            latch: 0,
            latched_at: [0; 8],
            read_buffer: 0xe8,
            data_read_at: 0,
            pads: [pad; 2],
            strobe_on: false,
            strobe_seen: false,
            strobe_at: 0,
            sprite_dma: None,
        }
    }

    /// Reads for the processor, and so leaves the value on its buses.
    fn read_onto_buses(&mut self, wires: &mut Wires, address: u16) -> u8 {
        let data = self.read(wires, address);
        wires.internal_bus = data;
        if address != 0x4015 {
            wires.bus = data;
        }
        data
    }

    /// Does the DMA that is due, and then lets the PPU catch up to some time from now.
    #[inline(always)]
    fn update_for(&mut self, wires: &mut Wires, ahead: Clock, address: u16) {
        self.dma(wires, address);
        self.ppu.run_to(wires, &mut self.board, wires.now + ahead);
    }

    #[inline(always)]
    fn update(&mut self, wires: &mut Wires, ahead: Clock) {
        self.update_for(wires, ahead, 0);
    }

    fn set_latch(&mut self, wires: &Wires, data: u8) {
        self.latch = data;
        self.keep_latch(wires, 0xff);
    }

    fn keep_latch(&mut self, wires: &Wires, bits: u8) {
        for (i, at) in self.latched_at.iter_mut().enumerate() {
            if bits >> i & 1 != 0 {
                *at = wires.total();
            }
        }
    }

    #[inline(never)]
    fn read_io(&mut self, wires: &mut Wires, address: u16) -> u8 {
        match address {
            0x3000 => {
                self.update(wires, DOT);
                self.latch
            }
            0x2000..0x4000 => match address & 7 {
                2 => self.read_ppu_status(wires, address),
                4 => self.read_oam(wires),
                7 => self.read_ppu_data(wires, address),
                _ if wires.total() - self.latched_at[0] > DECAY => 0,
                _ => self.latch,
            },
            0x4009 | 0x400d => wires.bus,
            0x4015 => {
                self.dma(wires, address);
                self.apu.read_status(wires)
            }
            0x4016 | 0x4017 => {
                self.dma(wires, address);
                self.show_strobe(wires);
                wires.bus & 0xe0 | self.pads[usize::from(address & 1)].read()
            }
            _ => {
                if address >= 0x4020
                    && let Some(data) = self.board.read(wires, address)
                {
                    return data;
                }
                // Nothing answers, but it is a read, and DMA can halt it.
                self.dma(wires, address);
                wires.bus
            }
        }
    }

    #[inline(never)]
    fn write_io(&mut self, wires: &mut Wires, address: u16, data: u8) {
        match address {
            0x2000..0x4000 => match address & 7 {
                0 => self.write_ppu_ctrl(wires, data),
                1 => self.write_ppu_mask(wires, data),
                2 => self.set_latch(wires, data),
                3 => {
                    self.update(wires, DOT);
                    self.ppu.oam_address = data;
                    self.set_latch(wires, data);
                }
                4 => self.write_oam(wires, data),
                5 => self.write_ppu_scroll(wires, data),
                6 => self.write_ppu_address(wires, data),
                _ => self.write_ppu_data(wires, data),
            },
            0x4009 | 0x400d => {}
            0x4012 | 0x4013 => self.apu.write(wires, address, data),
            0x4000..0x4014 => {
                self.dma(wires, 0);
                self.apu.write(wires, address, data);
            }
            0x4014 => self.write_sprite_dma(wires, data),
            0x4015 => {
                // DMA that halts the processor by the next cycle is done before this counts.
                self.dma(wires, 0);
                let soon = wires.now + CYCLE;
                self.run_first_read(wires, soon, 0);
                let soon = wires.now + CYCLE;
                if self.apu.dmc_at + 2 * CYCLE <= soon {
                    self.run_dmc(wires, soon, 0);
                }
                self.dma(wires, 0);
                self.apu.write_enables(wires, data);
            }
            0x4016 => {
                self.dma(wires, 0);
                self.write_strobe(wires, data & 1 != 0);
            }
            0x4017 => {
                self.dma(wires, 0);
                self.apu.write_frame_counter(wires, data);
            }
            0x4020.. => {
                if let Some(ahead) = self.board.before_write(wires.now, address, data) {
                    self.update(wires, ahead);
                }
                self.board.write(wires, address, data);
            }
            _ => {}
        }
    }

    // The PPU's registers.

    fn registers_listen(&self, wires: &Wires) -> bool {
        wires.now >= self.ppu.listens_at
    }

    fn write_ppu_ctrl(&mut self, wires: &mut Wires, data: u8) {
        self.update(wires, DOT);
        if !self.registers_listen(wires) {
            return;
        }
        let ppu = &mut self.ppu;
        ppu.scroll.latch = ppu.scroll.latch & 0x73ff | u16::from(data & 3) << 10;
        ppu.update_sprite_height(data);
        let was_on = ppu.ctrl & ctrl::NMI != 0;
        ppu.ctrl = data;
        let on = data & ctrl::NMI != 0 && ppu.status & status::VBLANK != 0;
        let at = wires.now + DOT;
        if on && !was_on && at < VBLANK_END {
            wires.nmi(at);
        }
        self.set_latch(wires, data);
    }

    /// One write counts at two times: grey and the tint change colours that were already chosen,
    /// while what is shown changes earlier stages, and is seen later.
    fn write_ppu_mask(&mut self, wires: &mut Wires, data: u8) {
        self.dma(wires, 0);
        let at = wires.now;
        if at > self.ppu.position() + DOT {
            self.ppu.run_to(wires, &mut self.board, at - DOT);
        }
        let listens = self.registers_listen(wires);
        if listens && (self.ppu.mask ^ data) & (mask::EMPHASIS | mask::GREY) != 0 {
            self.ppu.update_colors(data);
        }
        self.ppu.run_to(wires, &mut self.board, at + 3 * DOT);
        if !listens {
            return;
        }
        let shown = mask::RENDERING | mask::BACKGROUND_LEFT | mask::SPRITES_LEFT;
        if (self.ppu.mask ^ data) & shown != 0 {
            self.ppu.update_shown(data);
            if self.ppu.mask & mask::RENDERING != 0 && data & mask::RENDERING == 0 {
                self.scroll_changed(wires);
                self.ppu.stop_drawing();
            }
        }
        self.ppu.mask = data;
        self.set_latch(wires, data);
    }

    /// Vertical blanking is as it was when the read began. A sprite flag that is set during the
    /// read is not seen, and one that is cleared is.
    fn read_ppu_status(&mut self, wires: &mut Wires, address: u16) -> u8 {
        self.update_for(wires, DOT, address);
        let begin = self.ppu.status as u8;
        // This also prevents it when it was to begin at the next dot.
        self.ppu.status &= !(status::VBLANK | status::VBLANK_NEXT);
        self.ppu.scroll.second = false;
        self.update(wires, 2 * DOT);
        let sprites = (status::OVERFLOW | status::SPRITE_0) as u8;
        let flags = begin & (!sprites | self.ppu.status as u8);
        self.latch = self.latch & 0x1f | flags;
        self.keep_latch(wires, 0xe0);
        let mut kept = 0xe0;
        for (i, at) in self.latched_at[..5].iter().enumerate() {
            kept |= u8::from(wires.total() - at < DECAY) << i;
        }
        self.latch & kept
    }

    fn write_oam(&mut self, wires: &mut Wires, data: u8) {
        self.update(wires, DOT);
        self.set_latch(wires, data);
        if self.ppu.is_drawing() {
            // Nothing is written, but the address moves to the next sprite.
            self.ppu.oam_address = self.ppu.oam_address.wrapping_add(4) & 0xfc;
        } else {
            self.store_oam(data);
        }
    }

    /// Three bits of a sprite's attributes do not exist.
    fn store_oam(&mut self, data: u8) {
        let at = self.ppu.oam_address;
        self.ppu.oam[usize::from(at)] = if at & 3 == 2 { data & 0xe3 } else { data };
        self.ppu.oam_address = at.wrapping_add(1);
    }

    fn read_oam(&mut self, wires: &mut Wires) -> u8 {
        let lines = wires.now.wrapping_sub(wires.frame - 241 * LINE * DOT);
        let data = if self.ppu.mask & mask::RENDERING == 0 || lines >= 240 * LINE * DOT {
            self.ppu.oam[usize::from(self.ppu.oam_address)]
        } else {
            self.dma(wires, 0);
            let at = wires.now + DOT;
            let dot = self.ppu.dot_at(at);
            // Catching up can end in another line. This dot is of the one it began in.
            self.ppu.run_to(wires, &mut self.board, at);
            match dot.wrapping_sub(257) {
                // Four bytes for each sprite, of which the last is there for five dots.
                fetch @ 0..64 => {
                    let byte = (fetch >> 3) * 4 + (fetch & 7).min(3);
                    self.ppu.second_oam[byte as usize & 0x1f]
                }
                _ => self.ppu.oam_data,
            }
        };
        self.set_latch(wires, data);
        data
    }

    fn write_ppu_scroll(&mut self, wires: &mut Wires, data: u8) {
        self.update(wires, DOT);
        if !self.registers_listen(wires) {
            return;
        }
        self.set_latch(wires, data);
        let scroll = &mut self.ppu.scroll;
        let wide = u16::from(data);
        if scroll.second {
            scroll.latch = scroll.latch & 0x0c1f | (wide << 2 | wide << 12) & 0x73e0;
        } else {
            scroll.latch = scroll.latch & 0x7fe0 | wide >> 3;
            scroll.fine_x = data & 7;
        }
        scroll.second = !scroll.second;
    }

    fn write_ppu_address(&mut self, wires: &mut Wires, data: u8) {
        self.update(wires, DOT);
        if !self.registers_listen(wires) {
            return;
        }
        self.set_latch(wires, data);
        let scroll = &mut self.ppu.scroll;
        let second = scroll.second;
        scroll.second = !second;
        if second {
            scroll.latch = scroll.latch & 0x7f00 | u16::from(data);
            // The new address is in use three dots later.
            self.update(wires, 3 * DOT);
            self.ppu.scroll.address = self.ppu.scroll.latch;
            self.scroll_changed(wires);
        } else {
            scroll.latch = scroll.latch & 0x00ff | u16::from(data & 0x3f) << 8;
        }
    }

    fn scroll_changed(&mut self, wires: &mut Wires) {
        let (address, at) = (self.ppu.scroll.address & 0x3fff, wires.now);
        self.board.address_changed(wires, address, at);
    }

    /// Moves on after `$2007` is used. While the PPU draws, that moves both ways at once.
    fn next_ppu_address(&mut self) {
        if self.ppu.is_drawing() {
            self.ppu.scroll.next_x();
            self.ppu.scroll.next_y();
        } else {
            let step = if self.ppu.ctrl & ctrl::DOWN != 0 { 32 } else { 1 };
            self.ppu.scroll.address = (self.ppu.scroll.address + step) & 0x7fff;
        }
    }

    fn open_ppu_address(&mut self, wires: &mut Wires) {
        let address = self.ppu.scroll.address & 0x3fff;
        self.ppu.open(wires, &mut self.board, address);
    }

    fn read_ppu_memory(&mut self, address: u16) -> u8 {
        if address >= 0x2000 { self.board.name(address) } else { self.board.pattern(address) }
    }

    fn write_ppu_data(&mut self, wires: &mut Wires, data: u8) {
        self.update(wires, 4 * DOT);
        let address = self.ppu.scroll.address & 0x3fff;
        self.next_ppu_address();
        if self.ppu.is_drawing() {
            return;
        }
        self.open_ppu_address(wires);
        self.set_latch(wires, data);
        match address {
            0x3f00.. => self.ppu.write_palette(address, data),
            0x2000.. => self.board.write_name(address, data),
            _ => self.board.write_pattern(address, data),
        }
    }

    fn read_ppu_data(&mut self, wires: &mut Wires, address: u16) -> u8 {
        let before = self.latch;
        self.update_for(wires, DOT, address);
        // A read right after another gets what that one left.
        let again = wires.total() - self.data_read_at <= u64::from(CYCLE);
        self.data_read_at = wires.total();
        let address = self.ppu.scroll.address & 0x3fff;
        let drawing = self.ppu.is_drawing();
        if !drawing {
            self.next_ppu_address();
            self.open_ppu_address(wires);
        }
        if address >= 0x3f00 {
            let grey = if self.ppu.mask & mask::GREY != 0 { 0x30 } else { 0x3f };
            let high = if again { before } else { self.latch };
            self.latch = high & 0xc0 | self.ppu.palette[usize::from(address & 0x1f)] & grey;
            self.keep_latch(wires, 0x3f);
        } else {
            self.latch = if again { before } else { self.read_buffer };
            self.keep_latch(wires, 0xff);
        }
        let result = self.latch;
        if !drawing {
            self.read_buffer = self.read_ppu_memory(address);
            return result;
        }
        // While the PPU draws, the buffer is filled some dots later, from the address that the
        // fetch has out. If the fetch is putting one out just then, the latch gets what was on
        // the data bus instead.
        self.update(wires, 7 * DOT);
        if self.ppu.dot() & 1 != 0 {
            self.ppu.bus.latch = self.ppu.bus.data;
        }
        self.read_buffer = self.read_ppu_memory(self.ppu.bus.seen() & 0x3fff);
        self.ppu.bus.data = self.read_buffer;
        self.next_ppu_address();
        result
    }

    // Controllers.

    /// The controllers look when a get cycle ends, so a strobe of one cycle can be missed.
    fn show_strobe(&mut self, wires: &Wires) {
        if self.strobe_on
            && !self.strobe_seen
            && (!self.apu.is_put_cycle(self.strobe_at) || wires.now > self.strobe_at + CYCLE)
        {
            self.strobe_seen = true;
            self.pads.iter_mut().for_each(|pad| pad.strobe(true));
        }
    }

    fn write_strobe(&mut self, wires: &Wires, on: bool) {
        if on && !self.strobe_on {
            self.strobe_on = true;
            self.strobe_seen = false;
            self.strobe_at = wires.now;
        }
        self.show_strobe(wires);
        if !on {
            self.strobe_on = false;
            if std::mem::take(&mut self.strobe_seen) {
                self.pads.iter_mut().for_each(|pad| pad.strobe(false));
            }
        }
    }

    // DMA.

    fn write_sprite_dma(&mut self, wires: &mut Wires, page: u8) {
        // Of two writes in a row, only the second counts.
        if wires.is_write_cycle(wires.now + CYCLE) {
            return;
        }
        self.update(wires, DOT);
        wires.halt_for_dma();
        wires.steal(CYCLE);
        let hidden = self.ppu.mask & mask::RENDERING == 0 || wires.now <= VBLANK_END - 512 * CYCLE;
        let simple =
            self.ppu.oam_address == 0 && page < 0x20 && !wires.apu_registers_answer() && hidden;
        // Reads are in get cycles.
        if !self.apu.is_put_cycle(wires.now) {
            wires.steal(CYCLE);
        }
        let first = u16::from(page) << 8;
        for i in 0..=255u8 {
            self.sprite_dma = Some(i);
            let source = first | u16::from(i);
            if simple {
                wires.steal(CYCLE);
                self.dma(wires, 0);
                let data = wires.ram[usize::from(source & 0x7ff)];
                self.ppu.oam[usize::from(i)] = if i & 3 == 2 { data & 0xe3 } else { data };
                wires.steal(CYCLE);
                self.dma(wires, 0);
                continue;
            }
            let data = self.read_for_sprite_dma(wires, source);
            wires.bus = data;
            self.set_latch(wires, data);
            wires.steal(CYCLE);
            self.dma(wires, 0);
            self.update(wires, DOT);
            wires.steal(CYCLE);
            self.dma(wires, 0);
            if self.ppu.is_drawing() {
                self.latch = 0xff;
                let at = self.ppu.oam_address;
                self.ppu.oam[usize::from(at)] = 0xff;
                self.ppu.oam_address = at.wrapping_add(1);
            } else {
                if self.ppu.oam_address & 3 == 2 {
                    self.latch &= 0xe3;
                }
                self.store_oam(self.latch);
            }
        }
        self.sprite_dma = None;
        if simple {
            let last = self.ppu.oam[255];
            wires.bus = last;
            self.set_latch(wires, last);
        }
    }

    /// The APU's registers have only the low five bits of the address, and answer DMA while the
    /// processor's own address is theirs. Other memory wins over them, except for `$4015`.
    fn read_for_sprite_dma(&mut self, wires: &mut Wires, source: u16) -> u8 {
        let register = 0x4000 | source & 0x1f;
        if !wires.apu_registers_answer() {
            if source & 0xffe0 == 0x4000 { wires.bus } else { self.read(wires, source) }
        } else if source & 0xe000 == 0x4000 {
            self.read(wires, register)
        } else {
            let data = self.read(wires, source);
            wires.bus = data;
            wires.internal_bus = data;
            let driven = self.read(wires, register);
            if register == 0x4015 { driven } else { data }
        }
    }

    /// Plays the bits that are due, with the reads they need.
    #[cold]
    fn run_dmc(&mut self, wires: &mut Wires, to: Clock, address: u16) {
        loop {
            if let Some(at) = self.apu.play_bit() {
                self.read_sample(wires, at, address, 0);
            }
            if self.apu.dmc_at + 2 * CYCLE > to {
                break;
            }
        }
    }

    #[inline(always)]
    fn run_first_read(&mut self, wires: &mut Wires, to: Clock, address: u16) {
        if self.apu.dmc.load_at != 0 {
            self.run_pending_read(wires, to, address);
        }
    }

    #[cold]
    fn run_pending_read(&mut self, wires: &mut Wires, to: Clock, address: u16) {
        let halt = self.apu.dmc.load_at + 2 * CYCLE;
        if halt > to {
            return;
        }
        if self.sprite_dma.is_none() {
            // It waits while the processor writes. If that is now, the write comes first.
            let mut start = halt;
            for _ in 0..3 {
                if start > wires.now || !wires.is_write_cycle(start) {
                    break;
                }
                start += CYCLE;
            }
            if start > wires.now {
                wires.wake_at(start);
                return;
            }
        }
        // A bit that is due before the byte is read does not find it.
        if self.apu.dmc_at < halt + 2 * CYCLE {
            self.run_dmc(wires, to, 0);
        }
        let load_at = std::mem::take(&mut self.apu.dmc.load_at);
        if self.apu.dmc.byte.is_none() && self.apu.dmc.left != 0 {
            self.read_sample(wires, load_at, address, 1);
            self.apu.first_byte_read(wires, load_at);
        }
    }

    /// Halts the processor and reads a byte of the sample. `address` is what the processor is
    /// reading, or zero. `parity` is 1 when the halt was planned for a get cycle.
    fn read_sample(&mut self, wires: &mut Wires, at: Clock, address: u16, parity: u32) {
        let halt = at + 2 * CYCLE;
        // It waits while the processor writes, and until the channel is on. Each cycle it waits
        // moves the halt to the other kind of cycle.
        let mut delay = 0;
        let enabled_at = std::mem::take(&mut self.apu.dmc.enabled_at);
        if halt < enabled_at && enabled_at - halt <= 3 * CYCLE {
            while delay < 3 && halt + delay * CYCLE < enabled_at {
                delay += 1;
            }
        }
        if self.sprite_dma.is_none() {
            while delay < 3 && wires.is_write_cycle(halt + delay * CYCLE) {
                delay += 1;
            }
        }
        let cycles = match self.sprite_dma {
            Some(255) => 3,
            Some(254) => 1,
            Some(_) => 2,
            None if (parity + delay) & 1 != 0 => 3,
            None => 4,
        };
        // A processor that is halted at a read repeats it. Controllers see that as one read.
        let halted = address != 0 && wires.now == halt && !wires.is_write_cycle(halt);
        if halted {
            let repeats = if address & 0xfffe == 0x4016 { 1 } else { cycles - 1 };
            for _ in 0..repeats {
                self.read_onto_buses(wires, address);
            }
        }
        wires.steal(cycles * CYCLE);
        let source = self.apu.dmc.address;
        let byte = self.read(wires, source);
        if halted {
            wires.bus = byte;
            // The low bits of the DMA's address also choose one of the APU's registers.
            let register = 0x4000 | source & 0x1f;
            if address & 0xffe0 == 0x4000 && (0x4015..=0x4017).contains(&register) {
                self.read_onto_buses(wires, register);
            }
        }
        self.apu.take_byte(wires, byte, halt + (cycles - 1) * CYCLE);
    }

    /// Brings everything to the end of the frame, and counts from the next one.
    fn end_frame(&mut self, wires: &mut Wires) {
        self.ppu.end_frame(wires, &mut self.board);
        let frame = wires.frame;
        while self.apu.dmc_at < frame {
            let to = self.apu.dmc_at + 2 * CYCLE;
            self.run_dmc(wires, to, 0);
        }
        let load_at = self.apu.dmc.load_at;
        if load_at != 0 && load_at < frame {
            self.run_first_read(wires, load_at + 2 * CYCLE, 0);
        }
        self.apu.run_to(wires.now);
        self.apu.end_frame(frame);
        self.board.end_frame(frame);
        self.strobe_at = self.strobe_at.saturating_sub(frame);
    }
}

/// The console with a cartridge in it.
#[derive(Clone, Debug)]
pub struct Console<B> {
    /// The processor.
    pub cpu: Cpu,
    /// Everything else.
    pub machine: Machine<B>,
}

impl Console<Nrom> {
    /// Turns the console on with a game. `ram_fill` is what its memory has at first.
    pub fn load(file: &[u8], ram_fill: u8) -> Result<Self, LoadError> {
        let cartridge = Cartridge::read(file)?;
        match cartridge.mapper {
            0 => Ok(Self::new(Nrom::new(&cartridge)?, ram_fill)),
            n => Err(LoadError::Mapper(n)),
        }
    }
}

impl<B: Board> Console<B> {
    /// Turns the console on with this board.
    pub fn new(board: B, ram_fill: u8) -> Self {
        let mut machine = Machine::new(board);
        let mut cpu = Cpu::new(Box::new([ram_fill; 0x800]), ppu::FRAME);
        cpu.boot(&mut machine, 0);
        Self { cpu, machine }
    }

    /// Runs one frame with these buttons held: A, B, select, start, up, down, left and right,
    /// from bit 0. Opposite directions at once are let go, as no controller can press them.
    pub fn run_frame(&mut self, buttons: [u8; 2]) {
        for (pad, mut held) in self.machine.pads.iter_mut().zip(buttons) {
            for both in [0x30, 0xc0] {
                if held & both == both {
                    held &= !both;
                }
            }
            pad.buttons = held;
        }
        self.machine.apu.sound.begin_frame();
        self.machine.ppu.begin_frame(&mut self.cpu.wires);
        self.cpu.run_frame(&mut self.machine);
        self.machine.end_frame(&mut self.cpu.wires);
        self.cpu.end_frame();
        debug_assert!(self.machine.ppu.is_done() && self.cpu.wires.now != NEVER);
    }

    /// The picture: a colour (6 bits) and the tint (3 bits above it) for each dot.
    pub fn picture(&self) -> &[u16; WIDTH * HEIGHT] {
        &self.machine.ppu.picture
    }

    /// The last frame's sound: one channel, at [`crate::sound::RATE`].
    pub fn sound(&self) -> &[i16] {
        self.machine.apu.sound.samples()
    }

    /// The console's 2 KiB of memory.
    pub fn ram(&self) -> &[u8; 0x800] {
        &self.cpu.wires.ram
    }
}

/// A console with any cartridge in it. Each kind of board has code of its own behind this, so it
/// costs one indirect call a frame.
pub trait Nes: Send {
    /// See [`Console::run_frame`].
    fn run_frame(&mut self, buttons: [u8; 2]);
    /// See [`Console::picture`].
    fn picture(&self) -> &[u16; WIDTH * HEIGHT];
    /// See [`Console::sound`].
    fn sound(&self) -> &[i16];
    /// See [`Console::ram`].
    fn ram(&self) -> &[u8; 0x800];
    /// The memory that the cartridge's battery keeps, if it has one.
    fn battery(&self) -> Option<&[u8]>;
    /// Puts back what the battery kept. It changes nothing when the size is not the same, and
    /// says whether it was.
    fn load_battery(&mut self, kept: &[u8]) -> bool;
    /// This console as it is now.
    fn copy(&self) -> Box<dyn Nes>;
}

impl<B: Board> Nes for Console<B> {
    fn run_frame(&mut self, buttons: [u8; 2]) {
        Console::run_frame(self, buttons);
    }
    fn picture(&self) -> &[u16; WIDTH * HEIGHT] {
        Console::picture(self)
    }
    fn sound(&self) -> &[i16] {
        Console::sound(self)
    }
    fn ram(&self) -> &[u8; 0x800] {
        Console::ram(self)
    }
    fn battery(&self) -> Option<&[u8]> {
        self.machine.board.battery()
    }
    fn load_battery(&mut self, kept: &[u8]) -> bool {
        match self.machine.board.battery_mut() {
            Some(memory) if memory.len() == kept.len() => {
                memory.copy_from_slice(kept);
                true
            }
            _ => false,
        }
    }
    fn copy(&self) -> Box<dyn Nes> {
        Box::new(self.clone())
    }
}

/// Turns the console on with a game. `ram_fill` is what its memory has at first.
pub fn load(file: &[u8], ram_fill: u8) -> Result<Box<dyn Nes>, LoadError> {
    fn on<B: Board>(board: B, ram_fill: u8) -> Box<dyn Nes> {
        Box::new(Console::new(board, ram_fill))
    }
    let c = Cartridge::read(file)?;
    Ok(match (c.mapper, c.submapper) {
        (0, _) => on(Nrom::new(&c)?, ram_fill),
        (1, _) => on(Banked::new(&c, Mmc1::NEW)?, ram_fill),
        (2, _) => on(Banked::new(&c, Uxrom)?, ram_fill),
        (3, _) => on(Banked::new(&c, Cnrom)?, ram_fill),
        (4, 1) => return Err(LoadError::Chip("MMC6")),
        (4, 3) => return Err(LoadError::Chip("MC-ACC")),
        (4, _) => on(Banked::new(&c, Mmc3::NEW)?, ram_fill),
        (7, _) => on(Banked::new(&c, Axrom)?, ram_fill),
        (n, _) => return Err(LoadError::Mapper(n)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game of 32 KiB that starts at `$8000`, and whose NMI is at `$9000`.
    fn console(program: &[u8]) -> Console<Nrom> {
        let mut file = b"NES\x1a\x02\x01\0\0\0\0\0\0\0\0\0\0".to_vec();
        file.resize(16 + 0x8000 + 0x2000, 0xea);
        file[16..16 + program.len()].copy_from_slice(program);
        file[16 + 0x1000] = 0x40;
        file[16 + 0x7ffa..16 + 0x8000].copy_from_slice(&[0, 0x90, 0, 0x80, 0, 0x90]);
        Console::load(&file, 0).unwrap()
    }

    #[test]
    fn a_program_writes_memory_that_is_there_four_times() {
        // LDA #$5A, STA $1803, and then it stays where it is.
        let mut c = console(&[0xa9, 0x5a, 0x8d, 0x03, 0x18, 0x4c, 0x05, 0x80]);
        c.run_frame([0; 2]);
        assert_eq!(c.ram()[3], 0x5a);
    }

    #[test]
    fn the_buttons_are_read_in_order_and_then_come_ones() {
        // Strobes, and then reads $4016 ten times into $00-$09.
        let mut program = vec![0xa9, 1, 0x8d, 0x16, 0x40, 0xa9, 0, 0x8d, 0x16, 0x40, 0xa2, 0];
        program.extend([0xad, 0x16, 0x40, 0x29, 1, 0x95, 0, 0xe8, 0xe0, 10, 0xd0, 0xf4]);
        program.extend([0x4c, 0x18, 0x80]);
        let mut c = console(&program);
        c.run_frame([0b1001_0101, 0]);
        assert_eq!(c.ram()[..10], [1, 0, 1, 0, 1, 0, 0, 1, 1, 1]);
    }

    #[test]
    fn sprite_dma_copies_a_page_and_takes_over_five_hundred_cycles() {
        let mut c = console(&[]);
        for (i, byte) in c.cpu.wires.ram[0x200..0x300].iter_mut().enumerate() {
            *byte = i as u8;
        }
        let before = c.cpu.wires.now;
        c.machine.write(&mut c.cpu.wires, 0x4014, 2);
        let cycles = (c.cpu.wires.now - before) / CYCLE;
        assert!((513..=514).contains(&cycles), "{cycles}");
        let oam = &c.machine.ppu.oam;
        assert_eq!((oam[1], oam[2], oam[6], oam[0xff]), (1, 2, 2, 0xff));
    }

    #[test]
    fn the_same_game_and_input_give_the_same_console() {
        let program = [0xee, 0x00, 0x03, 0xad, 0x02, 0x20, 0x8d, 0x01, 0x20, 0x4c, 0x00, 0x80];
        let (mut a, mut b) = (console(&program), console(&program));
        for frame in 0..20 {
            a.run_frame([frame, 0]);
            b.run_frame([frame, 0]);
        }
        assert_eq!(a.cpu.registers(), b.cpu.registers());
        assert!(a.ram() == b.ram() && a.picture() == b.picture());
    }

    #[test]
    fn a_game_with_another_board_is_an_error_that_names_it() {
        let mut file = b"NES\x1a\x01\x01\x40\0\0\0\0\0\0\0\0\0".to_vec();
        file.resize(16 + 0x4000 + 0x2000, 0);
        assert_eq!(Console::load(&file, 0).err(), Some(LoadError::Mapper(4)));
    }

    #[test]
    fn reading_the_status_a_dot_before_vertical_blanking_prevents_it() {
        for (marked, stays) in [(status::VBLANK_NEXT, false), (status::VBLANK, false)] {
            let mut c = console(&[]);
            c.machine.ppu.begin_frame(&mut c.cpu.wires);
            c.machine.ppu.status = marked;
            c.machine.read(&mut c.cpu.wires, 0x2002);
            let left = c.machine.ppu.status & (status::VBLANK | status::VBLANK_NEXT);
            assert_eq!(left != 0, stays, "{marked:x}");
        }
    }
}
