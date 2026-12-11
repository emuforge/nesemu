//! Famicom Disk System (FDS): Ricoh 2C33 RAM Adapter, Quick Disk drive, wavetable expansion audio,
//! and our clean-room 6502 FDS BIOS.
//!
//! Hardware register layout and disk timing are ported from Nestopia's `NstFds.cpp` and
//! cross-checked against the NESdev Wiki (*FDS registers*, *FDS disk format*, *FDS audio*).
//! The 8 KiB BIOS (`$E000–$FFFF`) in [`bios`] is written completely from scratch in Rust source.

pub mod audio;
pub mod bios;
pub mod disk;

use crate::board::{Board, LoadError, NAMES_AT_POWER_ON};
use crate::cpu::{Clock, IrqSource, NEVER, Wires};
use crate::region::Region;
use crate::sound::Played;
use audio::FdsAudio;
use disk::{DiskImage, SIDE_FDS_SIZE, crc16_step};
use forge_state::StateIo;

/// CPU cycles per physical disk byte transfer (~96,400 bits/s on NTSC: ~149.1 cycles/byte).
const BYTE_CYCLES: u32 = 149;
/// CPU cycles per byte in fast-loading mode (only fires after the CPU consumes the prior byte).
const FAST_BYTE_CYCLES: u32 = 24;
/// Motor spin-up delay in CPU cycles when starting a disk scan (authentic mode).
const SPIN_UP_CYCLES: u32 = 20_000;
/// Motor spin-up delay in fast-loading mode.
const FAST_SPIN_UP_CYCLES: u32 = 64;
/// Eject pause duration in CPU cycles when flipping sides (authentic mode: ~1.5 s).
const EJECT_CYCLES: u32 = 2_680_000;
/// Eject pause duration in fast-loading mode (~0.15 s, long enough for games to see `$4032.0 = 1`).
const FAST_EJECT_CYCLES: u32 = 120_000;

/// A recorded port write during `forge-firmware` boundary watching.
#[cfg(feature = "firmware")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortWrite {
    /// CPU address written to.
    pub address: u32,
    /// Value written.
    pub value: u32,
    /// Width in bytes (always 1 on 6502).
    pub bytes: u8,
}

/// The Famicom Disk System RAM Adapter and Quick Disk drive, attached as a [`Board`].
#[derive(Clone, Debug)]
pub struct Fds {
    /// 32 KiB PRG-RAM mapped at `$6000–$DFFF`.
    prg_ram: Box<[u8; 0x8000]>,
    /// 8 KiB CHR-RAM mapped at PPU `$0000–$1FFF`.
    chr_ram: Box<[u8; 0x2000]>,
    /// 2 KiB nametable RAM with mirroring controlled by `$4025` bit 3.
    names: Box<[u8; 0x800]>,
    /// 8 KiB FDS BIOS ROM mapped at `$E000–$FFFF`.
    bios: Box<[u8; 0x2000]>,
    /// Physical byte streams for every side of the loaded disk image (mutable on writes).
    sides: Vec<Vec<u8>>,
    /// Original immutable physical streams, used to compute compact savestate diffs.
    original_sides: Vec<Vec<u8>>,
    /// Logical `.fds` image (`sides.len() * SIDE_FDS_SIZE`) kept synchronized for [`Board::battery`].
    saved_fds: Vec<u8>,
    /// Whether any write modified disk data since power-on or last save sync.
    disk_written: bool,
    /// Currently inserted side index (`None` = ejected).
    current_side: Option<usize>,
    /// Target side to insert once `eject_timer` reaches zero.
    pending_side: Option<usize>,
    /// Remaining CPU cycles in the ejected state during a side flip.
    eject_timer: u32,
    /// When true, shortens gap/spin-up/eject waits while keeping byte transfer timing intact.
    fast_loading: bool,
    /// When true, automatically advances to the next side if a game spins waiting for a disk swap.
    auto_flip: bool,
    /// Number of consecutive end-of-disk scans or eject polls without progress (for `auto_flip`).
    scan_count: u32,
    /// Master I/O enable register (`$4023`: bit 0 = disk I/O, bit 1 = sound I/O).
    io_enable: u8,
    /// FDS Control register (`$4025`).
    ctrl: u8,
    /// External connector output latch (`$4026`).
    ext_reg: u8,
    /// 16-bit IRQ timer reload latch (`$4020` / `$4021`).
    irq_reload: u16,
    /// 16-bit IRQ timer down-counter.
    irq_counter: u16,
    /// Whether the IRQ timer reloads automatically on expiration (`$4022` bit 0).
    irq_repeat: bool,
    /// Whether the IRQ timer is enabled (`$4022` bit 1 and `$4023` bit 0).
    irq_enabled: bool,
    /// Timer IRQ status flag (`$4030` bit 0).
    timer_irq: bool,
    /// Byte Transfer Flag (`$4030` bit 1).
    disk_irq: bool,
    /// Last byte read from the disk (`$4031`).
    read_latch: u8,
    /// Next byte queued to write to the disk (`$4024`).
    write_latch: u8,
    /// Byte position of the drive head in the active side's physical stream.
    head_pos: usize,
    /// CPU cycles until the next drive step / byte transfer.
    delay: u32,
    /// Whether the drive motor is spinning and scanning the disk.
    scanning: bool,
    /// True while scanning zero gap bytes waiting for the `$80` block-start marker.
    in_gap: bool,
    /// True once the head has reached the end of the disk (`$4030` bit 6).
    end_of_head: bool,
    /// Hardware 16-bit CRC accumulator.
    crc: u16,
    /// CRC mismatch flag (`$4030` bit 4).
    crc_error: bool,
    /// CRC byte phase (`0` = data, `1` = first CRC byte, `2` = second CRC byte).
    crc_phase: u8,
    /// Latched 16-bit CRC bytes to emit during write mode.
    crc_out: [u8; 2],
    /// Whether a `$80` block-start marker has been written in the current write transfer.
    write_started: bool,
    /// Master clock timestamp of the last `count_cycles` update.
    last_clock: Clock,
    /// Remainder master clocks below one CPU cycle.
    clock_frac: Clock,
    /// Ricoh 2C33 wavetable expansion audio.
    audio: FdsAudio,
    /// Tracks BIOS data reads during `forge-firmware` boundary watching.
    #[cfg(feature = "firmware")]
    watch_reads: bool,
    #[cfg(feature = "firmware")]
    bios_reads: Vec<u32>,
    /// Tracks hardware port writes during `forge-firmware` boundary watching.
    #[cfg(feature = "firmware")]
    watch_writes: bool,
    #[cfg(feature = "firmware")]
    port_writes: Vec<PortWrite>,
}

impl Fds {
    /// Creates an FDS RAM Adapter loaded with `file` and our clean-room 6502 BIOS.
    ///
    /// # Errors
    /// Returns a [`LoadError`] if `file` is not a valid `.fds` or `.qd` image.
    pub fn new(file: &[u8], region: Region) -> Result<Self, LoadError> {
        let image = DiskImage::parse(file)?;
        let saved_fds = DiskImage::to_fds_sides(&image.sides);
        let original_sides = image.sides.clone();
        Ok(Self {
            prg_ram: Box::new([0; 0x8000]),
            chr_ram: Box::new([0; 0x2000]),
            names: Box::new([NAMES_AT_POWER_ON; 0x800]),
            bios: Box::new(bios::build_bios()),
            sides: image.sides,
            original_sides,
            saved_fds,
            disk_written: false,
            current_side: Some(0),
            pending_side: None,
            eject_timer: 0,
            fast_loading: true,
            auto_flip: false,
            scan_count: 0,
            io_enable: 0,
            ctrl: 0x2e,
            ext_reg: 0,
            irq_reload: 0,
            irq_counter: 0,
            irq_repeat: false,
            irq_enabled: false,
            timer_irq: false,
            disk_irq: false,
            read_latch: 0,
            write_latch: 0,
            head_pos: 0,
            delay: 0,
            scanning: false,
            in_gap: true,
            end_of_head: true,
            crc: 0,
            crc_error: false,
            crc_phase: 0,
            crc_out: [0, 0],
            write_started: false,
            last_clock: 0,
            clock_frac: 0,
            audio: FdsAudio::new(region),
            #[cfg(feature = "firmware")]
            watch_reads: false,
            #[cfg(feature = "firmware")]
            bios_reads: Vec::new(),
            #[cfg(feature = "firmware")]
            watch_writes: false,
            #[cfg(feature = "firmware")]
            port_writes: Vec::new(),
        })
    }

    /// Number of disk sides in the loaded image.
    #[must_use]
    pub fn side_count(&self) -> usize {
        self.sides.len()
    }

    /// Currently inserted side index, or `None` if ejected.
    #[must_use]
    pub fn current_side(&self) -> Option<usize> {
        self.current_side
    }

    /// Switches to `side` (`None` = eject, `Some(i)` = eject briefly then insert side `i`).
    pub fn set_side(&mut self, side: Option<usize>) {
        let target = side.filter(|&i| i < self.sides.len());
        if target == self.current_side && self.pending_side.is_none() {
            return;
        }
        self.current_side = None;
        self.scanning = false;
        self.end_of_head = true;
        self.head_pos = 0;
        self.pending_side = target;
        self.eject_timer = if target.is_some() {
            if self.fast_loading { FAST_EJECT_CYCLES } else { EJECT_CYCLES }
        } else {
            0
        };
    }

    /// Enables or disables fast disk loading (shortens gaps, motor spin-up, and flip delays).
    pub fn set_fast_loading(&mut self, on: bool) {
        self.fast_loading = on;
    }

    /// Enables or disables automatic disk side flipping for unattended runs.
    pub fn set_auto_flip(&mut self, on: bool) {
        self.auto_flip = on;
    }

    /// The 32 KiB PRG-RAM (`$6000–$DFFF`).
    #[must_use]
    pub fn prg_ram(&self) -> &[u8; 0x8000] {
        &self.prg_ram
    }

    /// Mutable access to 32 KiB PRG-RAM (`$6000–$DFFF`).
    pub fn prg_ram_mut(&mut self) -> &mut [u8; 0x8000] {
        &mut self.prg_ram
    }

    /// The 8 KiB CHR-RAM (`$0000–$1FFF`).
    #[must_use]
    pub fn chr_ram(&self) -> &[u8; 0x2000] {
        &self.chr_ram
    }

    /// Mutable access to 8 KiB CHR-RAM (`$0000–$1FFF`).
    pub fn chr_ram_mut(&mut self) -> &mut [u8; 0x2000] {
        &mut self.chr_ram
    }

    /// Replaces the 8 KiB BIOS ROM with a developer's own dump for `forge-firmware` comparison.
    #[cfg(feature = "firmware")]
    pub fn set_firmware(&mut self, rom: &[u8; 0x2000]) {
        self.bios.copy_from_slice(rom);
    }

    /// Restores our built-in clean-room 6502 FDS BIOS.
    #[cfg(feature = "firmware")]
    pub fn use_builtin_bios(&mut self) {
        *self.bios = bios::build_bios();
    }

    /// Returns a byte of the currently loaded BIOS (`$E000–$FFFF`) for `forge-firmware` masking.
    #[cfg(feature = "firmware")]
    #[must_use]
    pub fn bios_byte(&self, address: u32) -> u8 {
        self.bios[(address as usize) & 0x1fff]
    }

    /// Starts noting data reads of `$E000–$FFFF` (for `forge-firmware`).
    #[cfg(feature = "firmware")]
    pub fn note_bios_reads(&mut self) {
        self.watch_reads = true;
        self.bios_reads.clear();
    }

    /// Stops noting BIOS reads and returns the addresses read.
    #[cfg(feature = "firmware")]
    pub fn take_bios_reads(&mut self) -> Vec<u32> {
        self.watch_reads = false;
        std::mem::take(&mut self.bios_reads)
    }

    /// Starts noting writes to FDS I/O ports (for `forge-firmware`).
    #[cfg(feature = "firmware")]
    pub fn note_port_writes(&mut self) {
        self.watch_writes = true;
        self.port_writes.clear();
    }

    /// Stops noting port writes and returns them.
    #[cfg(feature = "firmware")]
    pub fn take_port_writes(&mut self) -> Vec<PortWrite> {
        self.watch_writes = false;
        std::mem::take(&mut self.port_writes)
    }

    #[inline(always)]
    fn name_bit(&self) -> u32 {
        // $4025 bit 3: 0 = Vertical mirroring (side-by-side, bit 10), 1 = Horizontal (bit 11).
        if self.ctrl & 0x08 == 0 { 10 } else { 11 }
    }

    #[inline(always)]
    fn name_at(&self, address: u16) -> usize {
        usize::from((address & 0x3ff) | ((address >> self.name_bit() & 1) << 10))
    }

    #[inline]
    fn update_irq_line(&self, wires: &mut Wires) {
        let disk_active = self.disk_irq && (self.ctrl & 0x80 != 0);
        if self.timer_irq || disk_active {
            wires.irq(IrqSource::Cartridge, wires.now);
        } else {
            wires.clear_irq(IrqSource::Cartridge);
        }
    }

    /// Syncs `saved_fds` from the current physical disk streams if any writes occurred.
    fn sync_saved_fds(&mut self) {
        if self.disk_written {
            self.saved_fds = DiskImage::to_fds_sides(&self.sides);
        }
    }

    /// Advances the FDS IRQ timer, eject transition timer, and Quick Disk head by `cycles` CPU cycles.
    fn step_cpu_cycles(&mut self, wires: &mut Wires, cycles: u32) {
        if cycles == 0 {
            return;
        }

        // 1. Eject -> insert transition timer (when flipping sides).
        if self.eject_timer > 0 {
            if self.eject_timer <= cycles {
                self.eject_timer = 0;
                self.current_side = self.pending_side.take();
                self.head_pos = 0;
                self.scanning = false;
                self.end_of_head = true;
            } else {
                self.eject_timer -= cycles;
            }
        }

        // 2. 16-bit IRQ Timer ($4020-$4022).
        if self.irq_enabled {
            let mut left = cycles;
            while left > 0 {
                let counter = u32::from(self.irq_counter);
                if counter >= left {
                    self.irq_counter -= left as u16;
                    break;
                }
                // Counter reaches 0 and underflows on the next tick.
                left -= counter + 1;
                self.timer_irq = true;
                self.update_irq_line(wires);
                if self.irq_repeat {
                    self.irq_counter = self.irq_reload;
                } else {
                    self.irq_counter = 0;
                    self.irq_enabled = false;
                    break;
                }
            }
        }

        // 3. Disk drive head transfer.
        let Some(side_idx) = self.current_side else {
            return;
        };
        if !self.scanning || self.end_of_head {
            return;
        }

        let mut left = cycles;
        while left > 0 {
            if self.delay > left {
                self.delay -= left;
                return;
            }
            left -= self.delay;
            self.step_disk_byte(wires, side_idx);
            if !self.scanning || self.end_of_head {
                return;
            }
        }
    }

    /// Processes one physical byte position under the disk head.
    fn step_disk_byte(&mut self, wires: &mut Wires, side_idx: usize) {
        let side_len = self.sides[side_idx].len();
        if self.head_pos >= side_len {
            self.end_of_head = true;
            self.scanning = false;
            self.delay = 0;
            // In unattended auto-flip mode, if the disk scans to the end without finding its
            // target, cycle to the next side so multi-sided games can proceed.
            if self.auto_flip && self.sides.len() > 1 {
                self.scan_count += 1;
                if self.scan_count >= 2 {
                    self.scan_count = 0;
                    let next = (side_idx + 1) % self.sides.len();
                    self.set_side(Some(next));
                }
            }
            return;
        }

        let read_mode = self.ctrl & 0x04 != 0;
        let transfer_enable = self.ctrl & 0x40 != 0;
        let crc_control = self.ctrl & 0x10 != 0;

        let byte_delay = if self.fast_loading { FAST_BYTE_CYCLES } else { BYTE_CYCLES };

        if read_mode {
            if !transfer_enable {
                // Scanning with transfer disabled: advance through gap bytes without crossing `$80`
                // in fast-loading mode, or normally in authentic mode.
                let b = self.sides[side_idx][self.head_pos];
                if !self.fast_loading || b == 0 {
                    self.head_pos += 1;
                }
                self.delay = byte_delay;
                return;
            }

            if self.in_gap {
                // Fast-loading mode skips zero gap bytes rapidly once transfer is enabled.
                if self.fast_loading {
                    while self.head_pos < side_len && self.sides[side_idx][self.head_pos] == 0 {
                        self.head_pos += 1;
                    }
                    if self.head_pos >= side_len {
                        self.end_of_head = true;
                        self.scanning = false;
                        self.delay = 0;
                        return;
                    }
                }
                let b = self.sides[side_idx][self.head_pos];
                self.head_pos += 1;
                if b & 0x80 != 0 {
                    self.in_gap = false;
                    self.crc = crc16_step(0, 0x80);
                    self.crc_error = false;
                    self.crc_phase = 0;
                }
                self.delay = byte_delay;
                return;
            }

            // In fast-loading mode, wait if the CPU hasn't consumed the previous byte yet so we
            // never overrun a polling or IRQ loop.
            if self.fast_loading && self.disk_irq {
                self.delay = FAST_BYTE_CYCLES;
                return;
            }

            // Active block byte read.
            let b = self.sides[side_idx][self.head_pos];
            self.head_pos += 1;
            self.crc = crc16_step(self.crc, b);
            self.read_latch = b;
            self.scan_count = 0;

            if crc_control {
                self.crc_phase = self.crc_phase.saturating_add(1);
                if self.crc_phase >= 2 {
                    self.crc_error = self.crc != 0;
                }
            }
            self.disk_irq = true;
            self.update_irq_line(wires);
            self.delay = byte_delay;
        } else {
            // Write mode ($4025 bit 2 == 0): always use authentic BYTE_CYCLES so timed gap writes
            // (DelayMS) and 6502 write loops never overrun or double-write bytes.
            if !transfer_enable {
                // Writing zero gap bytes.
                self.sides[side_idx][self.head_pos] = 0;
                self.head_pos += 1;
                self.disk_written = true;
                self.crc = 0;
                self.write_started = false;
                self.delay = BYTE_CYCLES;
                return;
            }

            if crc_control {
                if self.crc_phase == 0 {
                    let final_crc = crc16_step(crc16_step(self.crc, 0), 0);
                    self.crc_out = final_crc.to_le_bytes();
                    self.crc_phase = 1;
                }
                let byte = match self.crc_phase {
                    1 => {
                        self.crc_phase = 2;
                        self.crc_out[0]
                    }
                    _ => {
                        self.crc_phase = 3;
                        self.crc_out[1]
                    }
                };
                self.sides[side_idx][self.head_pos] = byte;
                self.head_pos += 1;
                self.disk_written = true;
                if self.crc_phase >= 3 {
                    self.sync_saved_fds();
                    self.disk_irq = true;
                    self.update_irq_line(wires);
                }
                self.delay = BYTE_CYCLES;
                return;
            }

            let byte = self.write_latch;
            if !self.write_started {
                if byte != 0 {
                    self.write_started = true;
                    self.crc = crc16_step(0, byte);
                }
            } else {
                self.crc = crc16_step(self.crc, byte);
            }
            self.sides[side_idx][self.head_pos] = byte;
            self.head_pos += 1;
            self.disk_written = true;
            self.disk_irq = true;
            self.update_irq_line(wires);
            self.delay = BYTE_CYCLES;
        }
    }

    fn write_control(&mut self, wires: &mut Wires, data: u8) {
        let prev = self.ctrl;
        self.ctrl = data;

        let motor_on = data & 0x01 != 0;
        let reset_transfer = data & 0x02 != 0;
        let transfer_enable = data & 0x40 != 0;
        let crc_control = data & 0x10 != 0;

        if !motor_on || reset_transfer {
            if self.scanning && self.disk_written {
                self.sync_saved_fds();
            }
            self.scanning = false;
            self.head_pos = 0;
            self.end_of_head = true;
            self.in_gap = true;
            self.crc = 0;
            self.crc_error = false;
            self.crc_phase = 0;
            self.write_started = false;
            self.delay = 0;
        } else if !self.scanning && self.current_side.is_some() {
            // Motor started and transfer reset cleared: begin scanning from start of disk.
            self.scanning = true;
            self.head_pos = 0;
            self.end_of_head = false;
            self.in_gap = true;
            self.crc = 0;
            self.crc_error = false;
            self.crc_phase = 0;
            self.write_started = false;
            self.delay = if self.fast_loading { FAST_SPIN_UP_CYCLES } else { SPIN_UP_CYCLES };
        }

        // Clearing bit 6 resets block/CRC state back to gap scanning.
        if !transfer_enable {
            self.in_gap = true;
            self.crc = 0;
            self.crc_error = false;
            self.crc_phase = 0;
            self.write_started = false;
        } else if (prev & 0x40) == 0 && (data & 0x04) == 0 {
            // Entering active write transfer: immediately request first byte ($80 mark).
            self.write_started = false;
            self.crc = 0;
            self.crc_phase = 0;
            self.disk_irq = true;
        }

        // Edge on bit 4 (CRC control): reset crc_phase whenever cleared or newly raised.
        if !crc_control || (prev & 0x10) == 0 {
            self.crc_phase = 0;
        }

        self.update_irq_line(wires);
    }
}

impl Board for Fds {
    const COUNTS: bool = true;
    const TIMED: bool = true;
    const STEADY: bool = true;
    const KEYED: bool = true;

    #[inline(always)]
    fn name_table(&self, address: u16) -> &[u8; 0x400] {
        let at = self.name_at(address & !0x3ff);
        self.names[at..].first_chunk().expect("a whole name table")
    }

    #[inline(always)]
    fn pattern_bank(&self, address: u16) -> &[u8; 0x400] {
        let at = usize::from(address & 0x1c00);
        self.chr_ram[at..].first_chunk().expect("a whole pattern bank")
    }

    #[inline(always)]
    fn places(&self, address: u16, table: u16) -> ([u8; 2], [u32; 4]) {
        let names = [address, address ^ 0x400].map(|a| (self.name_at(a) >> 10) as u8);
        (names, [0, 1, 2, 3].map(|i| u32::from((table >> 10) & 4) + i))
    }

    #[inline(always)]
    fn program(&mut self, address: u16) -> u8 {
        if address < 0xe000 {
            self.prg_ram[usize::from(address - 0x6000)]
        } else {
            self.bios[usize::from(address & 0x1fff)]
        }
    }

    fn read(&mut self, wires: &mut Wires, address: u16) -> Option<u8> {
        match address {
            0x6000..=0x7fff => Some(self.prg_ram[usize::from(address - 0x6000)]),
            0x4030 => {
                self.count_cycles(wires);
                let mut status = wires.bus & 0x24;
                if self.timer_irq {
                    status |= 0x01;
                }
                if self.disk_irq {
                    status |= 0x02;
                }
                if self.ctrl & 0x08 != 0 {
                    status |= 0x08;
                }
                if self.crc_error {
                    status |= 0x10;
                }
                if self.end_of_head {
                    status |= 0x40;
                }
                if self.current_side.is_some() && self.scanning && !self.end_of_head {
                    status |= 0x80;
                }
                if self.fast_loading && self.disk_irq {
                    // Leave enough cycles after reading `$4030` for a polling loop to read `$4031`
                    // before the next byte overwrites `read_latch`.
                    self.delay = self.delay.max(FAST_BYTE_CYCLES);
                }
                self.timer_irq = false;
                self.disk_irq = false;
                self.update_irq_line(wires);
                Some(status)
            }
            0x4031 => {
                self.count_cycles(wires);
                self.disk_irq = false;
                self.update_irq_line(wires);
                Some(self.read_latch)
            }
            0x4032 => {
                self.count_cycles(wires);
                if self.auto_flip
                    && self.sides.len() > 1
                    && !self.scanning
                    && self.pending_side.is_none()
                    && let Some(cur) = self.current_side
                {
                    self.scan_count = self.scan_count.saturating_add(1);
                    if self.scan_count >= 120 {
                        self.scan_count = 0;
                        let next = (cur + 1) % self.sides.len();
                        self.set_side(Some(next));
                    }
                }
                let mut status = wires.bus & 0xf8;
                if self.current_side.is_none() {
                    // Disk ejected: bits 0, 1, 2 all high.
                    status |= 0x07;
                } else if !self.scanning || self.end_of_head {
                    // Disk inserted, but not ready / motor off / end of disk.
                    status |= 0x02;
                }
                Some(status)
            }
            0x4033 => {
                // Bit 7 = 1 (good battery voltage); bits 6..0 = external connector input.
                Some(0x80 | (self.ext_reg & 0x7f))
            }
            0x4040..=0x407f | 0x4090 | 0x4092 => self.audio.read(wires.now, address, wires.bus),
            _ => None,
        }
    }

    #[inline(always)]
    fn before_write(&self, _now: Clock, address: u16, _data: u8) -> Option<Clock> {
        // Sync PPU before mirroring changes via $4025.
        (address == 0x4025).then_some(1)
    }

    fn write(&mut self, wires: &mut Wires, address: u16, data: u8) {
        if (0x6000..=0xdfff).contains(&address) {
            self.prg_ram[usize::from(address - 0x6000)] = data;
            return;
        }
        #[cfg(feature = "firmware")]
        if self.watch_writes && (0x4020..=0x409f).contains(&address) {
            self.port_writes.push(PortWrite {
                address: u32::from(address),
                value: u32::from(data),
                bytes: 1,
            });
        }
        match address {
            0x4020 => {
                self.count_cycles(wires);
                self.irq_reload = (self.irq_reload & 0xff00) | u16::from(data);
            }
            0x4021 => {
                self.count_cycles(wires);
                self.irq_reload = (self.irq_reload & 0x00ff) | (u16::from(data) << 8);
            }
            0x4022 => {
                self.count_cycles(wires);
                self.irq_repeat = data & 0x01 != 0;
                self.irq_enabled = (data & 0x02 != 0) && (self.io_enable & 0x01 != 0);
                if self.irq_enabled {
                    self.irq_counter = self.irq_reload;
                } else {
                    self.timer_irq = false;
                    self.update_irq_line(wires);
                }
            }
            0x4023 => {
                self.count_cycles(wires);
                self.io_enable = data;
                if data & 0x01 == 0 {
                    self.irq_enabled = false;
                    self.timer_irq = false;
                    self.disk_irq = false;
                    self.update_irq_line(wires);
                }
                self.audio.set_enabled(wires.now, data & 0x02 != 0);
            }
            0x4024 => {
                self.count_cycles(wires);
                self.write_latch = data;
                self.disk_irq = false;
                self.update_irq_line(wires);
            }
            0x4025 => {
                self.count_cycles(wires);
                if self.io_enable & 0x01 != 0 {
                    self.write_control(wires, data);
                } else {
                    // Mirroring bit still takes effect.
                    self.ctrl = (self.ctrl & !0x08) | (data & 0x08);
                }
            }
            0x4026 => {
                self.ext_reg = data;
            }
            0x4040..=0x408a => {
                self.audio.write(wires.now, address, data);
            }
            _ => {}
        }
    }

    #[inline(always)]
    fn pattern(&mut self, address: u16) -> u8 {
        self.chr_ram[usize::from(address & 0x1fff)]
    }

    fn write_pattern(&mut self, address: u16, data: u8) {
        self.chr_ram[usize::from(address & 0x1fff)] = data;
    }

    #[inline(always)]
    fn name(&mut self, address: u16) -> u8 {
        self.names[self.name_at(address)]
    }

    fn write_name(&mut self, address: u16, data: u8) {
        let at = self.name_at(address);
        self.names[at] = data;
    }

    fn count_cycles(&mut self, wires: &mut Wires) {
        let delta = wires.now.saturating_sub(self.last_clock);
        if delta == 0 {
            return;
        }
        self.last_clock = wires.now;
        let total = self.clock_frac + delta;
        let cpu_cycles = total / wires.cycle;
        self.clock_frac = total % wires.cycle;
        self.step_cpu_cycles(wires, cpu_cycles);
    }

    #[inline(always)]
    fn interrupts_from(&self, cycle: Clock) -> Clock {
        let mut soonest = NEVER;
        if self.irq_enabled {
            let needed = (u32::from(self.irq_counter) + 1)
                .saturating_mul(cycle)
                .saturating_sub(self.clock_frac);
            soonest = soonest.min(self.last_clock.saturating_add(needed));
        }
        if self.scanning && !self.end_of_head && self.current_side.is_some() {
            let needed = self.delay.max(1).saturating_mul(cycle).saturating_sub(self.clock_frac);
            soonest = soonest.min(self.last_clock.saturating_add(needed));
        }
        if self.eject_timer > 0 {
            let needed = self.eject_timer.saturating_mul(cycle).saturating_sub(self.clock_frac);
            soonest = soonest.min(self.last_clock.saturating_add(needed));
        }
        soonest
    }

    fn add_sound(&mut self, now: Clock, samples: &mut [i16]) {
        self.audio.add_sound(now, samples);
    }

    fn set_sound_limit(&mut self, limit: Clock) {
        self.audio.set_sound_limit(limit);
    }

    fn end_frame(&mut self, frame: Clock) {
        self.last_clock = self.last_clock.saturating_sub(frame);
        self.audio.end_frame(frame);
    }

    fn reset(&mut self) {
        self.io_enable = 0;
        self.ctrl = 0x2e;
        self.irq_enabled = false;
        self.timer_irq = false;
        self.disk_irq = false;
        self.scanning = false;
        self.end_of_head = true;
        self.head_pos = 0;
        self.delay = 0;
        self.last_clock = 0;
        self.clock_frac = 0;
        self.audio.reset();
    }

    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.prg_ram);
        io.io(&mut self.chr_ram);
        io.io(&mut self.names);

        let mut cur = self.current_side.map_or(u8::MAX, |s| s as u8);
        let mut pend = self.pending_side.map_or(u8::MAX, |s| s as u8);
        io.io(&mut cur);
        io.io(&mut pend);
        self.current_side =
            (cur != u8::MAX && usize::from(cur) < self.sides.len()).then_some(usize::from(cur));
        self.pending_side =
            (pend != u8::MAX && usize::from(pend) < self.sides.len()).then_some(usize::from(pend));

        io.io(&mut self.eject_timer);
        io.io(&mut self.io_enable);
        io.io(&mut self.ctrl);
        io.io(&mut self.ext_reg);
        io.io(&mut self.irq_reload);
        io.io(&mut self.irq_counter);
        io.io(&mut self.irq_repeat);
        io.io(&mut self.irq_enabled);
        io.io(&mut self.timer_irq);
        io.io(&mut self.disk_irq);
        io.io(&mut self.read_latch);
        io.io(&mut self.write_latch);
        let mut head = self.head_pos as u32;
        io.io(&mut head);
        self.head_pos = head as usize;
        io.io(&mut self.delay);
        io.io(&mut self.scanning);
        io.io(&mut self.in_gap);
        io.io(&mut self.end_of_head);
        io.io(&mut self.crc);
        io.io(&mut self.crc_error);
        io.io(&mut self.crc_phase);
        io.io(&mut self.crc_out);
        io.io(&mut self.write_started);
        io.io(&mut self.last_clock);
        io.io(&mut self.clock_frac);
        io.io(&mut self.audio);
        io.io(&mut self.disk_written);

        // Save sparse diffs of modified disk sides as a single blob so savestates stay compact
        // and shape-stable for StateIo::probe().
        let mut diff_blob = Vec::new();
        if !io.loading() {
            for (idx, (side, orig)) in self.sides.iter().zip(&self.original_sides).enumerate() {
                if side != orig {
                    let diffs: Vec<(u32, u8)> = side
                        .iter()
                        .enumerate()
                        .filter_map(|(pos, &b)| {
                            let ob = orig.get(pos).copied().unwrap_or(0);
                            (b != ob).then_some((pos as u32, b))
                        })
                        .collect();
                    diff_blob.push(idx as u8);
                    diff_blob.extend_from_slice(&(diffs.len() as u32).to_le_bytes());
                    for (pos, val) in diffs {
                        diff_blob.extend_from_slice(&pos.to_le_bytes());
                        diff_blob.push(val);
                    }
                }
            }
        }
        io.blob(&mut diff_blob);
        if io.loading() {
            self.sides = self.original_sides.clone();
            let mut cursor = 0usize;
            while cursor + 5 <= diff_blob.len() {
                let s = usize::from(diff_blob[cursor]);
                let count = u32::from_le_bytes([
                    diff_blob[cursor + 1],
                    diff_blob[cursor + 2],
                    diff_blob[cursor + 3],
                    diff_blob[cursor + 4],
                ]) as usize;
                cursor += 5;
                for _ in 0..count {
                    if cursor + 5 > diff_blob.len() {
                        break;
                    }
                    let pos = u32::from_le_bytes([
                        diff_blob[cursor],
                        diff_blob[cursor + 1],
                        diff_blob[cursor + 2],
                        diff_blob[cursor + 3],
                    ]) as usize;
                    let val = diff_blob[cursor + 4];
                    cursor += 5;
                    if let Some(side) = self.sides.get_mut(s)
                        && let Some(slot) = side.get_mut(pos)
                    {
                        *slot = val;
                    }
                }
            }
            if self.disk_written {
                self.sync_saved_fds();
            }
        }
    }

    fn state_version(&self) -> u32 {
        1
    }

    fn added_state(&mut self, _io: &mut StateIo, _version: u32, _played: Played) {}

    fn battery(&self) -> Option<&[u8]> {
        self.disk_written.then_some(self.saved_fds.as_slice())
    }

    fn battery_mut(&mut self) -> Option<&mut [u8]> {
        // Handled via dedicated load_battery because physical sides must also rebuild.
        None
    }

    fn load_battery(&mut self, kept: &[u8]) -> bool {
        self.load_disk_save(kept)
    }

    fn fds_side_count(&self) -> usize {
        self.side_count()
    }

    fn fds_side(&self) -> Option<usize> {
        self.current_side()
    }

    fn set_fds_side(&mut self, side: Option<usize>) {
        self.set_side(side);
    }

    fn set_fds_fast_loading(&mut self, on: bool) {
        self.set_fast_loading(on);
    }

    fn set_fds_auto_flip(&mut self, on: bool) {
        self.set_auto_flip(on);
    }

    #[cfg(feature = "firmware")]
    fn note_data_read(&mut self, address: u16) {
        if self.watch_reads {
            self.bios_reads.push(u32::from(address));
        }
    }
}

impl Fds {
    /// Restores persistent disk save bytes (`sides.len() * SIDE_FDS_SIZE`) into physical sides.
    pub fn load_disk_save(&mut self, kept: &[u8]) -> bool {
        let Some(rebuilt) = DiskImage::from_fds_sides(kept, self.sides.len()) else {
            return false;
        };
        if kept.len() != self.sides.len() * SIDE_FDS_SIZE {
            return false;
        }
        self.sides = rebuilt;
        self.saved_fds.copy_from_slice(kept);
        self.disk_written = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console;
    use crate::input::Input;

    /// Builds a minimal headered `.fds` image containing one boot PRG file loaded at `$DFF0`
    /// (with reset vector at `$DFFC` pointing to `$6000`) and a code file at `$6000`.
    fn synthetic_fds(code_at_6000: &[u8]) -> Vec<u8> {
        let mut side = vec![0u8; SIDE_FDS_SIZE];
        // Block 1 (56 bytes): disk info
        side[0..15].copy_from_slice(b"\x01*NINTENDO-HVC*");
        side[15] = 0x01; // licensee
        side[16..20].copy_from_slice(b"TST ");
        side[25] = 0x0f; // boot read file code = $0F
        let mut pos = 56;
        // Block 2 (2 bytes): 2 files
        side[pos] = 0x02;
        side[pos + 1] = 2;
        pos += 2;
        // File 0: code at $6000 (file_id = 0, PRG)
        side[pos] = 0x03;
        side[pos + 1] = 0; // file_num
        side[pos + 2] = 0; // file_id
        side[pos + 3..pos + 11].copy_from_slice(b"CODE    ");
        side[pos + 11..pos + 13].copy_from_slice(&0x6000u16.to_le_bytes());
        side[pos + 13..pos + 15].copy_from_slice(&(code_at_6000.len() as u16).to_le_bytes());
        side[pos + 15] = 0; // PRG
        pos += 16;
        side[pos] = 0x04;
        side[pos + 1..pos + 1 + code_at_6000.len()].copy_from_slice(code_at_6000);
        pos += 1 + code_at_6000.len();
        // File 1: vectors at $DFF6..=$DFFF (10 bytes, file_id = 1, PRG)
        let mut vecs = [0u8; 10];
        vecs[6..8].copy_from_slice(&0x6000u16.to_le_bytes()); // $DFFC reset vector = $6000
        side[pos] = 0x03;
        side[pos + 1] = 1;
        side[pos + 2] = 1;
        side[pos + 3..pos + 11].copy_from_slice(b"VECS    ");
        side[pos + 11..pos + 13].copy_from_slice(&0xdff6u16.to_le_bytes());
        side[pos + 13..pos + 15].copy_from_slice(&10u16.to_le_bytes());
        side[pos + 15] = 0;
        pos += 16;
        side[pos] = 0x04;
        side[pos + 1..pos + 11].copy_from_slice(&vecs);

        let mut out = vec![0u8; 16 + SIDE_FDS_SIZE];
        out[..4].copy_from_slice(b"FDS\x1a");
        out[4] = 1;
        out[16..].copy_from_slice(&side);
        out
    }

    #[test]
    fn clean_bios_boots_fds_image_and_runs_game_code() {
        // Program at $6000: write $42 to $0020, call JumpEngine ($EAFB) with A=1 -> jump to $6010,
        // write $99 to $0021, then spin.
        let mut prog = vec![0xeau8; 0x20];
        let start = [
            0xa9, 0x42, 0x85, 0x20, // LDA #$42; STA $20
            0xa9, 0x01, // LDA #1
            0x20, 0xfd, 0xea, // JSR JumpEngine ($EAFD)
            0x00, 0x60, // entry 0 -> $6000
            0x10, 0x60, // entry 1 -> $6010
        ];
        prog[..start.len()].copy_from_slice(&start);
        let target = [
            0xa9, 0x99, 0x85, 0x21, // LDA #$99; STA $21
            0x4c, 0x14, 0x60, // JMP $6014 (spin)
        ];
        prog[0x10..0x10 + target.len()].copy_from_slice(&target);

        let fds_img = synthetic_fds(&prog);
        let mut nes = console::load(&fds_img, 0).expect("load FDS");
        nes.set_fds_fast_loading(true);
        assert_eq!(nes.fds_side_count(), 1);
        assert_eq!(nes.fds_side(), Some(0));

        for _ in 0..30 {
            nes.run_frame(Input::default());
        }
        assert_eq!(nes.ram()[0x20], 0x42, "boot program did not execute");
        assert_eq!(nes.ram()[0x21], 0x99, "JumpEngine did not dispatch to entry 1");
        assert_eq!(nes.ram()[0x102], 0x35);
        assert_eq!(nes.ram()[0x103], 0xac);

        // Verify savestate round-trip!
        let state = nes.save();
        nes.run_frame(Input::default());
        nes.load(&state).expect("FDS savestate load");
        assert_eq!(nes.ram()[0x20], 0x42);
        assert_eq!(nes.ram()[0x21], 0x99);
    }

    #[test]
    fn clean_bios_utility_routines_and_disk_write_roundtrip() {
        // Test program loaded at $6000 exercising MemFill ($EAD2), Random ($E9B1),
        // CounterLogic ($E9D3), PrepareVRAMString ($E8D2), UploadObject ($EC22),
        // LoadTileset ($EBAF) reading the clean font at $E000, and WriteFile ($E239) -> battery().
        let mut prog = vec![0x00u8; 0x100];
        let code: &[u8] = &[
            // 1. MemFill ($EAD2): fill page $05 ($0500..$05FF) with $5A.
            0xa9, 0x5a, 0xa2, 0x05, 0xa0, 0x05, 0x20, 0xd2, 0xea,
            // 2. Random ($E9B1): seed $30/$31 = $A5/$01 and advance 4 times.
            0xa9, 0xa5, 0x85, 0x30, 0xa9, 0x01, 0x85, 0x31, 0xa2, 0x30, 0xa0, 0x02, 0x20, 0xb1,
            0xe9, //
            // 3. CounterLogic ($E9D3): prescaler $40 = 0 (reloads to 9), fast $41 = 5, slow $42 = 3.
            0xa9, 0x00, 0x85, 0x40, 0xa9, 0x05, 0x85, 0x41, 0xa9, 0x03, 0x85, 0x42, 0xa2, 0x40,
            0xa9, 0x41, 0xa0, 0x42, 0x20, 0xd3, 0xe9, //
            // 4. PrepareVRAMString ($E8D2): append 4 bytes at $2040 into $0302 buffer.
            0xa9, 0x00, 0x8d, 0x01, 0x03, 0xa9, 0x20, 0xa2, 0x40, 0xa0, 0x04, 0x20, 0xd2, 0xe8,
            0x90, 0x60, // inline pointer -> $6090
            // 5. UploadObject ($EC22): upload 2x1 object at $60A0 to OAM $0220.
            0xa9, 0xa0, 0x85, 0x00, 0xa9, 0x60, 0x85, 0x01, 0x20, 0x22, 0xec,
            // 6. WriteFile ($E239): append save file (A=$FF) using DiskID at $60B0 & hdr at $60C0.
            0xa9, 0xff, 0x20, 0x39, 0xe2, 0xb0, 0x60, 0xc0, 0x60, //
            0x85, 0x22, // Save WriteFile result (expect 0) in $22
            0xa9, 0x77, 0x85, 0x23, // Done marker $77 in $23
            0x4c, 0x57, 0x60, // Spin
        ];
        prog[..code.len()].copy_from_slice(code);
        // $6090: 4-byte VRAM string
        prog[0x90..0x94].copy_from_slice(&[0x11, 0x22, 0x33, 0x44]);
        // $60A0: 12-byte UploadObject struct (render=0, Y=$30, X=$40, frame=0, direct tile $88,
        // flags=0, palette=2, height=2 width=1 ($21), OAM offset $20).
        prog[0xa0..0xac].copy_from_slice(&[
            0x00, 0x30, 0x00, 0x40, 0x00, 0x00, 0x00, 0x88, 0x00, 0x02, 0x21, 0x20,
        ]);
        // $60B0: wildcard DiskID (10 × $FF)
        prog[0xb0..0xba].fill(0xff);
        // $60C0: 17-byte WriteFile header: file_id=$10, name="SAVE    ", dest=$6000, size=4,
        // type=0 (PRG), src_addr=$6090, src_type=0 (CPU RAM).
        let mut hdr = [0u8; 17];
        hdr[0] = 0x10;
        hdr[1..9].copy_from_slice(b"SAVE    ");
        hdr[9..11].copy_from_slice(&0x6000u16.to_le_bytes());
        hdr[11..13].copy_from_slice(&4u16.to_le_bytes());
        hdr[13] = 0;
        hdr[14..16].copy_from_slice(&0x6090u16.to_le_bytes());
        hdr[16] = 0;
        prog[0xc0..0xd1].copy_from_slice(&hdr);

        let fds_img = synthetic_fds(&prog);
        let mut nes = console::load(&fds_img, 0).expect("load FDS");
        for _ in 0..60 {
            nes.run_frame(Input::default());
        }
        assert_eq!(nes.ram()[0x23], 0x77, "utility test program did not finish");
        assert_eq!(nes.ram()[0x22], 0x00, "WriteFile returned error");
        // 1. MemFill filled page $05
        assert!(nes.ram()[0x500..0x600].iter().all(|&b| b == 0x5a));
        // 2. Random modified seed
        assert_ne!((nes.ram()[0x30], nes.ram()[0x31]), (0xa5, 0x01));
        // 3. CounterLogic reloaded prescaler to 9 and decremented both fast & slow counters
        assert_eq!((nes.ram()[0x40], nes.ram()[0x41], nes.ram()[0x42]), (9, 4, 2));
        // 4. PrepareVRAMString appended [hi=$20, lo=$40, len=4, 11, 22, 33, 44, $FF]
        assert_eq!(nes.ram()[0x301], 7);
        assert_eq!(&nes.ram()[0x302..0x30a], &[0x20, 0x40, 0x04, 0x11, 0x22, 0x33, 0x44, 0xff]);
        // 5. UploadObject wrote 2 column-major sprites at $0220..$0227
        assert_eq!(&nes.ram()[0x220..0x228], &[0x30, 0x88, 0x02, 0x40, 0x38, 0x89, 0x02, 0x40]);
        // 6. Battery save persisted the written file and reloads cleanly
        let saved = nes.battery().expect("FDS disk should expose battery save").to_vec();
        assert_eq!(saved.len(), SIDE_FDS_SIZE);
        // Block 2 file count in saved logical FDS image should now be 3 (2 original + 1 appended).
        assert_eq!(saved[56], 0x02);
        assert_eq!(saved[57], 3);
        let mut reloaded = console::load(&fds_img, 0).expect("reload FDS");
        reloaded.load_battery(&saved);
        assert_eq!(reloaded.battery().unwrap()[57], 3);
    }
}
