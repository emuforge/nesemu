use super::*;
use crate::board::Abroad;
use crate::cpu::{CYCLE, Cpu};

/// Pattern memory whose tile 1 is solid, and name tables that can be written.
#[derive(Clone)]
struct Plain {
    names: [u8; 0x1000],
    changes: usize,
}

impl Board for Plain {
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
    fn address_changed(&mut self, _: &mut Wires, _: u16, _: Clock) {
        self.changes += 1;
    }
}

struct Test {
    ppu: Ppu,
    wires: Wires,
    board: Plain,
}

impl Test {
    /// A PPU whose first frame, the one after power-on, is over.
    fn new() -> Self {
        let wires = Cpu::new(Box::new([0; 0x800]), FRAME, [CYCLE, DOT]).wires;
        let mut t =
            Self { ppu: Ppu::new(), wires, board: Plain { names: [0; 0x1000], changes: 0 } };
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

#[test]
fn stopping_anywhere_gives_the_same_picture() {
    let draw = |stops: &dyn Fn(Clock) -> Clock| {
        let mut t = Test::new();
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
        (t.ppu.picture.clone(), statuses, t.ppu.scroll.address, t.board.changes)
    };
    let whole = draw(&|_| FRAME);
    assert!(whole.0.iter().any(|&p| p >= 0x10), "sprites are drawn");
    for stops in [1, 3, 5, 7, 13, 341, 1000] {
        assert!(draw(&|_| stops * DOT) == whole, "every {stops} dots");
    }
    assert!(draw(&|at| DOT * (1 + at / DOT * 7 % 19)) == whole, "uneven stops");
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
    let board = || Plain { names: [0; 0x1000], changes: 0 };
    assert_eq!(lines_until_blanking(board()), 1);
    assert_eq!(lines_until_blanking(Abroad::<_, false>(board())), 1, "PAL");
    assert_eq!(lines_until_blanking(Abroad::<_, true>(board())), 51, "Dendy");
}
