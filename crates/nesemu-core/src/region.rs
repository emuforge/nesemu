//! The three kinds of console, and their numbers.

use crate::cpu::Clock;
use crate::ppu::LINE;

/// A kind of console. They are not only faster and slower: a cycle of the processor has another
/// number of dots on PAL, and Dendy has NTSC's, with PAL's longer frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Region {
    /// The NES of Japan and America, and the Famicom.
    #[default]
    Ntsc,
    /// The NES of Europe and Australia.
    Pal,
    /// Copies of the Famicom for televisions like Europe's. They run games for NTSC.
    Dendy,
}

impl Region {
    /// All of them.
    pub const ALL: [Self; 3] = [Self::Ntsc, Self::Pal, Self::Dendy];

    /// How long a cycle of the processor is, in master clocks.
    pub const fn cycle(self) -> Clock {
        match self {
            Self::Ntsc => 12,
            Self::Pal => 16,
            Self::Dendy => 15,
        }
    }

    /// How long a dot is, in master clocks.
    pub const fn dot(self) -> Clock {
        match self {
            Self::Ntsc => 4,
            Self::Pal | Self::Dendy => 5,
        }
    }

    /// How many lines a frame has.
    pub const fn lines(self) -> Clock {
        match self {
            Self::Ntsc => 262,
            Self::Pal | Self::Dendy => 312,
        }
    }

    /// How many lines of vertical blanking come before the line that is before the picture.
    pub const fn blank_lines(self) -> Clock {
        match self {
            Self::Ntsc | Self::Dendy => 20,
            Self::Pal => 70,
        }
    }

    /// How many more lines than on other consoles nothing happens in, between the picture and
    /// vertical blanking.
    pub const fn idle_lines(self) -> Clock {
        match self {
            Self::Ntsc | Self::Pal => 0,
            Self::Dendy => 50,
        }
    }

    /// When vertical blanking ends, in master clocks since the frame began.
    pub const fn vblank_end(self) -> Clock {
        self.blank_lines() * LINE * self.dot()
    }

    /// How long a frame is, in master clocks.
    pub const fn frame(self) -> Clock {
        self.lines() * LINE * self.dot()
    }

    /// How many frames it has a second.
    pub fn rate(self) -> f64 {
        match self {
            // An odd frame is a dot shorter while something is drawn.
            Self::Ntsc => 39_375_000.0 / 655_171.0,
            Self::Pal | Self::Dendy => 53_203_425.0 / 1_063_920.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_frame_has_its_blanking_its_idle_lines_and_242_others() {
        for region in Region::ALL {
            let others = region.lines() - region.blank_lines() - region.idle_lines();
            assert_eq!(others, 242, "{region:?}: the picture, and the lines beside it");
        }
    }

    #[test]
    fn a_cycle_is_three_dots_but_on_pal() {
        let dots = Region::ALL.map(|r| f64::from(r.cycle()) / f64::from(r.dot()));
        assert_eq!(dots, [3.0, 3.2, 3.0]);
    }
}
