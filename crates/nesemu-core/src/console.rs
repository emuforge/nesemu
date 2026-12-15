//! The whole console: what the processor reaches by address, DMA, and frames.
//!
//! Ported from Nestopia (`ATTRIBUTION.md`): the PPU's registers and sprite DMA from `NstPpu.cpp`,
//! sample DMA from `NstApu.cpp`, the strobe from `NstMachine.cpp`, and reads of nothing from
//! `NstBoard.cpp`.

use forge_state::{StateIo, Stateful};

use crate::{
    apu::Apu,
    board::{Board, Cartridge, LoadError, Nrom, READS_ACT},
    boards::bandai::{Fcg, Karaoke, OekaKids},
    boards::banks::{G101, Namco340, Sunsoft4, Tc0190, Vrc1, Vrc7, X1005, X1017},
    boards::camerica::{Camerica, GoldenFive},
    boards::china::{Fs305, G0151, Latched},
    boards::counters::{Fme7, H3001, Ss88006, Sunsoft3},
    boards::few::{self, Few, Yc0309},
    boards::konami::{Vrc3, Vrc24},
    boards::korea::{Daou, Googoo, Igo},
    boards::latches::Latch,
    boards::mmc3_like::Mmc3Like,
    boards::mmc5::Mmc5,
    boards::multicarts::{Action52, D1012, Multicart, SuperHik},
    boards::n163::N163,
    boards::nanjing::{Cy2000, Fc001},
    boards::ntdec::{Asder, Tc112},
    boards::sachen::{Checked, Sachen, Tca01},
    boards::shared::Shared,
    boards::tengen::Rambo1,
    boards::vrc5::Vrc5,
    boards::vrc6::Vrc6,
    boards::{
        Axrom, Banked, Bnrom, Cnrom, Cprom, Dxrom, Gxrom, Mapper, Mmc1, Mmc2, Mmc3, NromWork, Uxrom,
    },
    cpu::{Bus, Clock, Cpu, NEVER, Wires},
    fds::{self, Fds},
    input::{Controllers, Input, Pad, Ports},
    ppu::{self, HEIGHT, LINE, Ppu, WIDTH, ctrl, mask, status},
    region::Region,
};

/// How many cycles the PPU's own data bus keeps a bit for: about 20 frames. It differs between chips.
const DECAY: u64 = 600_000;
/// How many dots before `$2002` can change the PPU catches up again when it is read. DMA takes up
/// to 4 cycles twice while it is.
const STILL_DOTS: Clock = 40;

/// When `$2007` is read again within this many master clocks, the second read gets what the first
/// one left. It is a cycle of an NTSC console, and shorter than one on PAL and Dendy, so there it
/// never happens. That is the base's choice, and what those consoles do is not known.
const READ_AGAIN: u64 = 12;

/// Sprite DMA: no transfer, or the byte that it is at.
type SpriteDma = Option<u8>;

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
    ports: Ports,
    strobe_on: bool,
    /// Whether the controllers have seen it.
    strobe_seen: bool,
    strobe_at: Clock,
    sprite_dma: SpriteDma,
    /// See [`Nes::set_headless`]. It is not saved.
    headless: bool,
    region: Region,
}

impl<B: Board> Bus for Machine<B> {
    const CYCLE: Clock = B::CYCLE;
    const PLAIN: bool = B::PLAIN;

    #[inline(always)]
    fn program_ahead(&self, address: u16) -> Option<&[u8; 4]> {
        if address >= 0x8000 { self.board.program_ahead(address) } else { None }
    }

    #[inline(always)]
    fn read(&mut self, wires: &mut Wires, address: u16) -> u8 {
        match address {
            0..0x2000 => wires.ram[usize::from(address & 0x7ff)],
            0x8000.. => {
                if !B::PLAIN
                    && address >= READS_ACT
                    && let Some(dots) = self.board.before_read(address)
                {
                    self.update(wires, dots * self.region.dot());
                }
                #[cfg(feature = "firmware")]
                if address >= 0xe000 && address != wires.pc {
                    self.board.note_data_read(address);
                }
                self.board.program(address)
            }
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
        if B::COUNTS && (!B::TIMED || self.board.interrupts_from(self.region.cycle()) <= wires.now)
        {
            self.count_cycles(wires);
        }
        // The PPU comes first, as in the base. The cycles that DMA takes below are for the next
        // instruction to see: an interrupt in them is not one that this instruction has seen.
        let mut quiet = NEVER;
        if B::LINES {
            // At the frame's end, the PPU's NMI can come before the last instructions end, and
            // the frame can be a dot shorter. As with each instruction's end, they see both.
            let last = wires.frame.saturating_sub(16 * self.region.dot());
            quiet = self.ppu.quiet_until(self.board.rises_left()).min(last);
            if quiet <= wires.now {
                self.ppu.run_to(wires, &mut self.board, wires.now);
                quiet = self.ppu.quiet_until(self.board.rises_left()).min(last);
            }
        } else if B::WATCHES {
            self.ppu.run_to(wires, &mut self.board, wires.now);
        }
        // This is between instructions, so a first read that is due halts the next one's fetch.
        self.run_first_read(wires, wires.now, wires.pc);
        if !self.apu.dmc_is_idle() && self.apu.dmc_at + 2 * self.region.cycle() < wires.now {
            self.run_dmc(wires, wires.now, 0);
        }
        if self.apu.is_irq_due(wires.now) {
            self.apu.raise_irq(wires, wires.now);
        }
        self.apu.run_abort(wires);
        if B::WATCHES && !B::LINES || B::COUNTS && !B::TIMED {
            return wires.now + 1;
        }
        if B::TIMED {
            quiet = quiet.min(self.board.interrupts_from(self.region.cycle()));
        }
        let next = self.apu.next();
        // What halts the very next cycle is left to its read.
        let next = if next <= wires.now { wires.now + self.region.cycle() } else { next };
        // DMA can have taken cycles since.
        next.min(quiet.max(wires.now + 1))
    }

    #[inline(always)]
    fn dma(&mut self, wires: &mut Wires, address: u16) {
        self.run_first_read(wires, wires.now, address);
        if !self.apu.dmc_is_idle() && self.apu.dmc_at + 2 * self.region.cycle() <= wires.now {
            self.run_dmc(wires, wires.now, address);
        }
    }
}

impl<B: Board> Machine<B> {
    fn new(board: B, region: Region) -> Self {
        Self {
            ppu: Ppu::new_in(region),
            apu: Apu::new(region),
            board,
            latch: 0,
            latched_at: [0; 8],
            read_buffer: 0xe8,
            data_read_at: 0,
            pads: [Pad::NEW; 2],
            ports: Ports::new(Controllers::Two),
            strobe_on: false,
            strobe_seen: false,
            strobe_at: 0,
            sprite_dma: None,
            headless: false,
            region,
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

    /// Lets the board count until now, with what it has to know of the PPU.
    fn count_cycles(&mut self, wires: &mut Wires) {
        if B::SEES_PPU {
            if self.board.needs_ppu(wires.now) {
                self.update(wires, 0);
            }
            self.board.see_ppu(self.ppu.view());
        }
        self.board.count_cycles(wires);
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
        // What reads `$2002` says itself whether that can be part of a wait.
        if address & 0xe007 != 0x2002 {
            wires.stir();
        }
        let data = self.read_device(wires, address);
        if address & 0xe007 == 0x2007 {
            self.ppu_changed(wires);
        }
        if B::LINES && address & 0xe007 == 0x2007 {
            self.lines_changed(wires);
        }
        data
    }

    /// What the rises of the PPU's address line 12 depend on may have changed, so when the board
    /// can interrupt has to be found again.
    fn lines_changed(&mut self, wires: &mut Wires) {
        wires.wake_at(wires.now);
    }

    /// What was found ahead of the PPU is not right any more.
    fn ppu_changed(&mut self, wires: &Wires) {
        self.ppu.still_until = 0;
        if self.ppu.is_drawing() {
            self.ppu.careful_until = wires.now + 2 * LINE * self.region.dot();
        }
    }

    #[inline(always)]
    fn read_device(&mut self, wires: &mut Wires, address: u16) -> u8 {
        match address {
            0x3000 => {
                self.update(wires, self.region.dot());
                self.latch
            }
            0x2000..0x4000 => match address & 7 {
                2 => self.read_ppu_status(wires, address),
                4 => self.read_oam(wires),
                7 => self.read_ppu_data(wires, address),
                _ if wires.total() - self.latched_at[0]
                    > DECAY * u64::from(self.region.cycle()) =>
                {
                    0
                }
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
                let sent = self.read_port(wires, usize::from(address & 1));
                wires.bus & 0xe0 | sent
            }
            _ => {
                if B::SEES_PPU && (0x5000..0x6000).contains(&address) {
                    self.count_cycles(wires);
                }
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
        self.write_device(wires, address, data);
        if matches!(address, 0x2000..0x4000 | 0x4014) {
            self.ppu_changed(wires);
        }
        if B::TIMED && address >= 0x4020 {
            wires.wake_at(wires.now);
        }
        if B::LINES {
            match address {
                0x2000..0x4000 | 0x4014 => self.lines_changed(wires),
                // Its own registers do not change what the PPU fetches.
                0x8000.. => wires.wake_at(wires.now),
                _ => {}
            }
        }
    }

    #[inline(always)]
    fn write_device(&mut self, wires: &mut Wires, address: u16, data: u8) {
        match address {
            0x2000..0x4000 => match address & 7 {
                0 => self.write_ppu_ctrl(wires, data),
                1 => self.write_ppu_mask(wires, data),
                2 => self.set_latch(wires, data),
                3 => {
                    self.update(wires, self.region.dot());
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
                let soon = wires.now + self.region.cycle();
                self.run_first_read(wires, soon, 0);
                let soon = wires.now + self.region.cycle();
                if self.apu.dmc_is_idle() {
                    self.apu.catch_up_idle_dmc_le(soon);
                } else if self.apu.dmc_at + 2 * self.region.cycle() <= soon {
                    self.run_dmc(wires, soon, 0);
                }
                self.dma(wires, 0);
                self.apu.write_enables(wires, data);
            }
            0x4016 => {
                self.dma(wires, 0);
                self.write_strobe(wires, data & 1 != 0);
                self.ports.scan(data);
            }
            0x4017 => {
                self.dma(wires, 0);
                self.apu.write_frame_counter(wires, data);
            }
            0x4020.. => {
                if let Some(dots) = self.board.before_write(wires.now, address, data) {
                    self.update(wires, dots * self.region.dot());
                }
                if B::SEES_PPU && address < 0x6000 {
                    self.count_cycles(wires);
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
        self.update(wires, self.region.dot());
        if !self.registers_listen(wires) {
            return;
        }
        let ppu = &mut self.ppu;
        ppu.scroll.latch = ppu.scroll.latch & 0x73ff | u16::from(data & 3) << 10;
        ppu.update_sprite_height(data);
        let was_on = ppu.ctrl & ctrl::NMI != 0;
        ppu.ctrl = data;
        let on = data & ctrl::NMI != 0 && ppu.status & status::VBLANK != 0;
        let at = wires.now + self.region.dot();
        if on && !was_on && at < self.region.vblank_end() {
            wires.nmi(at);
        }
        self.set_latch(wires, data);
    }

    /// One write counts at two times: grey and the tint change colours that were already chosen,
    /// while what is shown changes earlier stages, and is seen later.
    fn write_ppu_mask(&mut self, wires: &mut Wires, data: u8) {
        if B::SEES_PPU {
            self.count_cycles(wires);
            self.board.mask_written(data & mask::RENDERING != 0);
        }
        self.dma(wires, 0);
        let at = wires.now;
        if at > self.ppu.position() + self.region.dot() {
            self.ppu.run_to(wires, &mut self.board, at - self.region.dot());
        }
        let listens = self.registers_listen(wires);
        if listens && (self.ppu.mask ^ data) & (mask::EMPHASIS | mask::GREY) != 0 {
            self.ppu.update_colors(data);
        }
        self.ppu.run_to(wires, &mut self.board, at + 3 * self.region.dot());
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

    /// Whether `$2002` stays as it is for some time, so that the PPU does not have to catch up.
    /// DMA can take cycles while it is read, so this has to be for longer than that.
    #[inline(always)]
    fn status_is_still(&mut self, wires: &Wires) -> bool {
        if B::SEES_PPU || B::WATCHES && !B::LINES {
            return false;
        }
        let soon = wires.now + STILL_DOTS * self.region.dot();
        if soon >= self.ppu.still_until {
            self.ppu.still_until = self.ppu.find_still(wires.frame);
        }
        soon < self.ppu.still_until
    }

    /// Vertical blanking is as it was when the read began. A sprite flag that is set during the
    /// read is not seen, and one that is cleared is.
    fn read_ppu_status(&mut self, wires: &mut Wires, address: u16) -> u8 {
        self.dma(wires, address);
        let still = self.status_is_still(wires);
        if !still {
            self.ppu.run_to(wires, &mut self.board, wires.now + self.region.dot());
        }
        let begin = self.ppu.status as u8;
        let before = (self.latch, self.ppu.scroll.second, self.ppu.status);
        // This also prevents it when it was to begin at the next dot.
        self.ppu.status &= !(status::VBLANK | status::VBLANK_NEXT);
        self.ppu.scroll.second = false;
        self.dma(wires, 0);
        if still {
            self.ppu.owed = wires.now + 2 * self.region.dot();
        } else {
            self.ppu.run_to(wires, &mut self.board, wires.now + 2 * self.region.dot());
        }
        let sprites = (status::OVERFLOW | status::SPRITE_0) as u8;
        let flags = begin & (!sprites | self.ppu.status as u8);
        self.latch = self.latch & 0x1f | flags;
        self.keep_latch(wires, 0xe0);
        let mut kept = 0xe0;
        for (i, at) in self.latched_at[..5].iter().enumerate() {
            kept |= u8::from(wires.total() - at < DECAY * u64::from(self.region.cycle())) << i;
        }
        if still && before == (self.latch, self.ppu.scroll.second, self.ppu.status) {
            self.wait_for_status(wires, kept);
        } else {
            wires.stir();
        }
        self.latch & kept
    }

    /// Reading `$2002` again gives the same until it can change. A program that waits for that can
    /// pass the time at once, until just before.
    fn wait_for_status(&self, wires: &mut Wires, kept: u8) {
        wires.wake_at(self.ppu.still_until - STILL_DOTS * self.region.dot());
        for (i, at) in self.latched_at[..5].iter().enumerate() {
            // This bit of the latch is seen until it fades.
            if self.latch & kept & 1 << i != 0 {
                let left = at + DECAY * u64::from(self.region.cycle()) - wires.total();
                wires.wake_at(wires.now.saturating_add(left as Clock));
            }
        }
    }

    fn write_oam(&mut self, wires: &mut Wires, data: u8) {
        self.update(wires, self.region.dot());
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
        let value = if at & 3 == 2 { data & 0xe3 } else { data };
        if at & 3 == 0 && self.ppu.oam[usize::from(at)] != value {
            self.ppu.oam_changed();
        }
        self.ppu.oam[usize::from(at)] = value;
        self.ppu.oam_address = at.wrapping_add(1);
    }

    fn read_oam(&mut self, wires: &mut Wires) -> u8 {
        let lines = wires.now.wrapping_sub(wires.frame - 241 * LINE * self.region.dot());
        let data =
            if self.ppu.mask & mask::RENDERING == 0 || lines >= 240 * LINE * self.region.dot() {
                self.ppu.oam[usize::from(self.ppu.oam_address)]
            } else {
                // The dot is of the line that the PPU is on, so what `$2002` left out counts here.
                self.ppu.run_to(wires, &mut self.board, self.ppu.owed);
                self.dma(wires, 0);
                let at = wires.now + self.region.dot();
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
        self.update(wires, self.region.dot());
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
        self.update(wires, self.region.dot());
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
            self.update(wires, 3 * self.region.dot());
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
        self.update(wires, 4 * self.region.dot());
        let address = self.ppu.scroll.address & 0x3fff;
        self.next_ppu_address();
        if self.ppu.is_drawing() {
            return;
        }
        self.open_ppu_address(wires);
        self.set_latch(wires, data);
        // The same value again changes nothing.
        if B::KEYED && address < 0x3f00 && self.read_ppu_memory(address) != data {
            let (names, banks) = self.board.places(address, address & 0x1000);
            if address >= 0x2000 {
                self.ppu.name_changed(names[0], address);
            } else {
                self.ppu.pattern_changed(banks[usize::from(address >> 10 & 3)]);
            }
        }
        match address {
            0x3f00.. => self.ppu.write_palette(address, data),
            0x2000.. => self.board.write_name(address, data),
            _ => self.board.write_pattern(address, data),
        }
    }

    fn read_ppu_data(&mut self, wires: &mut Wires, address: u16) -> u8 {
        let before = self.latch;
        self.update_for(wires, self.region.dot(), address);
        // A read right after another gets what that one left.
        let again = wires.total() - self.data_read_at <= READ_AGAIN;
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
        self.update(wires, 7 * self.region.dot());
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
    fn read_port(&mut self, wires: &mut Wires, port: usize) -> u8 {
        match self.ports.kind {
            Controllers::Four => self.ports.read_four(port, &mut self.pads[port]),
            Controllers::FamicomFour => self.ports.read_famicom_four(port, &mut self.pads[port]),
            Controllers::LightGun if port == 1 => {
                if self.ports.input.aim.is_some() {
                    self.update(wires, 0);
                }
                let (line, dot) = (self.ppu.line, self.ppu.dot().min(255));
                let drawn = (0..HEIGHT as i32).contains(&line);
                let drawn = drawn.then(|| line as u32 * WIDTH as u32 + dot);
                self.ports.read_gun(drawn, &self.ppu.picture)
            }
            Controllers::PowerPad if port == 1 => self.ports.read_mat(),
            Controllers::Paddle if port == 1 => self.ports.read_paddle(),
            Controllers::Keyboard if port == 1 => {
                self.pads[port].read() | self.ports.read_keyboard()
            }
            _ => self.pads[port].read(),
        }
    }

    fn strobe(&mut self, on: bool) {
        self.pads.iter_mut().for_each(|pad| pad.strobe(on));
        self.ports.strobe(on);
    }

    fn show_strobe(&mut self, wires: &Wires) {
        if self.strobe_on
            && !self.strobe_seen
            && (!self.apu.is_put_cycle(self.strobe_at)
                || wires.now > self.strobe_at + self.region.cycle())
        {
            self.strobe_seen = true;
            self.strobe(true);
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
                self.strobe(false);
            }
        }
    }

    // DMA.

    fn write_sprite_dma(&mut self, wires: &mut Wires, page: u8) {
        // Of two writes in a row, only the second counts.
        if wires.is_write_cycle(wires.now + self.region.cycle()) {
            return;
        }
        self.update(wires, self.region.dot());
        wires.halt_for_dma();
        wires.steal(self.region.cycle());
        let hidden = self.ppu.mask & mask::RENDERING == 0
            || wires.now <= self.region.vblank_end() - 512 * self.region.cycle();
        let simple =
            self.ppu.oam_address == 0 && page < 0x20 && !wires.apu_registers_answer() && hidden;
        // Reads are in get cycles.
        if !self.apu.is_put_cycle(wires.now) {
            wires.steal(self.region.cycle());
        }
        let first = u16::from(page) << 8;
        for i in 0..=255u8 {
            self.sprite_dma = Some(i);
            let source = first | u16::from(i);
            if simple {
                wires.steal(self.region.cycle());
                self.dma(wires, 0);
                let data = wires.ram[usize::from(source & 0x7ff)];
                self.ppu.oam[usize::from(i)] = if i & 3 == 2 { data & 0xe3 } else { data };
                wires.steal(self.region.cycle());
                self.dma(wires, 0);
                continue;
            }
            let data = self.read_for_sprite_dma(wires, source);
            wires.bus = data;
            self.set_latch(wires, data);
            wires.steal(self.region.cycle());
            self.dma(wires, 0);
            self.update(wires, self.region.dot());
            wires.steal(self.region.cycle());
            self.dma(wires, 0);
            if self.ppu.is_drawing() {
                self.latch = 0xff;
                let at = self.ppu.oam_address;
                if at & 3 == 0 && self.ppu.oam[usize::from(at)] != 0xff {
                    self.ppu.oam_changed();
                }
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
            self.ppu.oam_changed();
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
            if self.apu.dmc_at + 2 * self.region.cycle() > to {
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
        let halt = self.apu.dmc.load_at + 2 * self.region.cycle();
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
                start += self.region.cycle();
            }
            if start > wires.now {
                wires.wake_at(start);
                return;
            }
        }
        // A bit that is due before the byte is read does not find it.
        if self.apu.dmc_at < halt + 2 * self.region.cycle() {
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
        let halt = at + 2 * self.region.cycle();
        // It waits while the processor writes, and until the channel is on. Each cycle it waits
        // moves the halt to the other kind of cycle.
        let mut delay = 0;
        let enabled_at = std::mem::take(&mut self.apu.dmc.enabled_at);
        if halt < enabled_at && enabled_at - halt <= 3 * self.region.cycle() {
            while delay < 3 && halt + delay * self.region.cycle() < enabled_at {
                delay += 1;
            }
        }
        if self.sprite_dma.is_none() {
            while delay < 3 && wires.is_write_cycle(halt + delay * self.region.cycle()) {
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
        wires.steal(cycles * self.region.cycle());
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
        self.apu.take_byte(wires, byte, halt + (cycles - 1) * self.region.cycle());
    }

    /// Brings everything to the end of the frame, and counts from the next one.
    fn end_frame(&mut self, wires: &mut Wires) {
        self.ppu.end_frame(wires, &mut self.board);
        let frame = wires.frame;
        if self.apu.dmc_is_idle() {
            let limit = frame.max(wires.now.saturating_sub(2 * self.region.cycle()));
            self.apu.catch_up_idle_dmc_lt(limit);
        } else {
            while self.apu.dmc_at < frame {
                let to = self.apu.dmc_at + 2 * self.region.cycle();
                self.run_dmc(wires, to, 0);
            }
        }
        let load_at = self.apu.dmc.load_at;
        if load_at != 0 && load_at < frame {
            self.run_first_read(wires, load_at + 2 * self.region.cycle(), 0);
        }
        self.apu.run_to(wires.now);
        self.board.add_sound(wires.now.min(self.apu.sound.limit), self.apu.sound.samples_mut());
        self.apu.end_frame(frame);
        // The DMA above took cycles too, and time starts again from here.
        if B::COUNTS {
            self.count_cycles(wires);
        }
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
        Self::new_in(board, B::REGION, ram_fill)
    }

    /// Turns the console on with this board, in this kind of console.
    pub fn new_in(board: B, region: Region, ram_fill: u8) -> Self {
        Self::new_with_ram(board, region, [ram_fill; 0x800])
    }

    /// Turns the console on with this board, in this kind of console, with explicit initial RAM.
    pub fn new_with_ram(board: B, region: Region, ram: [u8; 0x800]) -> Self {
        let mut machine = Machine::new(board, region);
        let mut cpu = Cpu::new(Box::new(ram), region.frame(), [region.cycle(), region.dot()]);
        cpu.boot(&mut machine, 0);
        Self { cpu, machine }
    }

    /// Presses the reset button, between two frames. The memory stays.
    pub fn reset(&mut self) {
        let Self { cpu, machine: m } = self;
        cpu.reset(m.region.frame());
        let frame_counter = m.apu.reset();
        m.pads = [Pad::NEW; 2];
        m.ports.reset();
        m.ppu.reset();
        m.latched_at = [0; 8];
        m.read_buffer = 0;
        m.data_read_at = 0;
        m.sprite_dma = None;
        m.board.reset();
        cpu.boot(m, frame_counter);
    }

    /// Runs one frame with these buttons held: A, B, select, start, up, down, left and right,
    /// from bit 0. Opposite directions at once are let go, as no controller can press them.
    pub fn run_frame(&mut self, input: impl Into<Input>) {
        let input = input.into();
        let m = &mut self.machine;
        m.pads.iter_mut().chain(&mut m.ports.pads).zip(input.pads).for_each(|(p, b)| p.hold(b));
        m.ports.input = input;
        // A light gun sees the picture.
        m.ppu.headless = m.headless && m.ports.kind != Controllers::LightGun;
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

    /// Saves or loads everything but the cartridge's programs and patterns. Each part has a
    /// version of its own, and an older one is still read.
    fn state(&mut self, io: &mut StateIo) {
        let Self { cpu, machine: m } = self;
        // A state from another kind of console cannot be used. NTSC's frames have lengths of
        // their own. PAL's and Dendy's are the same, so only Dendy's states have this section.
        if m.region == Region::Dendy {
            io.section(DENDY, 1, |_, _| {});
        }
        io.section(*b"CPU ", 1, |io, _| io.io(cpu));
        if m.ppu.extra_scanlines == 0 && !ppu::is_frame(m.region, cpu.wires.frame) {
            io.fail(ANOTHER_KIND);
        }
        io.section(*b"PPU ", 1, |io, _| io.io(&mut m.ppu));
        io.section(*b"APU ", 1, |io, _| io.io(&mut m.apu));
        io.section(*b"MACH", 2, |io, version| {
            io.io(&mut MachineState(m));
            if version >= 2 {
                io.io(&mut m.ports);
            } else {
                // There were only two controllers.
                m.ports.reset();
            }
        });
        let (newest, played) = (m.board.state_version(), m.apu.sound.played());
        io.section(*b"CART", newest, |io, version| {
            m.board.state(io);
            if newest > 1 {
                m.board.added_state(io, version, played);
            }
        });
    }

    /// The last frame's sound: one channel, at [`crate::sound::RATE`].
    pub fn sound(&self) -> &[i16] {
        self.machine.apu.sound.samples()
    }

    /// The console's 2 KiB of memory.
    pub fn ram(&self) -> &[u8; 0x800] {
        &self.cpu.wires.ram
    }

    /// Mutable access to the console's 2 KiB of RAM.
    pub fn ram_mut(&mut self) -> &mut [u8; 0x800] {
        &mut self.cpu.wires.ram
    }

    /// Begins a frame for instruction-by-instruction stepping (`forge-firmware`), returning the
    /// total master clock at which this frame ends.
    #[cfg(feature = "firmware")]
    pub fn begin_step_frame(&mut self, input: impl Into<Input>) -> u64 {
        let input = input.into();
        let m = &mut self.machine;
        m.pads.iter_mut().chain(&mut m.ports.pads).zip(input.pads).for_each(|(p, b)| p.hold(b));
        m.ports.input = input;
        m.ppu.headless = m.headless && m.ports.kind != Controllers::LightGun;
        self.machine.apu.sound.begin_frame();
        self.machine.ppu.begin_frame(&mut self.cpu.wires);
        self.cpu.service(&mut self.machine);
        self.cpu.wires.past + u64::from(self.cpu.wires.frame)
    }

    /// Updates controller input during an active stepped frame (`forge-firmware`).
    #[cfg(feature = "firmware")]
    pub fn set_step_input(&mut self, input: impl Into<Input>) {
        let input = input.into();
        let m = &mut self.machine;
        m.pads.iter_mut().chain(&mut m.ports.pads).zip(input.pads).for_each(|(p, b)| p.hold(b));
        m.ports.input = input;
    }

    /// Runs one instruction or takes a due interrupt (`forge-firmware`).
    #[cfg(feature = "firmware")]
    pub fn step_watched(&mut self) -> bool {
        self.cpu.step_watched(&mut self.machine)
    }

    /// Finishes a stepped frame (`forge-firmware`).
    #[cfg(feature = "firmware")]
    pub fn end_step_frame(&mut self) {
        self.machine.end_frame(&mut self.cpu.wires);
        self.cpu.end_frame();
    }

    /// Master clocks elapsed since power-on.
    #[cfg(feature = "firmware")]
    pub fn total_clocks(&self) -> u64 {
        self.cpu.wires.total()
    }

    /// Master clocks per frame.
    #[cfg(feature = "firmware")]
    pub fn frame_clocks(&self) -> u64 {
        u64::from(self.machine.region.frame())
    }
}

#[cfg(feature = "firmware")]
impl Console<Fds> {
    /// Boots an FDS disk image using a developer's own 8 KiB FDS BIOS dump (`guides/firmware.md`).
    ///
    /// # Errors
    /// Returns [`LoadError`] if `file` is not a valid `.fds` or `.qd` image.
    pub fn load_fds_with_firmware(
        file: &[u8],
        firmware: &[u8; 0x2000],
        ram_fill: u8,
    ) -> Result<Self, LoadError> {
        let mut board = Fds::new(file, Region::Ntsc)?;
        board.set_firmware(firmware);
        Ok(Self::new(board, ram_fill))
    }

    /// Boots an FDS disk image using our built-in clean-room FDS BIOS.
    ///
    /// # Errors
    /// Returns [`LoadError`] if `file` is not a valid `.fds` or `.qd` image.
    pub fn load_fds_builtin(file: &[u8], ram_fill: u8) -> Result<Self, LoadError> {
        let board = Fds::new(file, Region::Ntsc)?;
        Ok(Self::new(board, ram_fill))
    }
}

/// The section that only a Dendy's states have.
const DENDY: [u8; 4] = *b"DNDY";
/// Why a state is refused that NTSC, PAL or Dendy consoles cannot all use.
const ANOTHER_KIND: &str = "it is from another kind of console, or damaged";

/// What is between the parts that have sections of their own.
struct MachineState<'a, B>(&'a mut Machine<B>);

impl<B> Stateful for MachineState<'_, B> {
    fn state(&mut self, io: &mut StateIo) {
        let m = &mut *self.0;
        io.io(&mut m.latch);
        io.io(&mut m.latched_at);
        io.io(&mut m.read_buffer);
        io.io(&mut m.data_read_at);
        io.io(&mut m.pads);
        io.io(&mut m.strobe_on);
        io.io(&mut m.strobe_seen);
        io.io(&mut m.strobe_at);
        io.io(&mut m.sprite_dma);
    }
}

/// A console with any cartridge in it. Each kind of board has code of its own behind this, so it
/// costs one indirect call a frame.
pub trait Nes: Send {
    /// See [`Console::run_frame`].
    fn run_frame(&mut self, input: Input);
    /// The kind of console that this is.
    fn region(&self) -> Region;
    /// How many frames it has a second.
    fn rate(&self) -> f64 {
        self.region().rate()
    }
    /// What is saved, as a number that changes when that does.
    #[cfg(test)]
    fn shape(&mut self) -> u64;
    /// See [`Console::reset`].
    fn reset(&mut self);
    /// See [`Cpu::is_jammed`].
    fn is_jammed(&self) -> bool;
    /// Changes what is plugged in.
    fn plug_in(&mut self, controllers: Controllers);
    /// What is plugged in. At first, it is what the game's header says.
    fn controllers(&self) -> Controllers;
    /// See [`Console::picture`].
    fn picture(&self) -> &[u16; WIDTH * HEIGHT];
    /// See [`Console::sound`].
    fn sound(&self) -> &[i16];
    /// See [`Console::ram`].
    fn ram(&self) -> &[u8; 0x800];
    /// See [`Console::ram_mut`].
    fn ram_mut(&mut self) -> &mut [u8; 0x800];
    /// Sets extra idle scanlines inserted before VBlank (`0` = stock hardware).
    fn set_extra_scanlines(&mut self, lines: u16);
    /// Enables or disables rendering sprites beyond the hardware 8-per-scanline cap.
    fn set_no_sprite_limit(&mut self, on: bool);
    /// The memory that the cartridge's battery keeps, if it has one.
    fn battery(&self) -> Option<&[u8]>;
    /// Puts back what the battery kept. It changes nothing when the size is not the same, and
    /// says whether it was.
    fn load_battery(&mut self, kept: &[u8]) -> bool;
    /// The state between two frames, for the same game. It has the memory that a battery keeps,
    /// as that can also be what the game works with.
    fn save(&mut self) -> Vec<u8>;
    /// Goes on from a state. Nothing changes if it cannot be used, and it says why.
    fn load(&mut self, state: &[u8]) -> Result<(), String>;
    /// As [`Nes::save`], into memory that is used again.
    fn save_to(&mut self, buf: &mut Vec<u8>);
    /// Goes on from a state that this console saved, and leaves it where it is. If it cannot be
    /// used, the console is in no known state.
    fn load_own(&mut self, state: &mut Vec<u8>) -> Result<(), String>;
    /// Makes no picture and no sound. All that a program can see stays the same.
    fn set_headless(&mut self, on: bool);
    /// Number of FDS disk sides (0 for cartridge games).
    fn fds_side_count(&self) -> usize;
    /// Active FDS disk side (`None` if ejected or not an FDS game).
    fn fds_side(&self) -> Option<usize>;
    /// Switches the active FDS disk side (`None` = eject).
    fn set_fds_side(&mut self, side: Option<usize>);
    /// Enables or disables FDS fast loading.
    fn set_fds_fast_loading(&mut self, on: bool);
    /// Enables or disables automatic FDS side flipping in unattended runs.
    fn set_fds_auto_flip(&mut self, on: bool);
}

impl<B: Board> Nes for Console<B> {
    fn run_frame(&mut self, input: Input) {
        Console::run_frame(self, input);
    }
    fn region(&self) -> Region {
        self.machine.region
    }
    #[cfg(test)]
    fn shape(&mut self) -> u64 {
        let mut io = StateIo::probe();
        self.state(&mut io);
        io.shape_hash()
    }
    fn reset(&mut self) {
        Console::reset(self);
    }
    fn is_jammed(&self) -> bool {
        self.cpu.is_jammed()
    }
    fn plug_in(&mut self, controllers: Controllers) {
        if self.machine.ports.kind != controllers {
            self.machine.ports = Ports::new(controllers);
        }
    }
    fn controllers(&self) -> Controllers {
        self.machine.ports.kind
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
    fn ram_mut(&mut self) -> &mut [u8; 0x800] {
        Console::ram_mut(self)
    }
    fn set_extra_scanlines(&mut self, lines: u16) {
        let limit = if lines > 0 { self.machine.region.frame() } else { Clock::MAX };
        self.machine.ppu.extra_scanlines = lines;
        self.machine.apu.sound.limit = limit;
        self.machine.board.set_sound_limit(limit);
    }
    fn set_no_sprite_limit(&mut self, on: bool) {
        self.machine.ppu.set_no_sprite_limit(on);
    }
    fn battery(&self) -> Option<&[u8]> {
        self.machine.board.battery()
    }
    fn load_battery(&mut self, kept: &[u8]) -> bool {
        self.machine.board.load_battery(kept)
    }
    fn save(&mut self) -> Vec<u8> {
        let mut io = StateIo::save();
        self.state(&mut io);
        io.into_bytes()
    }
    fn load(&mut self, state: &[u8]) -> Result<(), String> {
        let tags = forge_state::check(state)?;
        if tags.contains(&DENDY) != (self.machine.region == Region::Dendy) {
            return Err(ANOTHER_KIND.into());
        }
        // Only what is saved is changed by loading, so that can be put back.
        let mut before = Vec::new();
        self.save_to(&mut before);
        let loaded = self.load_own(&mut state.to_vec());
        if loaded.is_err() {
            self.load_own(&mut before)?;
        }
        loaded
    }
    fn save_to(&mut self, buf: &mut Vec<u8>) {
        let mut io = StateIo::save_into(std::mem::take(buf));
        self.state(&mut io);
        *buf = io.into_bytes();
    }
    fn load_own(&mut self, state: &mut Vec<u8>) -> Result<(), String> {
        let mut io = StateIo::load(std::mem::take(state));
        self.state(&mut io);
        self.machine.ppu.forget_lines();
        let failed = io.failed().map(str::to_owned);
        *state = io.into_bytes();
        failed.map_or(Ok(()), Err)
    }
    fn set_headless(&mut self, on: bool) {
        self.machine.headless = on;
        self.machine.apu.sound.muted = on;
    }
    fn fds_side_count(&self) -> usize {
        self.machine.board.fds_side_count()
    }
    fn fds_side(&self) -> Option<usize> {
        self.machine.board.fds_side()
    }
    fn set_fds_side(&mut self, side: Option<usize>) {
        self.machine.board.set_fds_side(side);
    }
    fn set_fds_fast_loading(&mut self, on: bool) {
        self.machine.board.set_fds_fast_loading(on);
    }
    fn set_fds_auto_flip(&mut self, on: bool) {
        self.machine.board.set_fds_auto_flip(on);
    }
}

/// Turns the console on with a game. `ram_fill` is what its memory has at first.
pub fn load(file: &[u8], ram_fill: u8) -> Result<Box<dyn Nes>, LoadError> {
    load_in(file, ram_fill, None)
}

/// The same, in this kind of console, whatever the header says. Without one, it is as it says.
///
/// # Errors
/// Why the game cannot be used.
pub fn load_in(
    file: &[u8],
    ram_fill: u8,
    region: Option<Region>,
) -> Result<Box<dyn Nes>, LoadError> {
    load_with_ram(file, [ram_fill; 0x800], region)
}

/// Turns the console on with a game, explicit initial 2 KiB RAM contents, and an optional region.
///
/// # Errors
/// Why the game cannot be used.
pub fn load_with_ram(
    file: &[u8],
    ram: [u8; 0x800],
    region: Option<Region>,
) -> Result<Box<dyn Nes>, LoadError> {
    fn on<B: Board>(board: B, (region, ram): (Region, [u8; 0x800])) -> Box<dyn Nes> {
        Box::new(Console::new_with_ram(board, region, ram))
    }
    fn rare<M: Mapper>(
        c: &Cartridge,
        mapper: M,
        made: (Region, [u8; 0x800]),
    ) -> Result<Box<dyn Nes>, LoadError> {
        Ok(if M::COUNTS {
            on(Banked::new(c, Shared::<true>::new(mapper))?, made)
        } else {
            on(Banked::new(c, Shared::<false>::new(mapper))?, made)
        })
    }
    if fds::disk::is_fds(file) {
        let region = region.unwrap_or(Region::Ntsc);
        let board = Fds::new(file, region)?;
        return Ok(on(board, (region, ram)));
    }
    let mut c = Cartridge::read(file)?;
    c.region = region.unwrap_or(c.region);
    let controllers = Controllers::of(c.device);
    let made = (c.region, ram);
    let mut nes = match (c.mapper, c.submapper) {
        (0, _) if c.work != 0 => rare(&c, NromWork, made)?,
        (0, _) => on(Nrom::new(&c)?, made),
        (1, _) => rare(&c, Mmc1::NEW, made)?,
        (2, _) => rare(&c, Uxrom, made)?,
        (3, _) => rare(&c, Cnrom, made)?,
        (4, 1) => on(Banked::new(&c, Mmc3::MMC6)?, made),
        (4, 3) => on(Banked::new(&c, Mmc3::MC_ACC)?, made),
        (4, _) => on(Banked::new(&c, Mmc3::NEW)?, made),
        (5, _) => on(Mmc5::new(&c)?, made),
        (7, _) => rare(&c, Axrom, made)?,
        (9, _) => on(Banked::new(&c, Mmc2::NEW)?, made),
        (10, _) => on(Banked::new(&c, Mmc2::MMC4)?, made),
        (13, _) => {
            // The old format cannot say that there are 16 KiB.
            let c = Cartridge { pattern_ram: 0x4000, ..c };
            rare(&c, Cprom, made)?
        }
        (18, _) => rare(&c, Ss88006::NEW, made)?,
        (19, _) => on(N163::new(&c)?, made),
        (24 | 26, _) => rare(&c, Vrc6::new(c.mapper, c.region), made)?,
        (22, _) => rare(&c, Vrc24::VRC2A, made)?,
        (23, 0 | 3) => rare(&c, Vrc24::VRC2B, made)?,
        (21 | 23 | 25, submapper) => {
            let chip = Vrc24::<true>::of(c.mapper, submapper);
            rare(&c, chip.ok_or(LoadError::Mapper(c.mapper))?, made)?
        }
        // Larger games have another board, which the number was once for.
        (27, _) if c.program.len() > 0x8000 => return Err(LoadError::Mapper(27)),
        (32, 1) => rare(&c, G101::ONE_SCREEN, made)?,
        (32, _) => rare(&c, G101::NEW, made)?,
        (33, _) => rare(&c, Tc0190::<false>::NEW, made)?,
        // If not, it is a NINA-001, which is one of the last boards here.
        (34, _) if c.is_bnrom() => rare(&c, Bnrom, made)?,
        (37, _) => on(Banked::new(&c, Mmc3::ZZ)?, made),
        (41, _) => rare(&c, Multicart::CALTRON, made)?,
        (46, _) => rare(&c, Multicart::RUMBLE_STATION, made)?,
        (47, _) => on(Banked::new(&c, Mmc3::QJ)?, made),
        (48, _) => on(Banked::new(&c, Tc0190::<true>::NEW)?, made),
        (64, _) => on(Banked::new(&c, Rambo1::NEW)?, made),
        (65, _) => rare(&c, H3001::NEW, made)?,
        (66, _) => rare(&c, Gxrom, made)?,
        (67, _) => rare(&c, Sunsoft3::NEW, made)?,
        (68, 1) => on(Banked::new(&c, Sunsoft4::<true>::NEW)?, made),
        (68, _) => on(Banked::new(&c, Sunsoft4::<false>::NEW)?, made),
        (69, _) => on(Banked::new(&c, Fme7::new(c.region))?, made),
        (71 | 232, _) => {
            let board = Camerica::of(&c).ok_or(LoadError::Mapper(c.mapper))?;
            rare(&c, board, made)?
        }
        (73, _) => rare(&c, Vrc3::NEW, made)?,
        (75, _) => rare(&c, Vrc1::NEW, made)?,
        (76, _) => rare(&c, Dxrom::N3446, made)?,
        (80, _) => rare(&c, X1005::NEW, made)?,
        (82, _) => rare(&c, X1017::M82, made)?,
        (85, _) => rare(&c, Vrc7::new(c.region), made)?,
        (95, _) => rare(&c, Dxrom::N3425, made)?,
        (96, _) => {
            // The old format cannot say that there are 32 KiB.
            let c = Cartridge { pattern_ram: 0x8000, ..c };
            on(Banked::new(&c, OekaKids::NEW)?, made)
        }
        (104, _) => rare(&c, GoldenFive::NEW, made)?,
        (112, _) => rare(&c, Asder::NEW, made)?,
        (118, _) => on(Banked::new(&c, Mmc3::TXSROM)?, made),
        (119, _) => on(Banked::new(&c, Mmc3::TQROM)?, made),
        (36 | 132 | 136 | 147 | 172 | 173, _) => {
            let board = Checked::of(c.mapper).ok_or(LoadError::Mapper(c.mapper))?;
            rare(&c, board, made)?
        }
        (137..=139 | 141 | 150, _) => {
            let board = Sachen::of(c.mapper).ok_or(LoadError::Mapper(c.mapper))?;
            rare(&c, board, made)?
        }
        (143, _) => rare(&c, Tca01, made)?,
        (155, _) => rare(&c, Mmc1::MMC1A, made)?,
        (156, _) => rare(&c, Daou::NEW, made)?,
        (158, _) => on(Banked::new(&c, Rambo1::M158)?, made),
        (163, 0) => on(Banked::new(&c, Fc001::NEW)?, made),
        (164, _) => rare(&c, Cy2000::NEW, made)?,
        // A file for two ROMs, of which the second is there first.
        (242, _) if c.program.len() > 0x8_0000 => return Err(LoadError::Mapper(242)),
        (177 | 227 | 241 | 242, submapper) => {
            let board = Latched::of(c.mapper, submapper).ok_or(LoadError::Mapper(c.mapper))?;
            rare(&c, board, made)?
        }
        // The others have a speech chip, or solder pads that are read.
        (178, 0 | 1) => rare(&c, Fs305::NEW, made)?,
        (188, _) => rare(&c, Karaoke, made)?,
        (190, _) => rare(&c, Googoo, made)?,
        (193, _) => rare(&c, Tc112, made)?,
        (212, _) => rare(&c, SuperHik, made)?,
        (228, _) => rare(&c, Action52, made)?,
        (234, _) => on(Banked::new(&c, D1012::NEW)?, made),
        (290, _) => rare(&c, Few::ASDER, made)?,
        (299, _) => rare(&c, Few::MGC023, made)?,
        (533, _) => {
            let c = few::sachen_3014(c).ok_or(LoadError::Size)?;
            rare(&c, Few::SACHEN_3014, made)?
        }
        (246, _) => on(Banked::new(&c, G0151::NEW)?, made),
        (521, _) => rare(&c, Igo, made)?,
        (547, _) => on(Vrc5::new(&c)?, made),
        (552, _) => rare(&c, X1017::M552, made)?,
        (553, _) => on(Nrom::new(&few::sachen_3013(c).ok_or(LoadError::Size)?)?, made),
        (558, _) => rare(&c, Yc0309::new(&c), made)?,
        (16 | 153 | 157 | 159, submapper) => {
            let chip = Fcg::of(c.mapper, submapper).ok_or(LoadError::Mapper(c.mapper))?;
            rare(&c, chip, made)?
        }
        (154, _) => rare(&c, Dxrom::N34XX, made)?,
        (88 | 206, _) => rare(&c, Dxrom::NEW, made)?,
        (207, _) => rare(&c, X1005::BANKS_NAMES, made)?,
        (210, 1) => rare(&c, Namco340::N175, made)?,
        (210, _) => rare(&c, Namco340::NEW, made)?,
        (
            74 | 115 | 176 | 189 | 192 | 208 | 224 | 249 | 250 | 258 | 262 | 268 | 334 | 512 | 516,
            _,
        ) => {
            let board = Mmc3Like::of(&c).ok_or(LoadError::Mapper(c.mapper))?;
            on(Banked::new(&c, board)?, made)
        }
        (n, submapper) => match Latch::of(n, submapper) {
            Some(latch) => rare(&c, latch, made)?,
            None => return Err(LoadError::Mapper(n)),
        },
    };
    nes.plug_in(controllers);
    Ok(nes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{board::Abroad, cpu::CYCLE, ppu::VBLANK_END};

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
    fn reading_oam_while_drawing_is_the_same_when_the_status_made_nothing_catch_up() {
        // The sprites of the next line are fetched from dot 257 on, and are what is read then.
        let read = |catch_up: bool, dot: Clock| {
            let mut c = console(&[0x4c, 0, 0x80]);
            (0..3).for_each(|_| c.run_frame([0; 2]));
            let Console { cpu, machine: m } = &mut c;
            let w = &mut cpu.wires;
            m.ppu.mask = mask::RENDERING;
            m.ppu.update_shown(mask::RENDERING);
            // One sprite, below the lines that are looked at.
            m.ppu.oam.fill(0xff);
            m.ppu.oam[..4].copy_from_slice(&[100, 1, 2, 3]);
            m.ppu.oam_changed();
            m.ppu.begin_frame(w);
            m.ppu.run_to(w, &mut m.board, VBLANK_END + (7 * LINE + 290) * ppu::DOT);
            w.now = VBLANK_END + (8 * LINE + 200) * ppu::DOT;
            let owes = m.ppu.position() + LINE * ppu::DOT / 2 < w.now;
            assert!(owes && m.status_is_still(w), "the status cannot change here");
            if catch_up {
                m.ppu.run_to(w, &mut m.board, w.now + 2 * ppu::DOT);
            }
            let status = m.read(w, 0x2002);
            w.now = VBLANK_END + (8 * LINE + dot) * ppu::DOT;
            (status, m.read(w, 0x2004), m.read(w, 0x2000), m.ppu.position())
        };
        for dot in 250..330 {
            assert_eq!(read(false, dot), read(true, dot), "dot {dot}");
        }
    }

    #[test]
    fn a_light_gun_sees_the_picture_that_is_not_wanted() {
        let mut c = console(&[0x4c, 0, 0x80]);
        c.set_headless(true);
        c.run_frame([0; 2]);
        assert!(c.machine.ppu.headless);
        c.plug_in(Controllers::LightGun);
        c.run_frame([0; 2]);
        assert!(!c.machine.ppu.headless);
        c.set_headless(false);
        c.plug_in(Controllers::Two);
        c.run_frame([0; 2]);
        assert!(!c.machine.ppu.headless);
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

    /// A file for each board: 128 KiB of program and patterns, or memory for them. The program
    /// counts in memory, plays sound, and draws.
    fn games() -> Vec<(u16, Vec<u8>)> {
        let program = [
            0xa9, 0x1e, 0x8d, 0x01, 0x20, 0xa9, 0x0f, 0x8d, 0x15, 0x40, 0xa9, 0xbf, 0x8d, 0x00,
            0x40, 0x8d, 0x0c, 0x40, 0xa9, 0x40, 0x8d, 0x02, 0x40, 0x8d, 0x03, 0x40, 0x8d, 0x0e,
            0x40, 0x8d, 0x0f, 0x40, 0xe6, 0x10, 0xd0, 0xfc, 0xe6, 0x11, 0xa5, 0x11, 0x8d, 0x00,
            0x60, 0x4c, 0x20, 0xe0,
        ];
        let file = |mapper: u16| {
            let (banks, patterns) = match mapper {
                0 | 27 => (2, 1),
                13 => (2, 0),
                533 => (2, 2),
                547 => (40, 16),
                553 => (1, 1),
                558 => (8, 0),
                96 | 153 | 157 | 163 | 177 | 188 | 227 | 241 | 521 => (8, 0),
                _ => (8, (mapper % 2) as u8 * 4),
            };
            let mut file = vec![
                b'N',
                b'E',
                b'S',
                0x1a,
                banks,
                patterns,
                (mapper << 4) as u8 | if mapper == 0 { 0 } else { 2 },
                (mapper & 0xf0) as u8,
            ];
            file.resize(16, 0);
            if mapper > 0xff {
                file[7] |= 8;
                (file[8], file[10]) = ((mapper >> 8) as u8, 0x70);
                file[11] = if patterns == 0 { 7 } else { 0 };
            }
            if mapper == 185 {
                // An old header cannot say which of these boards it is.
                file[7] |= 8;
                (file[8], file[10]) = (0x40, 0x70);
            }
            for _ in 0..usize::from(banks) * 2 {
                let mut bank = vec![0xea; 0x2000];
                bank[..program.len()].copy_from_slice(&program);
                // Mapper 533 does not read its program at $E000 as it is, so this one runs at $C000.
                let page = if mapper == 533 { 0xc0 } else { 0xe0 };
                bank[program.len() - 1] = page;
                bank[0x1ffa..].copy_from_slice(&[0, page, 0, page, 0, page]);
                file.extend(bank);
            }
            file.extend((0..usize::from(patterns) * 0x2000).map(|i| ((i * 7) >> 3) as u8));
            file
        };
        [
            0, 1, 2, 3, 4, 5, 7, 9, 13, 18, 19, 34, 47, 66, 69, 118, 119, 206, 10, 32, 33, 37, 48,
            70, 72, 75, 76, 77, 78, 80, 86, 87, 88, 89, 92, 93, 94, 95, 97, 140, 152, 154, 180,
            184, 185, 207, 21, 22, 23, 25, 65, 67, 68, 73, 210, 16, 24, 26, 82, 85, 96, 153, 155,
            157, 159, 188, 290, 299, 533, 552, 547, 553, 558, 64, 158, 71, 232, 11, 38, 79, 113,
            133, 144, 148, 41, 46, 228, 234, 74, 115, 176, 189, 192, 208, 224, 249, 250, 258, 262,
            268, 334, 512, 516, 27, 36, 81, 104, 112, 132, 136, 137, 138, 139, 141, 143, 145, 147,
            150, 156, 163, 164, 172, 173, 177, 178, 190, 193, 212, 216, 227, 240, 241, 242, 244,
            246, 521,
        ]
        .map(|mapper| (mapper, file(mapper)))
        .into()
    }

    #[test]
    fn a_board_that_watches_the_ppu_does_not_see_the_cycles_of_dma_too_soon() {
        let (_, game) = games().into_iter().find(|game| game.0 == 4).unwrap();
        let cartridge = Cartridge::read(&game).unwrap();
        let mut console = Console::new(Banked::new(&cartridge, Mmc3::NEW).unwrap(), 0);
        (0..3).for_each(|_| console.run_frame([0, 0]));
        let Console { cpu, machine } = &mut console;
        machine.ppu.begin_frame(&mut cpu.wires);
        cpu.wires.now = VBLANK_END + 1000 * CYCLE;
        // The next time that line 12 rises can interrupt, so the PPU may not fall behind.
        machine.ppu.mask = mask::RENDERING;
        machine.ppu.ctrl = ctrl::BACKGROUND_TABLE;
        for address in [0xc000, 0xc001, 0xe001] {
            machine.board.write(&mut cpu.wires, address, 0);
        }
        // A byte is wanted once in eight bits.
        for _ in 0..8 {
            let before = cpu.wires.now;
            machine.apu.dmc.byte = Some(0);
            machine.apu.dmc.left = 2;
            machine.apu.dmc_at = before - 3 * CYCLE;
            machine.run(&mut cpu.wires);
            if cpu.wires.now != before {
                assert!(cpu.wires.now >= before + 3 * CYCLE);
                let seen = machine.ppu.position();
                assert!((before..before + CYCLE).contains(&seen), "{seen} is not {before}");
                return;
            }
            cpu.wires.now += 100 * CYCLE;
        }
        panic!("there was no DMA");
    }

    /// The same game with a header that says it is for PAL consoles.
    fn pal(game: &[u8]) -> Vec<u8> {
        let mut game = game.to_vec();
        let (battery, patterns) = (game[6] & 2 != 0, game[5]);
        game[7] |= 8;
        // NES 2.0 says how much memory there is, where an old header leaves it to be guessed.
        game[10] = if battery { 0x70 } else { 0 };
        game[11] = if patterns != 0 {
            0
        } else if (game[6] >> 4, game[7] >> 4) == (13, 0) {
            8
        } else {
            7
        };
        game[12] = 1;
        game
    }

    #[test]
    fn each_console_has_its_own_frames_a_second_and_sound_for_all_of_each() {
        for (mapper, game) in games() {
            for (region, rate) in
                [(Region::Ntsc, 60.0988), (Region::Pal, 50.007), (Region::Dendy, 50.007)]
            {
                let mut nes = load_in(&game, 0, Some(region)).unwrap();
                assert_eq!(nes.region(), region, "mapper {mapper}");
                assert!((nes.rate() - rate).abs() < 0.0001, "{}", nes.rate());
                (0..3).for_each(|_| nes.run_frame([0, 0].into()));
                let samples: usize = (0..100)
                    .map(|_| {
                        nes.run_frame([0, 0].into());
                        nes.sound().len()
                    })
                    .sum();
                let expected = 100.0 * f64::from(crate::sound::RATE) / nes.rate();
                assert!((samples as f64 - expected).abs() < 2.0, "{mapper}: {samples}");
            }
        }
    }

    #[test]
    fn two_reads_of_data_in_a_row_are_one_only_on_ntsc() {
        fn second<B: Board>(board: B) -> u8 {
            let mut console = Console::new(board, 0);
            let Console { cpu, machine } = &mut console;
            for (address, data) in [(0x2000, 0x11), (0x2001, 0x22)] {
                machine.board.write_name(address, data);
            }
            machine.ppu.scroll.address = 0x2000;
            cpu.wires.now = 1000 * B::CYCLE;
            machine.read_ppu_data(&mut cpu.wires, 0x2007);
            let first = machine.latch;
            cpu.wires.now += B::CYCLE;
            let second = machine.read_ppu_data(&mut cpu.wires, 0x2007);
            assert_ne!(first, 0x11, "the first read gets what was in the buffer");
            second
        }
        let (_, game) = games().remove(0);
        let board = || Nrom::new(&Cartridge::read(&game).unwrap()).unwrap();
        assert_ne!(second(board()), 0x11, "NTSC");
        assert_eq!(second(Abroad::<_, false>(board())), 0x11, "PAL");
        assert_eq!(second(Abroad::<_, true>(board())), 0x11, "Dendy");
    }

    #[test]
    fn a_game_is_in_the_console_of_its_header_or_the_one_that_was_chosen() {
        let (_, game) = games().remove(0);
        for (byte, says) in
            [(0, Region::Ntsc), (1, Region::Pal), (2, Region::Ntsc), (3, Region::Dendy)]
        {
            let mut game = pal(&game);
            game[12] = byte;
            assert_eq!(load(&game, 0).unwrap().region(), says, "{byte}");
            for region in Region::ALL {
                assert_eq!(load_in(&game, 0, Some(region)).unwrap().region(), region);
            }
        }
    }

    #[test]
    fn only_an_ntsc_console_has_shorter_frames() {
        fn lengths<B: Board>(board: B) -> [u64; 4] {
            let mut console = Console::new(board, 0);
            (0..4).for_each(|_| console.run_frame([0, 0]));
            std::array::from_fn(|_| {
                let before = console.cpu.wires.past;
                console.run_frame([0, 0]);
                console.cpu.wires.past - before
            })
        }
        // It turns the picture on again and again, as registers do not listen at first.
        let mut game = games().remove(0).1;
        for bank in game[16..16 + 4 * 0x2000].chunks_mut(0x2000) {
            bank[..8].copy_from_slice(&[0xa9, 0x1e, 0x8d, 0x01, 0x20, 0x4c, 0x00, 0xe0]);
        }
        let board = || Nrom::new(&Cartridge::read(&game).unwrap()).unwrap();
        assert_eq!(lengths(Abroad::<_, false>(board())), [312 * 341 * 5; 4]);
        assert_eq!(lengths(Abroad::<_, true>(board())), [312 * 341 * 5; 4]);
        let mut ntsc = lengths(board());
        ntsc.sort_unstable();
        let frame = 262 * 341 * 4;
        assert_eq!(ntsc, [frame - 4, frame - 4, frame, frame]);
    }

    /// PAL's and Dendy's frames have the same lengths, so it takes more than that to tell them
    /// apart.
    #[test]
    fn a_state_from_another_kind_of_console_is_refused() {
        for (mapper, game) in games() {
            let mut consoles = Region::ALL.map(|region| {
                let mut nes = load_in(&game, 0, Some(region)).unwrap();
                (0..20).for_each(|_| nes.run_frame([0, 0].into()));
                nes
            });
            let states = consoles.each_mut().map(|nes| nes.save());
            for (i, nes) in consoles.iter_mut().enumerate() {
                for (j, state) in states.iter().enumerate() {
                    if i == j {
                        nes.load(state).unwrap();
                        continue;
                    }
                    let why = nes.load(state).unwrap_err();
                    assert_eq!(why, ANOTHER_KIND, "mapper {mapper}, {j} on {i}");
                    assert_eq!(nes.save(), states[i], "mapper {mapper}");
                }
            }
        }
    }

    #[test]
    fn a_new_console_goes_on_from_a_state_as_the_old_one_does() {
        let each = |(mapper, game): (u16, Vec<u8>)| Region::ALL.map(|r| (mapper, game.clone(), r));
        for (mapper, game, region) in games().into_iter().flat_map(each) {
            let load = |game, fill| load_in(game, fill, Some(region));
            let mut old = load(&game, 0).unwrap();
            (0..20).for_each(|_| old.run_frame([1, 0].into()));
            let state = old.save();
            let mut new = load(&game, 0xff).unwrap();
            (0..3).for_each(|_| new.run_frame([0x18, 2].into()));
            new.load(&state).unwrap();
            assert_eq!(new.save(), state, "mapper {mapper}");
            assert_ne!(old.ram()[0x10..0x12], [0, 0], "the program runs");
            for frame in 0..20 {
                old.run_frame([frame, 0].into());
                new.run_frame([frame, 0].into());
                assert_eq!(old.ram(), new.ram(), "mapper {mapper}, frame {frame}");
                assert_eq!(old.sound(), new.sound(), "mapper {mapper}, frame {frame}");
                assert!(old.picture() == new.picture(), "mapper {mapper}, frame {frame}");
            }
            assert_eq!(old.save(), new.save());
        }
    }

    #[test]
    fn a_state_that_cannot_be_used_changes_nothing_and_never_panics() {
        for (mapper, game) in games() {
            let mut nes = load(&game, 0).unwrap();
            (0..5).for_each(|_| nes.run_frame([0, 0].into()));
            let before = nes.save();
            for length in (0..before.len()).step_by(97) {
                assert!(nes.load(&before[..length]).is_err(), "mapper {mapper}, {length}");
                assert_eq!(nes.save(), before);
            }
            // A file's sum finds damage first. This is for what got past it: the state is
            // refused, or the console runs on with it.
            for at in (0..before.len()).step_by(if mapper == 4 { 41 } else { 401 }) {
                let mut damaged = before.clone();
                damaged[at] ^= 0xff;
                let mut other = load(&game, 0).unwrap();
                if other.load(&damaged).is_ok() {
                    other.save();
                }
            }
        }
        let [mut a, b] = [1, 4].map(|m| {
            let (_, game) = games().into_iter().find(|g| g.0 == m).unwrap();
            load(&game, 0).unwrap()
        });
        let mut b = b;
        let state = b.save();
        assert!(a.load(&state).is_err(), "another board's");
    }

    /// When this fails, what is saved has changed. Give that section a new version, still read
    /// the old one, and only then record the new shape.
    #[test]
    fn a_state_from_before_there_were_more_than_two_controllers_is_still_read() {
        let (_, game) = games().remove(0);
        let mut console = Console::load(&game, 0).unwrap();
        let mut new = load(&game, 0).unwrap();
        (0..10).for_each(|frame| console.run_frame([frame, 0]));
        let mut io = StateIo::save();
        let Console { cpu, machine: m } = &mut console;
        io.section(*b"CPU ", 1, |io, _| io.io(cpu));
        io.section(*b"PPU ", 1, |io, _| io.io(&mut m.ppu));
        io.section(*b"APU ", 1, |io, _| io.io(&mut m.apu));
        io.section(*b"MACH", 1, |io, _| io.io(&mut MachineState(m)));
        io.section(*b"CART", 1, |io, _| m.board.state(io));
        new.plug_in(Controllers::Four);
        new.load(&io.into_bytes()).unwrap();
        assert_eq!(new.controllers(), Controllers::Four, "that is chosen, and not loaded");
        new.plug_in(Controllers::Two);
        for frame in 10..20 {
            console.run_frame([frame, 0]);
            new.run_frame([frame, 0].into());
            assert_eq!((console.ram(), console.sound()), (new.ram(), new.sound()));
        }
    }

    /// Saves a state as it was before this board had anything but version 1, and reads it.
    ///
    /// The console is in the middle of a sample here, and a cartridge's sound has to end each
    /// one with it. Adding it checks that there are as many samples as the console's.
    fn read_a_state_from_before_its_sound<B: Board>(game: &[u8], board: impl Fn(&Cartridge) -> B) {
        for frames in 10..20 {
            let mut console = Console::new(board(&Cartridge::read(game).unwrap()), 0);
            (0..frames).for_each(|_| console.run_frame([0, 0]));
            assert_eq!(console.machine.board.state_version(), 2);
            let mut io = StateIo::save();
            let Console { cpu, machine: m } = &mut console;
            io.section(*b"CPU ", 1, |io, _| io.io(cpu));
            io.section(*b"PPU ", 1, |io, _| io.io(&mut m.ppu));
            io.section(*b"APU ", 1, |io, _| io.io(&mut m.apu));
            io.section(*b"MACH", 2, |io, _| {
                io.io(&mut MachineState(m));
                io.io(&mut m.ports);
            });
            io.section(*b"CART", 1, |io, _| m.board.state(io));
            let mut new = load(game, 0xff).unwrap();
            (0..7).for_each(|_| new.run_frame([0, 0].into()));
            new.load(&io.into_bytes()).unwrap();
            for _ in 0..20 {
                console.run_frame([0, 0]);
                new.run_frame([0, 0].into());
                assert_eq!((console.ram(), console.sound()), (new.ram(), new.sound()));
            }
        }
    }

    #[test]
    fn a_state_from_before_a_boards_sound_is_read_and_goes_on_in_step() {
        let game = |mapper| games().into_iter().find(|game| game.0 == mapper).unwrap().1;
        read_a_state_from_before_its_sound(&game(5), |c| Mmc5::new(c).unwrap());
        read_a_state_from_before_its_sound(&game(69), |c| {
            Banked::new(c, Fme7::new(c.region)).unwrap()
        });
        read_a_state_from_before_its_sound(&game(85), |c| {
            Banked::new(c, Vrc7::new(c.region)).unwrap()
        });
    }

    #[test]
    fn a_reset_keeps_memory_and_starts_every_game_again_and_it_can_be_saved_after_it() {
        for (mapper, game) in games() {
            let mut nes = load(&game, 0).unwrap();
            nes.plug_in(Controllers::Four);
            (0..40).for_each(|_| nes.run_frame([0, 0].into()));
            let before = nes.ram()[0x11];
            assert!(before > 1, "mapper {mapper} counts");
            nes.reset();
            assert_eq!(nes.ram()[0x11], before);
            assert_eq!(nes.controllers(), Controllers::Four);
            let mut again = load(&game, 0).unwrap();
            again.plug_in(Controllers::Four);
            again.load(&nes.save()).unwrap();
            for _ in 0..5 {
                nes.run_frame([0, 0].into());
                again.run_frame([0, 0].into());
                assert_eq!((nes.ram(), nes.sound()), (again.ram(), again.sound()), "{mapper}");
            }
            assert!(nes.ram()[0x11] > before, "mapper {mapper} goes on counting");
        }
    }

    #[test]
    fn a_board_counts_the_cycles_of_dma_at_the_end_of_a_frame_too() {
        let (_, game) = games().into_iter().find(|game| game.0 == 19).unwrap();
        let mut console = Console::new(N163::new(&Cartridge::read(&game).unwrap()).unwrap(), 0);
        (0..3).for_each(|_| console.run_frame([0, 0]));
        let Console { cpu, machine } = &mut console;
        // Time is moved on by hand below, so nothing else can be due in it.
        machine.write(&mut cpu.wires, 0x4017, 0x40);
        machine.apu.sound.begin_frame();
        machine.ppu.begin_frame(&mut cpu.wires);
        // The last instruction ends just before the frame does, and then DMA goes beyond it.
        cpu.wires.now = cpu.wires.frame - 3 * CYCLE;
        machine.board.write(&mut cpu.wires, 0x5000, 0);
        machine.board.write(&mut cpu.wires, 0x5800, 0x80);
        let began = cpu.wires.total();
        cpu.wires.steal(4 * CYCLE);
        machine.end_frame(&mut cpu.wires);
        cpu.end_frame();
        let cycles = (cpu.wires.total() - began) / u64::from(CYCLE);
        let count = machine.board.read(&mut cpu.wires, 0x5000).unwrap();
        assert_eq!((cycles, count), (4, 4));
    }

    #[test]
    fn a_game_gets_what_its_header_says_it_is_made_for() {
        let (_, mut game) = games().remove(0);
        for (format, device, controllers) in [
            (8, 0x02, Controllers::Four),
            (8, 0x03, Controllers::FamicomFour),
            (8, 0x1c, Controllers::Four),
            (8, 0x08, Controllers::LightGun),
            (8, 0x0c, Controllers::PowerPad),
            (8, 0x0f, Controllers::Paddle),
            (8, 0x01, Controllers::Two),
            (0, 0x08, Controllers::Two),
        ] {
            (game[7], game[15]) = (format, device);
            assert_eq!(load(&game, 0).unwrap().controllers(), controllers);
        }
    }

    #[test]
    fn the_saved_layout_of_each_board_is_the_recorded_one() {
        let mut shapes = Vec::new();
        for (mapper, game) in games() {
            let [ntsc, pal, dendy] =
                Region::ALL.map(|region| load_in(&game, 0, Some(region)).unwrap().shape());
            assert_eq!(pal, ntsc, "mapper {mapper}, PAL");
            assert_ne!(dendy, ntsc, "mapper {mapper}: a Dendy's states have one section more");
            shapes.push((mapper, ntsc));
        }
        let (_, mut game) = games().into_iter().find(|game| game.0 == 4).unwrap();
        // MMC6 is submapper 1, and has its own memory.
        game = pal(&game);
        (game[8], game[12]) = (0x10, 0);
        shapes.push((4, load(&game, 0).unwrap().shape()));
        assert_eq!(shapes, RECORDED);
    }

    const RECORDED: [(u16, u64); 137] = [
        (0, 11869675149136531215),
        (1, 8488235150602102843),
        (2, 17063003863119921987),
        (3, 5490403243654688323),
        (4, 1366384511237156675),
        (5, 9645793184827892162),
        (7, 5490403243654688323),
        (9, 3617831480810072683),
        (13, 3599428897731067407),
        (18, 3993821721984460157),
        (19, 10648991315073259869),
        (34, 17063003863119921987),
        (47, 2735488608930475108),
        (66, 17063003863119921987),
        (69, 13331237590388168014),
        (118, 1366384511237156675),
        (119, 1366384511237156675),
        (206, 12572076217615156580),
        (10, 7681017342272483179),
        (32, 9166551270243866011),
        (33, 5490403243654688323),
        (37, 2735488608930475108),
        (48, 10778874861263965164),
        (70, 17063003863119921987),
        (72, 17063003863119921987),
        (75, 15210327115061129371),
        (76, 12572076217615156580),
        (77, 17063003863119921987),
        (78, 17063003863119921987),
        (80, 15683033283757777393),
        (86, 17063003863119921987),
        (87, 5490403243654688323),
        (88, 12572076217615156580),
        (89, 5490403243654688323),
        (92, 17063003863119921987),
        (93, 5490403243654688323),
        (94, 17063003863119921987),
        (95, 1083109247310719076),
        (97, 5490403243654688323),
        (140, 17063003863119921987),
        (152, 17063003863119921987),
        (154, 12572076217615156580),
        (180, 17063003863119921987),
        (184, 17063003863119921987),
        (185, 5490403243654688323),
        (207, 4820805218374038257),
        (21, 6480214130817076526),
        (22, 16947822503037553272),
        (23, 2279632327279620984),
        (25, 6480214130817076526),
        (65, 10922451858409625435),
        (67, 14371634735937042286),
        (68, 14912382044450961868),
        (73, 18298531447269044565),
        (210, 17063003863119921987),
        (16, 4692705580334466310),
        (24, 16721180934791092920),
        (26, 16721180934791092920),
        (82, 3774493592713014127),
        (85, 16592505036181684233),
        (96, 17745428290777341028),
        (153, 12990364368837097211),
        (155, 8488235150602102843),
        (157, 950955175619305142),
        (159, 11123916881989000794),
        (188, 17063003863119921987),
        (290, 17063003863119921987),
        (299, 5490403243654688323),
        (533, 5490403243654688323),
        (552, 3774493592713014127),
        (547, 8003617640832986907),
        (553, 11869675149136531215),
        (558, 13223002213703777948),
        (64, 166684996009384358),
        (158, 166684996009384358),
        (71, 5490403243654688323),
        (232, 17063003863119921987),
        (11, 5490403243654688323),
        (38, 17063003863119921987),
        (79, 5490403243654688323),
        (113, 5490403243654688323),
        (133, 5490403243654688323),
        (144, 17063003863119921987),
        (148, 17063003863119921987),
        (41, 15210327115061129371),
        (46, 9166551270243866011),
        (228, 17063003863119921987),
        (234, 9166551270243866011),
        (74, 6767855717936165555),
        (115, 10115685713912401611),
        (176, 12009730990352787220),
        (189, 335976048344018996),
        (192, 6767855717936165555),
        (208, 13478358586431209179),
        (224, 4759912705389825555),
        (249, 335976048344018996),
        (250, 6767855717936165555),
        (258, 8562561960323020084),
        (262, 8562561960323020084),
        (268, 4759912705389825555),
        (334, 8562561960323020084),
        (512, 17892464488995481222),
        (516, 8562561960323020084),
        (27, 5490403243654688323),
        (36, 3942705910406734804),
        (81, 5490403243654688323),
        (104, 14912382044450961868),
        (112, 7063508807168565572),
        (132, 3942705910406734804),
        (136, 3942705910406734804),
        (137, 5643475070600856644),
        (138, 7063508807168565572),
        (139, 5643475070600856644),
        (141, 5643475070600856644),
        (143, 5490403243654688323),
        (145, 5490403243654688323),
        (147, 12349079413267736276),
        (150, 7063508807168565572),
        (156, 2275677044720448611),
        (163, 10904815734800974460),
        (164, 15688069948618075487),
        (172, 3942705910406734804),
        (173, 12349079413267736276),
        (177, 17063003863119921987),
        (178, 14912382044450961868),
        (190, 17063003863119921987),
        (193, 5490403243654688323),
        (212, 17063003863119921987),
        (216, 17063003863119921987),
        (227, 17063003863119921987),
        (240, 17063003863119921987),
        (241, 17063003863119921987),
        (242, 17063003863119921987),
        (244, 17063003863119921987),
        (246, 15148552637063559982),
        (521, 17063003863119921987),
        (4, 4549470614421176727),
    ];
}
