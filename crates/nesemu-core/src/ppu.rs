//! The 2C02: the NTSC console's picture.
//!
//! Ported from Nestopia's `NstPpu.cpp` and `NstPpu.hpp` (`ATTRIBUTION.md`), with its model of time:
//! the PPU stands still until something could see it, and then catches up. What each dot does,
//! and in which order, is the base's. The registers that the processor uses are with the
//! console, since reaching them also does DMA.
//!
//! This is the exact version, one dot at a time. A faster one has to agree with it.

use forge_state::{StateIo, Stateful};

use crate::{
    board::Board,
    cpu::{Clock, NEVER, Wires},
    region::Region,
};

/// Master clocks in one dot of an NTSC console. [`Board::DOT`] is this console's.
pub const DOT: Clock = 4;
/// Dots in a line.
pub const LINE: Clock = 341;
/// The picture's width.
pub const WIDTH: usize = 256;
/// The picture's height.
pub const HEIGHT: usize = 240;

/// The line before the first one that is drawn.
const PRE_RENDER: i32 = -1;
/// The lines after the last one that is drawn.
const VBLANK: i32 = 240;

// A frame starts with vertical blanking, and an odd frame in which something is drawn is a dot
// shorter, on NTSC alone. `Region` has the numbers.
/// When vertical blanking ends on an NTSC console.
pub const VBLANK_END: Clock = Region::Ntsc.vblank_end();
/// How long a frame of an NTSC console is.
pub const FRAME: Clock = Region::Ntsc.frame();

/// Whether a frame can be this long. No length is both NTSC's and another console's, but PAL and
/// Dendy have the same ones.
pub fn is_frame(region: Region, clocks: Clock) -> bool {
    clocks == region.frame()
        || clocks == BOOT_FRAME * region.dot()
        || region == Region::Ntsc && clocks == region.frame() - region.dot()
}

/// How long the first frame after power-on is, in dots.
const BOOT_FRAME: Clock = 240 * LINE + 312;

// Where the PPU is, when that is not a dot of a line from 0 to 340. The pre-render line has its
// first 320 dots here, so that they cannot be taken for a line that is drawn.
const PRE: Clock = LINE;
const VBLANK_0: Clock = 681;
const VBLANK_1: Clock = 682;
const VBLANK_2: Clock = 684;
const BOOT: Clock = 685;

/// Bits of `$2000`.
pub mod ctrl {
    /// `$2007` moves down a row, and not to the next byte.
    pub const DOWN: u8 = 0x04;
    /// Sprites use the second pattern table.
    pub const SPRITE_TABLE: u8 = 0x08;
    /// The background uses the second pattern table.
    pub const BACKGROUND_TABLE: u8 = 0x10;
    /// Sprites are 16 lines high.
    pub const TALL: u8 = 0x20;
    /// Vertical blanking causes an NMI.
    pub const NMI: u8 = 0x80;
}

/// Bits of `$2001`.
pub mod mask {
    /// Only greys are shown.
    pub const GREY: u8 = 0x01;
    /// The background is shown in the leftmost 8 dots too.
    pub const BACKGROUND_LEFT: u8 = 0x02;
    /// Sprites are shown in the leftmost 8 dots too.
    pub const SPRITES_LEFT: u8 = 0x04;
    /// The background is shown.
    pub const BACKGROUND: u8 = 0x08;
    /// Sprites are shown.
    pub const SPRITES: u8 = 0x10;
    /// Either is shown, so the PPU fetches.
    pub const RENDERING: u8 = BACKGROUND | SPRITES;
    /// Colours are tinted.
    pub const EMPHASIS: u8 = 0xe0;
}

/// Bits of the status, of which `$2002` returns the low eight.
pub mod status {
    /// More than eight sprites were found on a line, as the chip looks for them.
    pub const OVERFLOW: u16 = 0x20;
    /// Sprite 0 was drawn over the background.
    pub const SPRITE_0: u16 = 0x40;
    /// Vertical blanking began.
    pub const VBLANK: u16 = 0x80;
    /// It begins at the next dot, unless `$2002` is read now.
    pub const VBLANK_NEXT: u16 = 0x100;
}

/// What sprite evaluation does on the next odd dot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    Y,
    Tile,
    Attributes,
    X,
    Overflow,
    Overflow1,
    Overflow2,
    Overflow3,
    Done,
}

/// One of the eight units that draw a sprite. It counts down to the sprite's first dot.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Unit {
    counter: u8,
    /// How many dots were drawn: 8 when there is nothing to draw.
    shift: u8,
    /// 3 if the sprite is behind the background.
    behind: u8,
    /// 3 if this is sprite 0.
    zero: u8,
    palette: u8,
    pixels: [u8; 8],
}

/// What a line was drawn from, all but what has a [`Changed`] of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Key {
    /// The address, the fine scroll and the name tables.
    scroll: [u8; 5],
    /// The masks, and which pattern table the background has.
    shown: [u8; 5],
    /// The two tiles that were fetched before it.
    tiles: [u8; 16],
    banks: [u32; 4],
}

/// A line of the picture, and what it came from. If that is still the same, so is the line.
#[derive(Clone, Copy, Debug, Default)]
struct Kept {
    /// The frame that it was drawn in, or found to be the same.
    frame: u64,
    /// When it was drawn, as [`Changed`] counts.
    at: u64,
    key: Key,
    active: usize,
    units: [Unit; 8],
    /// Whether sprite 0 was over the background.
    hit: bool,
}

/// When memory that lines are drawn from last changed. Time is the number of changes.
#[derive(Clone, Debug)]
struct Changed {
    now: u64,
    /// For each row of tiles in each name table.
    rows: [[u64; 32]; 4],
    /// For each KiB of patterns. Some share one.
    patterns: [u64; 32],
    colors: u64,
}

/// The lines of the last frame. None of this is saved, and a state that is loaded ends it.
#[derive(Clone, Debug)]
struct Lines {
    /// The frame's number, to know which lines are from the one before.
    frame: u64,
    kept: [Kept; HEIGHT],
    changed: Changed,
    /// Which sprites intersect each visible line, one bit per OAM entry.
    oam_rows: [u64; HEIGHT],
    /// Whether `oam_rows` must be rebuilt before the next fast line.
    oam_rows_dirty: bool,
}

/// The base's value for "OAM is not corrupted".
const NOT_CORRUPT: u8 = 0xff;

/// Where memory is addressed, and the address it starts again from: `v`, `t`, `x` and `w`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scroll {
    /// The address in use.
    pub address: u16,
    /// What the processor sets, and what each line and frame start from.
    pub latch: u16,
    /// The dot in a tile where a line starts.
    pub fine_x: u8,
    /// Whether the next write to `$2005` or `$2006` is the second one.
    pub second: bool,
}

impl Scroll {
    /// Moves to the next tile.
    #[inline(always)]
    pub fn next_x(&mut self) {
        if self.address & 0x1f == 0x1f {
            self.address ^= 0x041f;
        } else {
            self.address += 1;
        }
    }

    #[inline(always)]
    fn reset_x(&mut self) {
        self.address = self.address & !0x041f | self.latch & 0x041f;
    }

    /// Moves to the next line.
    #[inline(always)]
    pub fn next_y(&mut self) {
        if self.address & 0x7000 != 0x7000 {
            self.address += 0x1000;
            return;
        }
        match self.address & 0x03e0 {
            0x03a0 => self.address = (self.address ^ 0x0800) & !0x73e0,
            0x03e0 => self.address &= !0x73e0,
            _ => self.address = (self.address & !0x7000) + 0x20,
        }
    }
}

/// The address bus, whose low half is also the data bus.
#[derive(Clone, Copy, Debug, Default)]
pub struct MemoryBus {
    /// The address that was put out last.
    pub address: u16,
    /// Its low half, as the latch outside of the chip holds it.
    pub latch: u8,
    /// What was read last.
    pub data: u8,
    pattern: u16,
}

impl MemoryBus {
    /// The address that memory sees: the high half, and what the latch holds.
    #[inline(always)]
    pub fn seen(&self) -> u16 {
        self.address & 0xff00 | u16::from(self.latch)
    }
}

/// The background's shift registers, as sixteen dots that are drawn in a ring.
#[derive(Clone, Copy, Debug, Default)]
struct Tiles {
    pattern: [u8; 2],
    attribute: u8,
    /// Whether there is a tile to load. Without one, the chip shifts in what is on its input.
    fetched: bool,
    /// Where the next tile goes: 0 or 8.
    index: usize,
    pixels: [u8; 16],
}

#[derive(Clone, Debug)]
struct Sprites {
    phase: Phase,
    /// How many sprites were looked at on this line.
    index: u8,
    /// Where the next byte of secondary OAM goes.
    write: usize,
    /// How many bytes of it are in use, until it is next cleared.
    used: usize,
    /// The row that gets a copy of row 0, or [`NOT_CORRUPT`].
    corrupt: u8,
    address: u8,
    /// The address secondary OAM is read at. It only moves on dots that run.
    second_address: u8,
    second_full: bool,
    zero_in_line: bool,
    units: [Unit; 8],
    /// The units from here on have nothing to draw.
    active: usize,
}

/// Where the line is.
enum Next {
    /// Go on from the new dot.
    Dot,
    /// A line of this many dots ended.
    Line(Clock),
    /// The pre-render line got to dot 320.
    PreRender,
    /// There is nothing more to do in this frame.
    Frame,
}

/// What a board can know of the PPU.
#[derive(Clone, Copy, Debug, Default)]
pub struct View {
    /// Whether it draws, outside of vertical blanking: `$2001`.
    pub on: bool,
    /// Whether sprites are 16 lines tall.
    pub tall: bool,
    /// Whether it is after the last line and before the pre-render line.
    pub blank: bool,
    /// Whether its line is one that is seen.
    pub visible: bool,
    /// Whether this frame is a dot shorter, as it is now.
    pub short: bool,
}

/// The PPU.
#[derive(Clone, Debug)]
pub struct Ppu {
    /// `$2000`.
    pub ctrl: u8,
    /// `$2001`.
    pub mask: u8,
    /// `$2002`, and whether vertical blanking is about to begin.
    pub status: u16,
    /// `$2003`.
    pub oam_address: u8,
    /// Where memory is addressed.
    pub scroll: Scroll,
    /// The bus to pattern memory and name tables.
    pub bus: MemoryBus,
    /// Until when sprites may be fetched in ways that their tiles do not show, as something was
    /// written while the PPU drew. It is only for what is worked out ahead, and not saved.
    pub careful_until: Clock,
    /// How far the last read of `$2002` would have made it catch up, if it did not have to. What
    /// depends on where the PPU is catches up with that first. It is not saved.
    pub owed: Clock,
    /// What [`Ppu::find_still`] found, or 0 when that has to be done again. It is not saved.
    pub still_until: Clock,
    /// The byte of OAM that the chip has in hand, which `$2004` returns while it draws.
    pub oam_data: u8,
    /// The sprites: 64 of four bytes.
    pub oam: Box<[u8; 256]>,
    /// The sprites of the line.
    pub second_oam: [u8; 32],
    /// The palette's memory.
    pub palette: [u8; 32],
    /// The line.
    pub line: i32,
    /// Registers ignore writes before this moment.
    pub listens_at: Clock,
    /// The picture: a colour (6 bits) and the tint (3 bits above it) for each dot.
    pub picture: Box<[u16; WIDTH * HEIGHT]>,
    /// Where the PPU is, in master clocks. While it catches up, the dot it runs to instead.
    count: Clock,
    dot: Clock,
    /// Dots before this line, since the frame began.
    line_start: Clock,
    odd: bool,
    tiles: Tiles,
    background_mask: u8,
    sprite_mask: u8,
    /// The masks in the leftmost 8 dots, and in the others.
    background_show: [u8; 2],
    sprite_show: [u8; 2],
    sprites: Sprites,
    sprite_height: u32,
    /// The palette as it is shown.
    colors: [u16; 32],
    target: usize,
    /// Makes no picture, but all that a program can see.
    pub headless: bool,
    /// Extra idle scanlines inserted before VBlank (`0` = stock hardware). Not saved.
    pub extra_scanlines: u16,
    /// When `true`, renders sprites beyond the hardware 8-per-scanline cap. Not saved.
    pub no_sprite_limit: bool,
    /// Additional sprite units beyond the hardware 8-sprite cap (empty when disabled).
    extra_units: Vec<Unit>,
    region: Region,
    lines: Box<Lines>,
}

impl Default for Ppu {
    fn default() -> Self {
        Self::new()
    }
}

impl Ppu {
    /// A PPU that was just turned on. The memory's contents are the base's.
    pub fn new() -> Self {
        Self::new_in(Region::Ntsc)
    }

    /// A PPU that was just turned on, in this kind of console.
    pub fn new_in(region: Region) -> Self {
        let mut ppu = Self {
            ctrl: 0,
            mask: 0,
            status: 0,
            oam_address: 0,
            scroll: Scroll::default(),
            bus: MemoryBus::default(),
            careful_until: 0,
            owed: 0,
            still_until: 0,
            oam_data: 0,
            oam: Box::new([0xff; 256]),
            second_oam: [0xff; 32],
            palette: [
                0x09, 0x01, 0x00, 0x01, 0x00, 0x02, 0x02, 0x0d, 0x08, 0x10, 0x08, 0x24, 0x00, 0x00,
                0x04, 0x2c, 0x09, 0x01, 0x34, 0x03, 0x00, 0x04, 0x00, 0x14, 0x08, 0x3a, 0x00, 0x02,
                0x00, 0x20, 0x2c, 0x08,
            ],
            line: VBLANK,
            listens_at: 0,
            picture: Box::new([0; WIDTH * HEIGHT]),
            count: NEVER,
            dot: BOOT,
            line_start: 0,
            odd: false,
            tiles: Tiles { index: 8, ..Tiles::default() },
            background_mask: 0,
            sprite_mask: 0,
            background_show: [0; 2],
            sprite_show: [0; 2],
            sprites: Sprites {
                phase: Phase::Idle,
                index: 0,
                write: 0,
                used: 0,
                corrupt: NOT_CORRUPT,
                address: 0,
                second_address: 0,
                second_full: false,
                zero_in_line: false,
                units: [Unit::default(); 8],
                active: 0,
            },
            sprite_height: 8,
            colors: [0; 32],
            target: 0,
            headless: false,
            extra_scanlines: 0,
            no_sprite_limit: false,
            extra_units: Vec::new(),
            region,
            lines: Box::new(Lines {
                frame: 2,
                kept: [Kept::default(); HEIGHT],
                changed: Changed { now: 0, rows: [[0; 32]; 4], patterns: [0; 32], colors: 0 },
                oam_rows: [0; HEIGHT],
                oam_rows_dirty: true,
            }),
        };
        ppu.update_colors(ppu.mask);
        ppu
    }

    /// Whether the chip fetches and draws at this moment, and so owns its memory.
    #[inline(always)]
    pub fn is_drawing(&self) -> bool {
        self.mask & mask::RENDERING != 0 && self.line != VBLANK
    }

    /// Presses the reset button. The palette, the address in use and the picture stay, and
    /// registers do not listen for a frame.
    pub fn reset(&mut self) {
        let fresh = Self::new();
        let old = std::mem::replace(self, fresh);
        self.scroll.address = old.scroll.address;
        self.oam_address = old.oam_address;
        self.palette = old.palette;
        self.odd = old.odd;
        self.picture = old.picture;
        self.headless = old.headless;
        self.extra_scanlines = old.extra_scanlines;
        self.no_sprite_limit = old.no_sprite_limit;
        self.region = old.region;
        self.listens_at = NEVER;
        self.update_colors(self.mask);
    }

    /// Enables or disables rendering sprites beyond the hardware 8-per-scanline limit.
    pub fn set_no_sprite_limit(&mut self, on: bool) {
        if self.no_sprite_limit != on {
            self.no_sprite_limit = on;
            self.extra_units.clear();
            self.forget_lines();
        }
    }

    /// What a board can know of it.
    #[inline(always)]
    pub fn view(&self) -> View {
        let on = self.mask & mask::RENDERING != 0;
        View {
            on,
            tall: self.ctrl & ctrl::TALL != 0,
            blank: self.line == VBLANK,
            visible: (0..VBLANK).contains(&self.line),
            short: on && self.odd,
        }
    }

    /// Where the PPU is, in master clocks since the frame began.
    #[inline(always)]
    pub fn position(&self) -> Clock {
        (self.line_start + self.dot) * self.region.dot()
    }

    /// The dot that it is on.
    pub fn dot(&self) -> Clock {
        self.dot
    }

    /// Turns a moment into a dot of the line that the PPU is on. It can be in another line.
    pub fn dot_at(&self, at: Clock) -> Clock {
        self.dots(at).wrapping_sub(self.line_start)
    }

    /// How many dots there are in this time. The base rounds it up on PAL, where a cycle is not a
    /// whole number of dots, and on Dendy.
    #[inline(always)]
    fn dots(&self, at: Clock) -> Clock {
        if self.region.dot() == 5 { at.div_ceil(5) } else { at >> 2 }
    }

    /// Starts a frame, and says how long it is.
    pub fn begin_frame(&mut self, wires: &mut Wires) {
        let region = wires.region();
        self.region = region;
        // Only an NTSC console has odd frames.
        self.odd = region == Region::Ntsc && !self.odd;
        self.target = 0;
        self.lines.frame += 1;
        self.careful_until = 0;
        self.owed = 0;
        self.still_until = 0;
        self.extra_units.clear();
        let boot = BOOT_FRAME * wires.dot;
        let extra = Clock::from(self.extra_scanlines) * LINE * wires.dot;
        let (at, frame) = if self.dot == PRE {
            (region.vblank_end(), region.frame() + extra)
        } else {
            (boot, boot)
        };
        self.line_start = (at / wires.dot).wrapping_sub(self.dot);
        self.count = at;
        wires.set_frame(frame);
    }

    /// Draws the rest of the frame.
    pub fn end_frame<B: Board>(&mut self, wires: &mut Wires, board: &mut B) {
        if self.count != NEVER {
            self.count = NEVER;
            self.run(wires, board);
        }
    }

    /// Catches up with a moment, if it is ahead.
    #[inline(always)]
    pub fn run_to<B: Board>(&mut self, wires: &mut Wires, board: &mut B, at: Clock) {
        if self.count < at {
            self.count = self.dot_at(at);
            self.run(wires, board);
        }
    }

    /// Until when `$2002` stays as it is, if nothing is written until then and it is not read. It
    /// can be too early, and never too late. It does not depend on what the board has.
    ///
    /// Sprite 0 can only be hit in the lines after those that find it, and not before its place in
    /// them. Too many sprites are only found in a line that has at least 8, from dot 64 on.
    pub fn find_still(&self, frame: Clock) -> Clock {
        let now = self.position();
        // The line before the first clears it, and can make the frame shorter.
        if self.dot >= PRE
            || !(0..VBLANK).contains(&self.line)
            || now < self.careful_until
            || self.oam_address != 0
            || self.sprites.corrupt != NOT_CORRUPT
        {
            return now;
        }
        // At the frame's end comes vertical blanking, which the last instructions can see.
        let mut until = frame.saturating_sub(16 * self.region.dot());
        if self.mask & mask::RENDERING == 0 {
            return until;
        }
        let line = self.line as Clock;
        let start = |n: Clock| (self.line_start + (n - line) * LINE) * self.region.dot();
        if self.status & status::SPRITE_0 == 0 {
            let units = &self.sprites.units[..self.sprites.active.min(8)];
            if units.iter().any(|unit| unit.zero != 0 && unit.shift < 8) {
                return now;
            }
            if self.sprites.zero_in_line {
                until = until.min(start(line + 1));
            }
            let [y, _, _, x] = [0, 1, 2, 3].map(|i| Clock::from(self.oam[i]));
            if line < y + self.sprite_height {
                until = until.min(start(line.max(y) + 1) + x * self.region.dot());
            }
        }
        if self.status & status::OVERFLOW == 0 {
            let mut more = [0i8; HEIGHT + 1];
            for sprite in self.oam.as_chunks::<4>().0 {
                let y = usize::from(sprite[0]);
                if y < HEIGHT {
                    more[y] += 1;
                    more[(y + self.sprite_height as usize).min(HEIGHT)] -= 1;
                }
            }
            let from = if self.dot <= 256 { line } else { line + 1 };
            let mut found = 0;
            for (n, more) in (0..).zip(&more[..HEIGHT]) {
                found += more;
                if n >= from && found >= 8 {
                    until = until.min(start(n) + 64 * self.region.dot());
                    break;
                }
            }
        }
        until
    }

    /// Until when address line 12 cannot rise and count as often as this, if nothing is written
    /// until then. It can be too early, and never too late: it is for boards with
    /// [`Board::LINES`], which do not count a rise within 16 dots of the one before.
    ///
    /// The background's 32 tiles and the 2 that are fetched ahead are 8 dots apart, as are the 8
    /// sprites from dot 260. So of those that are in the upper table, only the first can count,
    /// and sprites only count more often, at most 4 times, when some are in each table.
    pub fn quiet_until(&self, rises: u32) -> Clock {
        let drawing = self.mask & mask::RENDERING != 0 && self.count != NEVER;
        if rises == u32::MAX || !drawing || self.dot >= VBLANK_0 {
            return NEVER;
        }
        let dot = if self.dot >= PRE { self.dot - PRE } else { self.dot };
        let start = self.line_start + self.dot - dot;
        let background = self.ctrl & ctrl::BACKGROUND_TABLE != 0;
        let upper = self.ctrl & ctrl::SPRITE_TABLE != 0;
        let tall = self.ctrl & ctrl::TALL != 0;
        let odd = |sprites: &[u8]| sprites.as_chunks::<4>().0.iter().all(|s| s[1] & 1 != 0);
        // Tall sprites choose their own table, and those that are not there have the upper one.
        let mixed = tall
            && (self.oam_address & 3 != 0
                || self.position() < self.careful_until
                || !odd(&self.oam[..])
                || !odd(&self.second_oam[..]));
        // How many can count in each line after this one, and after how many more in this one;
        // and at which dot the first of a line can be.
        let (each, extra, first) = match (background, upper || tall) {
            (false, false) => return NEVER,
            (false, true) => (if mixed { 4 } else { 1 }, 0, 260),
            (true, false) => (1, 1, 324),
            (true, true) => (6, 0, 0),
        };
        let rises = rises.max(1);
        if rises <= each + extra && (extra != 0 || dot >= first) {
            return self.position();
        }
        // The line before the first is a dot shorter in some frames.
        let lines = (rises - 1 - extra) / each;
        (start + lines * (LINE - 1) + first) * self.region.dot()
    }

    /// Whether a frame's work is done, so that nothing is left to catch up with.
    pub fn is_done(&self) -> bool {
        self.count == NEVER
    }

    /// The palette as it is shown with this `$2001`, which can be one that is still to come.
    pub fn update_colors(&mut self, with: u8) {
        let before = self.colors;
        for i in 0..32 {
            self.colors[i] = shown(self.palette[i], with);
        }
        if self.colors != before {
            self.colors_changed();
        }
    }

    fn colors_changed(&mut self) {
        let changed = &mut self.lines.changed;
        changed.now += 1;
        changed.colors = changed.now;
    }

    /// A byte of this name table changes.
    pub fn name_changed(&mut self, table: u8, address: u16) {
        let changed = &mut self.lines.changed;
        changed.now += 1;
        let rows = &mut changed.rows[usize::from(table & 3)];
        let at = usize::from(address & 0x3ff);
        rows[at >> 5] = changed.now;
        // Each row of attributes is for four rows of tiles.
        if at >= 0x3c0 {
            rows[(at >> 3 & 7) * 4..][..4].fill(changed.now);
        }
    }

    /// A byte of this KiB of patterns changes.
    pub fn pattern_changed(&mut self, bank: u32) {
        let changed = &mut self.lines.changed;
        changed.now += 1;
        changed.patterns[bank as usize & 31] = changed.now;
    }

    /// All that lines are drawn from can have changed, as a state was loaded.
    pub fn forget_lines(&mut self) {
        self.lines.frame += 2;
    }

    /// Writes the palette. The first colour of each sprite palette is the background's.
    pub fn write_palette(&mut self, address: u16, data: u8) {
        let i = usize::from(address & 0x1f);
        let color = shown(data, self.mask);
        if self.colors[i] != color || i & 3 == 0 && self.colors[i ^ 0x10] != color {
            self.colors_changed();
        }
        self.palette[i] = data;
        self.colors[i] = color;
        if i & 3 == 0 {
            self.palette[i ^ 0x10] = data;
            self.colors[i ^ 0x10] = color;
        }
    }

    /// Marks the cached per-line OAM visibility map dirty after OAM changes.
    #[inline(always)]
    pub fn oam_changed(&mut self) {
        self.lines.oam_rows_dirty = true;
    }

    /// Sets what `$2000` says about sprites.
    pub fn update_sprite_height(&mut self, ctrl: u8) {
        let height = if ctrl & ctrl::TALL != 0 { 16 } else { 8 };
        if self.sprite_height != height {
            self.sprite_height = height;
            self.lines.oam_rows_dirty = true;
        }
    }

    /// Sets what `$2001` shows, from the dot the PPU is on.
    pub fn update_shown(&mut self, new: u8) {
        let full = |set: bool| if set { 0xff } else { 0 };
        let background = new & mask::BACKGROUND != 0;
        let sprites = new & mask::SPRITES != 0;
        self.background_show =
            [full(background), full(background && new & mask::BACKGROUND_LEFT != 0)];
        self.sprite_show = [full(sprites), full(sprites && new & mask::SPRITES_LEFT != 0)];
        let left = usize::from(self.dot.wrapping_sub(8) >= 256 - 16);
        self.background_mask = self.background_show[left];
        self.sprite_mask = self.sprite_show[left];
    }

    /// Drawing stops in the middle of a line. A row of OAM is corrupted when it goes on.
    pub fn stop_drawing(&mut self) {
        if self.line != VBLANK {
            let at = match self.dot {
                0..64 => self.dot >> 1,
                64..256 => self.sprites.write as Clock & 0x1f,
                256..320 => ((self.dot - 256) >> 3) * 4,
                _ => 0,
            };
            self.sprites.corrupt = at as u8;
        }
    }

    /// Puts an address on the bus. Its low half is latched outside of the chip.
    #[inline(always)]
    pub fn open<B: Board>(&mut self, wires: &mut Wires, board: &mut B, address: u16) {
        self.bus.address = address;
        self.bus.latch = address as u8;
        board.address_changed(wires, address, self.position());
    }

    #[inline(always)]
    fn open_name<B: Board>(&mut self, wires: &mut Wires, board: &mut B) {
        self.open(wires, board, 0x2000 | self.scroll.address & 0x0fff);
    }

    #[inline(always)]
    fn fetch_name<B: Board>(&mut self, board: &mut B) {
        self.bus.data = board.name(self.bus.seen());
        self.bus.pattern = u16::from(self.bus.data) << 4
            | self.scroll.address >> 12
            | u16::from(self.ctrl & ctrl::BACKGROUND_TABLE) << 8;
    }

    #[inline(always)]
    fn open_attribute<B: Board>(&mut self, wires: &mut Wires, board: &mut B) {
        let v = self.scroll.address;
        self.open(wires, board, 0x23c0 | v & 0x0c00 | v >> 4 & 0x38 | v >> 2 & 7);
    }

    #[inline(always)]
    fn fetch_attribute<B: Board>(&mut self, board: &mut B) {
        let v = self.scroll.address;
        self.bus.data = board.name(self.bus.seen() & 0x0c3f | 0x03c0);
        self.tiles.attribute = self.bus.data >> (v & 2 | v >> 4 & 4);
    }

    #[inline(always)]
    fn fetch_pattern<B: Board>(&mut self, board: &mut B) -> u8 {
        self.bus.data = board.pattern(self.bus.seen() & 0x1fff);
        self.bus.data
    }

    #[inline(always)]
    fn fetch_background_0<B: Board>(&mut self, board: &mut B) {
        let pattern = self.fetch_pattern(board);
        self.tiles.pattern = [pattern >> 1 & 0x55, pattern & 0x55];
    }

    #[inline(always)]
    fn fetch_background_1<B: Board>(&mut self, board: &mut B) {
        let pattern = self.fetch_pattern(board);
        self.tiles.fetched = true;
        self.tiles.pattern[0] |= pattern & 0xaa;
        self.tiles.pattern[1] |= pattern << 1 & 0xaa;
    }

    /// Loads the next eight dots. If the tile was not fetched, they are what the registers'
    /// inputs have: 0 in the low plane and 1 in the high one.
    #[inline(always)]
    fn load_tile(&mut self, at: usize) {
        let palette = (self.tiles.attribute & 3) << 2;
        let mut pixels = [palette | 2; 8];
        if self.tiles.fetched {
            self.tiles.fetched = false;
            for (i, pixel) in pixels.iter_mut().enumerate() {
                let bits = self.tiles.pattern[i & 1] >> (6 - (i & 6)) & 3;
                *pixel = if bits == 0 { 0 } else { palette | bits };
            }
        }
        self.tiles.pixels[at & 8..][..8].copy_from_slice(&pixels);
    }

    #[inline(always)]
    fn step_second(&mut self, steps: u8) {
        for _ in 0..steps {
            if !self.sprites.second_full {
                self.sprites.second_address = (self.sprites.second_address + 1) & 0x1f;
                self.sprites.second_full = self.sprites.second_address == 0;
            }
        }
    }

    #[inline(always)]
    fn reset_second(&mut self) {
        self.sprites.second_address = 0;
        self.sprites.second_full = false;
    }

    fn corrupt_oam(&mut self) {
        let row = usize::from(self.sprites.corrupt) * 8;
        self.sprites.corrupt = NOT_CORRUPT;
        if row != 0 {
            self.oam.copy_within(0..8, row);
            self.lines.oam_rows_dirty = true;
        }
    }

    #[inline(always)]
    fn evaluate_even(&mut self) {
        self.oam_data =
            if self.dot >= 64 { self.oam[usize::from(self.sprites.address)] } else { 0xff };
        if self.sprites.corrupt != NOT_CORRUPT {
            self.corrupt_oam();
        }
    }

    #[inline(always)]
    fn is_in_line(&self, y: u8) -> bool {
        (self.line as u32).wrapping_sub(u32::from(y)) < self.sprite_height
    }

    /// With nowhere to write, the chip reads secondary OAM instead.
    #[inline(always)]
    fn read_second(&mut self) {
        self.oam_data = self.second_oam[self.sprites.write & 0x1f];
    }

    #[inline(always)]
    fn evaluate_odd(&mut self) {
        if self.dot < 64 {
            self.second_oam[(self.dot >> 1) as usize & 0x1f] = 0xff;
        }
        if self.sprites.phase != Phase::Idle {
            self.evaluate();
        }
    }

    fn evaluate(&mut self) {
        let data = self.oam_data;
        let hit = self.is_in_line(data);
        let s = &mut self.sprites;
        match s.phase {
            Phase::Idle => {}
            Phase::Y => {
                s.index += 1;
                // It is written before the chip knows whether it keeps it.
                if let Some(byte) = self.second_oam.get_mut(s.write) {
                    *byte = data;
                }
                if hit {
                    s.address = s.address.wrapping_add(1);
                    s.phase = Phase::Tile;
                    self.step_second(1);
                } else if s.index == 64 {
                    s.address = 0;
                    s.phase = Phase::Done;
                } else {
                    s.address = s.address.wrapping_add(4) & 0xfc;
                }
            }
            Phase::Tile | Phase::Attributes => {
                let (byte, next) =
                    if s.phase == Phase::Tile { (1, Phase::Attributes) } else { (2, Phase::X) };
                self.second_oam[(s.write + byte) & 0x1f] = data;
                s.address = s.address.wrapping_add(1);
                s.phase = next;
                self.step_second(1);
            }
            Phase::X => {
                self.second_oam[(s.write + 3) & 0x1f] = data;
                s.write += 4;
                s.used = (s.used + 4).min(32);
                if s.index == 64 {
                    s.address = 0;
                    s.phase = Phase::Done;
                } else {
                    s.phase = if s.write == 32 { Phase::Overflow } else { Phase::Y };
                    s.zero_in_line |= s.index == 1;
                    // The X position is compared like a Y position, too.
                    s.address = s.address.wrapping_add(1);
                    if !hit {
                        s.address &= 0xfc;
                    }
                }
                self.step_second(1);
            }
            Phase::Overflow => {
                if hit {
                    s.phase = Phase::Overflow1;
                    s.address = s.address.wrapping_add(1);
                    self.status |= status::OVERFLOW;
                } else {
                    // The chip's bug: it also moves to the next byte of the sprite.
                    s.address = (s.address.wrapping_add(4) & 0xfc)
                        .wrapping_add(s.address.wrapping_add(1) & 3);
                    if s.address <= 5 {
                        s.phase = Phase::Done;
                        s.address &= 0xfc;
                    }
                }
                self.read_second();
            }
            Phase::Overflow1 | Phase::Overflow2 => {
                s.phase =
                    if s.phase == Phase::Overflow1 { Phase::Overflow2 } else { Phase::Overflow3 };
                s.address = s.address.wrapping_add(1);
                self.read_second();
            }
            Phase::Overflow3 => {
                s.phase = Phase::Done;
                s.address =
                    if hit { s.address.wrapping_add(4) } else { s.address.wrapping_add(1) & 0xfc };
                self.read_second();
            }
            Phase::Done => {
                s.address = s.address.wrapping_add(4);
                self.read_second();
            }
        }
    }

    /// The line that sprites are fetched for. The chip compares only its low eight bits, so the
    /// pre-render line, 261, is line 5, or 55 on PAL and Dendy, where it is 311.
    #[inline(always)]
    fn sprite_line(&self) -> u32 {
        let pre_render = self.region.lines() - 1;
        if self.line == PRE_RENDER { pre_render & 0xff } else { self.line as u32 }
    }

    /// Where the pattern of a sprite that is not there is fetched.
    fn no_sprite_address(&self) -> u16 {
        if self.ctrl & (ctrl::SPRITE_TABLE | ctrl::TALL) != 0 { 0x1ff0 } else { 0x0ff0 }
    }

    fn sprite_address(&self, sprite: [u8; 4]) -> u16 {
        let [y, tile, attributes, _] = sprite;
        let flip = if attributes & 0x80 != 0 { 0xf } else { 0 };
        let row = self.sprite_line().wrapping_sub(u32::from(y)) as u16 ^ flip;
        let base = if self.ctrl & ctrl::TALL != 0 {
            u16::from(tile & 1) << 12 | u16::from(tile & 0xfe) << 4 | (row & 8) << 1
        } else {
            u16::from(self.ctrl & ctrl::SPRITE_TABLE) << 9 | u16::from(tile) << 4
        };
        base | row & 7
    }

    /// The sprite that secondary OAM's address is at. Three of its four steps were made. When
    /// the address has stopped, all four bytes are the one it stopped at.
    #[inline(always)]
    fn second_sprite(&self) -> [u8; 4] {
        let s = &self.sprites;
        if s.second_full {
            return [self.second_oam[usize::from(s.second_address & 0x1f)]; 4];
        }
        let base = usize::from(s.second_address).wrapping_sub(3);
        [0, 1, 2, 3].map(|i| self.second_oam[base.wrapping_add(i) & 0x1f])
    }

    /// Each fetch replaces one unit. Those it does not reach keep what they have.
    fn load_unit(&mut self, slot: usize, planes: Option<[u8; 2]>, sprite: [u8; 4]) {
        let s = &mut self.sprites;
        s.active = s.active.max(slot + 1);
        let unit = &mut s.units[slot & 7];
        let [low, high] = planes.unwrap_or_default();
        if low | high == 0 {
            unit.counter = 0;
            unit.shift = 8;
            return;
        }
        let [_, _, attributes, x] = sprite;
        for (i, pixel) in unit.pixels.iter_mut().enumerate() {
            let bit = if attributes & 0x40 != 0 { i } else { 7 - i };
            *pixel = low >> bit & 1 | (high >> bit & 1) << 1;
        }
        let three = |set: bool| if set { 3 } else { 0 };
        unit.counter = x;
        unit.shift = 0;
        unit.palette = 0x10 | (attributes & 3) << 2;
        unit.behind = three(attributes & 0x20 != 0);
        unit.zero = three(slot == 0 && s.zero_in_line);
    }

    /// Draws a dot. Sprite 0 is never found on the last one.
    #[inline(always)]
    fn draw<const LAST: bool>(&mut self) {
        let x = self.dot as usize;
        self.dot += 1;
        let mut pixel =
            self.tiles.pixels[(x + usize::from(self.scroll.fine_x)) & 15] & self.background_mask;
        let mut taken = false;
        // Each unit moves on at each dot, also when another one has the pixel.
        let active = self.sprites.active.min(8);
        for unit in &mut self.sprites.units[..active] {
            if unit.counter != 0 {
                unit.counter -= 1;
                continue;
            }
            if unit.shift == 8 {
                continue;
            }
            let sprite = unit.pixels[usize::from(unit.shift & 7)] & self.sprite_mask;
            unit.shift += 1;
            if sprite != 0 && !taken {
                taken = true;
                if !LAST && pixel & unit.zero != 0 {
                    self.status |= status::SPRITE_0;
                }
                if pixel & unit.behind == 0 {
                    pixel = unit.palette + sprite;
                }
            }
        }
        if !self.extra_units.is_empty() {
            for unit in &mut self.extra_units {
                if unit.counter != 0 {
                    unit.counter -= 1;
                    continue;
                }
                if unit.shift == 8 {
                    continue;
                }
                let sprite = unit.pixels[usize::from(unit.shift & 7)] & self.sprite_mask;
                unit.shift += 1;
                if sprite != 0 && !taken {
                    taken = true;
                    if pixel & unit.behind == 0 {
                        pixel = unit.palette + sprite;
                    }
                }
            }
        }
        self.put(self.colors[usize::from(pixel & 0x1f)]);
    }

    #[inline(always)]
    fn put(&mut self, color: u16) {
        if let Some(target) = self.picture.get_mut(self.target) {
            *target = color;
        }
        self.target += 1;
    }

    /// Runs to the dot in `count`, and leaves there where the PPU then is. That can be a dot
    /// later, as some steps are two dots. At least one step is always made.
    #[inline(never)]
    fn run<B: Board>(&mut self, wires: &mut Wires, board: &mut B) {
        let rendering = self.mask & mask::RENDERING != 0;
        loop {
            let fast = (!B::WATCHES || B::LINES) && !B::SEES_PPU && rendering && self.dot == 0;
            if fast && self.can_draw_line() {
                if self.lines.oam_rows_dirty {
                    self.sort_sprites();
                    self.lines.oam_rows_dirty = false;
                }
                let whole = self.count >= LINE && self.line < VBLANK - 1;
                // With `shadow`, each line that is drawn at once is drawn dot by dot too.
                #[cfg(feature = "shadow")]
                let shadow = {
                    let (mut ppu, mut board, mut wires) =
                        (self.clone(), board.clone(), wires.clone());
                    while ppu.dot < 256 {
                        ppu.step_visible(&mut wires, &mut board);
                    }
                    if whole {
                        while !matches!(ppu.step_on(&mut wires, &mut board), Next::Line(_)) {}
                        ppu.dot = 0;
                    }
                    (ppu, board, wires.irq_at)
                };
                if B::LINES {
                    self.rise_for_tiles(wires, board);
                }
                self.draw_line(board, self.lines.oam_rows[self.line as usize]);
                if whole {
                    self.finish_line(wires, board);
                }
                #[cfg(feature = "shadow")]
                {
                    let (ppu, mut other, irq_at) = shadow;
                    self.compare(ppu);
                    if B::LINES {
                        let saved = |board: &mut B| {
                            let mut io = StateIo::save();
                            board.state(&mut io);
                            io.into_bytes()
                        };
                        assert!(saved(board) == saved(&mut other), "board, line {}", self.line);
                        assert_eq!(wires.irq_at, irq_at, "interrupt, line {}", self.line);
                    }
                }
                if whole {
                    self.line_start = self.line_start.wrapping_add(LINE);
                    if self.count <= LINE {
                        break;
                    }
                    self.count -= LINE;
                    continue;
                }
                if self.count <= self.dot {
                    break;
                }
            }
            let next = match self.dot {
                VBLANK_0.. => self.step_vblank(wires),
                _ if rendering => self.step_on(wires, board),
                _ => self.step_off(wires, board),
            };
            match next {
                Next::Dot => {
                    if self.count <= self.dot {
                        break;
                    }
                }
                Next::Line(dots) => {
                    self.dot = 0;
                    self.line_start = self.line_start.wrapping_add(dots);
                    if self.count <= dots {
                        break;
                    }
                    self.count -= dots;
                }
                Next::PreRender => {
                    self.dot = 320;
                    self.line_start = self.line_start.wrapping_add(LINE);
                    self.count = self.count.saturating_sub(LINE);
                    if self.count <= self.dot {
                        break;
                    }
                }
                Next::Frame => return,
            }
        }
        self.count = self.position();
    }

    /// Whether the 256 dots from here can be drawn at once: nothing stops in them, and they
    /// start as a line does when drawing was on.
    #[inline(always)]
    fn can_draw_line(&self) -> bool {
        self.count >= 256
            && (0..VBLANK).contains(&self.line)
            && self.tiles.index == 8
            && self.sprites.phase == Phase::Idle
            && self.sprites.corrupt == NOT_CORRUPT
            && self.target + WIDTH <= WIDTH * HEIGHT
    }

    /// Compares all that is saved, and the picture.
    #[cfg(feature = "shadow")]
    fn compare(&mut self, mut other: Self) {
        let bytes = |ppu: &mut Self| {
            let mut io = StateIo::save();
            io.io(ppu);
            io.into_bytes()
        };
        assert_eq!((self.dot, self.count, self.target), (other.dot, other.count, other.target));
        let at = self.target - WIDTH;
        assert!(
            self.headless || self.picture[at..][..WIDTH] == other.picture[at..][..WIDTH],
            "picture, line {}",
            self.line
        );
        assert!(
            bytes(self) == bytes(&mut other),
            "line {}\n{:?}\n{:?}\n{:?}\n{:?}",
            self.line,
            self.tiles,
            other.tiles,
            self.sprites,
            other.sprites
        );
    }

    /// Address line 12 rises at this dot of the line, after it was low.
    #[inline(always)]
    fn rise<B: Board>(&self, wires: &mut Wires, board: &mut B, dot: Clock) {
        let at = (self.line_start + dot) * self.region.dot();
        board.address_changed(wires, 0, at);
        board.address_changed(wires, 0x1000, at);
    }

    /// What the board sees of address line 12 while the 256 dots of a line are drawn. Each rise
    /// is 8 dots after the one before, so all but the first can only put off when the next one
    /// counts, and the last of them decides that.
    #[inline(always)]
    fn rise_for_tiles<B: Board>(&self, wires: &mut Wires, board: &mut B) {
        board.address_changed(wires, 0, 0);
        if self.ctrl & ctrl::BACKGROUND_TABLE != 0 {
            self.rise(wires, board, 4);
            board.rose_again(wires, (self.line_start + 252) * self.region.dot());
        }
    }

    /// Draws the 256 dots of a line, and leaves all as [`Ppu::step_visible`] does.
    fn draw_line<B: Board>(&mut self, board: &mut B, sprites: u64) {
        // Without a picture, only sprite 0 needs the background. All that is left of it at the
        // line's end are the last three tiles.
        let hit = self.status & status::SPRITE_0 == 0
            && self.sprites.units[..self.sprites.active.min(8)]
                .iter()
                .any(|unit| unit.zero != 0 && unit.shift < 8);
        let mut skip = if self.headless && B::STEADY && !hit { 29 } else { 0 };
        // The background, from the tile that is on the left to the one that is last drawn.
        let mut line = [0u8; 272];
        line[..8].copy_from_slice(&self.tiles.pixels[..8]);
        self.load_tile(8);
        line[8..16].copy_from_slice(&self.tiles.pixels[8..]);
        let table = u16::from(self.ctrl & ctrl::BACKGROUND_TABLE) << 8;
        // A line that is the same as in the frame before is there already.
        let mut keep = None;
        if B::KEYED && !self.headless && !self.no_sprite_limit && self.target.is_multiple_of(WIDTH)
        {
            match self.find_line(board, line[..16].try_into().expect("two tiles"), table) {
                Some(hit) => {
                    skip = 29;
                    if hit {
                        self.status |= status::SPRITE_0;
                    }
                }
                None => keep = Some(self.target / WIDTH),
            }
        }
        let mut v = self.scroll;
        let (mut planes, mut attribute) = ([0; 2], 0);
        if skip != 0 {
            let x = (v.address & 0x1f) + skip as u16;
            v.address = (v.address & !0x1f ^ (x & 0x20) << 5) | x & 0x1f;
        }
        // Without side effects, where things are is worked out once.
        let fine = usize::from(v.address >> 12);
        if B::STEADY {
            let a = v.address;
            let row = usize::from(a & 0x3e0);
            let (shift, side) = (a >> 4 & 4, usize::from(0x3c0 | a >> 4 & 0x38));
            let tables = [a, a ^ 0x400].map(|a| board.name_table(0x2000 | a & 0x0c00));
            let banks = [0, 1, 2, 3].map(|i| board.pattern_bank(table | i << 10));
            let mut x = usize::from(a & 0x1f);
            let mut which = 0;
            for out in &mut line[16..].as_chunks_mut::<8>().0[skip..] {
                let names = tables[which];
                let name = usize::from(names[row | x]);
                attribute = names[side | x >> 2] >> (x as u16 & 2 | shift);
                let bank = banks[name >> 6];
                let at = (name & 0x3f) << 4 | fine;
                planes = [bank[at], bank[at | 8]];
                let [low, high] = planes.map(spread);
                let palette = u64::from(attribute & 3) << 2;
                *out = ((low | (high << 1)) | ((low | high) * palette)).to_le_bytes();
                self.bus.pattern = (name as u16) << 4 | fine as u16 | table;
                x += 1;
                which ^= x >> 5;
                x &= 0x1f;
            }
            v.address = a & !0x041f | (a ^ (which as u16) << 10) & 0x0400 | x as u16;
        }
        for out in &mut line[16..].as_chunks_mut::<8>().0[if B::STEADY { 32 } else { skip }..] {
            let a = v.address;
            self.bus.pattern = u16::from(board.name(0x2000 | a & 0x0fff)) << 4 | a >> 12 | table;
            attribute = board.name(0x23c0 | a & 0x0c00 | a >> 4 & 0x38 | a >> 2 & 7)
                >> (a & 2 | a >> 4 & 4);
            planes = [
                board.pattern(self.bus.pattern & 0x1fff),
                board.pattern((self.bus.pattern | 8) & 0x1fff),
            ];
            let [low, high] = planes.map(spread);
            let palette = u64::from(attribute & 3) << 2;
            *out = ((low | (high << 1)) | ((low | high) * palette)).to_le_bytes();
            v.next_x();
        }
        self.scroll.address = v.address;
        self.scroll.next_y();
        self.bus.address = self.bus.pattern | 8;
        self.bus.latch = self.bus.address as u8;
        self.bus.data = planes[1];
        self.tiles.attribute = attribute;
        self.tiles.fetched = true;
        self.tiles.pattern =
            [planes[0] >> 1 & 0x55 | planes[1] & 0xaa, planes[0] & 0x55 | planes[1] << 1 & 0xaa];
        // What is left in the ring: the two tiles that were loaded last.
        self.tiles.pixels[8..].copy_from_slice(&line[248..256]);
        self.tiles.pixels[..8].copy_from_slice(&line[256..264]);

        if skip != 0 {
            for unit in &mut self.sprites.units[..self.sprites.active.min(8)] {
                let x = usize::from(std::mem::take(&mut unit.counter));
                unit.shift += (8 - usize::from(unit.shift)).min(WIDTH - x) as u8;
            }
            self.background_mask = self.background_show[0];
            self.sprite_mask = self.sprite_show[0];
            self.target += WIDTH;
            self.evaluate_line(sprites);
            self.dot = 256;
            return;
        }
        let pixels: &mut [u8; WIDTH] = (&mut line[usize::from(self.scroll.fine_x & 7)..][..WIDTH])
            .try_into()
            .expect("one line");
        if self.background_mask != 0xff {
            pixels[..8].iter_mut().for_each(|p| *p &= self.background_mask);
        }
        if self.background_show[0] == 0 {
            pixels[8..].fill(0);
        }
        let hit = self.draw_sprites(pixels);
        if let Some(y) = keep {
            self.lines.kept[y].hit = hit;
        }
        self.background_mask = self.background_show[0];
        self.sprite_mask = self.sprite_show[0];
        if !self.headless {
            let picture = &mut self.picture[self.target..][..WIDTH];
            for (out, &pixel) in picture.iter_mut().zip(pixels.iter()) {
                *out = self.colors[usize::from(pixel & 0x1f)];
            }
        }
        self.target += WIDTH;
        self.evaluate_line(sprites);
        self.dot = 256;
    }

    /// If this line is as it was in the frame before, says whether sprite 0 was hit in it. If not,
    /// notes what it is now drawn from. A line that was drawn dot by dot in between is not known.
    #[inline(always)]
    fn find_line<B: Board>(&mut self, board: &B, tiles: [u8; 16], table: u16) -> Option<bool> {
        let a = self.scroll.address;
        let (names, banks) = board.places(a, table);
        let [low, high] = a.to_le_bytes();
        let key = Key {
            scroll: [low, high, self.scroll.fine_x, names[0], names[1]],
            shown: [
                self.background_mask,
                self.background_show[0],
                self.sprite_mask,
                self.sprite_show[0],
                (table >> 8) as u8,
            ],
            tiles,
            banks,
        };
        let active = self.sprites.active.min(8);
        let units = &self.sprites.units[..active];
        let Lines { frame, kept, changed, .. } = &mut *self.lines;
        let kept = &mut kept[self.target / WIDTH];
        let row = usize::from(a >> 5 & 31);
        let same = kept.frame + 1 == *frame
            && kept.key == key
            && changed.colors <= kept.at
            && names.iter().all(|&t| changed.rows[usize::from(t & 3)][row] <= kept.at)
            && banks.iter().all(|&b| changed.patterns[b as usize & 31] <= kept.at)
            && kept.active == active
            && kept.units[..active] == *units;
        kept.frame = *frame;
        if same {
            return Some(kept.hit);
        }
        kept.at = changed.now;
        kept.key = key;
        kept.active = active;
        kept.units[..active].copy_from_slice(units);
        None
    }

    /// Draws the line's sprites over its background, and moves their units on.
    #[inline(always)]
    fn draw_sprites(&mut self, pixels: &mut [u8; WIDTH]) -> bool {
        const BEHIND: u8 = 0x20;
        const ZERO: u8 = 0x40;
        let active = self.sprites.active.min(8);
        if active == 0 && self.extra_units.is_empty() {
            return false;
        }
        let mut over = [0u8; WIDTH + 8];
        let mut touched = 0u64;
        let sprite_mask = self.sprite_mask;
        let sprite_show = self.sprite_show[0];
        let same_mask = sprite_mask == sprite_show;
        // Extra sprites beyond the hardware 8-sprite cap have lower priority than the first 8.
        if !self.extra_units.is_empty() {
            for unit in self.extra_units.iter_mut().rev() {
                let x = usize::from(unit.counter);
                unit.counter = 0;
                if unit.shift >= 8 {
                    continue;
                }
                let flags = if unit.behind != 0 { BEHIND } else { 0 } | unit.palette;
                let from = usize::from(unit.shift);
                if x >= 8 || same_mask {
                    if sprite_show != 0 {
                        touched |= 3 << (x >> 3);
                        for (out, &pixel) in
                            over[x..][..8 - from].iter_mut().zip(&unit.pixels[from..])
                        {
                            if pixel & sprite_show != 0 {
                                *out = flags + pixel;
                            }
                        }
                    }
                } else {
                    touched |= 3 << (x >> 3);
                    for (i, &pixel) in unit.pixels[from..].iter().enumerate() {
                        let mask = if x + i < 8 { sprite_mask } else { sprite_show };
                        if pixel & mask != 0 {
                            over[x + i] = flags + pixel;
                        }
                    }
                }
                unit.shift += (8 - from).min(WIDTH - x) as u8;
            }
        }
        // The first unit that has a dot there wins, so it comes last here.
        for unit in self.sprites.units[..active].iter_mut().rev() {
            let x = usize::from(unit.counter);
            unit.counter = 0;
            if unit.shift >= 8 {
                continue;
            }
            let flags = if unit.behind != 0 { BEHIND } else { 0 };
            let flags = flags | if unit.zero != 0 { ZERO } else { 0 } | unit.palette;
            let from = usize::from(unit.shift);
            if x >= 8 || same_mask {
                if sprite_show != 0 {
                    touched |= 3 << (x >> 3);
                    for (out, &pixel) in over[x..][..8 - from].iter_mut().zip(&unit.pixels[from..])
                    {
                        if pixel & sprite_show != 0 {
                            *out = flags + pixel;
                        }
                    }
                }
            } else {
                touched |= 3 << (x >> 3);
                for (i, &pixel) in unit.pixels[from..].iter().enumerate() {
                    let mask = if x + i < 8 { sprite_mask } else { sprite_show };
                    if pixel & mask != 0 {
                        over[x + i] = flags + pixel;
                    }
                }
            }
            unit.shift += (8 - from).min(WIDTH - x) as u8;
        }
        if touched == 0 {
            return false;
        }
        let mut hit = 0;
        let groups = pixels.as_chunks_mut::<8>().0.iter_mut().zip(over.as_chunks::<8>().0);
        for (at, (group, sprites)) in groups.enumerate() {
            if touched >> at & 1 == 0 {
                continue;
            }
            for (i, (pixel, &sprite)) in group.iter_mut().zip(sprites).enumerate() {
                let solid = *pixel & 3 != 0;
                if solid && (at, i) != (31, 7) {
                    hit |= sprite;
                }
                if sprite != 0 && !(solid && sprite & BEHIND != 0) {
                    *pixel = sprite & 0x1f;
                }
            }
        }
        if hit & ZERO != 0 {
            self.status |= status::SPRITE_0;
        }
        hit & ZERO != 0
    }

    /// Finds which sprites each line finds, one bit for each.
    #[inline(never)]
    fn sort_sprites(&mut self) {
        let rows = &mut self.lines.oam_rows;
        rows.fill(0);
        for (i, sprite) in self.oam.as_chunks::<4>().0.iter().enumerate() {
            let y = usize::from(sprite[0]);
            let end = (y + self.sprite_height as usize).min(HEIGHT);
            for row in rows.get_mut(y..end).unwrap_or_default() {
                *row |= 1 << i;
            }
        }
    }

    /// Does dots 256 to 340 of a line that is drawn, when the next one is drawn too.
    fn finish_line<B: Board>(&mut self, wires: &mut Wires, board: &mut B) {
        board.sprites_start(wires);
        self.scroll.reset_x();
        for slot in 0..8 {
            let at = slot * 4;
            let sprite = [0, 1, 2, 3].map(|i| self.second_oam[at + i]);
            if B::LINES {
                board.address_changed(wires, 0, 0);
                let address = if at < self.sprites.used {
                    self.sprite_address(sprite)
                } else {
                    self.no_sprite_address()
                };
                if address & 0x1000 != 0 {
                    self.rise(wires, board, 260 + 8 * slot as Clock);
                }
            }
            let planes = (at < self.sprites.used).then(|| {
                let address = self.sprite_address(sprite) & 0x1fff;
                [board.pattern(address), board.pattern(address | 8)]
            });
            self.load_unit(slot, planes, sprite);
        }
        board.sprites_end(wires);
        if self.no_sprite_limit {
            self.load_extra_sprites(board);
        }
        let units = &self.sprites.units;
        while let Some(last) = self.sprites.active.checked_sub(1)
            && units[last & 7].shift == 8
            && units[last & 7].counter == 0
        {
            self.sprites.active = last;
        }
        self.oam_data = self.second_oam[0];
        self.sprites.write = 0;
        self.sprites.index = 0;
        self.sprites.phase = Phase::Idle;
        self.oam_address = 0;
        if B::LINES {
            if self.ctrl & ctrl::BACKGROUND_TABLE != 0 {
                self.rise(wires, board, 324);
                self.rise(wires, board, 332);
            }
            board.address_changed(wires, 0, 0);
        }
        for first in [true, false] {
            self.bus.address = 0x2000 | self.scroll.address & 0x0fff;
            self.bus.latch = self.bus.address as u8;
            self.fetch_name(board);
            let v = self.scroll.address;
            self.bus.address = 0x23c0 | v & 0x0c00 | v >> 4 & 0x38 | v >> 2 & 7;
            self.bus.latch = self.bus.address as u8;
            self.fetch_attribute(board);
            self.bus.address = self.bus.pattern;
            self.bus.latch = self.bus.address as u8;
            self.fetch_background_0(board);
            self.bus.address = self.bus.pattern | 8;
            self.bus.latch = self.bus.address as u8;
            self.fetch_background_1(board);
            self.scroll.next_x();
            if first {
                self.load_tile(0);
            }
        }
        self.bus.address = 0x2000 | self.scroll.address & 0x0fff;
        self.bus.latch = self.bus.address as u8;
        self.background_mask = self.background_show[1];
        self.sprite_mask = self.sprite_show[1];
        self.reset_second();
        self.line += 1;
        self.dot = 0;
    }

    /// Looks for the next line's sprites, as dots 0 to 255 do.
    #[inline(always)]
    fn evaluate_line(&mut self, sprites: u64) {
        self.second_oam = [0xff; 32];
        self.reset_second();
        self.sprites.address = self.oam_address;
        self.sprites.phase = Phase::Y;
        self.sprites.used = 0;
        self.sprites.zero_in_line = false;
        if self.oam_address != 0 || sprites.count_ones() >= 8 {
            for _ in 0..96 {
                self.oam_data = self.oam[usize::from(self.sprites.address)];
                self.evaluate();
            }
        } else {
            // All 64 are looked at, and none is too many: one step for each, and three more for
            // each that is in the line. The rest of the 96 only move the address.
            let mut left = sprites;
            let mut write = 0;
            while left != 0 {
                let at = left.trailing_zeros() as usize * 4;
                self.second_oam[write..][..4].copy_from_slice(&self.oam[at..][..4]);
                write += 4;
                left &= left - 1;
            }
            if sprites >> 63 == 0 {
                self.second_oam[write] = self.oam[252];
            }
            let s = &mut self.sprites;
            s.zero_in_line = sprites & 1 != 0;
            s.index = 64;
            s.write = write;
            s.used = write;
            s.phase = Phase::Done;
            s.address = ((32 - 3 * (write as u32 / 4)) * 4) as u8;
            self.read_second();
        }
        self.reset_second();
    }

    /// The start of vertical blanking, and the end of the first frame after power-on.
    fn step_vblank(&mut self, wires: &mut Wires) -> Next {
        match self.dot {
            VBLANK_0 => {
                self.status |= status::VBLANK_NEXT;
                self.dot = VBLANK_1;
                Next::Dot
            }
            VBLANK_1 => {
                self.status = self.status & 0xff | self.status >> 1 & status::VBLANK;
                self.sprites.active = 0;
                self.extra_units.clear();
                self.dot = VBLANK_2;
                Next::Dot
            }
            VBLANK_2 => {
                self.dot = PRE;
                self.count = NEVER;
                self.listens_at = 0;
                if u16::from(self.ctrl & ctrl::NMI) & self.status != 0 {
                    wires.nmi(wires.frame);
                }
                Next::Frame
            }
            _ => {
                self.status |= status::VBLANK;
                self.dot = PRE;
                self.count = NEVER;
                if self.listens_at != 0 {
                    // Registers listen again after this much of the second frame.
                    let lines = 240 + wires.region().blank_lines();
                    self.listens_at = (lines * LINE + 314 - BOOT_FRAME) * wires.dot;
                }
                Next::Frame
            }
        }
    }

    /// The end of a line. The pre-render line of an odd frame stops a dot before its end: what
    /// `$2001` has by then decides whether the frame is a dot shorter.
    fn end_line(&mut self) -> Next {
        self.line += 1;
        if self.line == VBLANK {
            self.dot = VBLANK_0;
            // Nothing happens in the idle lines, so they are only passed.
            let idle = self.region.idle_lines() + Clock::from(self.extra_scanlines);
            self.line_start = self.line_start.wrapping_add(idle * LINE);
            self.count = self.count.saturating_sub(idle * LINE);
            Next::Dot
        } else if self.line == 0 && self.odd {
            self.dot = 339;
            Next::Dot
        } else {
            Next::Line(LINE)
        }
    }

    /// One step with the background or sprites on.
    #[inline(always)]
    fn step_on<B: Board>(&mut self, wires: &mut Wires, board: &mut B) -> Next {
        match self.dot {
            0..256 => {
                self.step_visible(wires, board);
                return Next::Dot;
            }
            256 => {
                self.open_name(wires, board);
                self.oam_data = 0xff;
            }
            257 => {
                // Nothing uses this byte, but it is on the bus. The address is still the old one.
                self.bus.data = board.name(self.bus.seen());
                if B::SEES_PPU {
                    board.see_ppu(self.view());
                }
                board.sprites_start(wires);
                self.scroll.reset_x();
                self.step_second(1);
            }
            258..320 => {
                self.step_sprites(wires, board);
                return Next::Dot;
            }
            320 => {
                self.step_second(1);
                self.open_name(wires, board);
                if B::SEES_PPU {
                    board.see_ppu(self.view());
                }
                board.sprites_end(wires);
                if self.no_sprite_limit {
                    self.load_extra_sprites(board);
                }
                let units = &self.sprites.units;
                while let Some(last) = self.sprites.active.checked_sub(1)
                    && units[last & 7].shift == 8
                    && units[last & 7].counter == 0
                {
                    self.sprites.active = last;
                }
                self.oam_data = self.second_oam[usize::from(self.sprites.second_address & 0x1f)];
                self.sprites.write = 0;
                self.sprites.index = 0;
                self.sprites.phase = Phase::Idle;
                self.oam_address = 0;
            }
            321 | 329 => self.fetch_name(board),
            322 | 330 => self.open_attribute(wires, board),
            323 | 331 => self.fetch_attribute(board),
            324 | 332 => self.open(wires, board, self.bus.pattern),
            325 | 333 => self.fetch_background_0(board),
            326 | 334 => self.open(wires, board, self.bus.pattern | 8),
            327 | 335 => {
                self.fetch_background_1(board);
                self.scroll.next_x();
            }
            328 => {
                self.load_tile(0);
                self.open_name(wires, board);
            }
            336 => self.open_name(wires, board),
            337 => {
                self.background_mask = self.background_show[1];
                self.sprite_mask = self.sprite_show[1];
            }
            338 => {
                self.open_name(wires, board);
                self.reset_second();
                return self.end_line();
            }
            339 | 340 => {
                self.reset_second();
                let extra = Clock::from(self.extra_scanlines) * LINE * DOT;
                wires.set_frame(FRAME + extra - DOT);
                return Next::Line(LINE - 1);
            }
            _ => return self.step_pre_render(wires, board),
        }
        self.dot += 1;
        Next::Dot
    }

    /// A dot that is drawn: it is also part of a tile's fetch and of looking for sprites.
    #[inline(always)]
    fn step_visible<B: Board>(&mut self, wires: &mut Wires, board: &mut B) {
        match self.dot & 7 {
            0 => {
                if self.dot == 64 {
                    self.reset_second();
                    self.sprites.address = self.oam_address;
                    self.sprites.phase = Phase::Y;
                    self.oam_data = 0xff;
                    self.sprites.used = 0;
                    self.sprites.zero_in_line = false;
                }
                self.load_tile(self.tiles.index);
                self.tiles.index ^= 8;
                self.evaluate_even();
                self.open_name(wires, board);
            }
            1 => {
                self.fetch_name(board);
                self.evaluate_odd();
            }
            2 => {
                self.evaluate_even();
                self.open_attribute(wires, board);
            }
            3 => {
                self.fetch_attribute(board);
                self.evaluate_odd();
            }
            4 => {
                self.evaluate_even();
                self.open(wires, board, self.bus.pattern);
            }
            5 => {
                self.fetch_background_0(board);
                self.evaluate_odd();
            }
            6 => {
                self.evaluate_even();
                self.open(wires, board, self.bus.pattern | 8);
            }
            _ => {
                self.fetch_background_1(board);
                self.evaluate_odd();
                if self.dot == 255 {
                    self.reset_second();
                    self.scroll.next_y();
                    self.scroll.next_x();
                    self.draw::<true>();
                    return;
                }
                self.scroll.next_x();
                self.draw::<false>();
                self.background_mask = self.background_show[0];
                self.sprite_mask = self.sprite_show[0];
                return;
            }
        }
        self.draw::<false>();
    }

    /// Loads sprites 9..64 intersecting the current scanline when `no_sprite_limit` is enabled.
    #[cold]
    fn load_extra_sprites<B: Board>(&mut self, board: &mut B) {
        self.extra_units.clear();
        if self.sprites.used < 32 {
            return;
        }
        let mut found = 0usize;
        let line = self.sprite_line();
        for i in 0..64usize {
            let at = i * 4;
            let y = self.oam[at];
            if line.wrapping_sub(u32::from(y)) >= self.sprite_height {
                continue;
            }
            found += 1;
            if found <= 8 {
                continue;
            }
            let sprite = [self.oam[at], self.oam[at + 1], self.oam[at + 2], self.oam[at + 3]];
            let address = self.sprite_address(sprite) & 0x1fff;
            let low = board.pattern(address);
            let high = board.pattern(address | 8);
            if low | high == 0 {
                continue;
            }
            let [_, _, attributes, x] = sprite;
            let mut pixels = [0u8; 8];
            for (p, pixel) in pixels.iter_mut().enumerate() {
                let bit = if attributes & 0x40 != 0 { p } else { 7 - p };
                *pixel = low >> bit & 1 | (high >> bit & 1) << 1;
            }
            let behind = if attributes & 0x20 != 0 { 3 } else { 0 };
            self.extra_units.push(Unit {
                counter: x,
                shift: 0,
                behind,
                zero: 0,
                palette: 0x10 | (attributes & 3) << 2,
                pixels,
            });
        }
    }

    /// Dots 258 to 319 of a line that is drawn: eight for each sprite of the next line.
    fn step_sprites<B: Board>(&mut self, wires: &mut Wires, board: &mut B) {
        let slot = ((self.dot - 256) >> 3) as usize;
        match self.dot & 7 {
            4 => {
                let address = if slot * 4 >= self.sprites.used {
                    self.no_sprite_address()
                } else {
                    self.sprite_address(self.second_sprite())
                };
                self.open(wires, board, address);
                if self.line == 238 && self.dot == 316 {
                    self.oam_address = 0;
                }
                self.dot += 1;
            }
            5 => {
                if slot * 4 < self.sprites.write {
                    self.bus.pattern = u16::from(self.fetch_pattern(board));
                }
                self.dot += 1;
            }
            6 => {
                self.open(wires, board, self.bus.address | 8);
                self.dot += 1;
            }
            7 => {
                let sprite = self.second_sprite();
                let planes = (slot * 4 < self.sprites.used)
                    .then(|| [self.bus.pattern as u8, self.fetch_pattern(board)]);
                self.load_unit(slot, planes, sprite);
                self.dot += 1;
            }
            _ => {
                self.open_name(wires, board);
                self.step_second(2);
                self.dot += 2;
            }
        }
    }

    /// The first 320 dots of the pre-render line, two at a time. Sprites that secondary OAM still
    /// has are fetched if they are in line 5, and so can be drawn in line 0.
    fn step_pre_render<B: Board>(&mut self, wires: &mut Wires, board: &mut B) -> Next {
        let dot = self.dot - PRE;
        if dot == 0 {
            self.status = 0;
            self.line = PRE_RENDER;
            self.tiles.fetched = false;
            if self.sprites.corrupt != NOT_CORRUPT {
                self.corrupt_oam();
            }
        }
        if dot == 304 {
            self.scroll.address = self.scroll.latch;
        }
        let slot = (dot.wrapping_sub(256) >> 3) as usize & 7;
        let sprite = [0, 1, 2, 3].map(|i| self.second_oam[slot * 4 + i]);
        let found = slot * 4 < self.sprites.used
            && self.sprite_line().wrapping_sub(u32::from(sprite[0])) < self.sprite_height;
        match (dot & 6, dot < 256) {
            (0, _) | (2, false) => self.open_name(wires, board),
            (2, true) => self.open_attribute(wires, board),
            (4, true) => {
                let table = u16::from(self.ctrl & ctrl::BACKGROUND_TABLE) << 8;
                self.open(wires, board, table);
            }
            (4, false) => {
                let address =
                    if found { self.sprite_address(sprite) } else { self.no_sprite_address() };
                self.open(wires, board, address);
                if found {
                    self.bus.pattern = u16::from(self.fetch_pattern(board));
                }
            }
            (_, true) => self.open(wires, board, self.bus.address | 8),
            (_, false) => {
                self.open(wires, board, self.bus.address | 8);
                let planes = found.then(|| [self.bus.pattern as u8, self.fetch_pattern(board)]);
                self.load_unit(slot, planes, sprite);
                if dot == 318 {
                    return Next::PreRender;
                }
            }
        }
        self.dot += 2;
        Next::Dot
    }

    /// One step with the background and sprites off, which can be many dots.
    fn step_off<B: Board>(&mut self, wires: &mut Wires, board: &mut B) -> Next {
        match self.dot {
            0..256 => {
                let end = self.count.min(256);
                let dots = end - self.dot;
                // Units count down, but do not draw. A sprite is still at its place when drawing
                // goes on in the same line.
                let active = self.sprites.active.min(8);
                for unit in &mut self.sprites.units[..active] {
                    unit.counter = u32::from(unit.counter).saturating_sub(dots) as u8;
                }
                self.tiles.index = (end - 1) as usize & 8;
                // An address in the palette shows the colour there.
                let v = self.scroll.address;
                let color = if v & 0x3f00 == 0x3f00 { usize::from(v & 0x1f) } else { 0 };
                for _ in 0..dots {
                    self.put(self.colors[color]);
                }
                self.dot = end;
            }
            256 => self.dot = 257,
            257 => {
                if B::SEES_PPU {
                    board.see_ppu(self.view());
                }
                board.sprites_start(wires);
                self.dot = 258;
            }
            258..320 if self.count <= 320 => {
                // Drawing can only go on at a dot that has a step of its own.
                self.dot = self.count + Clock::from(matches!(self.count & 7, 1 | 3));
            }
            258..=320 => {
                self.dot = 321;
                if B::SEES_PPU {
                    board.see_ppu(self.view());
                }
                board.sprites_end(wires);
                self.sprites.write = 0;
                self.sprites.index = 0;
                self.sprites.phase = Phase::Idle;
            }
            321..338 => self.dot = self.count.min(338),
            338 => {
                // Nothing loads the counters again, so a sprite would be at the left edge.
                let active = self.sprites.active.min(8);
                for unit in &mut self.sprites.units[..active] {
                    unit.counter = 0;
                }
                let next = self.end_line();
                if self.line != VBLANK {
                    self.background_mask = self.background_show[1];
                    self.sprite_mask = self.sprite_show[1];
                }
                return next;
            }
            339 | 340 => return Next::Line(LINE),
            _ => {
                if self.dot == PRE {
                    self.status = 0;
                    self.line = PRE_RENDER;
                }
                if self.dot >= PRE + 318 || self.count > PRE + 318 {
                    return Next::PreRender;
                }
                self.dot = self.count | 1;
            }
        }
        Next::Dot
    }
}

/// A bit of the byte in each of eight bytes, from the leftmost dot on.
#[inline(always)]
fn spread(plane: u8) -> u64 {
    (u64::from(plane).wrapping_mul(0x8040_2010_0804_0201) >> 7) & 0x0101_0101_0101_0101
}

/// A colour of the palette as it is shown.
#[inline(always)]
fn shown(color: u8, with: u8) -> u16 {
    let keep = if with & mask::GREY != 0 { 0x30 } else { 0x3f };
    u16::from(color & keep) | u16::from(with & mask::EMPHASIS) << 1
}

impl Stateful for Phase {
    fn state(&mut self, io: &mut StateIo) {
        const ALL: [Phase; 10] = [
            Phase::Idle,
            Phase::Y,
            Phase::Tile,
            Phase::Attributes,
            Phase::X,
            Phase::Overflow,
            Phase::Overflow1,
            Phase::Overflow2,
            Phase::Overflow3,
            Phase::Done,
        ];
        let mut number = *self as u8;
        number.state(io);
        match ALL.get(usize::from(number)) {
            Some(phase) => *self = *phase,
            None => io.fail("there is no such phase of sprite evaluation"),
        }
    }
}

forge_state::state_fields!(Unit { counter, shift, behind, zero, palette, pixels });
forge_state::state_fields!(Scroll { address, latch, fine_x, second });
forge_state::state_fields!(MemoryBus { address, latch, data, pattern });
forge_state::state_fields!(Tiles { pattern, attribute, fetched, index, pixels });
forge_state::state_fields!(Sprites {
    phase,
    index,
    write,
    used,
    corrupt,
    address,
    second_address,
    second_full,
    zero_in_line,
    units,
    active,
});

/// All but the picture, which each frame draws again.
impl Stateful for Ppu {
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.ctrl);
        io.io(&mut self.mask);
        io.io(&mut self.status);
        io.io(&mut self.oam_address);
        io.io(&mut self.scroll);
        io.io(&mut self.bus);
        io.io(&mut self.oam_data);
        io.io(&mut self.oam);
        io.io(&mut self.second_oam);
        io.io(&mut self.palette);
        io.io(&mut self.line);
        io.io(&mut self.listens_at);
        io.io(&mut self.count);
        io.io(&mut self.dot);
        io.io(&mut self.line_start);
        io.io(&mut self.odd);
        io.io(&mut self.tiles);
        io.io(&mut self.background_mask);
        io.io(&mut self.sprite_mask);
        io.io(&mut self.background_show);
        io.io(&mut self.sprite_show);
        io.io(&mut self.sprites);
        io.io(&mut self.sprite_height);
        io.io(&mut self.colors);
        io.io(&mut self.target);
        self.lines.oam_rows_dirty = true;
        if self.sprites.active > 8 {
            io.fail("there are more than eight sprites in a line");
        }
    }
}

#[cfg(test)]
mod tests;
