//! Boards that few games have share the code of the console, so that it is not made again for
//! each of them, and then for PAL and Dendy too: that makes a build slow, and the app large.
//!
//! What they do is called through a pointer. A program writes to registers rarely, and for a board
//! that counts cycles it costs little. At each of the PPU's addresses it costs more, so a board
//! that watches those has code of its own. So does FME-7, whose games were slower here.

use super::{Mapper, Memory};
use crate::cpu::{Clock, Wires};
use crate::sound::Played;
use forge_state::StateIo;

/// A mapper of any type. It has what a mapper does, but for what is asked at each read or for each
/// of the PPU's addresses: see [`Mapper::READS`] and [`Mapper::WATCHES`].
trait Any: Send {
    fn copy(&self) -> Box<dyn Any>;
    fn power_on(&mut self, memory: &mut Memory);
    fn before_write(&self, now: Clock, address: u16, data: u8) -> Option<Clock>;
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8);
    fn read(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16) -> Option<u8>;
    fn before_write_low(&self, address: u16) -> Option<Clock>;
    fn write_low(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8);
    fn add_sound(&mut self, now: Clock, samples: &mut [i16]);
    fn set_sound_limit(&mut self, limit: Clock);
    fn count_cycles(&mut self, wires: &mut Wires);
    fn interrupts_from(&self, cycle: Clock) -> Clock;
    fn end_frame(&mut self, frame: Clock);
    fn reset(&mut self, memory: &mut Memory);
    fn state(&mut self, io: &mut StateIo);
    fn state_version(&self) -> u32;
    fn added_state(&mut self, io: &mut StateIo, version: u32, played: Played);
}

impl<M: Mapper> Any for M {
    fn copy(&self) -> Box<dyn Any> {
        Box::new(self.clone())
    }
    fn power_on(&mut self, memory: &mut Memory) {
        Mapper::power_on(self, memory);
    }
    fn before_write(&self, now: Clock, address: u16, data: u8) -> Option<Clock> {
        Mapper::before_write(self, now, address, data)
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        Mapper::write(self, memory, wires, address, data);
    }
    fn read(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16) -> Option<u8> {
        Mapper::read(self, memory, wires, address)
    }
    fn before_write_low(&self, address: u16) -> Option<Clock> {
        Mapper::before_write_low(self, address)
    }
    fn write_low(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        Mapper::write_low(self, memory, wires, address, data);
    }
    fn add_sound(&mut self, now: Clock, samples: &mut [i16]) {
        Mapper::add_sound(self, now, samples);
    }
    fn set_sound_limit(&mut self, limit: Clock) {
        Mapper::set_sound_limit(self, limit);
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        Mapper::count_cycles(self, wires);
    }
    fn interrupts_from(&self, cycle: Clock) -> Clock {
        Mapper::interrupts_from(self, cycle)
    }
    fn end_frame(&mut self, frame: Clock) {
        Mapper::end_frame(self, frame);
    }
    fn reset(&mut self, memory: &mut Memory) {
        Mapper::reset(self, memory);
    }
    fn state(&mut self, io: &mut StateIo) {
        Mapper::state(self, io);
    }
    fn state_version(&self) -> u32 {
        Mapper::state_version(self)
    }
    fn added_state(&mut self, io: &mut StateIo, version: u32, played: Played) {
        Mapper::added_state(self, io, version, played);
    }
}

/// Any mapper that counts cycles, or that does not, as this says. **It has to be what the mapper's
/// own is:** without it, the mapper's interrupts are lost.
pub struct Shared<const COUNTS: bool>(Box<dyn Any>);

impl<const COUNTS: bool> Shared<COUNTS> {
    /// The same mapper in this type.
    ///
    /// # Panics
    ///
    /// When the mapper counts and this type does not, or the other way around.
    pub fn new<M: Mapper>(mapper: M) -> Self {
        const { assert!(!M::READS && !M::WATCHES, "this mapper needs code of its own") };
        assert_eq!(M::COUNTS, COUNTS);
        Self(Box::new(mapper))
    }
}

impl<const COUNTS: bool> Clone for Shared<COUNTS> {
    fn clone(&self) -> Self {
        // Of what is in the box, and not of the box.
        Self((*self.0).copy())
    }
}

impl<const COUNTS: bool> Mapper for Shared<COUNTS> {
    const COUNTS: bool = COUNTS;

    fn power_on(&mut self, memory: &mut Memory) {
        (*self.0).power_on(memory);
    }
    fn before_write(&self, now: Clock, address: u16, data: u8) -> Option<Clock> {
        (*self.0).before_write(now, address, data)
    }
    fn write(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        (*self.0).write(memory, wires, address, data);
    }
    fn read(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16) -> Option<u8> {
        (*self.0).read(memory, wires, address)
    }
    fn before_write_low(&self, address: u16) -> Option<Clock> {
        (*self.0).before_write_low(address)
    }
    fn write_low(&mut self, memory: &mut Memory, wires: &mut Wires, address: u16, data: u8) {
        (*self.0).write_low(memory, wires, address, data);
    }
    fn add_sound(&mut self, now: Clock, samples: &mut [i16]) {
        (*self.0).add_sound(now, samples);
    }
    fn set_sound_limit(&mut self, limit: Clock) {
        (*self.0).set_sound_limit(limit);
    }
    #[inline(always)]
    fn count_cycles(&mut self, wires: &mut Wires) {
        if COUNTS {
            (*self.0).count_cycles(wires);
        }
    }
    fn interrupts_from(&self, cycle: Clock) -> Clock {
        (*self.0).interrupts_from(cycle)
    }
    fn end_frame(&mut self, frame: Clock) {
        (*self.0).end_frame(frame);
    }
    fn reset(&mut self, memory: &mut Memory) {
        (*self.0).reset(memory);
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
}
