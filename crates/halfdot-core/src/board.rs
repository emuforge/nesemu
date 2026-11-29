//! What a cartridge's board does for the PPU.

use crate::cpu::{Clock, Wires};

/// A cartridge's board, as the PPU sees it. It is a type parameter of the console, so that each
/// board gets code of its own with direct calls.
pub trait Board {
    /// Reads pattern memory, at `$0000-$1FFF`.
    fn pattern(&mut self, address: u16) -> u8;
    /// Writes pattern memory, if it can be written.
    fn write_pattern(&mut self, address: u16, data: u8);
    /// Reads a name table. Only the low 12 bits of the address count.
    fn name(&mut self, address: u16) -> u8;
    /// Writes a name table. Only the low 12 bits of the address count.
    fn write_name(&mut self, address: u16, data: u8);
    /// The PPU put another address on its bus at `at`.
    #[inline(always)]
    fn address_changed(&mut self, _wires: &mut Wires, _address: u16, _at: Clock) {}
    /// Dot 257 of a line that is drawn.
    #[inline(always)]
    fn sprites_start(&mut self, _wires: &mut Wires) {}
    /// Dot 320 of a line that is drawn, and of the one before the first.
    #[inline(always)]
    fn sprites_end(&mut self, _wires: &mut Wires) {}
}
