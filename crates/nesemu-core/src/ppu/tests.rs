use super::*;
use crate::board::Abroad;
use crate::cpu::{CYCLE, Cpu};

/// Pattern memory whose tile 1 is solid, and name tables that can be written. Only a board that
/// watches the PPU has to see each address, and no line is drawn at once with it.
#[derive(Clone)]
struct Plain<const WATCHES: bool = false> {
    names: [u8; 0x1000],
    changes: usize,
    /// When address line 12 rose, at least 16 dots after it did before, and when it last did.
    rises: Vec<Clock>,
    rose: Clock,
    high: bool,
}

impl<const WATCHES: bool> Plain<WATCHES> {
    fn new() -> Self {
        Self { names: [0; 0x1000], changes: 0, rises: vec![], rose: 0, high: false }
    }
}

impl<const WATCHES: bool> Board for Plain<WATCHES> {
    const WATCHES: bool = WATCHES;

    fn state(&mut self, _: &mut forge_state::StateIo) {}
    fn program(&mut self, _: u16) -> u8 {
        0
    }
    fn pattern(&mut self, address: u16) -> u8 {
        if address & 0x0ff0 == 0x10 { 0xff } else { 0 }
    }
    fn write_pattern(&mut self, _: u16, _: u8) {}
    fn name(&mut self, address: u16) -> u8 {
        self.names[usize::from(address & 0xfff)]
    }
    fn write_name(&mut self, address: u16, data: u8) {
        self.names[usize::from(address & 0xfff)] = data;
    }
    fn address_changed(&mut self, _: &mut Wires, address: u16, at: Clock) {
        self.changes += 1;
        let before = std::mem::replace(&mut self.high, address & 0x1000 != 0);
        if self.high && !before {
            if at >= self.rose + 16 * DOT {
                self.rises.push(at);
            }
            self.rose = at;
        }
    }
}

struct Test<const WATCHES: bool = false> {
    ppu: Ppu,
    wires: Wires,
    board: Plain<WATCHES>,
}

impl Test {
    /// See [`Test::with_board`]. Its board does not watch the PPU.
    fn new() -> Self {
        Self::with_board()
    }
}

impl<const WATCHES: bool> Test<WATCHES> {
    /// A PPU whose first frame, the one after power-on, is over.
    fn with_board() -> Self {
        let wires = Cpu::new(Box::new([0; 0x800]), FRAME, [CYCLE, DOT]).wires;
        let mut t = Self { ppu: Ppu::new(), wires, board: Plain::new() };
        t.ppu.palette = std::array::from_fn(|i| i as u8);
        t.ppu.update_colors(0);
        t.frame();
        t
    }

    fn show(&mut self, mask: u8) {
        self.ppu.mask = mask;
        self.ppu.update_shown(mask);
        self.ppu.update_colors(mask);
    }

    fn begin(&mut self) {
        self.ppu.begin_frame(&mut self.wires);
    }

    fn run_to(&mut self, at: Clock) {
        self.ppu.run_to(&mut self.wires, &mut self.board, at);
    }

    fn end(&mut self) -> Clock {
        self.ppu.end_frame(&mut self.wires, &mut self.board);
        self.wires.frame
    }

    fn frame(&mut self) -> Clock {
        self.begin();
        self.end()
    }
}

const ALL: u8 = mask::RENDERING | mask::BACKGROUND_LEFT | mask::SPRITES_LEFT;

#[test]
fn every_other_frame_is_a_dot_shorter_when_something_is_drawn() {
    let mut t = Test::new();
    t.show(ALL);
    let frames = [t.frame(), t.frame(), t.frame(), t.frame()];
    assert_eq!(frames[0] + frames[1], 2 * FRAME - DOT);
    assert_eq!(frames[0], frames[2]);
    assert_eq!(frames[1], frames[3]);
}

#[test]
fn no_frame_is_shorter_when_nothing_is_drawn() {
    let mut t = Test::new();
    assert_eq!([t.frame(), t.frame(), t.frame()], [FRAME; 3]);
    assert_eq!(t.board.changes, 0, "and nothing is fetched");
}

#[test]
fn vertical_blanking_ends_after_twenty_lines() {
    let mut t = Test::new();
    t.begin();
    t.run_to(VBLANK_END);
    assert_ne!(t.ppu.status & status::VBLANK, 0);
    t.run_to(VBLANK_END + DOT);
    assert_eq!(t.ppu.status, 0);
}

#[test]
fn an_nmi_comes_only_when_it_is_on() {
    for on in [false, true] {
        let mut t = Test::new();
        t.ppu.ctrl = if on { ctrl::NMI } else { 0 };
        t.wires.wake = NEVER;
        t.frame();
        assert_ne!(t.ppu.status & status::VBLANK, 0);
        assert!(t.ppu.is_done());
    }
}

#[test]
fn with_nothing_drawn_the_picture_is_the_backdrop() {
    let mut t = Test::new();
    t.ppu.write_palette(0x3f00, 0x21);
    t.frame();
    assert!(t.ppu.picture.iter().all(|&p| p == 0x21));
}

#[test]
fn a_solid_background_fills_every_dot_of_the_picture() {
    let mut t = Test::new();
    t.board.names = [1; 0x1000];
    t.show(ALL);
    t.frame();
    t.frame();
    // Attributes are name table bytes too, so they are 1: the first palette's second half.
    assert!(t.ppu.picture.iter().all(|&p| p & 3 == 3), "{:?}", &t.ppu.picture[..16]);
}

#[test]
fn the_tint_and_the_grey_are_part_of_each_dot() {
    let mut t = Test::new();
    t.ppu.write_palette(0x3f00, 0x21);
    t.show(mask::EMPHASIS | mask::GREY);
    t.frame();
    assert!(t.ppu.picture.iter().all(|&p| p == 0x20 | 0x1c0));
}

fn with_sprite_zero(x: u8) -> Test {
    let mut t = Test::new();
    t.board.names = [1; 0x1000];
    t.ppu.oam[..4].copy_from_slice(&[30, 1, 0, x]);
    t.show(ALL);
    t.frame();
    t.begin();
    t
}

#[test]
fn sprite_zero_is_found_on_the_line_below_its_y_and_not_before() {
    let mut t = with_sprite_zero(100);
    // Line 31 starts 21 + 31 lines into the frame, less the dot of an odd one.
    let line = VBLANK_END + (1 + 31) * LINE * DOT;
    t.run_to(line);
    assert_eq!(t.ppu.status & status::SPRITE_0, 0);
    t.run_to(line + 110 * DOT);
    assert_ne!(t.ppu.status & status::SPRITE_0, 0);
}

#[test]
fn sprite_zero_is_never_found_on_the_last_dot() {
    let mut t = with_sprite_zero(255);
    t.run_to(FRAME - 10 * LINE * DOT);
    assert_eq!(t.ppu.status & status::SPRITE_0, 0);
}

#[test]
fn a_ninth_sprite_on_a_line_sets_overflow() {
    for (sprites, overflow) in [(8, false), (9, true)] {
        let mut t = Test::new();
        for i in 0..sprites {
            t.ppu.oam[i * 4..][..4].copy_from_slice(&[50, 1, 0, 8 * i as u8]);
        }
        t.show(ALL);
        t.begin();
        t.run_to(FRAME - 10 * LINE * DOT);
        assert_eq!(t.ppu.status & status::OVERFLOW != 0, overflow, "{sprites} sprites");
    }
}

/// Three frames with background and sprites, drawn with these stops: the picture, what `$2002`
/// had at the last stop of each frame, the address at the end, and how many addresses the board saw.
#[allow(clippy::type_complexity)]
fn draw<const WATCHES: bool>(
    stops: &dyn Fn(Clock) -> Clock,
) -> ((Box<[u16; WIDTH * HEIGHT]>, Vec<u16>, u16), usize) {
    let mut t = Test::<WATCHES>::with_board();
    for (i, name) in t.board.names.iter_mut().enumerate() {
        *name = (i % 3 == 0) as u8;
    }
    for i in 0..64 {
        let y = (i * 37 % 240) as u8;
        t.ppu.oam[i * 4..][..4].copy_from_slice(&[y, 1, (i * 29) as u8, (i * 53) as u8]);
    }
    (t.ppu.scroll.latch, t.ppu.scroll.fine_x) = (0x1234, 5);
    t.show(ALL);
    let mut statuses = vec![];
    for _ in 0..3 {
        t.begin();
        let mut at = 0;
        while at < FRAME - DOT * 4 {
            at += stops(at);
            t.run_to(at.min(FRAME - DOT * 4));
        }
        statuses.push(t.ppu.status);
        t.end();
    }
    ((t.ppu.picture.clone(), statuses, t.ppu.scroll.address), t.board.changes)
}

#[test]
fn stopping_anywhere_gives_the_same_picture() {
    let whole = draw::<false>(&|_| FRAME);
    let watched = draw::<true>(&|_| FRAME);
    assert!(whole.0.0.iter().any(|&p| p >= 0x10), "sprites are drawn");
    assert!(whole.0 == watched.0, "lines that are drawn at once are as those drawn dot by dot");
    let check = |stops: &dyn Fn(Clock) -> Clock, name: &str| {
        assert!(draw::<false>(stops).0 == whole.0, "{name}");
        assert!(draw::<true>(stops) == watched, "{name}, with a board that watches");
    };
    for stops in [1, 3, 5, 7, 13, 341, 1000] {
        check(&|_| stops * DOT, &format!("every {stops} dots"));
    }
    check(&|at| DOT * (1 + at / DOT * 7 % 19), "uneven stops");
}

/// How many lines after the picture's end vertical blanking begins.
fn lines_until_blanking<B: Board>(mut board: B) -> Clock {
    let mut wires = Cpu::new(Box::new([0; 0x800]), B::REGION.frame(), [B::CYCLE, B::DOT]).wires;
    let mut ppu = Ppu::new();
    // The first frame after power-on is another one.
    ppu.begin_frame(&mut wires);
    ppu.end_frame(&mut wires, &mut board);
    ppu.begin_frame(&mut wires);
    // The flag is still there from the frame before, until the line before the picture.
    let (mut ended, mut drawn) = (None, false);
    for line in 1..=B::REGION.lines() {
        ppu.run_to(&mut wires, &mut board, line * LINE * B::DOT);
        drawn |= (0..VBLANK).contains(&ppu.line);
        if drawn && ppu.line == VBLANK {
            let ended = *ended.get_or_insert(line);
            if ppu.status & (status::VBLANK | status::VBLANK_NEXT) != 0 {
                return line - ended;
            }
        }
    }
    panic!("vertical blanking never began")
}

#[test]
fn a_dendy_waits_50_lines_more_before_vertical_blanking() {
    let board = || Plain::<false>::new();
    assert_eq!(lines_until_blanking(board()), 1);
    assert_eq!(lines_until_blanking(Abroad::<_, false>(board())), 1, "PAL");
    assert_eq!(lines_until_blanking(Abroad::<_, true>(board())), 51, "Dendy");
}

/// Numbers that look random, and are the same each time.
fn numbers(mut seed: u64) -> impl FnMut() -> u64 {
    move || {
        seed = seed.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        seed >> 33
    }
}

/// A PPU with sprites and settings that are random. Many of the sprites are in the same lines.
fn scene(next: &mut impl FnMut() -> u64) -> Test<true> {
    let mut t = Test::<true>::with_board();
    t.board.names.iter_mut().for_each(|name| *name = u8::from(next().is_multiple_of(4)));
    let (top, height) = (next() % 200, 1 + next() % 100);
    let tiles = [0xff, 0x01, 0xfe][(next() % 3) as usize];
    for sprite in t.ppu.oam.as_chunks_mut::<4>().0 {
        let y = if next().is_multiple_of(8) { next() % 256 } else { top + next() % height };
        *sprite = [y as u8, next() as u8 & tiles | 1 & !tiles, next() as u8 & 0xe3, next() as u8];
    }
    let set = next() as u8 & (ctrl::BACKGROUND_TABLE | ctrl::SPRITE_TABLE | ctrl::TALL);
    t.ppu.ctrl = set;
    t.ppu.update_sprite_height(set);
    t.show(ALL);
    t
}

#[test]
fn the_status_never_changes_before_the_ppu_says_that_it_can() {
    let mut next = numbers(1);
    let (mut hits, mut overflows, mut waits) = (0, 0, 0);
    for _ in 0..150 {
        let mut t = scene(&mut next);
        // Sprites of the frame before can still be in the first line.
        t.frame();
        t.begin();
        let frame = t.wires.frame;
        let (mut at, mut expected) = (VBLANK_END, (0, 0));
        while at < frame - 20 * DOT {
            at += (1 + next() as Clock % 60) * DOT;
            t.run_to(at.min(frame - 20 * DOT));
            let now = t.ppu.position();
            if now <= expected.1 {
                assert_eq!(t.ppu.status, expected.0, "at {now}, before {}", expected.1);
            }
            let until = t.ppu.find_still(frame);
            waits += u32::from(until > now + LINE * DOT);
            if now >= expected.1 || until > expected.1 {
                expected = (t.ppu.status, until);
            }
        }
        hits += u32::from(t.ppu.status & status::SPRITE_0 != 0);
        overflows += u32::from(t.ppu.status & status::OVERFLOW != 0);
    }
    assert!(hits > 20 && overflows > 20 && waits > 1000, "{hits}, {overflows}, {waits}");
}

#[test]
fn line_12_never_rises_more_often_than_the_ppu_says_that_it_can() {
    let mut next = numbers(2);
    let mut waits = 0;
    for _ in 0..150 {
        let mut t = scene(&mut next);
        t.frame();
        t.board.rose = 0;
        t.begin();
        let frame = t.wires.frame;
        let mut said = vec![];
        let mut at = VBLANK_END;
        while at < frame - 20 * DOT {
            at += (1 + next() as Clock % 900) * DOT;
            let now = t.ppu.position();
            for rises in [1, 2, 3, 7, 30, 100] {
                let until = t.ppu.quiet_until(rises);
                waits += u32::from(until > now + LINE * DOT && until != NEVER);
                said.push((t.board.rises.len(), rises as usize, until));
            }
            t.run_to(at.min(frame - 20 * DOT));
        }
        for (before, rises, until) in said {
            if let Some(&at) = t.board.rises.get(before + rises - 1) {
                assert!(at >= until, "rise {rises} at {at}, before {until}: {:#x}", t.ppu.ctrl);
            }
        }
    }
    assert!(waits > 1000, "{waits}");
}

#[test]
fn cached_oam_rows_invalidation_matches_dot_by_dot() {
    let mut fast = Test::<false>::with_board();
    let mut exact = Test::<true>::with_board();
    for i in 0..16 {
        let sprite = [(20 + i * 10) as u8, 1, (i & 3) as u8, (i * 12) as u8];
        fast.ppu.oam[i * 4..][..4].copy_from_slice(&sprite);
        exact.ppu.oam[i * 4..][..4].copy_from_slice(&sprite);
    }
    fast.ppu.oam_changed();
    exact.ppu.oam_changed();
    // Test with left-8 clipping enabled (`sprite_mask != sprite_show[0]`).
    let clipped = mask::BACKGROUND | mask::SPRITES;
    fast.show(clipped);
    exact.show(clipped);
    fast.frame();
    exact.frame();
    assert_eq!(fast.ppu.picture, exact.ppu.picture);

    // Toggle tall sprites (invalidates `oam_rows` via `update_sprite_height`).
    fast.ppu.ctrl = ctrl::TALL;
    exact.ppu.ctrl = ctrl::TALL;
    fast.ppu.update_sprite_height(ctrl::TALL);
    exact.ppu.update_sprite_height(ctrl::TALL);
    fast.frame();
    exact.frame();
    assert_eq!(fast.ppu.picture, exact.ppu.picture);

    // Mutate OAM and mark dirty, then check savestate reload invalidates cached rows too.
    let mut saved = StateIo::save();
    fast.ppu.state(&mut saved);
    let bytes = saved.into_bytes();

    fast.ppu.oam.fill(0xff);
    fast.ppu.oam_changed();
    fast.frame();
    assert_ne!(fast.ppu.picture, exact.ppu.picture);

    let mut load = StateIo::load(bytes);
    fast.ppu.state(&mut load);
    fast.ppu.forget_lines();
    fast.frame();
    exact.frame();
    assert_eq!(fast.ppu.picture, exact.ppu.picture);
}
