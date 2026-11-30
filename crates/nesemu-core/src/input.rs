//! What can be plugged in, and what the players do with it.
//!
//! Ported from Nestopia's `NstInpAdapter`, `NstInpFamilyKeyboard`, `NstInpPad`, `NstInpPaddle`, `NstInpPowerPad`,
//! `NstInpZapper` and `NstCartridgeInes` (`ATTRIBUTION.md`).

use crate::four_players;
use crate::ppu::{HEIGHT, WIDTH};
use forge_state::{StateIo, Stateful};

/// What is plugged into the console. All but four controllers leave the first one as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Controllers {
    /// Two controllers.
    #[default]
    Two,
    /// Four controllers, with the NES's adapter.
    Four,
    /// Four controllers, with the Famicom's adapter.
    FamicomFour,
    /// A light gun in the second port.
    LightGun,
    /// A Power Pad in the second port.
    PowerPad,
    /// A paddle in the second port.
    Paddle,
    /// The Famicom's keyboard, beside two controllers. Its data recorder is not here.
    Keyboard,
}

impl Controllers {
    /// What a game is made for, by the number that its NES 2.0 header has for it.
    pub fn of(device: u8) -> Self {
        match device {
            // With the second number, each player holds two controllers.
            four_players::NES | 0x1c => Self::Four,
            four_players::FAMICOM => Self::FamicomFour,
            0x08 => Self::LightGun,
            0x0b | 0x0c => Self::PowerPad,
            0x0f => Self::Paddle,
            0x23 => Self::Keyboard,
            _ => Self::Two,
        }
    }
}

/// What the players do in a frame. What is not plugged in does not matter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Input {
    /// The buttons of up to four controllers: A, B, select, start, up, down, left and right,
    /// from bit 0.
    pub pads: [u8; 4],
    /// The dot of the picture that the light gun points at, if any: how far right, and down.
    pub aim: Option<(u8, u8)>,
    /// Whether the light gun's trigger is pulled.
    pub trigger: bool,
    /// The Power Pad's buttons 1 to 12, from bit 0.
    pub mat: u16,
    /// Where the paddle is: from 32, all the way left, to 176.
    pub paddle: u8,
    /// Whether the paddle's button is held.
    pub paddle_button: bool,
    /// The keyboard's keys that are held, a byte for each row. Bits 0 to 3 are the first column's
    /// keys, as they are in bits 1 to 4 of what is read, and bits 4 to 7 are the second one's. See
    /// <https://www.nesdev.org/wiki/Family_BASIC_Keyboard>.
    pub keys: [u8; 9],
}

impl From<[u8; 2]> for Input {
    fn from([first, second]: [u8; 2]) -> Self {
        Self { pads: [first, second, 0, 0], ..Self::default() }
    }
}

/// A controller. Its buttons are as in [`Input::pads`].
#[derive(Clone, Copy, Debug)]
pub struct Pad {
    /// The buttons that are held.
    pub buttons: u8,
    strobe: bool,
    /// The buttons that are still to be read, inverted. After them come ones.
    stream: u8,
}

forge_state::state_fields!(Pad { buttons, strobe, stream });

impl Pad {
    /// A controller that nobody holds.
    pub const NEW: Self = Self { buttons: 0, strobe: false, stream: 0xff };

    /// Holds these buttons. The D-pad cannot be pressed on two opposite sides.
    pub fn hold(&mut self, mut buttons: u8) {
        for both in [0x30, 0xc0] {
            if buttons & both == both {
                buttons &= !both;
            }
        }
        self.buttons = buttons;
    }

    /// Reads the next button.
    pub fn read(&mut self) -> u8 {
        if self.strobe {
            return self.buttons & 1;
        }
        let bit = !self.stream & 1;
        self.stream >>= 1;
        bit
    }

    /// The console's strobe changes.
    pub fn strobe(&mut self, on: bool) {
        if self.strobe && !on {
            self.stream = !self.buttons;
        }
        self.strobe = on;
    }
}

/// What a Power Pad sends when nobody is on it.
const EMPTY_MAT: u32 = 0x55ff << 3;

/// Where each of the Power Pad's buttons is in what it sends, two bits at a time.
const MAT: [u32; 12] =
    [0x20, 0x08, 0x40, 0x10, 0x80, 0x800, 0x2_0000, 0x400, 0x200, 0x2000, 0x8000, 0x100];

/// Everything that is plugged in but the first two controllers.
#[derive(Clone, Debug)]
pub struct Ports {
    /// What is plugged in. It is chosen, and so it is not a part of a state.
    pub kind: Controllers,
    /// What the players do in this frame. It is not a part of a state either.
    pub input: Input,
    /// The third and the fourth controller.
    pub pads: [Pad; 2],
    strobe: bool,
    /// How much of each side of the adapter was read. For the keyboard, it is the row, and then
    /// whether the second column is chosen (bit 1) and the keys are on (bit 2).
    counts: [u8; 2],
    mat: u32,
    paddle: u16,
    paddle_button: u8,
}

impl Ports {
    /// Nothing but two controllers.
    pub fn new(kind: Controllers) -> Self {
        Self {
            kind,
            input: Input::default(),
            pads: [Pad::NEW; 2],
            strobe: false,
            counts: [0; 2],
            mat: EMPTY_MAT,
            paddle: 0,
            paddle_button: 0,
        }
    }

    /// Puts all that changes back to how it was when the console was turned on.
    pub fn reset(&mut self) {
        *self = Self { input: self.input, ..Self::new(self.kind) };
    }

    /// The console's strobe changes.
    pub fn strobe(&mut self, on: bool) {
        self.pads.iter_mut().for_each(|pad| pad.strobe(on));
        if on && self.kind != Controllers::Keyboard {
            self.counts = [0; 2];
        }
        if on && !self.strobe {
            let held = (0..12).filter(|i| self.input.mat >> i & 1 != 0);
            self.mat = held.fold(0, |all, i| all | MAT[i]) ^ EMPTY_MAT;
        }
        if !on && self.strobe {
            let position = u32::from(self.input.paddle.clamp(32, 176)) - 32;
            let sent = 255 - (82 + 172 * position / 144) as u8;
            self.paddle = u16::from(sent.reverse_bits()) << 4;
            self.paddle_button = u8::from(self.input.paddle_button) << 3;
        }
        self.strobe = on;
    }

    /// Reads one side of the adapter for four controllers. After two controllers, it says which
    /// side it is.
    pub fn read_four(&mut self, side: usize, first: &mut Pad) -> u8 {
        let at = self.counts[side];
        if at < 20 {
            self.counts[side] += u8::from(!self.strobe);
        }
        match at {
            0..8 => first.read(),
            8..16 => self.pads[side].read(),
            18..20 => (at - 18) ^ side as u8,
            _ => 0,
        }
    }

    /// Reads one side of the Famicom's adapter. It sends the third and the fourth controller at
    /// the same time as the first two, in the bit next to theirs.
    pub fn read_famicom_four(&mut self, side: usize, first: &mut Pad) -> u8 {
        first.read() | self.pads[side].read() << 1
    }

    /// What is written to `$4016` chooses the keyboard's row and column. The next row comes when
    /// the second column goes, and after the last there is one without keys.
    pub fn scan(&mut self, data: u8) {
        if self.kind != Controllers::Keyboard {
            return;
        }
        let [row, before] = &mut self.counts;
        if data & 4 != 0 {
            if *before & !data & 2 != 0 {
                *row = if *row < 9 { *row + 1 } else { 0 };
            }
            if data & 1 != 0 {
                *row = 0;
            }
            *before = data & 6;
        } else {
            // As in the base, the row and the column stay.
            *before &= 2;
        }
    }

    /// Reads four of the keyboard's keys: a bit is 0 when its key is held, and all are while the
    /// keys are off. The base does not turn them off: see the page that [`Input::keys`] names.
    pub fn read_keyboard(&self) -> u8 {
        let [row, chosen] = self.counts;
        if chosen & 4 == 0 {
            return 0;
        }
        let keys = self.input.keys.get(usize::from(row)).copied().unwrap_or(0);
        let keys = if chosen & 2 != 0 { keys >> 4 } else { keys & 0xf };
        (!keys & 0xf) << 1
    }

    /// Reads the Power Pad.
    pub fn read_mat(&mut self) -> u8 {
        let sent = self.mat;
        if !self.strobe {
            self.mat >>= 2;
        }
        !sent as u8 & 0x18
    }

    /// Reads the paddle.
    pub fn read_paddle(&mut self) -> u8 {
        let sent = self.paddle;
        if !self.strobe {
            self.paddle >>= 1;
        }
        sent as u8 & 0x10 | self.paddle_button
    }

    /// Reads the light gun, when so much of this picture is drawn. It sees a dot that is bright
    /// and was drawn just before.
    pub fn read_gun(&self, drawn: Option<u32>, picture: &[u16; WIDTH * HEIGHT]) -> u8 {
        let lit = || {
            let (x, y) = self.input.aim?;
            let dot = u32::from(y) * WIDTH as u32 + u32::from(x);
            let (drawn, color) = (drawn?, *picture.get(dot as usize)?);
            // As in the base, it sees nothing this early in the picture.
            let recent = (drawn.checked_sub(GLOW)?..drawn).contains(&dot);
            Some(recent && LIGHT[usize::from(color & 511)] >= BRIGHT)
        };
        u8::from(!lit().unwrap_or(false)) << 3 | u8::from(self.input.trigger) << 4
    }
}

/// All that changes while a game runs.
impl Stateful for Ports {
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.pads);
        io.io(&mut self.strobe);
        io.io(&mut self.counts);
        io.io(&mut self.mat);
        io.io(&mut self.paddle);
        io.io(&mut self.paddle_button);
    }
}

/// How many dots a dot glows for.
const GLOW: u32 = 384;
/// How much light the gun needs.
const BRIGHT: u8 = 0x40;
/// How much light each colour gives, with each tint.
#[rustfmt::skip]
const LIGHT: [u8; 512] = [
    0x66, 0x28, 0x23, 0x24, 0x29, 0x28, 0x25, 0x2b, 0x2f, 0x2e, 0x30, 0x2f, 0x2e, 0x00, 0x00, 0x00,
    0xad, 0x56, 0x56, 0x56, 0x56, 0x56, 0x57, 0x5c, 0x60, 0x60, 0x5b, 0x5a, 0x59, 0x00, 0x00, 0x00,
    0xff, 0xa2, 0x9d, 0x9d, 0xa3, 0xa4, 0xa5, 0xa7, 0xa9, 0xa8, 0xa7, 0xa7, 0xa7, 0x4f, 0x00, 0x00,
    0xff, 0xd9, 0xd7, 0xd8, 0xda, 0xda, 0xdb, 0xdc, 0xdc, 0xdc, 0xdb, 0xdc, 0xdc, 0xb8, 0x00, 0x00,
    0x5c, 0x19, 0x1b, 0x26, 0x2c, 0x2b, 0x24, 0x22, 0x25, 0x26, 0x23, 0x22, 0x21, 0x00, 0x00, 0x00,
    0xa0, 0x48, 0x48, 0x48, 0x4a, 0x49, 0x49, 0x50, 0x55, 0x54, 0x4e, 0x49, 0x49, 0x20, 0x00, 0x00,
    0xe6, 0x92, 0x8d, 0x8e, 0x90, 0x8a, 0x8c, 0x95, 0x99, 0x98, 0x96, 0x95, 0x95, 0x46, 0x00, 0x00,
    0xe6, 0xc9, 0xc7, 0xc8, 0xc4, 0xc1, 0xc1, 0xc5, 0xc9, 0xca, 0xca, 0xc9, 0xc9, 0xa9, 0x00, 0x00,
    0x5c, 0x25, 0x1a, 0x19, 0x1e, 0x1c, 0x1f, 0x26, 0x29, 0x2c, 0x32, 0x30, 0x2b, 0x00, 0x00, 0x00,
    0x9f, 0x4c, 0x48, 0x48, 0x48, 0x48, 0x4c, 0x55, 0x5a, 0x5a, 0x59, 0x57, 0x54, 0x10, 0x00, 0x00,
    0xea, 0x95, 0x94, 0x94, 0x95, 0x95, 0x95, 0x9b, 0x9f, 0x9f, 0x99, 0x96, 0x95, 0x46, 0x00, 0x00,
    0xea, 0xc9, 0xc9, 0xc9, 0xc9, 0xc9, 0xc9, 0xca, 0xca, 0xca, 0xc9, 0xca, 0xc9, 0xa9, 0x00, 0x00,
    0x50, 0x16, 0xf0, 0x1a, 0x20, 0x1e, 0x1b, 0x1a, 0x1d, 0x1e, 0x23, 0x22, 0x1d, 0x00, 0x00, 0x00,
    0x8f, 0x38, 0x38, 0x38, 0x39, 0x38, 0x3b, 0x44, 0x49, 0x48, 0x46, 0x43, 0x41, 0x00, 0x00, 0x00,
    0xd7, 0x7f, 0x7e, 0x7e, 0x7f, 0x7f, 0x80, 0x85, 0x89, 0x89, 0x83, 0x7f, 0x7f, 0x3b, 0x00, 0x00,
    0xd7, 0xb3, 0xb3, 0xb3, 0xb3, 0xb3, 0xb4, 0xb4, 0xb4, 0xb4, 0xb4, 0xb4, 0xb4, 0x98, 0x00, 0x00,
    0x5c, 0x24, 0x19, 0x20, 0x26, 0x25, 0x1c, 0x1e, 0x21, 0x23, 0x29, 0x2b, 0x2a, 0x00, 0x00, 0x00,
    0x9f, 0x4b, 0x44, 0x44, 0x48, 0x48, 0x49, 0x4a, 0x4f, 0x4e, 0x4e, 0x55, 0x53, 0x10, 0x00, 0x00,
    0xe8, 0x8a, 0x85, 0x86, 0x8c, 0x95, 0x95, 0x95, 0x95, 0x95, 0x95, 0x95, 0x93, 0x46, 0x00, 0x00,
    0xe8, 0xc2, 0xc0, 0xc0, 0xc2, 0xc6, 0xc9, 0xc9, 0xc9, 0xc9, 0xc9, 0xc9, 0xc6, 0xa9, 0x00, 0x00,
    0x50, 0x16, 0x14, 0x1f, 0x25, 0x23, 0x1c, 0x15, 0x19, 0x19, 0x1e, 0x1d, 0x1c, 0x00, 0x00, 0x00,
    0x8f, 0x38, 0x37, 0x39, 0x40, 0x3e, 0x38, 0x3e, 0x42, 0x42, 0x3f, 0x41, 0x40, 0x00, 0x00, 0x00,
    0xd7, 0x7a, 0x75, 0x75, 0x7b, 0x7f, 0x7f, 0x80, 0x81, 0x81, 0x7f, 0x7f, 0x7f, 0x3b, 0x00, 0x00,
    0xd7, 0xb2, 0xaf, 0xb0, 0xb2, 0xb3, 0xb3, 0xb4, 0xb4, 0xb3, 0xb3, 0xb4, 0xb3, 0x98, 0x00, 0x00,
    0x4f, 0x1c, 0x12, 0x17, 0x1c, 0x1b, 0x15, 0x17, 0x1a, 0x22, 0x27, 0x25, 0x23, 0x00, 0x00, 0x00,
    0x8f, 0x40, 0x38, 0x37, 0x38, 0x38, 0x38, 0x41, 0x45, 0x45, 0x4a, 0x4a, 0x49, 0x00, 0x00, 0x00,
    0xd7, 0x7e, 0x79, 0x7a, 0x7f, 0x7f, 0x7f, 0x80, 0x84, 0x84, 0x80, 0x80, 0x7f, 0x3b, 0x00, 0x00,
    0xd7, 0xb3, 0xb3, 0xb3, 0xb3, 0xb3, 0xb3, 0xb4, 0xb4, 0xb4, 0xb3, 0xb4, 0xb3, 0x98, 0x00, 0x00,
    0x45, 0x15, 0x10, 0x19, 0x1f, 0x1d, 0x18, 0x14, 0x17, 0x1b, 0x21, 0x1f, 0x1c, 0x00, 0x00, 0x00,
    0x85, 0x3a, 0x36, 0x36, 0x3a, 0x38, 0x37, 0x40, 0x45, 0x44, 0x44, 0x44, 0x43, 0x00, 0x00, 0x00,
    0xce, 0x7e, 0x79, 0x7a, 0x7f, 0x7f, 0x7f, 0x80, 0x85, 0x85, 0x80, 0x80, 0x7f, 0x30, 0x00, 0x00,
    0xce, 0xae, 0xae, 0xae, 0xae, 0xae, 0xae, 0xae, 0xaf, 0xaf, 0xae, 0xae, 0xae, 0x8e, 0x00, 0x00,
];

#[cfg(test)]
mod tests {
    use super::*;

    fn ports(kind: Controllers, input: Input) -> Ports {
        let mut ports = Ports::new(kind);
        ports.input = input;
        ports.strobe(true);
        ports.strobe(false);
        ports
    }

    #[test]
    fn the_adapter_sends_two_controllers_and_then_which_side_it_is() {
        for (side, name) in [(0, [0, 1]), (1, [1, 0])] {
            let mut ports = Ports::new(Controllers::Four);
            let mut first = Pad::NEW;
            first.hold(0b0001_0101);
            ports.pads[side].hold(0b1000_0010);
            for on in [true, false] {
                first.strobe(on);
                ports.strobe(on);
            }
            let sent: Vec<u8> = (0..22).map(|_| ports.read_four(side, &mut first)).collect();
            let byte = |bits: &[u8]| bits.iter().rev().fold(0, |all, bit| all << 1 | bit);
            assert_eq!((byte(&sent[..8]), byte(&sent[8..16])), (0b0001_0101, 0b1000_0010));
            assert_eq!(sent[16..], [0, 0, name[0], name[1], 0, 0]);
        }
    }

    #[test]
    fn the_famicoms_adapter_sends_both_controllers_of_a_side_at_once() {
        for side in [0, 1] {
            let mut ports = Ports::new(Controllers::FamicomFour);
            let mut first = Pad::NEW;
            first.hold(0b0001_0101);
            ports.pads[side].hold(0b1000_0010);
            ports.pads[1 - side].hold(0b0100_1000);
            for on in [true, false] {
                first.strobe(on);
                ports.strobe(on);
            }
            let sent: Vec<u8> = (0..9).map(|_| ports.read_famicom_four(side, &mut first)).collect();
            let byte = |bit: u8| sent[..8].iter().rev().fold(0, |all, s| all << 1 | s >> bit & 1);
            assert_eq!((byte(0), byte(1)), (0b0001_0101, 0b1000_0010));
            // After their buttons, controllers send ones.
            assert_eq!(sent[8], 3);
        }
    }

    #[test]
    fn each_button_of_the_power_pad_is_sent_in_its_own_place() {
        // As the console reads them: what bit 3 has, and then what bit 4 has.
        let order = [[2, 1, 5, 9, 6, 10, 11, 7], [4, 3, 12, 8, 0, 0, 0, 0]];
        for button in 1..=12 {
            let mat = 1 << (button - 1);
            let mut ports = ports(Controllers::PowerPad, Input { mat, ..Input::default() });
            for at in 0..8 {
                let sent = ports.read_mat();
                for (bit, order) in [0x08, 0x10].into_iter().zip(order) {
                    if order[at] != 0 {
                        assert_eq!(sent & bit != 0, order[at] == button, "{button}, {at}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_paddle_sends_where_it_is_from_the_highest_bit() {
        let read = |paddle, paddle_button| {
            let input = Input { paddle, paddle_button, ..Input::default() };
            let mut ports = ports(Controllers::Paddle, input);
            let sent: Vec<u8> = (0..8).map(|_| ports.read_paddle()).collect();
            assert!(sent.iter().all(|byte| (byte & 8 != 0) == paddle_button));
            sent.iter().fold(0u8, |all, byte| all << 1 | byte >> 4 & 1)
        };
        assert_eq!((read(0, false), read(32, true)), (255 - 82, 255 - 82));
        assert_eq!((read(176, true), read(255, false)), (1, 1));
    }

    #[test]
    fn the_keyboard_sends_four_keys_at_a_time_and_nothing_while_it_is_off() {
        let mut ports = Ports::new(Controllers::Keyboard);
        ports.input.keys = [0x21, 0, 0, 0, 0, 0, 0, 0, 0x80];
        assert_eq!(ports.read_keyboard(), 0, "it is off");
        ports.scan(5);
        let mut read = |data| {
            ports.scan(data);
            ports.read_keyboard()
        };
        assert_eq!([read(4), read(6), read(4)], [0x1c, 0x1a, 0x1e], "the second row has none");
        for _ in 2..9 {
            assert_eq!([read(6), read(4)], [0x1e; 2]);
        }
        assert_eq!([read(6), read(4)], [0x0e, 0x1e], "the last row, and the one without keys");
        assert_eq!([read(6), read(4), read(0), read(4)], [0x1e, 0x1c, 0, 0x1c], "the first again");
        ports.strobe(true);
        assert_eq!(ports.read_keyboard(), 0x1c, "a strobe alone is no scan");
    }

    #[test]
    fn the_gun_sees_a_bright_dot_just_after_it_was_drawn() {
        let mut picture = [0x0f; WIDTH * HEIGHT];
        let dot = 100 * WIDTH + 50;
        picture[dot] = 0x30;
        let read = |aim, drawn: Option<usize>| {
            let input = Input { aim, trigger: true, ..Input::default() };
            let ports = ports(Controllers::LightGun, input);
            ports.read_gun(drawn.map(|drawn| drawn as u32), &picture)
        };
        let (dark, light) = (0x18, 0x10);
        let aim = Some((50, 100));
        assert_eq!(read(aim, Some(dot)), dark, "it is not drawn yet");
        assert_eq!([dot + 1, dot + 384].map(|drawn| read(aim, Some(drawn))), [light; 2]);
        assert_eq!(read(aim, Some(dot + 385)), dark, "it does not glow any more");
        assert_eq!(read(Some((51, 100)), Some(dot + 2)), dark);
        assert_eq!((read(None, Some(dot + 1)), read(aim, None)), (dark, dark));
        assert_eq!(read(Some((0, 255)), Some(dot + 1)), dark, "that is below the picture");
    }
}
