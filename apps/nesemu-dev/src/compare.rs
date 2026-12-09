//! Boundary watching of the Famicom Disk System BIOS via `forge-firmware` (`guides/firmware.md`).
//!
//! Only compiled when `--features firmware` is passed to `nesemu-dev`. Never enabled in default,
//! app, lab, libretro, wasm, or published builds.

use std::borrow::Cow;
use std::collections::BTreeSet;

use forge_firmware::{Call, Known, Memory, Options, Register, Watched, Write, compare, identify};
use nesemu_core::console::{Console, Nes};
use nesemu_core::cpu::Registers;
use nesemu_core::fds::Fds;
use nesemu_core::input::Input;

/// Known good 8 KiB FDS BIOS dumps (SHA-1 hashes only, which are facts).
pub const KNOWN_FDS: &[Known] = &[
    Known {
        sha1: "57fe1bdee955bb48d357e463ccbf129496930b62",
        name: "Nintendo Famicom Disk System BIOS (Rev 01A)",
    },
    Known {
        sha1: "e47d425251200f1585513290e5395111264980a8",
        name: "Sharp Twin Famicom BIOS (Rev 02)",
    },
    Known {
        sha1: "af401007a5f32a60b0f8f9dc426856760d814924",
        name: "Nintendo Famicom Disk System BIOS (Rev 01)",
    },
];

/// Identifies a BIOS dump against known SHA-1 hashes.
pub fn check_known(dump: &[u8]) {
    match identify(dump, KNOWN_FDS) {
        Ok(name) => eprintln!("firmware: {name}"),
        Err(sha1) => eprintln!("firmware: unknown dump (sha1 {sha1})"),
    }
}

/// Watched FDS console for `forge-firmware::compare`.
#[derive(Clone)]
pub struct WatchedFds {
    console: Console<Fds>,
    in_frame: bool,
    last_input: u8,
}

impl WatchedFds {
    /// Creates a watched FDS console booted with the supplied 8 KiB BIOS dump.
    pub fn new(
        game: &[u8],
        firmware: &[u8; 0x2000],
        fast_loading: bool,
        auto_flip: bool,
    ) -> Result<Self, String> {
        let mut console = Console::load_fds_with_firmware(game, firmware, 0)
            .map_err(|e| format!("refused: {e}"))?;
        console.set_headless(true);
        console.machine.board.set_fast_loading(fast_loading);
        console.machine.board.set_auto_flip(auto_flip);
        Ok(Self { console, in_frame: false, last_input: 0 })
    }
}

impl Watched for WatchedFds {
    fn begin_frame(&mut self, input: u32) -> u64 {
        self.last_input = input as u8;
        if !self.in_frame {
            self.console.begin_step_frame(Input::from([self.last_input, 0]));
            self.in_frame = true;
        } else {
            self.console.set_step_input(Input::from([self.last_input, 0]));
        }
        self.console.cpu.wires.past + u64::from(self.console.cpu.wires.frame)
    }

    fn end_frame(&mut self) {
        if self.in_frame && self.console.cpu.wires.now >= self.console.cpu.wires.frame {
            self.console.end_step_frame();
            self.in_frame = false;
        }
    }

    fn step(&mut self) -> bool {
        if !self.in_frame {
            self.console.begin_step_frame(Input::from([self.last_input, 0]));
            self.in_frame = true;
        } else if self.console.cpu.wires.now >= self.console.cpu.wires.frame {
            self.console.end_step_frame();
            self.console.begin_step_frame(Input::from([self.last_input, 0]));
        }
        self.console.step_watched()
    }

    fn cycles(&self) -> u64 {
        self.console.total_clocks()
    }

    fn frame_cycles(&self) -> u64 {
        self.console.frame_clocks()
    }

    fn pc(&self) -> u32 {
        u32::from(self.console.cpu.registers().pc)
    }

    fn sp(&self) -> u32 {
        0x0100 | u32::from(self.console.cpu.registers().sp)
    }

    fn in_firmware(&self, address: u32) -> bool {
        (0xe000..=0xffff).contains(&address)
    }

    fn entered(&self, from: u32) -> Option<Call> {
        let entry = self.pc();
        if !self.in_firmware(from) && self.in_firmware(entry) {
            Some(Call { entry, from, back: self.sp() })
        } else {
            None
        }
    }

    fn registers(&self) -> Vec<Register> {
        let r = self.console.cpu.registers();
        vec![
            Register { name: "A", value: u64::from(r.a), bytes: 1, compared: 0xff },
            Register { name: "X", value: u64::from(r.x), bytes: 1, compared: 0xff },
            Register { name: "Y", value: u64::from(r.y), bytes: 1, compared: 0xff },
            Register { name: "P", value: u64::from(r.p), bytes: 1, compared: 0xcf },
        ]
    }

    fn take_registers(&mut self, from: &Self) {
        let s = from.console.cpu.registers();
        let cur = self.console.cpu.registers();
        self.console.cpu.set_registers(Registers {
            a: s.a,
            x: s.x,
            y: s.y,
            sp: cur.sp,
            p: s.p,
            pc: cur.pc,
        });
    }

    fn memories(&self) -> Vec<Memory<'_>> {
        vec![
            Memory {
                name: "ram",
                base: 0x0000,
                bytes: Cow::Borrowed(self.console.ram()),
                stack: true,
                followed: true,
            },
            Memory {
                name: "prgram",
                base: 0x6000,
                bytes: Cow::Borrowed(self.console.machine.board.prg_ram()),
                stack: false,
                followed: true,
            },
            Memory {
                name: "chrram",
                base: 0x0000,
                bytes: Cow::Borrowed(self.console.machine.board.chr_ram()),
                stack: false,
                followed: false,
            },
        ]
    }

    fn take_memory(&mut self, name: &str, from: &Self) {
        match name {
            "ram" => self.console.ram_mut().copy_from_slice(from.console.ram()),
            "prgram" => self
                .console
                .machine
                .board
                .prg_ram_mut()
                .copy_from_slice(from.console.machine.board.prg_ram()),
            _ => {}
        }
    }

    fn note_reads(&mut self) {
        self.console.machine.board.note_bios_reads();
    }

    fn take_reads(&mut self) -> Vec<u32> {
        self.console.machine.board.take_bios_reads()
    }

    fn note_writes(&mut self) {
        self.console.machine.board.note_port_writes();
    }

    fn take_writes(&mut self) -> (Vec<Write>, usize) {
        let raw = self.console.machine.board.take_port_writes();
        let total = raw.len();
        let list = raw
            .into_iter()
            .take(64)
            .map(|w| Write { address: w.address, value: w.value, bytes: w.bytes })
            .collect();
        (list, total)
    }

    fn firmware_byte(&self, address: u32) -> u8 {
        self.console.machine.board.bios_byte(address)
    }

    fn use_ours(&mut self) {
        self.console.machine.board.use_builtin_bios();
    }
}

/// Runs `forge_firmware::compare` on an FDS game using the developer's BIOS dump.
#[allow(clippy::too_many_arguments)]
pub fn run_compare(
    game: &[u8],
    firmware: &[u8; 0x2000],
    frames: usize,
    detail: usize,
    only: Option<u32>,
    watch: Option<(String, u32)>,
    presses: &[(usize, usize, u8)],
    fast_loading: bool,
    auto_flip: bool,
) -> Result<(), String> {
    check_known(firmware);
    let mut machine = WatchedFds::new(game, firmware, fast_loading, auto_flip)?;
    let opts = Options {
        frames,
        detail,
        only,
        watch,
        budget: 180,
        follow: 30,
        followed: 2,
        digits: 4,
        ..Options::default()
    };
    let report = compare(
        &mut machine,
        &|frame| {
            let f = frame.saturating_sub(1);
            let mut pad = 0u8;
            for &(from, to, buttons) in presses {
                if (from..to).contains(&f) {
                    pad |= buttons;
                }
            }
            // Gently press Start periodically after boot if no explicit presses were supplied.
            if presses.is_empty() && f >= 300 && f % 120 < 4 {
                pad |= 0x08;
            }
            u32::from(pad)
        },
        &opts,
    );
    print!("{}", report.text());
    Ok(())
}

/// Compares cold-boot handoff (when PC first enters game code `< $E000`) between the developer's
/// BIOS dump and our built-in BIOS without logging instructions or ROM bytes.
pub fn run_handoff(
    game: &[u8],
    firmware: &[u8; 0x2000],
    max_frames: usize,
    fast_loading: bool,
) -> Result<(), String> {
    check_known(firmware);

    let boot_until_game =
        |mut console: Console<Fds>| -> (Option<(usize, Registers)>, Console<Fds>) {
            console.machine.board.set_fast_loading(fast_loading);
            console.machine.board.set_auto_flip(true);
            for frame in 0..max_frames {
                let end = console.begin_step_frame(Input::default());
                while console.total_clocks() < end {
                    let pc = console.cpu.registers().pc;
                    if pc < 0xe000 {
                        let regs = console.cpu.registers();
                        console.end_step_frame();
                        return (Some((frame, regs)), console);
                    }
                    console.step_watched();
                }
                console.end_step_frame();
            }
            (None, console)
        };

    let real_console =
        Console::load_fds_with_firmware(game, firmware, 0).map_err(|e| format!("refused: {e}"))?;
    let ours_console = Console::load_fds_builtin(game, 0).map_err(|e| format!("refused: {e}"))?;

    let (real_hit, real) = boot_until_game(real_console);
    let (ours_hit, ours) = boot_until_game(ours_console);

    let show = |label: &str, hit: Option<(usize, Registers)>, c: &Console<Fds>| match hit {
        Some((f, r)) => {
            let ram = c.ram();
            println!(
                "{label}: reached game at frame {f} PC=${:04X} A={:02X} X={:02X} Y={:02X} SP={:02X} P={:02X} \
                     $0100..$0103=[{:02X} {:02X} {:02X} {:02X}] $F9..$FF=[{:02X} {:02X} {:02X} {:02X} {:02X} {:02X} {:02X}]",
                r.pc,
                r.a,
                r.x,
                r.y,
                r.sp,
                r.p,
                ram[0x100],
                ram[0x101],
                ram[0x102],
                ram[0x103],
                ram[0xf9],
                ram[0xfa],
                ram[0xfb],
                ram[0xfc],
                ram[0xfd],
                ram[0xfe],
                ram[0xff],
            );
        }
        None => {
            let r = c.cpu.registers();
            let colors: BTreeSet<u16> = c.picture().iter().copied().collect();
            println!(
                "{label}: still in BIOS after {max_frames} frames (PC=${:04X}, {} unique colors)",
                r.pc,
                colors.len()
            );
        }
    };

    show("real", real_hit, &real);
    show("ours", ours_hit, &ours);

    if real_hit.is_some() && ours_hit.is_some() {
        let prg_diffs = real
            .machine
            .board
            .prg_ram()
            .iter()
            .zip(ours.machine.board.prg_ram())
            .filter(|(a, b)| a != b)
            .count();
        let chr_diffs = real
            .machine
            .board
            .chr_ram()
            .iter()
            .zip(ours.machine.board.chr_ram())
            .filter(|(a, b)| a != b)
            .count();
        println!("PRG-RAM diffs: {prg_diffs} bytes, CHR-RAM diffs: {chr_diffs} bytes");
    }
    Ok(())
}
