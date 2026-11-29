use super::*;

/// 64 KiB of memory, of which the first 2 KiB are the processor's own.
struct Flat {
    memory: Vec<u8>,
    reads: Vec<(Clock, u16)>,
    writes: Vec<(Clock, u16, u8)>,
    steal: Clock,
}

impl Bus for Flat {
    fn read(&mut self, w: &mut Wires, address: u16) -> u8 {
        self.reads.push((w.now, address));
        let at = usize::from(address);
        if at < 0x800 { w.ram[at] } else { self.memory[at] }
    }
    fn write(&mut self, w: &mut Wires, address: u16, data: u8) {
        self.writes.push((w.now, address, data));
        let at = usize::from(address);
        if at < 0x800 {
            w.ram[at] = data;
        } else {
            self.memory[at] = data;
        }
    }
    fn run(&mut self, _: &mut Wires) -> Clock {
        NEVER
    }
    fn dma(&mut self, w: &mut Wires, _: u16) {
        w.steal(self.steal);
    }
}

fn console(program: &[u8]) -> (Cpu, Flat) {
    let mut bus = Flat { memory: vec![0xea; 0x10000], reads: vec![], writes: vec![], steal: 0 };
    bus.memory[0x8000..0x8000 + program.len()].copy_from_slice(program);
    bus.memory[0xfffa..].copy_from_slice(&[0x00, 0x90, 0x00, 0x80, 0x00, 0xa0]);
    let mut cpu = Cpu::new(Box::new([0; 0x800]), 357_368, [CYCLE, 4]);
    cpu.boot(&mut bus, 0);
    bus.reads.clear();
    bus.writes.clear();
    (cpu, bus)
}

/// The cycles each instruction takes when no index carries and no branch is taken.
#[rustfmt::skip]
const CYCLES: [u8; 256] = [
    7, 6, 2, 8, 3, 3, 5, 5, 3, 2, 2, 2, 4, 4, 6, 6, 2, 5, 2, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7,
    6, 6, 2, 8, 3, 3, 5, 5, 4, 2, 2, 2, 4, 4, 6, 6, 2, 5, 2, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7,
    6, 6, 2, 8, 3, 3, 5, 5, 3, 2, 2, 2, 3, 4, 6, 6, 2, 5, 2, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7,
    6, 6, 2, 8, 3, 3, 5, 5, 4, 2, 2, 2, 5, 4, 6, 6, 2, 5, 2, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7,
    2, 6, 2, 6, 3, 3, 3, 3, 2, 2, 2, 2, 4, 4, 4, 4, 2, 6, 2, 6, 4, 4, 4, 4, 2, 5, 2, 5, 5, 5, 5, 5,
    2, 6, 2, 6, 3, 3, 3, 3, 2, 2, 2, 2, 4, 4, 4, 4, 2, 5, 2, 5, 4, 4, 4, 4, 2, 4, 2, 4, 4, 4, 4, 4,
    2, 6, 2, 8, 3, 3, 5, 5, 2, 2, 2, 2, 4, 4, 6, 6, 2, 5, 2, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7,
    2, 6, 2, 8, 3, 3, 5, 5, 2, 2, 2, 2, 4, 4, 6, 6, 2, 5, 2, 8, 4, 4, 6, 6, 2, 4, 2, 7, 4, 4, 7, 7,
];

#[test]
fn every_instruction_takes_the_documented_cycles() {
    let mut wrong = vec![];
    for opcode in 0..=255u8 {
        let (mut cpu, mut bus) = console(&[opcode, 0x10, 0x02]);
        // No branch is taken: each is tried with the flag that stops it.
        match opcode {
            0x30 | 0xb0 | 0x70 | 0xf0 => cpu.set_flags(R | I),
            0x10 | 0x90 | 0x50 | 0xd0 => {
                cpu.set_flags(R | I | N | C | V | if opcode == 0xd0 { Z } else { 0 })
            }
            _ => {}
        }
        let before = cpu.wires.now;
        cpu.step(&mut bus);
        let took = (cpu.wires.now - before) / CYCLE;
        if took != u32::from(CYCLES[usize::from(opcode)]) {
            wrong.push((opcode, took, CYCLES[usize::from(opcode)]));
        }
    }
    assert!(wrong.is_empty(), "opcode, cycles, expected: {wrong:02x?}");
}

#[test]
fn a_taken_branch_takes_one_more_cycle_and_another_across_a_page() {
    for (offset, cycles) in [(0x10, 3), (0x80, 4)] {
        let (mut cpu, mut bus) = console(&[0x90, offset]);
        let before = cpu.wires.now;
        cpu.step(&mut bus);
        assert_eq!((cpu.wires.now - before) / CYCLE, cycles);
    }
}

#[test]
fn an_index_that_carries_first_reads_the_address_without_the_carry() {
    let (mut cpu, mut bus) = console(&[0xbd, 0xff, 0x20]);
    cpu.x = 1;
    let before = cpu.wires.now;
    cpu.step(&mut bus);
    assert_eq!((cpu.wires.now - before) / CYCLE, 5);
    let last: Vec<u16> = bus.reads.iter().rev().take(2).map(|r| r.1).collect();
    assert_eq!(last, [0x2100, 0x2000]);
}

#[test]
fn read_modify_write_writes_the_old_value_first_a_cycle_earlier() {
    let (mut cpu, mut bus) = console(&[0xee, 0x00, 0x60]);
    bus.memory[0x6000] = 0x41;
    cpu.step(&mut bus);
    let [(first, 0x6000, 0x41), (second, 0x6000, 0x42)] = bus.writes[..] else {
        panic!("{:x?}", bus.writes)
    };
    assert_eq!(second - first, CYCLE);
}

#[test]
fn jmp_indirect_stays_in_the_pointers_page() {
    let (mut cpu, mut bus) = console(&[0x6c, 0xff, 0x60]);
    bus.memory[0x60ff] = 0x34;
    bus.memory[0x6000] = 0x12;
    bus.memory[0x6100] = 0x56;
    cpu.step(&mut bus);
    assert_eq!(cpu.registers().pc, 0x1234);
}

#[test]
fn adc_and_sbc_set_carry_and_overflow_for_every_operand() {
    for a in 0..=255u8 {
        for data in 0..=255u8 {
            for carry in 0..=1u8 {
                let (mut cpu, _) = console(&[]);
                (cpu.a, cpu.c) = (a, carry);
                cpu.adc(data);
                let sum = i32::from(a) + i32::from(data) + i32::from(carry);
                let signed = i32::from(a as i8) + i32::from(data as i8) + i32::from(carry);
                assert_eq!((cpu.a, cpu.c != 0), (sum as u8, sum > 255));
                assert_eq!(cpu.v, !(-128..=127).contains(&signed));

                (cpu.a, cpu.c) = (a, carry);
                cpu.sbc(data);
                let difference = i32::from(a) - i32::from(data) - i32::from(1 - carry);
                let signed = i32::from(a as i8) - i32::from(data as i8) - i32::from(1 - carry);
                assert_eq!((cpu.a, cpu.c != 0), (difference as u8, difference >= 0));
                assert_eq!(cpu.v, !(-128..=127).contains(&signed));
            }
        }
    }
}

#[test]
fn flags_survive_being_packed_whatever_they_are() {
    let (mut cpu, _) = console(&[]);
    for p in 0..=255u8 {
        cpu.set_flags(p);
        assert_eq!(cpu.flags(), p & !B | R);
    }
}

#[test]
fn reading_4015_changes_only_the_internal_bus() {
    let (mut cpu, mut bus) = console(&[0xad, 0x15, 0x40]);
    bus.memory[0x4015] = 0x99;
    cpu.step(&mut bus);
    assert_eq!((cpu.wires.internal_bus, cpu.wires.bus), (0x99, 0x40));
}

#[test]
fn shy_stores_the_register_alone_when_dma_halts_it() {
    for (steal, stored) in [(0, 0x61), (4 * CYCLE, 0xff)] {
        let (mut cpu, mut bus) = console(&[0x9c, 0x00, 0x60]);
        (cpu.y, bus.steal) = (0xff, steal);
        cpu.step(&mut bus);
        assert_eq!(bus.writes.last().map(|w| (w.1, w.2)), Some((0x6000, stored)));
    }
}

#[test]
fn an_irq_is_taken_only_when_it_is_not_masked() {
    let (mut cpu, mut bus) = console(&[0x58, 0xea, 0xea]);
    cpu.wires.irq(IrqSource::Cartridge, 0);
    cpu.step(&mut bus);
    cpu.service(&mut bus);
    assert_eq!(cpu.registers().pc, 0x8001, "one more instruction runs after CLI");
    cpu.step(&mut bus);
    cpu.service(&mut bus);
    assert_eq!(cpu.registers().pc, 0xa000);
    assert!(cpu.wires.masked);
}

#[test]
fn an_nmi_comes_before_an_irq() {
    let (mut cpu, mut bus) = console(&[0xea, 0xea]);
    cpu.set_flags(R);
    let now = cpu.wires.now;
    cpu.wires.irq(IrqSource::Frame, now);
    cpu.wires.nmi(now);
    cpu.step(&mut bus);
    cpu.service(&mut bus);
    assert_eq!(cpu.registers().pc, 0x9000);
}

#[test]
fn a_jammed_processor_stays_where_it_is_and_ignores_interrupts() {
    let (mut cpu, mut bus) = console(&[0x02]);
    for _ in 0..3 {
        cpu.step(&mut bus);
        cpu.wires.nmi(0);
        cpu.service(&mut bus);
        assert_eq!(cpu.registers().pc, 0x8000);
    }
}

#[test]
fn an_interrupt_takes_seven_cycles() {
    let (mut cpu, mut bus) = console(&[0xea]);
    cpu.wires.nmi(0);
    let before = cpu.wires.now;
    cpu.service(&mut bus);
    assert_eq!(cpu.registers().pc, 0x9000);
    assert_eq!((cpu.wires.now - before) / CYCLE, 7);
}

#[test]
fn the_program_starts_nine_cycles_after_power_on() {
    let (cpu, _) = console(&[]);
    assert_eq!(cpu.wires.now, 9 * CYCLE);
    assert_eq!(cpu.registers().pc, 0x8000);
}

#[test]
fn a_reset_keeps_memory_and_registers_and_moves_the_stack_down() {
    let (mut cpu, _) = console(&[]);
    (cpu.a, cpu.wires.ram[5], cpu.wires.masked) = (7, 9, false);
    cpu.reset(357_368);
    assert_eq!((cpu.a, cpu.wires.ram[5], cpu.sp), (7, 9, 0xfa));
    assert!(cpu.wires.masked);
}
