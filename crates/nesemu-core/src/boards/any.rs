//! Any board, behind a pointer. A Dendy has its boards this way, as few games are for one alone:
//! code of its own for each board would make each build much longer. It is slower than that, and
//! still many times faster than the console.

use crate::board::Board;
use crate::cpu::{Clock, Wires};
use crate::ppu::View;
use crate::sound::Played;
use forge_state::StateIo;

/// What a board does, as one that a pointer can have. Its methods are all of [`Board`]'s.
trait Object: Send {
    fn copy(&self) -> Box<dyn Object>;
    fn program(&mut self, address: u16) -> u8;
    fn read(&mut self, wires: &mut Wires, address: u16) -> Option<u8>;
    fn before_write(&self, now: Clock, address: u16, data: u8) -> Option<Clock>;
    fn before_read(&self, address: u16) -> Option<Clock>;
    fn write(&mut self, wires: &mut Wires, address: u16, data: u8);
    fn pattern(&mut self, address: u16) -> u8;
    fn write_pattern(&mut self, address: u16, data: u8);
    fn name(&mut self, address: u16) -> u8;
    fn write_name(&mut self, address: u16, data: u8);
    fn address_changed(&mut self, wires: &mut Wires, address: u16, at: Clock);
    fn sprites_start(&mut self, wires: &mut Wires);
    fn sprites_end(&mut self, wires: &mut Wires);
    fn see_ppu(&mut self, view: View);
    fn needs_ppu(&self, now: Clock) -> bool;
    fn mask_written(&mut self, on: bool);
    fn count_cycles(&mut self, wires: &mut Wires);
    fn add_sound(&mut self, now: Clock, samples: &mut [i16]);
    fn end_frame(&mut self, frame: Clock);
    fn reset(&mut self);
    fn state(&mut self, io: &mut StateIo);
    fn state_version(&self) -> u32;
    fn added_state(&mut self, io: &mut StateIo, version: u32, played: Played);
    fn battery(&self) -> Option<&[u8]>;
    fn battery_mut(&mut self) -> Option<&mut [u8]>;
    fn load_battery(&mut self, kept: &[u8]) -> bool;
    fn fds_side_count(&self) -> usize;
    fn fds_side(&self) -> Option<usize>;
    fn set_fds_side(&mut self, side: Option<usize>);
    fn set_fds_fast_loading(&mut self, on: bool);
    fn set_fds_auto_flip(&mut self, on: bool);
}

impl<B: Board> Object for B {
    fn copy(&self) -> Box<dyn Object> {
        Box::new(self.clone())
    }
    fn program(&mut self, address: u16) -> u8 {
        Board::program(self, address)
    }
    fn read(&mut self, wires: &mut Wires, address: u16) -> Option<u8> {
        Board::read(self, wires, address)
    }
    fn before_write(&self, now: Clock, address: u16, data: u8) -> Option<Clock> {
        Board::before_write(self, now, address, data)
    }
    fn before_read(&self, address: u16) -> Option<Clock> {
        Board::before_read(self, address)
    }
    fn write(&mut self, wires: &mut Wires, address: u16, data: u8) {
        Board::write(self, wires, address, data);
    }
    fn pattern(&mut self, address: u16) -> u8 {
        Board::pattern(self, address)
    }
    fn write_pattern(&mut self, address: u16, data: u8) {
        Board::write_pattern(self, address, data);
    }
    fn name(&mut self, address: u16) -> u8 {
        Board::name(self, address)
    }
    fn write_name(&mut self, address: u16, data: u8) {
        Board::write_name(self, address, data);
    }
    fn address_changed(&mut self, wires: &mut Wires, address: u16, at: Clock) {
        Board::address_changed(self, wires, address, at);
    }
    fn sprites_start(&mut self, wires: &mut Wires) {
        Board::sprites_start(self, wires);
    }
    fn sprites_end(&mut self, wires: &mut Wires) {
        Board::sprites_end(self, wires);
    }
    fn see_ppu(&mut self, view: View) {
        Board::see_ppu(self, view);
    }
    fn needs_ppu(&self, now: Clock) -> bool {
        Board::needs_ppu(self, now)
    }
    fn mask_written(&mut self, on: bool) {
        Board::mask_written(self, on);
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        Board::count_cycles(self, wires);
    }
    fn add_sound(&mut self, now: Clock, samples: &mut [i16]) {
        Board::add_sound(self, now, samples);
    }
    fn end_frame(&mut self, frame: Clock) {
        Board::end_frame(self, frame);
    }
    fn reset(&mut self) {
        Board::reset(self);
    }
    fn state(&mut self, io: &mut StateIo) {
        Board::state(self, io);
    }
    fn state_version(&self) -> u32 {
        Board::state_version(self)
    }
    fn added_state(&mut self, io: &mut StateIo, version: u32, played: Played) {
        Board::added_state(self, io, version, played);
    }
    fn battery(&self) -> Option<&[u8]> {
        Board::battery(self)
    }
    fn battery_mut(&mut self) -> Option<&mut [u8]> {
        Board::battery_mut(self)
    }
    fn load_battery(&mut self, kept: &[u8]) -> bool {
        Board::load_battery(self, kept)
    }
    fn fds_side_count(&self) -> usize {
        Board::fds_side_count(self)
    }
    fn fds_side(&self) -> Option<usize> {
        Board::fds_side(self)
    }
    fn set_fds_side(&mut self, side: Option<usize>) {
        Board::set_fds_side(self, side);
    }
    fn set_fds_fast_loading(&mut self, on: bool) {
        Board::set_fds_fast_loading(self, on);
    }
    fn set_fds_auto_flip(&mut self, on: bool) {
        Board::set_fds_auto_flip(self, on);
    }
}

/// Any board that watches the PPU, counts cycles and has to know what the PPU does, as these
/// say. **They have to be the board's own:** games can differ when the PPU catches up more often.
pub struct Any<const WATCHES: bool, const COUNTS: bool, const SEES_PPU: bool>(Box<dyn Object>);

impl<const WATCHES: bool, const COUNTS: bool, const SEES_PPU: bool> Any<WATCHES, COUNTS, SEES_PPU> {
    /// The same board in this type.
    ///
    /// # Panics
    ///
    /// When one of them is not the board's own.
    pub fn new<B: Board>(board: B) -> Self {
        assert_eq!((B::WATCHES, B::COUNTS, B::SEES_PPU), (WATCHES, COUNTS, SEES_PPU));
        Self(Box::new(board))
    }
}

impl<const WATCHES: bool, const COUNTS: bool, const SEES_PPU: bool> Clone
    for Any<WATCHES, COUNTS, SEES_PPU>
{
    fn clone(&self) -> Self {
        // Of what is in the box, and not of the box.
        Self((*self.0).copy())
    }
}

impl<const WATCHES: bool, const COUNTS: bool, const SEES_PPU: bool> Board
    for Any<WATCHES, COUNTS, SEES_PPU>
{
    const WATCHES: bool = WATCHES;
    const COUNTS: bool = COUNTS;
    const SEES_PPU: bool = SEES_PPU;

    fn program(&mut self, address: u16) -> u8 {
        (*self.0).program(address)
    }
    fn read(&mut self, wires: &mut Wires, address: u16) -> Option<u8> {
        (*self.0).read(wires, address)
    }
    fn before_write(&self, now: Clock, address: u16, data: u8) -> Option<Clock> {
        (*self.0).before_write(now, address, data)
    }
    fn before_read(&self, address: u16) -> Option<Clock> {
        (*self.0).before_read(address)
    }
    fn write(&mut self, wires: &mut Wires, address: u16, data: u8) {
        (*self.0).write(wires, address, data);
    }
    fn pattern(&mut self, address: u16) -> u8 {
        (*self.0).pattern(address)
    }
    fn write_pattern(&mut self, address: u16, data: u8) {
        (*self.0).write_pattern(address, data);
    }
    fn name(&mut self, address: u16) -> u8 {
        (*self.0).name(address)
    }
    fn write_name(&mut self, address: u16, data: u8) {
        (*self.0).write_name(address, data);
    }
    fn address_changed(&mut self, wires: &mut Wires, address: u16, at: Clock) {
        (*self.0).address_changed(wires, address, at);
    }
    fn sprites_start(&mut self, wires: &mut Wires) {
        (*self.0).sprites_start(wires);
    }
    fn sprites_end(&mut self, wires: &mut Wires) {
        (*self.0).sprites_end(wires);
    }
    fn see_ppu(&mut self, view: View) {
        (*self.0).see_ppu(view);
    }
    fn needs_ppu(&self, now: Clock) -> bool {
        (*self.0).needs_ppu(now)
    }
    fn mask_written(&mut self, on: bool) {
        (*self.0).mask_written(on);
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        (*self.0).count_cycles(wires);
    }
    fn add_sound(&mut self, now: Clock, samples: &mut [i16]) {
        (*self.0).add_sound(now, samples);
    }
    fn end_frame(&mut self, frame: Clock) {
        (*self.0).end_frame(frame);
    }
    fn reset(&mut self) {
        (*self.0).reset();
    }
    fn state(&mut self, io: &mut StateIo) {
        (*self.0).state(io);
    }
    fn state_version(&self) -> u32 {
        (*self.0).state_version()
    }
    fn added_state(&mut self, io: &mut StateIo, version: u32, played: Played) {
        (*self.0).added_state(io, version, played);
    }
    fn battery(&self) -> Option<&[u8]> {
        (*self.0).battery()
    }
    fn battery_mut(&mut self) -> Option<&mut [u8]> {
        (*self.0).battery_mut()
    }
    fn load_battery(&mut self, kept: &[u8]) -> bool {
        (*self.0).load_battery(kept)
    }
    fn fds_side_count(&self) -> usize {
        (*self.0).fds_side_count()
    }
    fn fds_side(&self) -> Option<usize> {
        (*self.0).fds_side()
    }
    fn set_fds_side(&mut self, side: Option<usize>) {
        (*self.0).set_fds_side(side);
    }
    fn set_fds_fast_loading(&mut self, on: bool) {
        (*self.0).set_fds_fast_loading(on);
    }
    fn set_fds_auto_flip(&mut self, on: bool) {
        (*self.0).set_fds_auto_flip(on);
    }
}
