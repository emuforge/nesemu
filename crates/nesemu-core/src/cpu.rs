//! The 2A03's processor: a 6502 without decimal mode.
//!
//! Ported from Nestopia's `NstCpu.cpp` and `NstCpu.hpp` (`ATTRIBUTION.md`), with its model of time.
//! Time is counted in master clocks, and devices catch up to [`Wires::now`] when they are reached.
//! So what matters is *when* in an instruction each access happens, and the addressing modes
//! follow the base in that, access by access.
//!
//! Unlike the base, the bus is a type parameter. An access is then a direct call that can be
//! inlined, where the base looks up a function for each address.

use crate::region::Region;

/// A moment, or a length of time, in master clocks since the frame began.
pub type Clock = u32;

/// A moment that never comes.
pub const NEVER: Clock = Clock::MAX;

/// How long a cycle is on an NTSC console, in master clocks. [`Bus::CYCLE`] is this console's.
pub const CYCLE: Clock = 12;

const NMI_VECTOR: u32 = 0xfffa;
const RESET_VECTOR: u32 = 0xfffc;
const IRQ_VECTOR: u32 = 0xfffe;

/// What can hold the IRQ line low.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum IrqSource {
    /// The cartridge.
    Cartridge = 0x01,
    /// The APU's frame counter.
    Frame = 0x40,
    /// The APU's delta modulation channel.
    Dmc = 0x80,
}

/// What the processor shares with everything on its bus.
#[derive(Clone, Debug)]
pub struct Wires {
    /// Now, in master clocks since the frame began.
    pub now: Clock,
    /// When the instruction that runs began.
    pub began: Clock,
    /// When devices have to be looked at next.
    pub wake: Clock,
    /// How long this frame is.
    pub frame: Clock,
    /// The length of all frames before this one.
    pub past: u64,
    /// The external data bus, which reads of nothing return.
    pub bus: u8,
    /// The internal data bus. Unlike the external one, it also follows reads of `$4015`.
    pub internal_bus: u8,
    /// Where the next byte of the program is read.
    pub pc: u16,
    /// The instruction that runs.
    pub opcode: u8,
    /// How long a cycle and a dot are on this console, in master clocks. They never change, and
    /// are for what is not made for each console.
    pub cycle: Clock,
    /// See `cycle`.
    pub dot: Clock,
    /// Whether the processor ignores IRQs: its I flag.
    pub masked: bool,
    /// The console's 2 KiB of memory.
    pub ram: Box<[u8; 0x800]>,
    nmi_at: Clock,
    pub(crate) irq_at: Clock,
    /// When this instruction looked for interrupts, if that was not just before its last cycle.
    polled_at: Clock,
    irq_low: u8,
    /// All of the processor when it last went back in the program, and when that was. It is zero
    /// when something else than the processor's registers has changed since, or could have. It is
    /// never saved, as each frame begins with [`Cpu::service`].
    seen: u64,
    seen_at: Clock,
}

/// The bus, with the bytes of the instruction that runs. They stay next to the code that uses
/// them, and not in memory, and where they are is known to be where the program counter was.
/// Nothing reads them again after an instruction's own write, which can change the bank.
struct Ahead<'a, T> {
    bus: &'a mut T,
    at: u16,
    bytes: [u8; 4],
}

impl<T: Bus> Bus for Ahead<'_, T> {
    const CYCLE: Clock = T::CYCLE;
    const PLAIN: bool = T::PLAIN;

    #[inline(always)]
    fn read(&mut self, wires: &mut Wires, address: u16) -> u8 {
        match self.bytes.get(usize::from(address.wrapping_sub(self.at))) {
            Some(&byte) => byte,
            None => self.bus.read(wires, address),
        }
    }
    #[inline(always)]
    fn write(&mut self, wires: &mut Wires, address: u16, data: u8) {
        self.bus.write(wires, address, data);
    }
    #[inline(always)]
    fn run(&mut self, wires: &mut Wires) -> Clock {
        self.bus.run(wires)
    }
    #[inline(always)]
    fn dma(&mut self, wires: &mut Wires, address: u16) {
        self.bus.dma(wires, address);
    }
}

impl Wires {
    /// Something happens that a program can wait for, or that happens again each time.
    #[inline(always)]
    pub fn stir(&mut self) {
        self.seen = 0;
    }

    /// This is about to be written to RAM. The same value again changes nothing.
    #[inline(always)]
    fn stir_ram(&mut self, address: u16, data: u8) {
        if self.ram[usize::from(address & 0x7ff)] != data {
            self.stir();
        }
    }

    /// Master clocks since the console was turned on.
    pub fn total(&self) -> u64 {
        self.past + u64::from(self.now)
    }

    /// Stops the processor for some time, as DMA does.
    pub fn steal(&mut self, clocks: Clock) {
        self.now += clocks;
    }

    /// Makes sure that devices are looked at by then.
    pub fn wake_at(&mut self, at: Clock) {
        self.wake = self.wake.min(at);
    }

    /// Sets how long this frame is, which changes while it runs.
    pub fn set_frame(&mut self, clocks: Clock) {
        self.frame = clocks;
        self.wake_at(clocks);
    }

    /// The kind of console that this is.
    pub fn region(&self) -> Region {
        let is_this = |region: &Region| region.cycle() == self.cycle;
        Region::ALL.into_iter().find(is_this).unwrap_or_default()
    }

    /// How long after an interrupt is asked for the processor can see it.
    fn interrupt_edge(&self) -> Clock {
        self.cycle + self.cycle / 2
    }

    /// A device holds the IRQ line low from `at`.
    pub fn irq(&mut self, source: IrqSource, at: Clock) {
        self.irq_low |= source as u8;
        if !self.masked && self.irq_at == NEVER {
            self.irq_at = at + self.interrupt_edge();
            self.wake_at(self.irq_at);
        }
    }

    /// A device lets go of the IRQ line.
    pub fn clear_irq(&mut self, source: IrqSource) {
        self.irq_low &= !(source as u8);
        if self.irq_low == 0 {
            self.irq_at = NEVER;
        }
    }

    /// Which devices hold the IRQ line low, as bits of [`IrqSource`].
    pub fn irq_low(&self) -> u8 {
        self.irq_low
    }

    /// The PPU asks for an NMI at `at`.
    pub fn nmi(&mut self, at: Clock) {
        if self.nmi_at == NEVER {
            self.nmi_at = at + self.interrupt_edge();
            self.wake_at(self.nmi_at);
        }
    }

    /// Sprite DMA starts with the write that asks for it, when the instruction has already looked
    /// for interrupts. One that comes during the transfer waits for the next instruction's end.
    pub fn halt_for_dma(&mut self) {
        if self.polled_at == NEVER {
            self.polled_at = self.now + self.cycle;
        }
    }

    /// Whether the processor writes in the cycle that has this moment. DMA cannot halt it then.
    pub fn is_write_cycle(&self, at: Clock) -> bool {
        let cycle = at.wrapping_sub(self.began) / self.cycle;
        cycle < 8 && WRITE_CYCLES[usize::from(self.opcode)] >> cycle & 1 != 0
    }

    /// The APU's registers answer only while the processor's own address is in `$4000-$401F`.
    /// During DMA that address is where it was halted: the next byte of the program.
    pub fn apu_registers_answer(&self) -> bool {
        self.pc & 0xffe0 == 0x4000
    }

    fn set_buses(&mut self, data: u8) -> u8 {
        self.bus = data;
        self.internal_bus = data;
        data
    }
}

/// Everything the processor reaches by address, except its own memory's fast paths.
pub trait Bus {
    /// How long a cycle is, in master clocks.
    const CYCLE: Clock = CYCLE;
    /// See [`crate::board::Board::PLAIN`]. Then a read that can do or see more than the memory
    /// that is there calls [`Wires::stir`].
    const PLAIN: bool = false;
    /// Four bytes of the program from this address on, if reading them does nothing else.
    #[inline(always)]
    fn program_ahead(&self, _address: u16) -> Option<&[u8; 4]> {
        None
    }
    /// Reads an address, with all that reading it does. The processor sets its buses from it.
    fn read(&mut self, wires: &mut Wires, address: u16) -> u8;
    /// Writes to an address. Both buses already have the value.
    fn write(&mut self, wires: &mut Wires, address: u16, data: u8);
    /// Brings devices that run by themselves up to now, and says when they need it next.
    fn run(&mut self, wires: &mut Wires) -> Clock;
    /// Does the DMA that is due before the processor reads this address.
    fn dma(&mut self, wires: &mut Wires, address: u16);
}

/// The processor's registers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Registers {
    /// The accumulator.
    pub a: u8,
    /// The X index.
    pub x: u8,
    /// The Y index.
    pub y: u8,
    /// The stack pointer.
    pub sp: u8,
    /// The flags as they are pushed by an interrupt: B is clear, and bit 5 is set.
    pub p: u8,
    /// The program counter.
    pub pc: u16,
}

const C: u8 = 0x01;
const Z: u8 = 0x02;
const I: u8 = 0x04;
const D: u8 = 0x08;
const B: u8 = 0x10;
const R: u8 = 0x20;
const V: u8 = 0x40;
const N: u8 = 0x80;

/// The processor.
#[derive(Clone, Debug)]
pub struct Cpu {
    /// What it shares with the bus.
    pub wires: Wires,
    a: u8,
    x: u8,
    y: u8,
    sp: u8,
    /// Zero when the low byte is, and negative when bit 7 or 8 is set: BIT sets both apart.
    nz: u16,
    c: u8,
    v: bool,
    d: bool,
    jammed: bool,
}

impl Cpu {
    /// A processor that was just turned on, with this in its memory. It has not run its reset
    /// sequence: [`Cpu::boot`] does.
    pub fn new(ram: Box<[u8; 0x800]>, frame: Clock, [cycle, dot]: [Clock; 2]) -> Self {
        Self {
            wires: Wires {
                now: 0,
                began: 0,
                wake: 0,
                frame,
                past: 0,
                bus: 0,
                internal_bus: 0,
                pc: 0xfffc,
                opcode: 0,
                cycle,
                dot,
                masked: true,
                ram,
                nmi_at: NEVER,
                irq_at: NEVER,
                polled_at: NEVER,
                irq_low: 0,
                seen: 0,
                seen_at: 0,
            },
            a: 0,
            x: 0,
            y: 0,
            sp: 0xfd,
            nz: 1,
            c: 0,
            v: false,
            d: false,
            jammed: false,
        }
    }

    /// Presses the reset button. Memory and the other registers stay. [`Cpu::boot`] comes next.
    pub fn reset(&mut self, frame: Clock) {
        let ram = std::mem::replace(&mut self.wires.ram, Box::new([0; 0x800]));
        let fresh = Self::new(ram, frame, [self.wires.cycle, self.wires.dot]);
        self.wires = fresh.wires;
        self.sp = self.sp.wrapping_sub(3);
        self.jammed = false;
    }

    /// Reads where the program starts. `frame_counter` is what the APU's `$4017` has from then on.
    pub fn boot<T: Bus>(&mut self, bus: &mut T, frame_counter: u8) {
        self.wires.pc = self.read16(bus, RESET_VECTOR);
        bus.write(&mut self.wires, 0x4017, frame_counter);
        self.wires.now = 9 * T::CYCLE;
    }

    /// Whether an instruction has stopped the processor, until a reset.
    pub fn is_jammed(&self) -> bool {
        self.jammed
    }

    /// The registers, as a trace shows them.
    pub fn registers(&self) -> Registers {
        Registers {
            a: self.a,
            x: self.x,
            y: self.y,
            sp: self.sp,
            p: self.flags(),
            pc: self.wires.pc,
        }
    }

    /// Replaces the processor's registers (used by `forge-firmware` when comparing calls).
    #[cfg(feature = "firmware")]
    pub fn set_registers(&mut self, regs: Registers) {
        self.a = regs.a;
        self.x = regs.x;
        self.y = regs.y;
        self.sp = regs.sp;
        self.set_flags(regs.p);
        self.wires.pc = regs.pc;
    }

    /// Executes one instruction or takes a due interrupt, returning `true` if an interrupt was
    /// entered. Used by `forge-firmware` boundary watching.
    #[cfg(feature = "firmware")]
    pub fn step_watched<T: Bus>(&mut self, bus: &mut T) -> bool {
        let before_nmi = self.wires.nmi_at;
        let before_irq = self.wires.irq_at;
        let before_pc = self.wires.pc;
        let before_sp = self.sp;
        if self.wires.now >= self.wires.wake {
            self.service(bus);
            let took_interrupt = (before_nmi != NEVER && self.wires.nmi_at == NEVER)
                || (before_irq != NEVER && self.wires.irq_at == NEVER && self.sp != before_sp)
                || (self.wires.pc != before_pc && self.sp == before_sp.wrapping_sub(3));
            if took_interrupt {
                return true;
            }
        }
        self.step(bus);
        if self.wires.now >= self.wires.wake {
            self.service(bus);
        }
        false
    }

    /// Runs until the frame's end. The last instruction can end after it.
    pub fn run_frame<T: Bus>(&mut self, bus: &mut T) {
        self.service(bus);
        loop {
            loop {
                self.step(bus);
                if self.wires.now >= self.wires.wake {
                    break;
                }
            }
            self.service(bus);
            if self.wires.now >= self.wires.frame {
                break;
            }
        }
    }

    /// Starts counting from the next frame. Devices have done the same for their own times.
    pub fn end_frame(&mut self) {
        let w = &mut self.wires;
        w.now -= w.frame;
        w.past += u64::from(w.frame);
        if w.nmi_at != NEVER {
            w.nmi_at -= w.frame;
        }
        if w.irq_at != NEVER {
            w.irq_at = w.irq_at.saturating_sub(w.frame);
        }
        // This is about the instruction that just ran, and `service` has yet to use it.
        if w.polled_at != NEVER {
            w.polled_at = w.polled_at.saturating_sub(w.frame);
        }
    }

    /// Brings devices up to now and takes an interrupt that is due.
    pub fn service<T: Bus>(&mut self, bus: &mut T) {
        self.wires.stir();
        let mut next = bus.run(&mut self.wires).min(self.wires.frame);
        let w = &mut self.wires;
        let polled = if w.polled_at == NEVER { w.now } else { w.polled_at };
        if w.now < w.nmi_at {
            next = next.min(w.nmi_at);
            if polled < w.irq_at {
                next = next.min(w.irq_at);
            } else {
                w.irq_at = NEVER;
                self.interrupt(bus, false);
            }
        } else {
            w.nmi_at = NEVER;
            w.irq_at = NEVER;
            self.interrupt(bus, true);
        }
        self.wires.wake = next;
    }

    fn interrupt<T: Bus>(&mut self, bus: &mut T, nmi: bool) {
        if self.jammed {
            return;
        }
        // It looks like BRK to whatever asks which cycles write.
        self.wires.began = self.wires.now;
        self.wires.opcode = 0;
        self.push16(self.wires.pc);
        self.push(self.flags());
        self.wires.masked = true;
        self.wires.now += 7 * T::CYCLE;
        let vector = if nmi { NMI_VECTOR } else { self.irq_vector(bus) };
        self.wires.pc = self.read16(bus, vector);
        bus.run(&mut self.wires);
    }

    /// An NMI that comes early enough takes over the vector of an IRQ or BRK.
    fn irq_vector<T: Bus>(&mut self, bus: &mut T) -> u32 {
        if self.wires.now >= self.wires.frame {
            self.read(bus, 0x3000);
        }
        let w = &mut self.wires;
        if w.nmi_at != NEVER {
            if w.nmi_at + 2 * T::CYCLE <= w.now {
                w.nmi_at = NEVER;
                return NMI_VECTOR;
            }
            w.nmi_at = w.now + 1;
        }
        IRQ_VECTOR
    }

    fn flags(&self) -> u8 {
        let n = (self.nz | self.nz >> 1) as u8 & N;
        let z = if self.nz as u8 == 0 { Z } else { 0 };
        let flag = |set: bool, bit| if set { bit } else { 0 };
        n | z | self.c | flag(self.v, V) | flag(self.wires.masked, I) | flag(self.d, D) | R
    }

    fn set_flags(&mut self, p: u8) {
        self.nz = u16::from(!p & Z) | u16::from(p & N) << 1;
        self.c = p & C;
        self.v = p & V != 0;
        self.wires.masked = p & I != 0;
        self.d = p & D != 0;
    }

    // Accesses. They take addresses as `u32` so that indexing can go past the end and wrap.

    #[inline(always)]
    fn tick<T: Bus>(&mut self, cycles: Clock) {
        self.wires.now += cycles * T::CYCLE;
    }

    #[inline(always)]
    fn read<T: Bus>(&mut self, bus: &mut T, address: u32) -> u8 {
        let address = address as u16;
        let data = bus.read(&mut self.wires, address);
        self.wires.internal_bus = data;
        // $4015 is read inside the chip, so the external bus keeps what it had.
        if address != 0x4015 {
            self.wires.bus = data;
        }
        data
    }

    /// Two reads of which only the second is left on the buses.
    #[inline(always)]
    fn read16<T: Bus>(&mut self, bus: &mut T, address: u32) -> u16 {
        let low = bus.read(&mut self.wires, address as u16);
        let high = bus.read(&mut self.wires, address.wrapping_add(1) as u16);
        self.wires.set_buses(high);
        u16::from_le_bytes([low, high])
    }

    #[inline(always)]
    fn write<T: Bus>(&mut self, bus: &mut T, address: u32, data: u8) {
        match address as u16 {
            address @ 0..0x2000 => self.wires.stir_ram(address, data),
            _ => self.wires.stir(),
        }
        self.wires.set_buses(data);
        bus.write(&mut self.wires, address as u16, data);
    }

    #[inline(always)]
    fn read_zero(&mut self, address: u8) -> u8 {
        let data = self.wires.ram[usize::from(address)];
        self.wires.set_buses(data)
    }

    #[inline(always)]
    fn read_zero16(&mut self, address: u8) -> u32 {
        let low = self.read_zero(address);
        let high = self.read_zero(address.wrapping_add(1));
        u32::from(u16::from_le_bytes([low, high]))
    }

    #[inline(always)]
    fn fetch<T: Bus>(&mut self, bus: &mut T) -> u8 {
        let data = self.read(bus, u32::from(self.wires.pc));
        self.wires.pc = self.wires.pc.wrapping_add(1);
        data
    }

    /// Reads an operand of two bytes. Each has its own cycle, so that DMA can land on either.
    #[inline(always)]
    fn fetch16<T: Bus>(&mut self, bus: &mut T) -> u32 {
        self.tick::<T>(1);
        let low = self.fetch(bus);
        self.tick::<T>(1);
        let high = self.fetch(bus);
        u32::from(u16::from_le_bytes([low, high]))
    }

    #[inline(always)]
    fn push(&mut self, data: u8) {
        self.wires.stir_ram(0x100 + u16::from(self.sp), data);
        self.wires.ram[0x100 + usize::from(self.sp)] = data;
        self.wires.set_buses(data);
        self.sp = self.sp.wrapping_sub(1);
    }

    #[inline(always)]
    fn push16(&mut self, data: u16) {
        let [low, high] = data.to_le_bytes();
        self.push(high);
        self.push(low);
    }

    #[inline(always)]
    fn pull(&mut self) -> u8 {
        self.sp = self.sp.wrapping_add(1);
        let data = self.wires.ram[0x100 + usize::from(self.sp)];
        self.wires.set_buses(data)
    }

    #[inline(always)]
    fn pull16(&mut self) -> u16 {
        let low = self.pull();
        let high = self.pull();
        u16::from_le_bytes([low, high])
    }

    // Addressing modes: `*_r` reads, `*_w` gives an address to write to, and `*_rw` does both. A
    // read-modify-write instruction outside of the zero page first writes back what it read.

    #[inline(always)]
    fn implied<T: Bus>(&mut self, bus: &mut T) {
        self.tick::<T>(1);
        self.read(bus, u32::from(self.wires.pc));
        self.tick::<T>(1);
    }

    #[inline(always)]
    fn imm<T: Bus>(&mut self, bus: &mut T) -> u8 {
        let data = self.fetch(bus);
        self.tick::<T>(2);
        data
    }

    #[inline(always)]
    fn zp_r<T: Bus>(&mut self, bus: &mut T) -> u8 {
        let address = self.fetch(bus);
        self.tick::<T>(3);
        self.read_zero(address)
    }

    #[inline(always)]
    fn zp_w<T: Bus>(&mut self, bus: &mut T) -> u8 {
        let address = self.fetch(bus);
        self.tick::<T>(3);
        address
    }

    #[inline(always)]
    fn zp_rw<T: Bus>(&mut self, bus: &mut T) -> (u8, u8) {
        let address = self.fetch(bus);
        self.tick::<T>(5);
        (address, self.read_zero(address))
    }

    #[inline(always)]
    fn zpi_r<T: Bus>(&mut self, bus: &mut T, index: u8) -> u8 {
        let address = self.fetch(bus).wrapping_add(index);
        self.tick::<T>(4);
        self.read_zero(address)
    }

    #[inline(always)]
    fn zpi_w<T: Bus>(&mut self, bus: &mut T, index: u8) -> u8 {
        let address = self.fetch(bus).wrapping_add(index);
        self.tick::<T>(4);
        address
    }

    #[inline(always)]
    fn zpi_rw<T: Bus>(&mut self, bus: &mut T, index: u8) -> (u8, u8) {
        let address = self.fetch(bus).wrapping_add(index);
        self.tick::<T>(6);
        (address, self.read_zero(address))
    }

    #[inline(always)]
    fn abs_r<T: Bus>(&mut self, bus: &mut T) -> u8 {
        let address = self.abs_w(bus);
        self.timed_read(bus, address)
    }

    #[inline(always)]
    fn abs_w<T: Bus>(&mut self, bus: &mut T) -> u32 {
        let address = self.fetch16(bus);
        self.tick::<T>(1);
        address
    }

    #[inline(always)]
    fn abs_rw<T: Bus>(&mut self, bus: &mut T) -> (u32, u8) {
        let address = self.abs_w(bus);
        self.read_write_back(bus, address)
    }

    #[inline(always)]
    fn timed_read<T: Bus>(&mut self, bus: &mut T, address: u32) -> u8 {
        let data = self.read(bus, address);
        self.tick::<T>(1);
        data
    }

    #[inline(always)]
    fn read_write_back<T: Bus>(&mut self, bus: &mut T, address: u32) -> (u32, u8) {
        let data = self.timed_read(bus, address);
        self.store(bus, address, data);
        (address, data)
    }

    /// Reads a two-byte operand and adds the index. The first value is the sum, and the second the
    /// carry out of its low byte: without it, the sum is the address the chip reads first.
    #[inline(always)]
    fn indexed<T: Bus>(&mut self, bus: &mut T, index: u8) -> (u32, u32) {
        let pc = u32::from(self.wires.pc);
        let low = u32::from(self.read(bus, pc)) + u32::from(index);
        let high = u32::from(self.read(bus, pc + 1)) << 8;
        (high + low, low & 0x100)
    }

    #[inline(always)]
    fn abi_r<T: Bus>(&mut self, bus: &mut T, index: u8) -> u8 {
        let (address, carry) = self.indexed(bus, index);
        self.tick::<T>(3);
        if carry != 0 {
            self.timed_read(bus, address - carry);
        }
        let data = self.read(bus, address);
        self.wires.pc = self.wires.pc.wrapping_add(2);
        self.tick::<T>(1);
        data
    }

    #[inline(always)]
    fn abi_w<T: Bus>(&mut self, bus: &mut T, index: u8) -> u32 {
        let (address, carry) = self.indexed(bus, index);
        self.read(bus, address - carry);
        self.wires.pc = self.wires.pc.wrapping_add(2);
        self.tick::<T>(4);
        address
    }

    /// The read before the real one is a cycle earlier, in the APU's other phase, which `$4015`
    /// can tell.
    #[inline(always)]
    fn abi_rw<T: Bus>(&mut self, bus: &mut T, index: u8) -> (u32, u8) {
        let (address, carry) = self.indexed(bus, index);
        self.wires.pc = self.wires.pc.wrapping_add(2);
        self.tick::<T>(3);
        self.timed_read(bus, address - carry);
        self.read_write_back(bus, address)
    }

    #[inline(always)]
    fn izx_w<T: Bus>(&mut self, bus: &mut T) -> u32 {
        let pointer = self.fetch(bus).wrapping_add(self.x);
        self.tick::<T>(5);
        self.read_zero16(pointer)
    }

    #[inline(always)]
    fn izx_r<T: Bus>(&mut self, bus: &mut T) -> u8 {
        let address = self.izx_w(bus);
        self.timed_read(bus, address)
    }

    #[inline(always)]
    fn izx_rw<T: Bus>(&mut self, bus: &mut T) -> (u32, u8) {
        let address = self.izx_w(bus);
        self.read_write_back(bus, address)
    }

    #[inline(always)]
    fn izy<T: Bus>(&mut self, bus: &mut T, cycles: Clock) -> (u32, u32) {
        let pointer = self.fetch(bus);
        self.tick::<T>(cycles);
        let base = self.read_zero16(pointer);
        let address = base + u32::from(self.y);
        (address, ((base & 0xff) + u32::from(self.y)) & 0x100)
    }

    #[inline(always)]
    fn izy_r<T: Bus>(&mut self, bus: &mut T) -> u8 {
        let (address, carry) = self.izy(bus, 4);
        if carry != 0 {
            self.timed_read(bus, address - carry);
        }
        self.timed_read(bus, address)
    }

    #[inline(always)]
    fn izy_w<T: Bus>(&mut self, bus: &mut T) -> u32 {
        let (address, carry) = self.izy(bus, 5);
        self.read(bus, address - carry);
        address
    }

    #[inline(always)]
    fn izy_rw<T: Bus>(&mut self, bus: &mut T) -> (u32, u8) {
        let address = self.izy_w(bus);
        self.read_write_back(bus, address)
    }

    #[inline(always)]
    fn store<T: Bus>(&mut self, bus: &mut T, address: u32, data: u8) {
        self.write(bus, address, data);
        self.tick::<T>(1);
    }

    #[inline(always)]
    fn store_zero(&mut self, address: u8, data: u8) {
        self.wires.stir_ram(address.into(), data);
        self.wires.ram[usize::from(address)] = data;
        self.wires.set_buses(data);
    }

    // What instructions do.

    #[inline(always)]
    fn set_nz(&mut self, data: u8) -> u8 {
        self.nz = u16::from(data);
        data
    }

    fn lda(&mut self, data: u8) {
        self.a = self.set_nz(data);
    }

    fn ldx(&mut self, data: u8) {
        self.x = self.set_nz(data);
    }

    fn ldy(&mut self, data: u8) {
        self.y = self.set_nz(data);
    }

    fn lax(&mut self, data: u8) {
        self.lda(data);
        self.x = data;
    }

    fn adc(&mut self, data: u8) {
        let sum = u16::from(self.a) + u16::from(data) + u16::from(self.c);
        let result = sum as u8;
        self.v = !(self.a ^ data) & (self.a ^ result) & 0x80 != 0;
        self.c = (sum >> 8) as u8;
        self.lda(result);
    }

    fn sbc(&mut self, data: u8) {
        self.adc(!data);
    }

    fn and(&mut self, data: u8) {
        self.lda(self.a & data);
    }

    fn ora(&mut self, data: u8) {
        self.lda(self.a | data);
    }

    fn eor(&mut self, data: u8) {
        self.lda(self.a ^ data);
    }

    fn bit(&mut self, data: u8) {
        self.nz = u16::from(data & self.a != 0) | u16::from(data & N) << 1;
        self.v = data & V != 0;
    }

    fn compare(&mut self, register: u8, data: u8) {
        self.c = u8::from(register >= data);
        self.set_nz(register.wrapping_sub(data));
    }

    fn cmp(&mut self, data: u8) {
        self.compare(self.a, data);
    }

    fn cpx(&mut self, data: u8) {
        self.compare(self.x, data);
    }

    fn cpy(&mut self, data: u8) {
        self.compare(self.y, data);
    }

    fn asl(&mut self, data: u8) -> u8 {
        self.c = data >> 7;
        self.set_nz(data << 1)
    }

    fn lsr(&mut self, data: u8) -> u8 {
        self.c = data & 1;
        self.set_nz(data >> 1)
    }

    fn rol(&mut self, data: u8) -> u8 {
        let result = data << 1 | self.c;
        self.c = data >> 7;
        self.set_nz(result)
    }

    fn ror(&mut self, data: u8) -> u8 {
        let result = data >> 1 | self.c << 7;
        self.c = data & 1;
        self.set_nz(result)
    }

    fn inc(&mut self, data: u8) -> u8 {
        self.set_nz(data.wrapping_add(1))
    }

    fn dec(&mut self, data: u8) -> u8 {
        self.set_nz(data.wrapping_sub(1))
    }

    fn slo(&mut self, data: u8) -> u8 {
        let data = self.asl(data);
        self.ora(data);
        data
    }

    fn rla(&mut self, data: u8) -> u8 {
        let data = self.rol(data);
        self.and(data);
        data
    }

    fn sre(&mut self, data: u8) -> u8 {
        let data = self.lsr(data);
        self.eor(data);
        data
    }

    fn rra(&mut self, data: u8) -> u8 {
        let data = self.ror(data);
        self.adc(data);
        data
    }

    fn dcp(&mut self, data: u8) -> u8 {
        let data = data.wrapping_sub(1);
        self.cmp(data);
        data
    }

    fn isb(&mut self, data: u8) -> u8 {
        let data = data.wrapping_add(1);
        self.sbc(data);
        data
    }

    fn anc(&mut self, data: u8) {
        self.and(data);
        self.c = self.a >> 7;
    }

    fn ane(&mut self, data: u8) {
        self.lda((self.a | 0xee) & self.x & data);
    }

    fn arr(&mut self, data: u8) {
        self.lda((self.a & data) >> 1 | self.c << 7);
        self.c = self.a >> 6 & 1;
        self.v = (self.a >> 6 ^ self.a >> 5) & 1 != 0;
    }

    fn asr(&mut self, data: u8) {
        self.a = self.lsr(self.a & data);
    }

    fn las(&mut self, data: u8) {
        self.sp &= data;
        self.lax(self.sp);
    }

    fn sbx(&mut self, data: u8) {
        let masked = self.a & self.x;
        self.compare(masked, data);
        self.x = masked.wrapping_sub(data);
    }

    /// SHA, SHS, SHX and SHY store a register ANDed with the operand's high byte plus one. When
    /// the index carries, the address's high byte is ANDed with the register too. When DMA halts
    /// the processor on the read before the write, the value is the register alone.
    fn store_high<T: Bus>(&mut self, bus: &mut T, base: u32, index: u8, register: u8) {
        let mut address = base + u32::from(index);
        let first = base & 0xff00 | address & 0xff;
        let before = self.wires.now;
        bus.dma(&mut self.wires, first as u16);
        let halted = self.wires.now != before;
        self.timed_read(bus, first);
        if (base ^ address) & 0x100 != 0 {
            address = address & u32::from(register) << 8 | address & 0xff;
        }
        let high = ((base >> 8) as u8).wrapping_add(1);
        self.store(bus, address, if halted { register } else { register & high });
    }

    fn branch<T: Bus>(&mut self, bus: &mut T, taken: bool) {
        if !taken {
            self.wires.pc = self.wires.pc.wrapping_add(1);
            self.tick::<T>(2);
            return;
        }
        let offset = self.read(bus, u32::from(self.wires.pc)) as i8;
        let next = self.wires.pc.wrapping_add(1);
        let target = next.wrapping_add_signed(i16::from(offset));
        self.wires.pc = target;
        // The low byte is ready a cycle before the high one, and reads go out in between.
        let unfixed = u32::from(next & 0xff00 | target & 0x00ff);
        self.tick::<T>(2);
        self.read(bus, unfixed);
        if (next ^ target) & 0x100 != 0 {
            self.tick::<T>(1);
            self.read(bus, unfixed);
        } else {
            // Within a page it looks for interrupts before its second cycle only.
            self.wires.polled_at = self.wires.began + 2 * T::CYCLE;
        }
        self.tick::<T>(1);
        if offset < 0 {
            self.went_back::<T>();
        }
    }

    /// The processor went back in the program. When all of it is as it was the last time, and
    /// nothing else was done since, then it waits: it does the same again, in the same time, until
    /// devices have to be looked at. So most of the wait is passed at once. The last time around is
    /// always run, and leaves the rest as it has to be.
    #[inline(always)]
    fn went_back<T: Bus>(&mut self) {
        if !T::PLAIN {
            return;
        }
        let w = &mut self.wires;
        let registers = u32::from_le_bytes([self.a, self.x, self.y, self.sp]);
        let flags = [self.c, u8::from(self.v), u8::from(self.d), u8::from(w.masked)];
        let flags = flags.iter().fold(1, |all, &flag| all << 1 | u16::from(flag));
        let flags = flags << 9 | self.nz;
        let now = u64::from(registers) << 32 | u64::from(w.pc) << 16 | u64::from(flags);
        if now == w.seen {
            let pass = w.now - w.seen_at;
            w.now += w.wake.saturating_sub(w.now + 1) / pass * pass;
        }
        w.seen = now;
        w.seen_at = w.now;
    }

    /// With the line already low, an interrupt comes after the instruction that follows.
    fn irq_after_next(&mut self) {
        self.wires.irq_at = self.wires.now + 1;
        self.wires.wake_at(self.wires.irq_at);
    }

    fn sei<T: Bus>(&mut self, bus: &mut T) {
        self.wires.stir();
        self.implied(bus);
        if !self.wires.masked {
            self.wires.masked = true;
            self.wires.irq_at = NEVER;
            if self.wires.irq_low != 0 {
                self.interrupt(bus, false);
            }
        }
    }

    fn cli<T: Bus>(&mut self, bus: &mut T) {
        self.wires.stir();
        self.implied(bus);
        if self.wires.masked {
            self.wires.masked = false;
            if self.wires.irq_low != 0 {
                self.irq_after_next();
            }
        }
    }

    fn plp<T: Bus>(&mut self, bus: &mut T) {
        self.wires.stir();
        self.implied(bus);
        self.tick::<T>(2);
        let before = self.wires.masked;
        let p = self.pull();
        self.set_flags(p);
        if self.wires.irq_low != 0 {
            if before && !self.wires.masked {
                self.irq_after_next();
            } else if !before && self.wires.masked {
                self.wires.irq_at = NEVER;
                self.interrupt(bus, false);
            }
        }
    }

    fn rti<T: Bus>(&mut self, bus: &mut T) {
        self.wires.stir();
        self.implied(bus);
        self.tick::<T>(4);
        let p = self.pull();
        self.wires.pc = self.pull16();
        self.set_flags(p);
        if self.wires.irq_low == 0 || self.wires.masked {
            self.wires.irq_at = NEVER;
        } else {
            self.wires.irq_at = 0;
            self.wires.wake = 0;
        }
    }

    fn rts<T: Bus>(&mut self, bus: &mut T) {
        self.implied(bus);
        self.tick::<T>(1);
        self.wires.pc = self.pull16();
        self.tick::<T>(2);
        self.read(bus, u32::from(self.wires.pc));
        self.wires.pc = self.wires.pc.wrapping_add(1);
        self.tick::<T>(1);
    }

    /// The high byte is read after the pushes, which can have changed it.
    fn jsr<T: Bus>(&mut self, bus: &mut T) {
        self.tick::<T>(1);
        let low = self.fetch(bus);
        self.tick::<T>(2);
        let [pc_low, pc_high] = self.wires.pc.to_le_bytes();
        self.push(pc_high);
        self.tick::<T>(1);
        self.push(pc_low);
        self.tick::<T>(1);
        let high = self.read(bus, u32::from(self.wires.pc));
        self.wires.pc = u16::from_le_bytes([low, high]);
        self.tick::<T>(1);
    }

    /// The pointer's high byte comes from the same page as its low byte.
    fn jmp_indirect<T: Bus>(&mut self, bus: &mut T) {
        let pointer = self.read16(bus, u32::from(self.wires.pc));
        let low = self.read(bus, u32::from(pointer));
        let high = self.read(bus, u32::from(pointer & 0xff00 | pointer.wrapping_add(1) & 0xff));
        self.wires.pc = u16::from_le_bytes([low, high]);
        self.tick::<T>(5);
    }

    fn brk<T: Bus>(&mut self, bus: &mut T) {
        self.tick::<T>(1);
        self.read(bus, u32::from(self.wires.pc));
        self.push16(self.wires.pc.wrapping_add(1));
        self.push(self.flags() | B);
        self.wires.masked = true;
        self.wires.irq_at = NEVER;
        self.tick::<T>(6);
        let vector = self.irq_vector(bus);
        self.wires.pc = self.read16(bus, vector);
    }

    /// Nothing but a reset ends this.
    fn jam(&mut self) {
        self.wires.pc = self.wires.pc.wrapping_sub(1);
        self.wires.now += 2 * self.wires.cycle;
        if !self.jammed {
            self.jammed = true;
            self.wires.nmi_at = NEVER;
            self.wires.irq_at = NEVER;
            self.wires.polled_at = NEVER;
            self.wires.irq_low = 0;
        }
    }

    /// Runs one instruction. Its bytes are read together when they are in one bank of the program.
    #[inline(always)]
    pub fn step<T: Bus>(&mut self, bus: &mut T) {
        let at = self.wires.pc;
        if T::PLAIN {
            if let Some(&bytes) = bus.program_ahead(at) {
                self.run_one(&mut Ahead { bus, at, bytes });
            } else {
                self.step_alone(bus);
            }
        } else {
            self.run_one(bus);
        }
    }

    /// Runs one instruction that is in RAM, or at the end of a bank.
    #[cold]
    #[inline(never)]
    fn step_alone<T: Bus>(&mut self, bus: &mut T) {
        self.run_one(bus);
    }

    #[inline(always)]
    fn run_one<T: Bus>(&mut self, bus: &mut T) {
        self.wires.began = self.wires.now;
        self.wires.polled_at = NEVER;
        let opcode = self.fetch(bus);
        self.wires.opcode = opcode;

        macro_rules! read {
            ($op:ident, $mode:ident $(, $index:ident)?) => {{
                let data = self.$mode(bus $(, self.$index)?);
                self.$op(data);
            }};
        }
        macro_rules! modify {
            ($op:ident, $mode:ident $(, $index:ident)?) => {{
                let (address, data) = self.$mode(bus $(, self.$index)?);
                let data = self.$op(data);
                self.store(bus, address, data);
            }};
        }
        macro_rules! modify_zero {
            ($op:ident, $mode:ident $(, $index:ident)?) => {{
                let (address, data) = self.$mode(bus $(, self.$index)?);
                let data = self.$op(data);
                self.store_zero(address, data);
            }};
        }
        macro_rules! modify_a {
            ($op:ident) => {{
                self.implied(bus);
                self.a = self.$op(self.a);
            }};
        }
        macro_rules! write {
            ($value:expr, $mode:ident $(, $index:ident)?) => {{
                let address = self.$mode(bus $(, self.$index)?);
                self.store(bus, address, $value);
            }};
        }
        macro_rules! write_zero {
            ($value:expr, $mode:ident $(, $index:ident)?) => {{
                let address = self.$mode(bus $(, self.$index)?);
                self.store_zero(address, $value);
            }};
        }
        macro_rules! implied {
            ($($then:tt)*) => {{
                self.implied(bus);
                $($then)*
            }};
        }

        match opcode {
            0x69 => read!(adc, imm),
            0x65 => read!(adc, zp_r),
            0x75 => read!(adc, zpi_r, x),
            0x6d => read!(adc, abs_r),
            0x7d => read!(adc, abi_r, x),
            0x79 => read!(adc, abi_r, y),
            0x61 => read!(adc, izx_r),
            0x71 => read!(adc, izy_r),

            0x29 => read!(and, imm),
            0x25 => read!(and, zp_r),
            0x35 => read!(and, zpi_r, x),
            0x2d => read!(and, abs_r),
            0x3d => read!(and, abi_r, x),
            0x39 => read!(and, abi_r, y),
            0x21 => read!(and, izx_r),
            0x31 => read!(and, izy_r),

            0x0a => modify_a!(asl),
            0x06 => modify_zero!(asl, zp_rw),
            0x16 => modify_zero!(asl, zpi_rw, x),
            0x0e => modify!(asl, abs_rw),
            0x1e => modify!(asl, abi_rw, x),

            0x90 => self.branch(bus, self.c == 0),
            0xb0 => self.branch(bus, self.c != 0),
            0xf0 => self.branch(bus, self.nz & 0xff == 0),
            0xd0 => self.branch(bus, self.nz & 0xff != 0),
            0x30 => self.branch(bus, self.nz & 0x180 != 0),
            0x10 => self.branch(bus, self.nz & 0x180 == 0),
            0x50 => self.branch(bus, !self.v),
            0x70 => self.branch(bus, self.v),

            0x24 => read!(bit, zp_r),
            0x2c => read!(bit, abs_r),

            0x18 => implied!(self.c = 0),
            0x38 => implied!(self.c = C),
            0xd8 => implied!(self.d = false),
            0xf8 => implied!(self.d = true),
            0xb8 => implied!(self.v = false),
            0x58 => self.cli(bus),
            0x78 => self.sei(bus),

            0xc9 => read!(cmp, imm),
            0xc5 => read!(cmp, zp_r),
            0xd5 => read!(cmp, zpi_r, x),
            0xcd => read!(cmp, abs_r),
            0xdd => read!(cmp, abi_r, x),
            0xd9 => read!(cmp, abi_r, y),
            0xc1 => read!(cmp, izx_r),
            0xd1 => read!(cmp, izy_r),
            0xe0 => read!(cpx, imm),
            0xe4 => read!(cpx, zp_r),
            0xec => read!(cpx, abs_r),
            0xc0 => read!(cpy, imm),
            0xc4 => read!(cpy, zp_r),
            0xcc => read!(cpy, abs_r),

            0xc6 => modify_zero!(dec, zp_rw),
            0xd6 => modify_zero!(dec, zpi_rw, x),
            0xce => modify!(dec, abs_rw),
            0xde => modify!(dec, abi_rw, x),
            0xca => implied!(self.ldx(self.x.wrapping_sub(1))),
            0x88 => implied!(self.ldy(self.y.wrapping_sub(1))),

            0x49 => read!(eor, imm),
            0x45 => read!(eor, zp_r),
            0x55 => read!(eor, zpi_r, x),
            0x4d => read!(eor, abs_r),
            0x5d => read!(eor, abi_r, x),
            0x59 => read!(eor, abi_r, y),
            0x41 => read!(eor, izx_r),
            0x51 => read!(eor, izy_r),

            0xe6 => modify_zero!(inc, zp_rw),
            0xf6 => modify_zero!(inc, zpi_rw, x),
            0xee => modify!(inc, abs_rw),
            0xfe => modify!(inc, abi_rw, x),
            0xe8 => implied!(self.ldx(self.x.wrapping_add(1))),
            0xc8 => implied!(self.ldy(self.y.wrapping_add(1))),

            0x4c => {
                let from = self.wires.pc.wrapping_sub(1);
                self.wires.pc = self.read16(bus, u32::from(self.wires.pc));
                self.tick::<T>(3);
                if self.wires.pc <= from {
                    self.went_back::<T>();
                }
            }
            0x6c => self.jmp_indirect(bus),
            0x20 => self.jsr(bus),
            0x60 => self.rts(bus),
            0x40 => self.rti(bus),
            0x00 => self.brk(bus),

            0xa9 => read!(lda, imm),
            0xa5 => read!(lda, zp_r),
            0xb5 => read!(lda, zpi_r, x),
            0xad => read!(lda, abs_r),
            0xbd => read!(lda, abi_r, x),
            0xb9 => read!(lda, abi_r, y),
            0xa1 => read!(lda, izx_r),
            0xb1 => read!(lda, izy_r),
            0xa2 => read!(ldx, imm),
            0xa6 => read!(ldx, zp_r),
            0xb6 => read!(ldx, zpi_r, y),
            0xae => read!(ldx, abs_r),
            0xbe => read!(ldx, abi_r, y),
            0xa0 => read!(ldy, imm),
            0xa4 => read!(ldy, zp_r),
            0xb4 => read!(ldy, zpi_r, x),
            0xac => read!(ldy, abs_r),
            0xbc => read!(ldy, abi_r, x),

            0x4a => modify_a!(lsr),
            0x46 => modify_zero!(lsr, zp_rw),
            0x56 => modify_zero!(lsr, zpi_rw, x),
            0x4e => modify!(lsr, abs_rw),
            0x5e => modify!(lsr, abi_rw, x),

            0x1a | 0x3a | 0x5a | 0x7a | 0xda | 0xea | 0xfa => self.implied(bus),

            0x09 => read!(ora, imm),
            0x05 => read!(ora, zp_r),
            0x15 => read!(ora, zpi_r, x),
            0x0d => read!(ora, abs_r),
            0x1d => read!(ora, abi_r, x),
            0x19 => read!(ora, abi_r, y),
            0x01 => read!(ora, izx_r),
            0x11 => read!(ora, izy_r),

            0x48 => implied!({
                self.tick::<T>(1);
                self.push(self.a);
            }),
            0x08 => implied!({
                self.tick::<T>(1);
                self.push(self.flags() | B);
            }),
            0x68 => implied!({
                self.tick::<T>(2);
                let data = self.pull();
                self.lda(data);
            }),
            0x28 => self.plp(bus),

            0x2a => modify_a!(rol),
            0x26 => modify_zero!(rol, zp_rw),
            0x36 => modify_zero!(rol, zpi_rw, x),
            0x2e => modify!(rol, abs_rw),
            0x3e => modify!(rol, abi_rw, x),
            0x6a => modify_a!(ror),
            0x66 => modify_zero!(ror, zp_rw),
            0x76 => modify_zero!(ror, zpi_rw, x),
            0x6e => modify!(ror, abs_rw),
            0x7e => modify!(ror, abi_rw, x),

            0xe9 | 0xeb => read!(sbc, imm),
            0xe5 => read!(sbc, zp_r),
            0xf5 => read!(sbc, zpi_r, x),
            0xed => read!(sbc, abs_r),
            0xfd => read!(sbc, abi_r, x),
            0xf9 => read!(sbc, abi_r, y),
            0xe1 => read!(sbc, izx_r),
            0xf1 => read!(sbc, izy_r),

            0x85 => write_zero!(self.a, zp_w),
            0x95 => write_zero!(self.a, zpi_w, x),
            0x8d => write!(self.a, abs_w),
            0x9d => write!(self.a, abi_w, x),
            0x99 => write!(self.a, abi_w, y),
            0x81 => write!(self.a, izx_w),
            0x91 => write!(self.a, izy_w),
            0x86 => write_zero!(self.x, zp_w),
            0x96 => write_zero!(self.x, zpi_w, y),
            0x8e => write!(self.x, abs_w),
            0x84 => write_zero!(self.y, zp_w),
            0x94 => write_zero!(self.y, zpi_w, x),
            0x8c => write!(self.y, abs_w),

            0xaa => implied!(self.ldx(self.a)),
            0xa8 => implied!(self.ldy(self.a)),
            0xba => implied!(self.ldx(self.sp)),
            0x8a => implied!(self.lda(self.x)),
            0x9a => implied!(self.sp = self.x),
            0x98 => implied!(self.lda(self.y)),

            // The rest are not documented by the chip's makers, but games and tests use them.
            0x02 | 0x12 | 0x22 | 0x32 | 0x42 | 0x52 | 0x62 | 0x72 | 0x92 | 0xb2 | 0xd2 | 0xf2 => {
                self.jam();
            }

            0x0b | 0x2b => read!(anc, imm),
            0x8b => read!(ane, imm),
            0x6b => read!(arr, imm),
            0x4b => read!(asr, imm),
            0xcb => read!(sbx, imm),
            0xab => read!(lax, imm),

            0xc7 => modify_zero!(dcp, zp_rw),
            0xd7 => modify_zero!(dcp, zpi_rw, x),
            0xcf => modify!(dcp, abs_rw),
            0xdf => modify!(dcp, abi_rw, x),
            0xdb => modify!(dcp, abi_rw, y),
            0xc3 => modify!(dcp, izx_rw),
            0xd3 => modify!(dcp, izy_rw),
            0xe7 => modify_zero!(isb, zp_rw),
            0xf7 => modify_zero!(isb, zpi_rw, x),
            0xef => modify!(isb, abs_rw),
            0xff => modify!(isb, abi_rw, x),
            0xfb => modify!(isb, abi_rw, y),
            0xe3 => modify!(isb, izx_rw),
            0xf3 => modify!(isb, izy_rw),
            0x27 => modify_zero!(rla, zp_rw),
            0x37 => modify_zero!(rla, zpi_rw, x),
            0x2f => modify!(rla, abs_rw),
            0x3f => modify!(rla, abi_rw, x),
            0x3b => modify!(rla, abi_rw, y),
            0x23 => modify!(rla, izx_rw),
            0x33 => modify!(rla, izy_rw),
            0x67 => modify_zero!(rra, zp_rw),
            0x77 => modify_zero!(rra, zpi_rw, x),
            0x6f => modify!(rra, abs_rw),
            0x7f => modify!(rra, abi_rw, x),
            0x7b => modify!(rra, abi_rw, y),
            0x63 => modify!(rra, izx_rw),
            0x73 => modify!(rra, izy_rw),
            0x07 => modify_zero!(slo, zp_rw),
            0x17 => modify_zero!(slo, zpi_rw, x),
            0x0f => modify!(slo, abs_rw),
            0x1f => modify!(slo, abi_rw, x),
            0x1b => modify!(slo, abi_rw, y),
            0x03 => modify!(slo, izx_rw),
            0x13 => modify!(slo, izy_rw),
            0x47 => modify_zero!(sre, zp_rw),
            0x57 => modify_zero!(sre, zpi_rw, x),
            0x4f => modify!(sre, abs_rw),
            0x5f => modify!(sre, abi_rw, x),
            0x5b => modify!(sre, abi_rw, y),
            0x43 => modify!(sre, izx_rw),
            0x53 => modify!(sre, izy_rw),

            0xbb => read!(las, abi_r, y),
            0xa7 => read!(lax, zp_r),
            0xb7 => read!(lax, zpi_r, y),
            0xaf => read!(lax, abs_r),
            0xbf => read!(lax, abi_r, y),
            0xa3 => read!(lax, izx_r),
            0xb3 => read!(lax, izy_r),
            0x87 => write_zero!(self.a & self.x, zp_w),
            0x97 => write_zero!(self.a & self.x, zpi_w, y),
            0x8f => write!(self.a & self.x, abs_w),
            0x83 => write!(self.a & self.x, izx_w),

            0x9f => {
                let base = self.abs_w(bus);
                self.store_high(bus, base, self.y, self.a & self.x);
            }
            0x93 => {
                let pointer = self.fetch(bus);
                self.tick::<T>(4);
                let base = self.read_zero16(pointer);
                self.store_high(bus, base, self.y, self.a & self.x);
            }
            0x9b => {
                let base = self.abs_w(bus);
                self.sp = self.a & self.x;
                self.store_high(bus, base, self.y, self.sp);
            }
            0x9e => {
                let base = self.abs_w(bus);
                self.store_high(bus, base, self.y, self.x);
            }
            0x9c => {
                let base = self.abs_w(bus);
                self.store_high(bus, base, self.x, self.y);
            }

            // These do nothing with what they read, but they do read it.
            0x80 | 0x82 | 0x89 | 0xc2 | 0xe2 => {
                self.imm(bus);
            }
            0x04 | 0x44 | 0x64 => {
                self.zp_r(bus);
            }
            0x14 | 0x34 | 0x54 | 0x74 | 0xd4 | 0xf4 => {
                self.zpi_r(bus, self.x);
            }
            0x0c => {
                self.abs_r(bus);
            }
            0x1c | 0x3c | 0x5c | 0x7c | 0xdc | 0xfc => {
                self.abi_r(bus, self.x);
            }
        }
    }
}

/// For each instruction, the cycles it writes in: bit 0 is its first. From the base.
#[rustfmt::skip]
const WRITE_CYCLES: [u8; 256] = [
    0x1c, 0x00, 0x00, 0xc0, 0x00, 0x00, 0x18, 0x18, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x30, 0x30,
    0x00, 0x00, 0x00, 0xc0, 0x00, 0x00, 0x30, 0x30, 0x00, 0x00, 0x00, 0x60, 0x00, 0x00, 0x60, 0x60,
    0x18, 0x00, 0x00, 0xc0, 0x00, 0x00, 0x18, 0x18, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x30, 0x30,
    0x00, 0x00, 0x00, 0xc0, 0x00, 0x00, 0x30, 0x30, 0x00, 0x00, 0x00, 0x60, 0x00, 0x00, 0x60, 0x60,
    0x00, 0x00, 0x00, 0xc0, 0x00, 0x00, 0x18, 0x18, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x30, 0x30,
    0x00, 0x00, 0x00, 0xc0, 0x00, 0x00, 0x30, 0x30, 0x00, 0x00, 0x00, 0x60, 0x00, 0x00, 0x60, 0x60,
    0x00, 0x00, 0x00, 0xc0, 0x00, 0x00, 0x18, 0x18, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x30, 0x30,
    0x00, 0x00, 0x00, 0xc0, 0x00, 0x00, 0x30, 0x30, 0x00, 0x00, 0x00, 0x60, 0x00, 0x00, 0x60, 0x60,
    0x00, 0x20, 0x00, 0x20, 0x04, 0x04, 0x04, 0x04, 0x00, 0x00, 0x00, 0x00, 0x08, 0x08, 0x08, 0x08,
    0x00, 0x20, 0x00, 0x00, 0x08, 0x08, 0x08, 0x08, 0x00, 0x10, 0x00, 0x00, 0x10, 0x10, 0x10, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0xc0, 0x00, 0x00, 0x18, 0x18, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x30, 0x30,
    0x00, 0x00, 0x00, 0xc0, 0x00, 0x00, 0x30, 0x30, 0x00, 0x00, 0x00, 0x60, 0x00, 0x00, 0x60, 0x60,
    0x00, 0x00, 0x00, 0xc0, 0x00, 0x00, 0x18, 0x18, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x30, 0x30,
    0x00, 0x00, 0x00, 0xc0, 0x00, 0x00, 0x30, 0x30, 0x00, 0x00, 0x00, 0x60, 0x00, 0x00, 0x60, 0x60,
];

forge_state::state_fields!(Wires {
    now,
    began,
    wake,
    frame,
    past,
    bus,
    internal_bus,
    pc,
    opcode,
    masked,
    ram,
    nmi_at,
    irq_at,
    polled_at,
    irq_low,
});
forge_state::state_fields!(Cpu { wires, a, x, y, sp, nz, c, v, d, jammed });

#[cfg(test)]
mod tests;
