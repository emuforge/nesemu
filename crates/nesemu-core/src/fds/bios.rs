//! Clean-room 8 KiB Famicom Disk System BIOS replacement (`$E000–$FFFF`).
//!
//! Written from scratch as native 6502 machine code generated from Rust source using the public
//! NESdev Wiki *FDS BIOS* ABI specification and refined via `forge-firmware` boundary watching
//! (`guides/firmware.md`, `docs/hw/fds-bios.md`). Contains zero bytes from Nintendo's FDS BIOS ROM.
//!
//! Public entry points in `$E149–$EE24` dispatch to our own 6502 routines in `$F000–$FFF9`, while
//! hardware vectors live at `$FFFA–$FFFF`. Cold boot skips Nintendo's title/license screen and
//! loads the disk's boot files directly before jumping to `($DFFC)`.

/// Base CPU address of the 8 KiB FDS BIOS ROM.
pub const BASE: u16 = 0xe000;

/// Minimal 6502 assembler with label patching so no branch or jump offset is hand-counted.
struct Asm<'a> {
    rom: &'a mut [u8; 0x2000],
    pc: u16,
}

impl<'a> Asm<'a> {
    fn new(rom: &'a mut [u8; 0x2000], origin: u16) -> Self {
        assert!(origin >= BASE);
        Self { rom, pc: origin }
    }

    fn pc(&self) -> u16 {
        self.pc
    }

    #[inline(never)]
    fn emit(&mut self, bytes: &[u8]) {
        for &b in bytes {
            let off = usize::from(self.pc - BASE);
            assert!(off < self.rom.len(), "BIOS assembly overflow past $FFFF at ${:04X}", self.pc);
            self.rom[off] = b;
            self.pc = self.pc.wrapping_add(1);
        }
    }

    #[inline(never)]
    fn jmp(&mut self, target: u16) {
        let [lo, hi] = target.to_le_bytes();
        self.emit(&[0x4c, lo, hi]);
    }

    #[inline(never)]
    fn jsr(&mut self, target: u16) {
        let [lo, hi] = target.to_le_bytes();
        self.emit(&[0x20, lo, hi]);
    }

    #[inline(never)]
    fn branch_fwd(&mut self, opcode: u8) -> u16 {
        self.emit(&[opcode]);
        let patch = self.pc;
        self.emit(&[0x00]);
        patch
    }

    #[inline(never)]
    fn patch_branch(&mut self, patch: u16) {
        let rel = i32::from(self.pc) - (i32::from(patch) + 1);
        assert!((-128..=127).contains(&rel), "branch out of range ({rel}) at ${patch:04X}");
        self.rom[usize::from(patch - BASE)] = (rel as i8) as u8;
    }

    #[inline(never)]
    fn branch_back(&mut self, opcode: u8, target: u16) {
        let rel = i32::from(target) - (i32::from(self.pc) + 2);
        assert!((-128..=127).contains(&rel), "back branch out of range ({rel}) to ${target:04X}");
        self.emit(&[opcode, (rel as i8) as u8]);
    }

    #[inline(never)]
    fn jmp_fwd(&mut self) -> u16 {
        self.emit(&[0x4c]);
        let patch = self.pc;
        self.emit(&[0x00, 0x00]);
        patch
    }

    #[inline(never)]
    fn bcs_long(&mut self) -> u16 {
        self.emit(&[0x90, 0x03]); // BCC +3
        self.jmp_fwd()
    }

    #[inline(never)]
    fn bne_long(&mut self) -> u16 {
        self.emit(&[0xf0, 0x03]); // BEQ +3
        self.jmp_fwd()
    }

    #[inline(never)]
    fn patch_jmp(&mut self, patch: u16) {
        let [lo, hi] = self.pc.to_le_bytes();
        let off = usize::from(patch - BASE);
        self.rom[off] = lo;
        self.rom[off + 1] = hi;
    }

    fn bpl_fwd(&mut self) -> u16 {
        self.branch_fwd(0x10)
    }
    fn bmi_fwd(&mut self) -> u16 {
        self.branch_fwd(0x30)
    }
    fn bvs_fwd(&mut self) -> u16 {
        self.branch_fwd(0x70)
    }
    fn bcc_fwd(&mut self) -> u16 {
        self.branch_fwd(0x90)
    }
    fn bcs_fwd(&mut self) -> u16 {
        self.branch_fwd(0xb0)
    }
    fn bne_fwd(&mut self) -> u16 {
        self.branch_fwd(0xd0)
    }
    fn beq_fwd(&mut self) -> u16 {
        self.branch_fwd(0xf0)
    }
}

/// Zero-page addresses used by the FDS BIOS ABI.
mod zp {
    pub const PTR1_LO: u8 = 0x00;
    pub const PTR1_HI: u8 = 0x01;
    pub const PTR2_LO: u8 = 0x02;
    pub const PTR2_HI: u8 = 0x03;
    pub const TMP0: u8 = 0x04;
    pub const RET_LO: u8 = 0x05;
    pub const RET_HI: u8 = 0x06;
    pub const FILE_COUNT: u8 = 0x06;
    pub const BOOT_ID: u8 = 0x07;
    pub const DEST_LO: u8 = 0x08;
    pub const DEST_HI: u8 = 0x09;
    pub const SIZE_LO: u8 = 0x0a;
    pub const SIZE_HI: u8 = 0x0b;
    pub const FILE_TYPE: u8 = 0x0c;
    pub const MATCHED: u8 = 0x0d;
    pub const LOADED_CNT: u8 = 0x0e;
    pub const RETRY_CNT: u8 = 0x0f;

    // Documented FDS BIOS zero-page mirrors ($F1-$FF).
    pub const EXP_PAD1: u8 = 0xf1;
    pub const EXP_PAD2: u8 = 0xf2;
    pub const PAD1: u8 = 0xf5;
    pub const PAD2: u8 = 0xf6;
    pub const PAD1_DOWN: u8 = 0xf7;
    pub const FDS_EXT: u8 = 0xf9;
    pub const FDS_CTRL: u8 = 0xfa;
    pub const JOY_STROBE: u8 = 0xfb;
    pub const PPU_SCROLL_Y: u8 = 0xfc;
    pub const PPU_SCROLL_X: u8 = 0xfd;
    pub const PPU_MASK: u8 = 0xfe;
    pub const PPU_CTRL: u8 = 0xff;
}

/// Public FDS BIOS entry point addresses (from NESdev Wiki *FDS BIOS* and boundary watching).
pub mod entry {
    /// 131-cycle delay routine.
    pub const DELAY_131: u16 = 0xe149;
    /// Millisecond delay routine (`Y` ms, `0` = 256).
    pub const DELAY_MS: u16 = 0xe153;
    /// Disable background and sprites (`PPUMASK` / `$FE`).
    pub const DIS_PF_OBJ: u16 = 0xe161;
    /// Enable background and sprites (`PPUMASK` / `$FE`).
    pub const EN_PF_OBJ: u16 = 0xe16b;
    /// Disable sprites (`PPUMASK` / `$FE`).
    pub const DIS_OBJ: u16 = 0xe171;
    /// Enable sprites (`PPUMASK` / `$FE`).
    pub const EN_OBJ: u16 = 0xe178;
    /// Disable background (`PPUMASK` / `$FE`).
    pub const DIS_PF: u16 = 0xe17e;
    /// Enable background (`PPUMASK` / `$FE`).
    pub const EN_PF: u16 = 0xe185;
    /// Hardware NMI dispatcher (`$FFFA` vector).
    pub const NMI: u16 = 0xe18b;
    /// Wait for next VBlank interrupt (`VINTWait`).
    pub const VINT_WAIT: u16 = 0xe1b2;
    /// Hardware IRQ dispatcher (`$FFFE` vector).
    pub const IRQ: u16 = 0xe1c7;
    /// Load files from disk (`DiskID`, `FileList` inline direct pointers).
    pub const LOAD_FILES: u16 = 0xe1f8;
    /// Append a file to the end of disk (`DiskID`, `FileHeader` inline direct pointers).
    pub const APPEND_FILE: u16 = 0xe237;
    /// Write a file at index `A` (`DiskID`, `FileHeader` inline direct pointers).
    pub const WRITE_FILE: u16 = 0xe239;
    /// Verify and set file count (`DiskID` inline pointer, `A` = count).
    pub const CHECK_FILE_COUNT: u16 = 0xe2b7;
    /// Reduce file count by `A` (`DiskID` inline pointer).
    pub const ADJUST_FILE_COUNT: u16 = 0xe2bb;
    /// Set file count to `A + 1` (`DiskID` inline pointer).
    pub const SET_FILE_COUNT_1: u16 = 0xe301;
    /// Set file count to `A` (`DiskID` inline pointer).
    pub const SET_FILE_COUNT: u16 = 0xe305;
    /// Read disk header and file directory into caller buffer (`BufPtr` inline pointer).
    pub const GET_DISK_INFO: u16 = 0xe32a;
    /// Low-level disk pointer fetch helper (`GetHardCodedPointers`).
    pub const GET_HARDCODED_PTRS: u16 = 0xe3e7;
    /// Low-level disk header verification (`CheckDiskHeader`).
    pub const CHECK_DISK_HEADER: u16 = 0xe445;
    /// Low-level Block 2 file count reader (`GetNumFiles`).
    pub const GET_NUM_FILES: u16 = 0xe484;
    /// Low-level disk transfer completion (`XferDone`: stop motor, return A=0, X=0, C=0, I=0).
    pub const XFER_DONE: u16 = 0xe778;
    /// Low-level IRQ-driven single-byte disk transfer (`XferByte`: CLI and wait for `$40` IRQ).
    pub const XFER_BYTE: u16 = 0xe7a3;
    /// Transfer structured VRAM data (`VRAMStructPtr` inline pointer).
    pub const VRAM_STRUCT_WRITE: u16 = 0xe7bb;
    /// Fetch 2-byte inline pointer after caller's `JSR` into `$00/$01` (caller PC in `$05/$06`).
    pub const FETCH_DIRECT_PTR: u16 = 0xe844;
    /// Flush `$0302..` VRAM write buffer to PPU.
    pub const WRITE_VRAM_BUFFER: u16 = 0xe86a;
    /// Read VRAM bytes into `$0300` read buffer.
    pub const READ_VRAM_BUFFER: u16 = 0xe8b3;
    /// Copy string into `$0302` VRAM write buffer (inline direct pointer).
    pub const PREPARE_VRAM_STRING: u16 = 0xe8d2;
    /// Append string at `($00/$01)` to `$0302` VRAM write buffer (`$02/$03` addr, `A` = len).
    pub const PREPARE_VRAM_STRING_BUF: u16 = 0xe8db;
    /// Copy 2D string table into `$0302` VRAM write buffer (inline direct pointer).
    pub const PREPARE_VRAM_STRINGS: u16 = 0xe8e1;
    /// Look up cached VRAM byte in `$0300` read buffer.
    pub const GET_VRAM_BUFFER_BYTE: u16 = 0xe94f;
    /// Convert pixel coordinates `($02,$03)` to nametable address `($00,$01)`.
    pub const PIXEL_TO_NAM: u16 = 0xe97d;
    /// Convert nametable address `($00,$01)` to pixel coordinates `($02,$03)`.
    pub const NAM_TO_PIXEL: u16 = 0xe997;
    /// Shift LFSR pseudo-random state (`X` = ZP addr, `Y` = length).
    pub const RANDOM: u16 = 0xe9b1;
    /// Perform `$0200` OAM Sprite DMA.
    pub const SPRITE_DMA: u16 = 0xe9c8;
    /// Decrement fast (`X+1..=A`) and 10-frame slow (`A+1..=Y`) zero-page counters.
    pub const COUNTER_LOGIC: u16 = 0xe9d3;
    /// Read hardwired and expansion joypads.
    pub const READ_PADS: u16 = 0xe9eb;
    /// OR expansion joypads into hardwired joypads.
    pub const OR_PADS: u16 = 0xea0d;
    /// Read hardwired joypads and compute down-edges.
    pub const READ_DOWN_PADS: u16 = 0xea1a;
    /// Read hardwired + expansion joypads and compute down-edges.
    pub const READ_OR_DOWN_PADS: u16 = 0xea1f;
    /// DMC-safe joypad read + down-edges.
    pub const READ_DOWN_VERIFY_PADS: u16 = 0xea36;
    /// DMC-safe hardwired + expansion joypad read + down-edges.
    pub const READ_OR_DOWN_VERIFY_PADS: u16 = 0xea4c;
    /// Read hardwired and expansion joypads with separate down-edges.
    pub const READ_DOWN_EXP_PADS: u16 = 0xea68;
    /// Fill VRAM pattern table or nametable + attributes.
    pub const VRAM_FILL: u16 = 0xea84;
    /// Fill RAM pages `X..=Y` with `A`.
    pub const MEM_FILL: u16 = 0xead2;
    /// Apply `$FC/$FD/$FF` PPU scroll and control shadows.
    pub const SET_SCROLL: u16 = 0xeaea;
    /// Inline jump-table dispatcher indexed by `A` (confirmed at `$EAFD` across 19 games).
    pub const JUMP_ENGINE: u16 = 0xeafd;
    /// Read Family BASIC keyboard state.
    pub const READ_KEYBOARD: u16 = 0xeb13;
    /// Load or read 1BPP/2BPP tileset to/from VRAM (inline direct pointer).
    pub const LOAD_TILESET: u16 = 0xebaf;
    /// Upload OAM object/metasprite structure (`$00/$01` pointer).
    pub const UPLOAD_OBJECT: u16 = 0xec22;
    /// Hardware / software reset entry (`$FFFC` vector; also called directly by games).
    pub const RESET: u16 = 0xee24;
}

/// Builds our 8 KiB clean-room FDS BIOS ROM (`$E000–$FFFF`).
#[must_use]
pub fn build_bios() -> [u8; 0x2000] {
    // Fill unused ROM with RTS ($60) so accidental calls into unimplemented addresses return safely.
    let mut rom = [0x60u8; 0x2000];

    // --- Assemble main implementations in `$F000–$FFF9` ---
    let mut body = Asm::new(&mut rom, 0xf000);

    // 1. Wildcard boot Disk ID (10 × $FF), Disk ID mismatch error codes ($04..$10), and Boot File List.
    let boot_disk_id = body.pc();
    body.emit(&[0xff; 10]);
    let disk_id_errors = body.pc();
    // Per-byte Disk ID mismatch codes (NESdev Wiki FDS error codes):
    // 0: licensee ($04), 1..4: name ($05), 5: version ($06), 6: side ($07),
    // 7: disk# ($08), 8: type ($09), 9: extra ($10).
    body.emit(&[0x04, 0x05, 0x05, 0x05, 0x05, 0x06, 0x07, 0x08, 0x09, 0x10]);
    let boot_file_list = body.pc();
    body.emit(&[0xff]);

    // Tiny entry helpers moved out of $E000..$E148 so $E000..$E13F holds our clean 8x8 1BPP font.
    let delay131_body = body.pc();
    body.emit(&[0x48, 0xa9, 16]); // PHA; LDA #16
    let d131_lp = body.pc();
    body.emit(&[0x38, 0xe9, 0x01]);
    body.branch_back(0xd0, d131_lp);
    body.emit(&[0x18, 0x68, 0x60]); // CLC; PLA; RTS

    let ppumask_tail = body.pc();
    body.emit(&[0x85, zp::PPU_MASK, 0x8d, 0x01, 0x20, 0x60]);
    let dis_pf_obj_impl = body.pc();
    body.emit(&[0xa5, zp::PPU_MASK, 0x29, 0xe7]);
    body.jmp(ppumask_tail);
    let en_pf_obj_impl = body.pc();
    body.emit(&[0xa5, zp::PPU_MASK, 0x09, 0x18]);
    body.jmp(ppumask_tail);
    let dis_obj_impl = body.pc();
    body.emit(&[0xa5, zp::PPU_MASK, 0x29, 0xef]);
    body.jmp(ppumask_tail);
    let en_obj_impl = body.pc();
    body.emit(&[0xa5, zp::PPU_MASK, 0x09, 0x10]);
    body.jmp(ppumask_tail);
    let dis_pf_impl = body.pc();
    body.emit(&[0xa5, zp::PPU_MASK, 0x29, 0xf7]);
    body.jmp(ppumask_tail);
    let en_pf_impl = body.pc();
    body.emit(&[0xa5, zp::PPU_MASK, 0x09, 0x08]);
    body.jmp(ppumask_tail);

    let vint_wake = body.pc();
    body.emit(&[
        0xa5,
        zp::PPU_CTRL,
        0x29,
        0x7f,
        0x85,
        zp::PPU_CTRL,
        0x8d,
        0x00,
        0x20,
        0xad,
        0x02,
        0x20,
        0x68,
        0x68,
        0x68,
        0x68,
        0x8d,
        0x00,
        0x01,
        0x68,
        0x60,
    ]);

    let vint_wait_body = body.pc();
    body.emit(&[
        0x48,
        0xad,
        0x00,
        0x01,
        0x48,
        0xa9,
        0x00,
        0x8d,
        0x00,
        0x01,
        0xad,
        0x02,
        0x20,
        0xa5,
        zp::PPU_CTRL,
        0x09,
        0x80,
        0x85,
        zp::PPU_CTRL,
        0x8d,
        0x00,
        0x20,
    ]);
    let vint_spin = body.pc();
    body.jmp(vint_spin);

    // $0101 = $00..$3F (00xxxxxx): BIOS disk skip-bytes IRQ (read $4031, decrement $0101, RTI).
    let irq_skip_body = body.pc();
    body.emit(&[0x48, 0xad, 0x31, 0x40, 0xce, 0x01, 0x01, 0x68, 0x40]);

    // $0101 = $40 (01xxxxxx): Disk byte transfer IRQ.
    // Writes A -> $4024 (harmless in read mode), reads $4031 -> A & X, unwinds the 3-byte IRQ
    // frame (P, PC_lo, PC_hi) without clobbering A/X, and returns via RTS to the caller of XferByte.
    let irq_xfer_body = body.pc();
    body.emit(&[
        0x8d, 0x24, 0x40, // STA $4024
        0xad, 0x31, 0x40, // LDA $4031
        0xaa, // TAX
        0x68, 0x68, 0x68, // PLA; PLA; PLA (discard IRQ P, PC_lo, PC_hi)
        0x8a, // TXA (restore byte into A, setting N/Z)
        0x60, // RTS
    ]);

    // 2. Inline direct pointer fetch helpers.
    // `fetch_two_ptrs` and `fetch_one_ptr` mirror FetchDirectPtr ($E844, caller PC in $05/$06).
    // `fetch_one_ptr_clean` preserves `$05/$06` (needed by PrepareVRAMString/Strings and LoadTileset).
    let fetch_two_ptrs = body.pc();
    emit_fetch_inline_ptrs(&mut body, 2, false);

    let fetch_one_ptr = body.pc();
    emit_fetch_inline_ptrs(&mut body, 1, false);

    let fetch_one_ptr_clean = body.pc();
    emit_fetch_inline_ptrs(&mut body, 1, true);

    // 3. Disk byte transfer helpers.
    let xfer_read_byte = body.pc();
    emit_xfer_read_byte(&mut body);

    let xfer_write_byte = body.pc();
    emit_xfer_write_byte(&mut body);

    let stop_motor = body.pc();
    emit_stop_motor(&mut body);

    let start_and_verify = body.pc();
    emit_start_and_verify(&mut body, xfer_read_byte, stop_motor, disk_id_errors);

    let check_crc = body.pc();
    emit_check_crc(&mut body, xfer_read_byte);

    // 4. High-level disk API implementations.
    let load_files_impl = body.pc();
    emit_load_files(
        &mut body,
        fetch_two_ptrs,
        start_and_verify,
        xfer_read_byte,
        check_crc,
        stop_motor,
    );

    let write_file_impl = body.pc();
    emit_write_file(
        &mut body,
        fetch_two_ptrs,
        start_and_verify,
        xfer_read_byte,
        xfer_write_byte,
        check_crc,
        stop_motor,
    );

    let check_file_count_impl = body.pc();
    emit_file_count_op(&mut body, fetch_one_ptr, start_and_verify, stop_motor, 0);
    let adjust_file_count_impl = body.pc();
    emit_file_count_op(&mut body, fetch_one_ptr, start_and_verify, stop_motor, 1);
    let set_file_count_impl = body.pc();
    emit_file_count_op(&mut body, fetch_one_ptr, start_and_verify, stop_motor, 2);

    let get_disk_info_impl = body.pc();
    emit_get_disk_info(&mut body, fetch_one_ptr, xfer_read_byte, check_crc, stop_motor);

    // Low-level disk primitives ($E3E7, $E445, $E484, $E778, $E7A3).
    let check_disk_header_impl = body.pc();
    emit_check_disk_header(&mut body, xfer_read_byte, stop_motor, disk_id_errors);
    let get_num_files_impl = body.pc();
    emit_get_num_files(&mut body, xfer_read_byte, check_crc);
    let xfer_done_impl = body.pc();
    emit_xfer_done(&mut body);
    let xfer_byte_impl = body.pc();
    body.emit(&[0x58]); // CLI
    let xfer_byte_spin = body.pc();
    body.jmp(xfer_byte_spin);

    // 5. PPU / VRAM / RAM / Utility implementations.
    let vram_struct_write_impl = body.pc();
    emit_vram_struct_write(&mut body, fetch_one_ptr);

    let write_vram_buffer_impl = body.pc();
    emit_write_vram_buffer(&mut body);

    let read_vram_buffer_impl = body.pc();
    emit_read_vram_buffer(&mut body);

    let prepare_vram_string_buf_impl = body.pc();
    emit_prepare_vram_string_buf(&mut body);

    let prepare_vram_string_impl = body.pc();
    emit_prepare_vram_string(&mut body, fetch_one_ptr_clean, prepare_vram_string_buf_impl);

    let prepare_vram_strings_impl = body.pc();
    emit_prepare_vram_strings(&mut body, fetch_one_ptr_clean);

    let get_vram_byte_impl = body.pc();
    emit_get_vram_byte(&mut body);

    let pixel_to_nam_impl = body.pc();
    emit_pixel_to_nam(&mut body);
    let nam_to_pixel_impl = body.pc();
    emit_nam_to_pixel(&mut body);

    let random_impl = body.pc();
    emit_random(&mut body);
    let counter_logic_impl = body.pc();
    emit_counter_logic(&mut body);

    let read_pads_impl = body.pc();
    emit_read_pads(&mut body);
    let or_pads_impl = body.pc();
    emit_or_pads(&mut body);
    let calc_down_pads = body.pc();
    emit_calc_down_pads(&mut body);
    let read_down_pads_impl = body.pc();
    emit_read_down_pads(&mut body, read_pads_impl, calc_down_pads);
    let read_or_down_pads_impl = body.pc();
    emit_read_or_down_pads(&mut body, read_pads_impl, or_pads_impl, calc_down_pads);
    let read_down_verify_impl = body.pc();
    emit_read_verify_pads(&mut body, read_pads_impl, calc_down_pads, false);
    let read_or_down_verify_impl = body.pc();
    emit_read_verify_pads(&mut body, read_pads_impl, calc_down_pads, true);
    let read_down_exp_impl = body.pc();
    emit_read_down_exp_pads(&mut body, read_pads_impl, calc_down_pads);

    let vram_fill_impl = body.pc();
    emit_vram_fill(&mut body);
    let mem_fill_impl = body.pc();
    emit_mem_fill(&mut body);
    let set_scroll_impl = body.pc();
    emit_set_scroll(&mut body);
    let jump_engine_impl = body.pc();
    emit_jump_engine(&mut body);
    let read_keyboard_impl = body.pc();
    emit_read_keyboard(&mut body);
    let load_tileset_impl = body.pc();
    emit_load_tileset(&mut body, fetch_one_ptr);
    let upload_object_impl = body.pc();
    emit_upload_object(&mut body);

    // 6. Reset handler ($EE24 -> reset_impl).
    let reset_impl = body.pc();
    emit_reset(&mut body, boot_disk_id, boot_file_list);

    assert!(body.pc() <= 0xfffa, "BIOS body overlapped vectors: ${:04X}", body.pc());

    // --- Place our original clean-room 8x8 1BPP font at `$E000..$E13F` (40 glyphs) ---
    write_clean_font(&mut rom[..0x140]);

    // --- Place exact public ABI entry points in `$E149–$EE26` ---

    // $E149/$E14D/$E14F: Delay131
    {
        let mut a = Asm::new(&mut rom, entry::DELAY_131);
        a.jmp(delay131_body); // $E149..$E14B
        a.emit(&[0xea, 0xea, 0xea]); // $E14C..$E14E ($E14D falls into $E14F)
        a.jmp(delay131_body); // $E14F..$E151
        assert!(a.pc() <= entry::DELAY_MS);
    }

    // $E153: Delayms (Y ms, 0 => 256 ms; ~1790 cycles per ms)
    {
        let mut a = Asm::new(&mut rom, entry::DELAY_MS);
        let outer = a.pc();
        a.emit(&[0xa2, 0xfe]); // LDX #$FE
        let inner = a.pc();
        a.emit(&[0xea, 0xca]); // NOP; DEX
        a.branch_back(0xd0, inner);
        a.emit(&[0x88]); // DEY
        a.branch_back(0xd0, outer);
        a.emit(&[0x60]); // RTS
        assert!(a.pc() <= entry::DIS_PF_OBJ);
    }

    // $E161..$E18A: PPUMASK helpers (DisPFObj, EnPFObj, DisObj, EnObj, DisPF, EnPF).
    Asm::new(&mut rom, entry::DIS_PF_OBJ).jmp(dis_pf_obj_impl);
    Asm::new(&mut rom, entry::EN_PF_OBJ).jmp(en_pf_obj_impl);
    Asm::new(&mut rom, entry::DIS_OBJ).jmp(dis_obj_impl);
    Asm::new(&mut rom, entry::EN_OBJ).jmp(en_obj_impl);
    Asm::new(&mut rom, entry::DIS_PF).jmp(dis_pf_impl);
    Asm::new(&mut rom, entry::EN_PF).jmp(en_pf_impl);

    // $E18B: NMI dispatcher ($FFFA vector)
    {
        let mut a = Asm::new(&mut rom, entry::NMI);
        a.emit(&[0x2c, 0x00, 0x01]); // BIT $0100
        let not_neg = a.bpl_fwd();
        let both_set = a.bvs_fwd();
        a.emit(&[0x6c, 0xf8, 0xdf]); // 10 ($80): JMP ($DFF8)
        a.patch_branch(both_set);
        a.emit(&[0x6c, 0xfa, 0xdf]); // 11 ($C0): JMP ($DFFA)
        a.patch_branch(not_neg);
        let bit6_set = a.bvs_fwd();
        a.jmp(vint_wake); // 00 ($00): VINTWait wake-up
        a.patch_branch(bit6_set);
        a.emit(&[0x6c, 0xf6, 0xdf]); // 01 ($40): JMP ($DFF6)
        assert!(a.pc() <= entry::VINT_WAIT);
    }

    // $E1B2: VINTWait
    Asm::new(&mut rom, entry::VINT_WAIT).jmp(vint_wait_body);

    // $E1C7: IRQ dispatcher ($FFFE vector)
    {
        let mut a = Asm::new(&mut rom, entry::IRQ);
        a.emit(&[0x2c, 0x01, 0x01]); // BIT $0101
        let not_neg = a.bpl_fwd();
        let both_set = a.bvs_fwd();
        // 10 ($80): BIOS acknowledge & delay
        a.emit(&[0x48, 0xad, 0x30, 0x40]);
        a.jsr(entry::DELAY_131);
        a.emit(&[0x68, 0x40]); // PLA; RTI
        a.patch_branch(both_set);
        a.emit(&[0x6c, 0xfe, 0xdf]); // 11 ($C0): JMP ($DFFE)
        a.patch_branch(not_neg);
        let bit6_set = a.bvs_fwd();
        // 00 ($00..$3F): BIOS skip-bytes IRQ (read $4031, DEC $0101, RTI)
        a.jmp(irq_skip_body);
        a.patch_branch(bit6_set);
        // 01 ($40): BIOS disk byte transfer IRQ
        a.jmp(irq_xfer_body);
        assert!(a.pc() <= entry::LOAD_FILES);
    }

    // Disk API entry points.
    Asm::new(&mut rom, entry::LOAD_FILES).jmp(load_files_impl);
    {
        let mut a = Asm::new(&mut rom, entry::APPEND_FILE);
        a.emit(&[0xa9, 0xff]); // LDA #$FF falls into $E239 WriteFile
        assert_eq!(a.pc(), entry::WRITE_FILE);
        a.jmp(write_file_impl);
    }
    Asm::new(&mut rom, entry::CHECK_FILE_COUNT).jmp(check_file_count_impl);
    Asm::new(&mut rom, entry::ADJUST_FILE_COUNT).jmp(adjust_file_count_impl);
    {
        let mut a = Asm::new(&mut rom, entry::SET_FILE_COUNT_1);
        a.emit(&[0x18, 0x69, 0x01, 0xea]); // CLC; ADC #1; NOP falls into $E305 SetFileCount
        assert_eq!(a.pc(), entry::SET_FILE_COUNT);
        a.jmp(set_file_count_impl);
    }
    Asm::new(&mut rom, entry::GET_DISK_INFO).jmp(get_disk_info_impl);
    Asm::new(&mut rom, entry::GET_HARDCODED_PTRS).jmp(fetch_two_ptrs);
    Asm::new(&mut rom, entry::CHECK_DISK_HEADER).jmp(check_disk_header_impl);
    Asm::new(&mut rom, entry::GET_NUM_FILES).jmp(get_num_files_impl);
    Asm::new(&mut rom, entry::XFER_DONE).jmp(xfer_done_impl);
    Asm::new(&mut rom, entry::XFER_BYTE).jmp(xfer_byte_impl);

    // Utility entry points.
    Asm::new(&mut rom, entry::VRAM_STRUCT_WRITE).jmp(vram_struct_write_impl);
    Asm::new(&mut rom, entry::FETCH_DIRECT_PTR).jmp(fetch_one_ptr);
    Asm::new(&mut rom, entry::WRITE_VRAM_BUFFER).jmp(write_vram_buffer_impl);
    Asm::new(&mut rom, entry::READ_VRAM_BUFFER).jmp(read_vram_buffer_impl);
    Asm::new(&mut rom, entry::PREPARE_VRAM_STRING).jmp(prepare_vram_string_impl);
    Asm::new(&mut rom, entry::PREPARE_VRAM_STRING_BUF).jmp(prepare_vram_string_buf_impl);
    Asm::new(&mut rom, entry::PREPARE_VRAM_STRINGS).jmp(prepare_vram_strings_impl);
    Asm::new(&mut rom, entry::GET_VRAM_BUFFER_BYTE).jmp(get_vram_byte_impl);
    Asm::new(&mut rom, entry::PIXEL_TO_NAM).jmp(pixel_to_nam_impl);
    Asm::new(&mut rom, entry::NAM_TO_PIXEL).jmp(nam_to_pixel_impl);
    Asm::new(&mut rom, entry::RANDOM).jmp(random_impl);

    // $E9C8: SpriteDMA
    {
        let mut a = Asm::new(&mut rom, entry::SPRITE_DMA);
        a.emit(&[0xa9, 0x00, 0x8d, 0x03, 0x20, 0xa9, 0x02, 0x8d, 0x14, 0x40, 0x60]);
        assert!(a.pc() <= entry::COUNTER_LOGIC);
    }

    Asm::new(&mut rom, entry::COUNTER_LOGIC).jmp(counter_logic_impl);
    Asm::new(&mut rom, entry::READ_PADS).jmp(read_pads_impl);
    Asm::new(&mut rom, entry::OR_PADS).jmp(or_pads_impl);
    Asm::new(&mut rom, entry::READ_DOWN_PADS).jmp(read_down_pads_impl);
    Asm::new(&mut rom, entry::READ_OR_DOWN_PADS).jmp(read_or_down_pads_impl);
    Asm::new(&mut rom, entry::READ_DOWN_VERIFY_PADS).jmp(read_down_verify_impl);
    Asm::new(&mut rom, entry::READ_OR_DOWN_VERIFY_PADS).jmp(read_or_down_verify_impl);
    Asm::new(&mut rom, entry::READ_DOWN_EXP_PADS).jmp(read_down_exp_impl);
    Asm::new(&mut rom, entry::VRAM_FILL).jmp(vram_fill_impl);
    Asm::new(&mut rom, entry::MEM_FILL).jmp(mem_fill_impl);
    Asm::new(&mut rom, entry::SET_SCROLL).jmp(set_scroll_impl);
    Asm::new(&mut rom, entry::JUMP_ENGINE).jmp(jump_engine_impl);
    Asm::new(&mut rom, entry::READ_KEYBOARD).jmp(read_keyboard_impl);
    Asm::new(&mut rom, entry::LOAD_TILESET).jmp(load_tileset_impl);
    Asm::new(&mut rom, entry::UPLOAD_OBJECT).jmp(upload_object_impl);
    Asm::new(&mut rom, entry::RESET).jmp(reset_impl);

    // --- 6502 Hardware Vectors ($FFFA–$FFFF) ---
    let mut vecs = Asm::new(&mut rom, 0xfffa);
    vecs.emit(&entry::NMI.to_le_bytes());
    vecs.emit(&entry::RESET.to_le_bytes());
    vecs.emit(&entry::IRQ.to_le_bytes());

    rom
}

/// Emits helper to fetch `count` (1 or 2) inline little-endian pointers located right after the
/// outer caller's `JSR`, storing them at `$00/$01` (and `$02/$03`) and advancing the outer return
/// address on the stack by `2 * count`. When `preserve_ret` is `false`, leaves the outer return
/// pointer in `$05/$06` (matching `FetchDirectPtr` `$E844`); when `true`, saves and restores
/// `$05/$06` on the stack so callers like `PrepareVRAMString`/`LoadTileset` leave `$05/$06` alone.
fn emit_fetch_inline_ptrs(a: &mut Asm, count: u8, preserve_ret: bool) {
    a.emit(&[
        0x48, // PHA (save A)
        0x8a, // TXA
        0x48, // PHA (save X)
    ]);
    let ret_off = if preserve_ret {
        a.emit(&[
            0xa5,
            zp::RET_LO,
            0x48, // PHA ($05)
            0xa5,
            zp::RET_HI,
            0x48, // PHA ($06)
        ]);
        0x07u8
    } else {
        0x05u8
    };
    a.emit(&[
        0xba, // TSX
        0xbd,
        ret_off,
        0x01, // LDA $0105/$0107,X (outer_lo)
        0x85,
        zp::RET_LO, // STA $05
        0xbd,
        ret_off + 1,
        0x01, // LDA $0106/$0108,X (outer_hi)
        0x85,
        zp::RET_HI, // STA $06
        0xa0,
        0x01, // LDY #1
        0xb1,
        zp::RET_LO, // LDA ($05),Y
        0x85,
        zp::PTR1_LO,
        0xc8, // INY
        0xb1,
        zp::RET_LO,
        0x85,
        zp::PTR1_HI,
    ]);
    if count == 2 {
        a.emit(&[
            0xc8, // INY (Y=3)
            0xb1,
            zp::RET_LO,
            0x85,
            zp::PTR2_LO,
            0xc8, // INY (Y=4)
            0xb1,
            zp::RET_LO,
            0x85,
            zp::PTR2_HI,
        ]);
    }
    let advance = count * 2;
    a.emit(&[
        0x18, // CLC
        0xa5,
        zp::RET_LO,
        0x69,
        advance,
        0x9d,
        ret_off,
        0x01,
        0xa5,
        zp::RET_HI,
        0x69,
        0x00,
        0x9d,
        ret_off + 1,
        0x01,
    ]);
    if preserve_ret {
        a.emit(&[
            0x68,
            0x85,
            zp::RET_HI, // PLA; STA $06
            0x68,
            0x85,
            zp::RET_LO, // PLA; STA $05
        ]);
    }
    a.emit(&[
        0x68, // PLA -> X
        0xaa, 0x68, // PLA -> A
        0x60,
    ]);
}

/// Waits for one disk read byte via `$4030`/`$4031` polling (returns byte in `A`, or carry set if
/// end-of-head `$4030.6` or disk ejected `$4032.0` is detected).
fn emit_xfer_read_byte(a: &mut Asm) {
    let poll = a.pc();
    a.emit(&[0xad, 0x32, 0x40, 0x29, 0x01]);
    let ejected = a.bne_fwd();
    a.emit(&[0xad, 0x30, 0x40, 0x29, 0x42]);
    a.branch_back(0xf0, poll);
    a.emit(&[0x29, 0x02]);
    let not_ready = a.beq_fwd();
    a.emit(&[0xad, 0x31, 0x40, 0x18, 0x60]); // LDA $4031; CLC; RTS
    a.patch_branch(ejected);
    a.patch_branch(not_ready);
    a.emit(&[0x38, 0x60]); // SEC; RTS
}

/// Writes `A` to `$4024` and waits for the byte transfer flag (`$4030.1`) to acknowledge it.
fn emit_xfer_write_byte(a: &mut Asm) {
    a.emit(&[0x8d, 0x24, 0x40]);
    let poll = a.pc();
    a.emit(&[0xad, 0x32, 0x40, 0x29, 0x01]);
    let ejected = a.bne_fwd();
    a.emit(&[0xad, 0x30, 0x40, 0x29, 0x42]);
    a.branch_back(0xf0, poll);
    a.emit(&[0x29, 0x02]);
    let not_ready = a.beq_fwd();
    a.emit(&[0x18, 0x60]);
    a.patch_branch(ejected);
    a.patch_branch(not_ready);
    a.emit(&[0x38, 0x60]);
}

/// Stops the disk motor and clears `$4025` transfer/IRQ bits while preserving mirroring (`$FA.3`).
fn emit_stop_motor(a: &mut Asm) {
    a.emit(&[
        0xa5,
        zp::FDS_CTRL,
        0x29,
        0x08,
        0x09,
        0x26, // Motor off, transfer reset=1, read=1, bit5=1
        0x85,
        zp::FDS_CTRL,
        0x8d,
        0x25,
        0x40,
        0xad,
        0x30,
        0x40,
        0x60,
    ]);
}

/// Low-level `XferDone` ($E778): stops disk motor (`$FA = ($FA & $08) | $27`), returns `A=0, X=0, C=0, I=0`.
fn emit_xfer_done(a: &mut Asm) {
    a.emit(&[
        0xa5,
        zp::FDS_CTRL,
        0x29,
        0x08,
        0x09,
        0x27,
        0x85,
        zp::FDS_CTRL,
        0x8d,
        0x25,
        0x40,
        0x18, // CLC
        0x58, // CLI
        0xa2,
        0x00,
        0xa9,
        0x00,
        0x60,
    ]);
}

/// Sets `$4025` bit 4 (CRC control), reads 2 CRC bytes, checks `$4030.4` (`crc_error`), then clears
/// `$4025` bits 6 and 4 to return to gap scanning. Returns `A = 0` (`Z=1`) on OK, else `A = $27`.
fn emit_check_crc(a: &mut Asm, xfer_read_byte: u16) {
    a.emit(&[0xa5, zp::FDS_CTRL, 0x09, 0x10, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40]);
    a.jsr(xfer_read_byte);
    let err1 = a.bcs_fwd();
    a.jsr(xfer_read_byte);
    let err2 = a.bcs_fwd();
    a.emit(&[0xad, 0x30, 0x40, 0x29, 0x10]);
    let crc_bad = a.bne_fwd();
    a.emit(&[
        0xa5,
        zp::FDS_CTRL,
        0x29,
        0xaf,
        0x85,
        zp::FDS_CTRL,
        0x8d,
        0x25,
        0x40,
        0xa9,
        0x00,
        0x60,
    ]);
    a.patch_branch(err1);
    a.patch_branch(err2);
    a.patch_branch(crc_bad);
    a.emit(&[0xa9, 0x27, 0x60]);
}

/// Low-level `CheckDiskHeader` ($E445): starts motor, verifies Block 1 and 10-byte Disk ID at `($00)`.
fn emit_check_disk_header(a: &mut Asm, xfer_read_byte: u16, stop_motor: u16, disk_id_errors: u16) {
    a.emit(&[0xad, 0x32, 0x40, 0x29, 0x01]);
    let has = a.beq_fwd();
    a.emit(&[0xa9, 0x01, 0xaa, 0x60]);
    a.patch_branch(has);
    a.emit(&[
        0xa9,
        0x03,
        0x8d,
        0x23,
        0x40,
        0xa5,
        zp::FDS_CTRL,
        0x29,
        0x08,
        0x09,
        0x26,
        0x8d,
        0x25,
        0x40,
        0xa5,
        zp::FDS_CTRL,
        0x29,
        0x08,
        0x09,
        0x65,
        0x85,
        zp::FDS_CTRL,
        0x8d,
        0x25,
        0x40,
    ]);
    let wait_rdy = a.pc();
    a.emit(&[0xad, 0x32, 0x40, 0x29, 0x01]);
    let ej = a.bne_long();
    a.emit(&[0xad, 0x32, 0x40, 0x29, 0x02]);
    a.branch_back(0xd0, wait_rdy);

    a.jsr(xfer_read_byte);
    let e1 = a.bcs_long();
    a.emit(&[0xc9, 0x01]);
    let b1_ok = a.beq_fwd();
    let fail_22 = a.jmp_fwd();

    a.patch_branch(b1_ok);
    a.emit(&[0xa2, 14]);
    let s1 = a.pc();
    a.jsr(xfer_read_byte);
    let e2 = a.bcs_long();
    a.emit(&[0xca]);
    a.branch_back(0xd0, s1);

    a.emit(&[0xa0, 0x00]);
    let cmp_id = a.pc();
    a.jsr(xfer_read_byte);
    let e3 = a.bcs_long();
    a.emit(&[0x85, zp::TMP0, 0xb1, zp::PTR1_LO, 0xc9, 0xff]);
    let wild = a.beq_fwd();
    a.emit(&[0xc5, zp::TMP0]);
    let ok = a.beq_fwd();
    let fail_id = a.jmp_fwd();
    a.patch_branch(wild);
    a.patch_branch(ok);
    a.emit(&[0xc8, 0xc0, 10]);
    a.branch_back(0xd0, cmp_id);

    a.jsr(xfer_read_byte);
    let e4 = a.bcs_long();
    a.emit(&[0x85, zp::BOOT_ID, 0xa2, 30]);
    let s2 = a.pc();
    a.jsr(xfer_read_byte);
    let e5 = a.bcs_long();
    a.emit(&[0xca]);
    a.branch_back(0xd0, s2);

    // Block 1 CRC
    a.emit(&[0xa5, zp::FDS_CTRL, 0x09, 0x10, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40]);
    a.jsr(xfer_read_byte);
    let e6 = a.bcs_long();
    a.jsr(xfer_read_byte);
    let e7 = a.bcs_long();
    a.emit(&[0xad, 0x30, 0x40, 0x29, 0x10]);
    let e8 = a.bne_long();
    a.emit(&[
        0xa5,
        zp::FDS_CTRL,
        0x29,
        0xaf,
        0x85,
        zp::FDS_CTRL,
        0x8d,
        0x25,
        0x40,
        0xa9,
        0x00,
        0xaa,
        0x60,
    ]);

    a.patch_jmp(ej);
    a.jsr(stop_motor);
    a.emit(&[0xa9, 0x01, 0xaa, 0x60]);
    a.patch_jmp(fail_22);
    a.jsr(stop_motor);
    a.emit(&[0xa9, 0x22, 0xaa, 0x60]);
    a.patch_jmp(fail_id);
    let [elo, ehi] = disk_id_errors.to_le_bytes();
    a.emit(&[0xb9, elo, ehi, 0x48]); // LDA disk_id_errors,Y; PHA
    a.jsr(stop_motor);
    a.emit(&[0x68, 0xaa, 0x60]); // PLA; TAX; RTS
    for p in [e1, e2, e3, e4, e5, e6, e7, e8] {
        a.patch_jmp(p);
    }
    a.jsr(stop_motor);
    a.emit(&[0xa9, 0x27, 0xaa, 0x60]);
}

/// Low-level `GetNumFiles` ($E484): reads Block 2 (`$02`, file count) into `$06` and checks CRC.
fn emit_get_num_files(a: &mut Asm, xfer_read_byte: u16, check_crc: u16) {
    a.emit(&[0xa5, zp::FDS_CTRL, 0x09, 0x40, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40]);
    a.jsr(xfer_read_byte);
    let e1 = a.bcs_fwd();
    a.emit(&[0xc9, 0x02]);
    let bad = a.bne_fwd();
    a.jsr(xfer_read_byte);
    let e2 = a.bcs_fwd();
    a.emit(&[0x85, zp::FILE_COUNT]);
    a.jsr(check_crc);
    a.emit(&[0x60]);
    a.patch_branch(e1);
    a.patch_branch(e2);
    a.patch_branch(bad);
    a.emit(&[0xa9, 0x22, 0x60]);
}

/// Starts disk motor, verifies Block 1 Disk ID at `($00)`, stores boot ID in `$07`, reads Block 2
/// file count into `$06`, and leaves drive in gap mode ready for Block 3.
fn emit_start_and_verify(a: &mut Asm, xfer_read_byte: u16, stop_motor: u16, disk_id_errors: u16) {
    a.emit(&[0xad, 0x32, 0x40, 0x29, 0x01]);
    let has_disk = a.beq_fwd();
    a.emit(&[0xa9, 0x01, 0x60]);

    a.patch_branch(has_disk);
    a.emit(&[
        0xa9,
        0x03,
        0x8d,
        0x23,
        0x40,
        0xa5,
        zp::FDS_CTRL,
        0x29,
        0x08,
        0x09,
        0x26,
        0x8d,
        0x25,
        0x40,
        0xa5,
        zp::FDS_CTRL,
        0x29,
        0x08,
        0x09,
        0x65,
        0x85,
        zp::FDS_CTRL,
        0x8d,
        0x25,
        0x40,
    ]);

    let wait_rdy = a.pc();
    a.emit(&[0xad, 0x32, 0x40, 0x29, 0x01]);
    let ej = a.bne_long();
    a.emit(&[0xad, 0x32, 0x40, 0x29, 0x02]);
    a.branch_back(0xd0, wait_rdy);

    a.jsr(xfer_read_byte);
    let b1_err = a.bcs_long();
    a.emit(&[0xc9, 0x01]);
    let b1_ok = a.beq_fwd();
    let fail_21 = a.jmp_fwd();

    a.patch_branch(b1_ok);
    a.emit(&[0xa2, 14]);
    let skip_sig = a.pc();
    a.jsr(xfer_read_byte);
    let sig_err = a.bcs_long();
    a.emit(&[0xca]);
    a.branch_back(0xd0, skip_sig);

    a.emit(&[0xa0, 0x00]);
    let cmp_id = a.pc();
    a.jsr(xfer_read_byte);
    let id_err = a.bcs_long();
    a.emit(&[0x85, zp::TMP0, 0xb1, zp::PTR1_LO, 0xc9, 0xff]);
    let id_match = a.beq_fwd();
    a.emit(&[0xc5, zp::TMP0]);
    let id_ok = a.beq_fwd();
    let fail_id = a.jmp_fwd();

    a.patch_branch(id_match);
    a.patch_branch(id_ok);
    a.emit(&[0xc8, 0xc0, 10]);
    a.branch_back(0xd0, cmp_id);

    a.jsr(xfer_read_byte);
    let b1_tail_err = a.bcs_long();
    a.emit(&[0x85, zp::BOOT_ID]);

    a.emit(&[0xa2, 30]);
    let skip_b1 = a.pc();
    a.jsr(xfer_read_byte);
    let b1_end_err = a.bcs_long();
    a.emit(&[0xca]);
    a.branch_back(0xd0, skip_b1);

    a.emit(&[0xa5, zp::FDS_CTRL, 0x09, 0x10, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40]);
    a.jsr(xfer_read_byte);
    let c1_err1 = a.bcs_long();
    a.jsr(xfer_read_byte);
    let c1_err2 = a.bcs_long();
    a.emit(&[0xad, 0x30, 0x40, 0x29, 0x10]);
    let c1_bad = a.bne_long();
    a.emit(&[
        0xa5,
        zp::FDS_CTRL,
        0x29,
        0xaf,
        0x8d,
        0x25,
        0x40,
        0x09,
        0x40,
        0x85,
        zp::FDS_CTRL,
        0x8d,
        0x25,
        0x40,
    ]);

    a.jsr(xfer_read_byte);
    let b2_err1 = a.bcs_long();
    a.emit(&[0xc9, 0x02]);
    let b2_bad = a.bne_long();
    a.jsr(xfer_read_byte);
    let b2_err2 = a.bcs_long();
    a.emit(&[0x85, zp::FILE_COUNT]);

    a.emit(&[0xa5, zp::FDS_CTRL, 0x09, 0x10, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40]);
    a.jsr(xfer_read_byte);
    let c2_err1 = a.bcs_long();
    a.jsr(xfer_read_byte);
    let c2_err2 = a.bcs_long();
    a.emit(&[0xad, 0x30, 0x40, 0x29, 0x10]);
    let c2_bad = a.bne_long();
    a.emit(&[0xa5, zp::FDS_CTRL, 0x29, 0xaf, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40]);
    a.emit(&[0xa9, 0x00, 0x60]);

    a.patch_jmp(ej);
    a.jsr(stop_motor);
    a.emit(&[0xa9, 0x01, 0x60]);

    a.patch_jmp(fail_21);
    a.patch_jmp(b2_bad);
    a.jsr(stop_motor);
    a.emit(&[0xa9, 0x22, 0xaa, 0x60]);

    a.patch_jmp(fail_id);
    let [elo, ehi] = disk_id_errors.to_le_bytes();
    a.emit(&[0xb9, elo, ehi, 0x48]); // LDA disk_id_errors,Y; PHA (e.g. $07 = wrong side!)
    a.jsr(stop_motor);
    a.emit(&[0x68, 0xaa, 0x60]); // PLA; TAX; RTS

    for patch in [
        b1_err,
        sig_err,
        id_err,
        b1_tail_err,
        b1_end_err,
        c1_err1,
        c1_err2,
        c1_bad,
        b2_err1,
        b2_err2,
        c2_err1,
        c2_err2,
        c2_bad,
    ] {
        a.patch_jmp(patch);
    }
    a.jsr(stop_motor);
    a.emit(&[0xa9, 0x27, 0x60]);
}

/// Emits `LoadFiles` ($E1F8).
fn emit_load_files(
    a: &mut Asm,
    fetch_two_ptrs: u16,
    start_and_verify: u16,
    xfer_read_byte: u16,
    check_crc: u16,
    stop_motor: u16,
) {
    a.jsr(fetch_two_ptrs);
    a.emit(&[
        0xa5,
        zp::PPU_CTRL,
        0x48,
        0x29,
        0x7f,
        0x85,
        zp::PPU_CTRL,
        0x8d,
        0x00,
        0x20,
        0xa9,
        0x02,
        0x85,
        zp::RETRY_CNT,
    ]);

    let attempt = a.pc();
    a.emit(&[0xa9, 0x00, 0x85, zp::LOADED_CNT]);
    a.jsr(start_and_verify);
    let verify_ok = a.beq_fwd();
    let retry_jmp = a.jmp_fwd();

    a.patch_branch(verify_ok);
    a.emit(&[0xa5, zp::FILE_COUNT]);
    let has_files = a.bne_fwd();
    let done_ok = a.jmp_fwd();

    a.patch_branch(has_files);
    let file_loop = a.pc();
    a.emit(&[0xa5, zp::FDS_CTRL, 0x09, 0x40, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40]);
    a.jsr(xfer_read_byte);
    let b3_err = a.bcs_long();
    a.emit(&[0xc9, 0x03]);
    let b3_ok = a.beq_fwd();
    let b3_bad_jmp = a.jmp_fwd();

    a.patch_branch(b3_ok);
    a.jsr(xfer_read_byte);
    let h_err1 = a.bcs_long();
    a.jsr(xfer_read_byte);
    let h_err2 = a.bcs_long();
    a.emit(&[0x85, zp::TMP0]);
    a.emit(&[0xa2, 8]);
    let skip_name = a.pc();
    a.jsr(xfer_read_byte);
    let h_err3 = a.bcs_long();
    a.emit(&[0xca]);
    a.branch_back(0xd0, skip_name);
    a.jsr(xfer_read_byte);
    let h_err4 = a.bcs_long();
    a.emit(&[0x85, zp::DEST_LO]);
    a.jsr(xfer_read_byte);
    let h_err5 = a.bcs_long();
    a.emit(&[0x85, zp::DEST_HI]);
    a.jsr(xfer_read_byte);
    let h_err6 = a.bcs_long();
    a.emit(&[0x85, zp::SIZE_LO]);
    a.jsr(xfer_read_byte);
    let h_err7 = a.bcs_long();
    a.emit(&[0x85, zp::SIZE_HI]);
    a.jsr(xfer_read_byte);
    let h_err8 = a.bcs_long();
    a.emit(&[0x85, zp::FILE_TYPE]);

    a.jsr(check_crc);
    let c3_ok = a.beq_fwd();
    let c3_fail = a.jmp_fwd();

    a.patch_branch(c3_ok);
    a.emit(&[0xa9, 0x00, 0x85, zp::MATCHED, 0xa0, 0x00, 0xb1, zp::PTR2_LO, 0xc9, 0xff]);
    let list_mode = a.bne_fwd();
    a.emit(&[0xa5, zp::BOOT_ID, 0xc5, zp::TMP0]);
    let not_boot = a.bcc_fwd();
    a.emit(&[0xa9, 0x01, 0x85, zp::MATCHED]);
    let after_match_boot = a.jmp_fwd();

    a.patch_branch(list_mode);
    let scan_list = a.pc();
    a.emit(&[0xb1, zp::PTR2_LO, 0xc9, 0xff]);
    let list_end = a.beq_fwd();
    a.emit(&[0xc5, zp::TMP0]);
    let list_hit = a.beq_fwd();
    a.emit(&[0xc8, 0xc0, 20]);
    a.branch_back(0xd0, scan_list);
    let list_done_no = a.jmp_fwd();

    a.patch_branch(list_hit);
    a.emit(&[0xa9, 0x01, 0x85, zp::MATCHED]);

    a.patch_branch(not_boot);
    a.patch_branch(list_end);
    a.patch_jmp(after_match_boot);
    a.patch_jmp(list_done_no);

    a.emit(&[0xa5, zp::FDS_CTRL, 0x09, 0x40, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40]);
    a.jsr(xfer_read_byte);
    let b4_err = a.bcs_long();
    a.emit(&[0xc9, 0x04]);
    let b4_ok = a.beq_fwd();
    let b4_bad_jmp = a.jmp_fwd();

    a.patch_branch(b4_ok);
    a.emit(&[0xa5, zp::MATCHED]);
    let skip_ppu_setup = a.beq_fwd();
    a.emit(&[0xa5, zp::FILE_TYPE]);
    let is_prg_setup = a.beq_fwd();
    a.jsr(entry::DIS_PF_OBJ);
    a.emit(&[
        0xa5,
        zp::PPU_CTRL,
        0x29,
        0xfb,
        0x85,
        zp::PPU_CTRL,
        0x8d,
        0x00,
        0x20,
        0xad,
        0x02,
        0x20,
        0xa5,
        zp::DEST_HI,
        0x8d,
        0x06,
        0x20,
        0xa5,
        zp::DEST_LO,
        0x8d,
        0x06,
        0x20,
    ]);
    a.patch_branch(is_prg_setup);
    a.patch_branch(skip_ppu_setup);

    let byte_loop = a.pc();
    a.emit(&[0xa5, zp::SIZE_LO, 0x05, zp::SIZE_HI]);
    let bytes_done = a.beq_fwd();

    a.jsr(xfer_read_byte);
    let data_err = a.bcs_long();
    a.emit(&[0xaa, 0xa5, zp::MATCHED]);
    let skip_store = a.beq_fwd();
    a.emit(&[0xa5, zp::FILE_TYPE]);
    let store_prg = a.beq_fwd();
    a.emit(&[0x8e, 0x07, 0x20]);
    let stored_vram = a.jmp_fwd();

    a.patch_branch(store_prg);
    a.emit(&[0x8a, 0xa0, 0x00, 0x91, zp::DEST_LO, 0xe6, zp::DEST_LO]);
    let no_hi_inc = a.bne_fwd();
    a.emit(&[0xe6, zp::DEST_HI]);
    a.patch_branch(no_hi_inc);

    a.patch_jmp(stored_vram);
    a.patch_branch(skip_store);

    a.emit(&[0xa5, zp::SIZE_LO]);
    let dec_lo_only = a.bne_fwd();
    a.emit(&[0xc6, zp::SIZE_HI]);
    a.patch_branch(dec_lo_only);
    a.emit(&[0xc6, zp::SIZE_LO]);
    a.jmp(byte_loop);

    a.patch_branch(bytes_done);
    a.jsr(check_crc);
    let c4_ok = a.beq_fwd();
    let c4_fail = a.jmp_fwd();

    a.patch_branch(c4_ok);
    a.emit(&[0xa5, zp::MATCHED]);
    let not_inc_loaded = a.beq_fwd();
    a.emit(&[0xe6, zp::LOADED_CNT]);
    a.patch_branch(not_inc_loaded);

    a.emit(&[0xc6, zp::FILE_COUNT]);
    let next_file_done = a.beq_fwd();
    a.jmp(file_loop);

    a.patch_branch(next_file_done);
    a.patch_jmp(done_ok);
    a.jsr(stop_motor);
    a.emit(&[
        0x68,
        0x85,
        zp::PPU_CTRL,
        0x8d,
        0x00,
        0x20,
        0xa4,
        zp::LOADED_CNT,
        0xa2,
        0x00,
        0xa9,
        0x00,
        0x58, // CLI
        0x60,
    ]);

    for p in
        [b3_err, h_err1, h_err2, h_err3, h_err4, h_err5, h_err6, h_err7, h_err8, b4_err, data_err]
    {
        a.patch_jmp(p);
    }
    a.patch_jmp(b3_bad_jmp);
    a.patch_jmp(b4_bad_jmp);
    a.emit(&[0xa9, 0x27]);
    a.patch_jmp(c3_fail);
    a.patch_jmp(c4_fail);
    a.patch_jmp(retry_jmp);
    a.emit(&[0x48]);
    a.jsr(stop_motor);
    a.emit(&[0xc6, zp::RETRY_CNT]);
    let give_up = a.beq_fwd();
    a.emit(&[0x68]);
    a.jmp(attempt);

    a.patch_branch(give_up);
    a.emit(&[
        0x68,
        0xaa, // X = error code
        0x68,
        0x85,
        zp::PPU_CTRL,
        0x8d,
        0x00,
        0x20,
        0xa4,
        zp::LOADED_CNT,
        0x8a, // A = error code (matches X, sets Z)
        0x58, // CLI
        0x60,
    ]);
}

/// Emits `WriteFile` ($E239) / `AppendFile` ($E237, `A = $FF`).
fn emit_write_file(
    a: &mut Asm,
    fetch_two_ptrs: u16,
    start_and_verify: u16,
    xfer_read_byte: u16,
    xfer_write_byte: u16,
    check_crc: u16,
    stop_motor: u16,
) {
    a.jsr(fetch_two_ptrs);
    a.emit(&[
        0x85,
        zp::LOADED_CNT,
        0xa5,
        zp::PPU_CTRL,
        0x48,
        0x29,
        0x7f,
        0x85,
        zp::PPU_CTRL,
        0x8d,
        0x00,
        0x20,
    ]);

    a.jsr(start_and_verify);
    let ok1 = a.beq_fwd();
    let fail_early = a.jmp_fwd();

    a.patch_branch(ok1);
    a.emit(&[0xad, 0x32, 0x40, 0x29, 0x04]);
    let writable = a.beq_fwd();
    a.jsr(stop_motor);
    a.emit(&[0xa9, 0x03]);
    let fail_wp = a.jmp_fwd();

    a.patch_branch(writable);
    a.emit(&[0xa5, zp::LOADED_CNT, 0xc9, 0xff]);
    let not_append = a.bne_fwd();
    a.emit(&[0xa5, zp::FILE_COUNT, 0x85, zp::LOADED_CNT]);
    a.patch_branch(not_append);

    a.emit(&[0xa5, zp::LOADED_CNT, 0x85, zp::RETRY_CNT]);
    let skip_loop = a.pc();
    a.emit(&[0xa5, zp::RETRY_CNT]);
    let done_skip = a.beq_fwd();

    a.emit(&[0xa5, zp::FDS_CTRL, 0x09, 0x40, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40, 0xa2, 13]);
    let sk3 = a.pc();
    a.jsr(xfer_read_byte);
    let sk_e1 = a.bcs_long();
    a.emit(&[0xca]);
    a.branch_back(0xd0, sk3);
    a.jsr(xfer_read_byte);
    let sk_e2 = a.bcs_long();
    a.emit(&[0x85, zp::SIZE_LO]);
    a.jsr(xfer_read_byte);
    let sk_e3 = a.bcs_long();
    a.emit(&[0x85, zp::SIZE_HI]);
    a.jsr(xfer_read_byte);
    let sk_e4 = a.bcs_long();
    a.jsr(check_crc);
    let sk_c3_ok = a.beq_fwd();
    let sk_fail1 = a.jmp_fwd();

    a.patch_branch(sk_c3_ok);
    a.emit(&[0xa5, zp::FDS_CTRL, 0x09, 0x40, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40]);
    a.jsr(xfer_read_byte);
    let sk_e5 = a.bcs_long();
    let sk4 = a.pc();
    a.emit(&[0xa5, zp::SIZE_LO, 0x05, zp::SIZE_HI]);
    let sk4_done = a.beq_fwd();
    a.jsr(xfer_read_byte);
    let sk_e6 = a.bcs_long();
    a.emit(&[0xa5, zp::SIZE_LO]);
    let sk4_lo = a.bne_fwd();
    a.emit(&[0xc6, zp::SIZE_HI]);
    a.patch_branch(sk4_lo);
    a.emit(&[0xc6, zp::SIZE_LO]);
    a.jmp(sk4);

    a.patch_branch(sk4_done);
    a.jsr(check_crc);
    let sk_c4_ok = a.beq_fwd();
    let sk_fail2 = a.jmp_fwd();
    a.patch_branch(sk_c4_ok);
    a.emit(&[0xc6, zp::RETRY_CNT]);
    a.jmp(skip_loop);

    a.patch_branch(done_skip);
    a.emit(&[
        0xa5,
        zp::FDS_CTRL,
        0x29,
        0x08,
        0x09,
        0x21,
        0x85,
        zp::FDS_CTRL,
        0x8d,
        0x25,
        0x40,
        0xa0,
        0x02,
    ]);
    a.jsr(entry::DELAY_MS);
    a.emit(&[0xa5, zp::FDS_CTRL, 0x09, 0x40, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40, 0xa9, 0x80]);
    a.jsr(xfer_write_byte);
    a.emit(&[0xa9, 0x03]);
    a.jsr(xfer_write_byte);
    a.emit(&[0xa5, zp::LOADED_CNT]);
    a.jsr(xfer_write_byte);
    a.emit(&[0xa0, 0x00]);
    let w3_lp = a.pc();
    a.emit(&[0xb1, zp::PTR2_LO]);
    a.jsr(xfer_write_byte);
    a.emit(&[0xc8, 0xc0, 14]);
    a.branch_back(0xd0, w3_lp);
    a.emit(&[0xa5, zp::FDS_CTRL, 0x09, 0x10, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40, 0xa9, 0x00]);
    a.jsr(xfer_write_byte);

    a.emit(&[0xa5, zp::FDS_CTRL, 0x29, 0xaf, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40, 0xa0, 0x04]);
    a.jsr(entry::DELAY_MS);

    a.emit(&[
        0xa0,
        11,
        0xb1,
        zp::PTR2_LO,
        0x85,
        zp::SIZE_LO,
        0xc8,
        0xb1,
        zp::PTR2_LO,
        0x85,
        zp::SIZE_HI,
        0xa0,
        14,
        0xb1,
        zp::PTR2_LO,
        0x85,
        zp::DEST_LO,
        0xc8,
        0xb1,
        zp::PTR2_LO,
        0x85,
        zp::DEST_HI,
        0xc8,
        0xb1,
        zp::PTR2_LO,
        0x85,
        zp::FILE_TYPE,
    ]);
    a.emit(&[0xa5, zp::FILE_TYPE]);
    let src_prg = a.beq_fwd();
    a.jsr(entry::DIS_PF_OBJ);
    a.emit(&[
        0xad,
        0x02,
        0x20,
        0xa5,
        zp::DEST_HI,
        0x8d,
        0x06,
        0x20,
        0xa5,
        zp::DEST_LO,
        0x8d,
        0x06,
        0x20,
        0xad,
        0x07,
        0x20,
    ]);
    a.patch_branch(src_prg);

    a.emit(&[0xa5, zp::FDS_CTRL, 0x09, 0x40, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40, 0xa9, 0x80]);
    a.jsr(xfer_write_byte);
    a.emit(&[0xa9, 0x04]);
    a.jsr(xfer_write_byte);

    let w4_lp = a.pc();
    a.emit(&[0xa5, zp::SIZE_LO, 0x05, zp::SIZE_HI]);
    let w4_done = a.beq_fwd();
    a.emit(&[0xa5, zp::FILE_TYPE]);
    let w4_prg = a.beq_fwd();
    a.emit(&[0xad, 0x07, 0x20]);
    let w4_have = a.jmp_fwd();
    a.patch_branch(w4_prg);
    a.emit(&[0xa0, 0x00, 0xb1, zp::DEST_LO, 0xe6, zp::DEST_LO]);
    let w4_nohi = a.bne_fwd();
    a.emit(&[0xe6, zp::DEST_HI]);
    a.patch_branch(w4_nohi);
    a.patch_jmp(w4_have);
    a.jsr(xfer_write_byte);
    a.emit(&[0xa5, zp::SIZE_LO]);
    let w4_dlo = a.bne_fwd();
    a.emit(&[0xc6, zp::SIZE_HI]);
    a.patch_branch(w4_dlo);
    a.emit(&[0xc6, zp::SIZE_LO]);
    a.jmp(w4_lp);

    a.patch_branch(w4_done);
    a.emit(&[0xa5, zp::FDS_CTRL, 0x09, 0x10, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40, 0xa9, 0x00]);
    a.jsr(xfer_write_byte);
    a.emit(&[0xa5, zp::FDS_CTRL, 0x29, 0xaf, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40, 0xa0, 0x04]);
    a.jsr(entry::DELAY_MS);
    a.jsr(stop_motor);

    a.emit(&[
        0xa5,
        zp::LOADED_CNT,
        0x18,
        0x69,
        0x01,
        0x85,
        zp::FILE_COUNT,
        0xa5,
        zp::FDS_CTRL,
        0x29,
        0x08,
        0x09,
        0x65,
        0x85,
        zp::FDS_CTRL,
        0x8d,
        0x25,
        0x40,
    ]);
    let wrdy2 = a.pc();
    a.emit(&[0xad, 0x32, 0x40, 0x29, 0x02]);
    a.branch_back(0xd0, wrdy2);
    a.emit(&[0xa2, 58]);
    let sk_b1 = a.pc();
    a.jsr(xfer_read_byte);
    a.emit(&[0xca]);
    a.branch_back(0xd0, sk_b1);
    a.emit(&[
        0xa5,
        zp::FDS_CTRL,
        0x29,
        0x08,
        0x09,
        0x21,
        0x85,
        zp::FDS_CTRL,
        0x8d,
        0x25,
        0x40,
        0xa0,
        0x02,
    ]);
    a.jsr(entry::DELAY_MS);
    a.emit(&[0xa5, zp::FDS_CTRL, 0x09, 0x40, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40, 0xa9, 0x80]);
    a.jsr(xfer_write_byte);
    a.emit(&[0xa9, 0x02]);
    a.jsr(xfer_write_byte);
    a.emit(&[0xa5, zp::FILE_COUNT]);
    a.jsr(xfer_write_byte);
    a.emit(&[0xa5, zp::FDS_CTRL, 0x09, 0x10, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40, 0xa9, 0x00]);
    a.jsr(xfer_write_byte);
    a.emit(&[0xa5, zp::FDS_CTRL, 0x29, 0xaf, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40, 0xa0, 0x02]);
    a.jsr(entry::DELAY_MS);
    a.jsr(stop_motor);

    a.emit(&[0x68, 0x85, zp::PPU_CTRL, 0x8d, 0x00, 0x20, 0xa9, 0x00, 0x60]);

    for p in [sk_e1, sk_e2, sk_e3, sk_e4, sk_e5, sk_e6] {
        a.patch_jmp(p);
    }
    a.patch_jmp(sk_fail1);
    a.patch_jmp(sk_fail2);
    a.jsr(stop_motor);
    a.emit(&[0xa9, 0x27]);
    a.patch_jmp(fail_early);
    a.patch_jmp(fail_wp);
    a.emit(&[0xaa, 0x68, 0x85, zp::PPU_CTRL, 0x8d, 0x00, 0x20, 0x8a, 0x60]);
}

/// Emits `CheckFileCount` (`mode=0`), `AdjustFileCount` (`mode=1`), or `SetFileCount` (`mode=2`).
fn emit_file_count_op(
    a: &mut Asm,
    fetch_one_ptr: u16,
    start_and_verify: u16,
    stop_motor: u16,
    mode: u8,
) {
    a.jsr(fetch_one_ptr);
    a.emit(&[0x85, zp::TMP0]);
    a.jsr(start_and_verify);
    let ok = a.beq_fwd();
    a.emit(&[0x60]);
    a.patch_branch(ok);
    a.jsr(stop_motor);
    if mode == 0 || mode == 1 {
        a.emit(&[0xa5, zp::FILE_COUNT, 0xc5, zp::TMP0]);
        let enough = a.bcs_fwd();
        a.emit(&[0xa9, 0x31, 0x60]);
        a.patch_branch(enough);
    }
    a.emit(&[0xa9, 0x00, 0x60]);
}

/// Emits `GetDiskInfo` ($E32A).
fn emit_get_disk_info(
    a: &mut Asm,
    fetch_one_ptr: u16,
    xfer_read_byte: u16,
    check_crc: u16,
    stop_motor: u16,
) {
    a.jsr(fetch_one_ptr);
    a.emit(&[0xad, 0x32, 0x40, 0x29, 0x01]);
    let has = a.beq_fwd();
    a.emit(&[0xa9, 0x01, 0x60]);
    a.patch_branch(has);

    a.emit(&[
        0xa9,
        0x03,
        0x8d,
        0x23,
        0x40,
        0xa5,
        zp::FDS_CTRL,
        0x29,
        0x08,
        0x09,
        0x65,
        0x85,
        zp::FDS_CTRL,
        0x8d,
        0x25,
        0x40,
    ]);
    let rdy = a.pc();
    a.emit(&[0xad, 0x32, 0x40, 0x29, 0x02]);
    a.branch_back(0xd0, rdy);

    a.emit(&[0xa2, 15]);
    let s1 = a.pc();
    a.jsr(xfer_read_byte);
    a.emit(&[0xca]);
    a.branch_back(0xd0, s1);

    a.emit(&[0xa0, 0x00]);
    let c_id = a.pc();
    a.jsr(xfer_read_byte);
    a.emit(&[0x91, zp::PTR1_LO, 0xc8, 0xc0, 10]);
    a.branch_back(0xd0, c_id);

    a.emit(&[0xa2, 31]);
    let s2 = a.pc();
    a.jsr(xfer_read_byte);
    a.emit(&[0xca]);
    a.branch_back(0xd0, s2);
    a.jsr(check_crc);

    a.emit(&[0xa5, zp::FDS_CTRL, 0x09, 0x40, 0x85, zp::FDS_CTRL, 0x8d, 0x25, 0x40]);
    a.jsr(xfer_read_byte);
    a.jsr(xfer_read_byte);
    a.emit(&[0x85, zp::FILE_COUNT, 0xa0, 10, 0x91, zp::PTR1_LO]);
    a.jsr(check_crc);
    a.jsr(stop_motor);
    a.emit(&[0xa9, 0x00, 0x60]);
}

/// Emits `VRAMStructWrite` ($E7BB): transfers structured VRAM packets from inline pointer,
/// leaving `$04` untouched (`$05/$06` holds caller's return pointer from `FetchDirectPtr`),
/// returning with `A = $FF` (terminator byte) and `+1` VRAM increment restored.
fn emit_vram_struct_write(a: &mut Asm, fetch_one_ptr: u16) {
    a.jsr(fetch_one_ptr);
    a.emit(&[0xad, 0x02, 0x20]); // LDA $2002 (reset latch without clobbering V)

    let next_pkt = a.pc();
    a.emit(&[0xa0, 0x00, 0xb1, zp::PTR1_LO]); // High VRAM byte
    let done = a.bmi_fwd(); // Bit 7 set ($80..$FF) = end of list (leaves A = terminator, e.g. $FF)
    a.emit(&[0xc9, 0x4c]);
    let not_sub = a.bne_fwd();
    // Nested sub-structure call ($4C lo hi): jump to sub-structure.
    a.emit(&[
        0xc8,
        0xb1,
        zp::PTR1_LO,
        0xaa, // X = new lo
        0xc8,
        0xb1,
        zp::PTR1_LO, // A = new hi
        0x86,
        zp::PTR1_LO,
        0x85,
        zp::PTR1_HI,
    ]);
    a.jmp(next_pkt);

    a.patch_branch(not_sub);
    a.emit(&[
        0x8d,
        0x06,
        0x20, // STA $2006 (high)
        0xc8,
        0xb1,
        zp::PTR1_LO,
        0x8d,
        0x06,
        0x20, // STA $2006 (low)
        0xc8,
        0xb1,
        zp::PTR1_LO, // flags + length -> push on stack (don't clobber $04!)
        0x48,
    ]);
    // Set PPUCTRL bit 2 (+32 increment) from flags bit 7.
    a.emit(&[0xaa, 0xa5, zp::PPU_CTRL, 0x29, 0xfb, 0x8a]); // X = flags; A = flags
    let inc_1 = a.bpl_fwd();
    a.emit(&[0xa5, zp::PPU_CTRL, 0x09, 0x04]);
    let store_ctrl = a.jmp_fwd();
    a.patch_branch(inc_1);
    a.emit(&[0xa5, zp::PPU_CTRL, 0x29, 0xfb]);
    a.patch_jmp(store_ctrl);
    a.emit(&[0x85, zp::PPU_CTRL, 0x8d, 0x00, 0x20]);

    // Extract length from X (bits 5..0; 0 means 64).
    a.emit(&[0x8a, 0x29, 0x3f]);
    let len_nz = a.bne_fwd();
    a.emit(&[0xa9, 64]);
    a.patch_branch(len_nz);
    a.emit(&[0xaa]); // X = count

    // Advance PTR1 by 3 (past hi, lo, flags_len).
    a.emit(&[0x18, 0xa5, zp::PTR1_LO, 0x69, 0x03, 0x85, zp::PTR1_LO]);
    let no_c1 = a.bcc_fwd();
    a.emit(&[0xe6, zp::PTR1_HI]);
    a.patch_branch(no_c1);

    // Pop flags byte and check fill bit (bit 6).
    a.emit(&[0x68, 0x29, 0x40]);
    let copy_mode = a.beq_fwd();
    // Fill mode: read 1 byte, write X times, advance PTR1 by 1.
    a.emit(&[0xa0, 0x00, 0xb1, zp::PTR1_LO]);
    let fill_lp = a.pc();
    a.emit(&[0x8d, 0x07, 0x20, 0xca]);
    a.branch_back(0xd0, fill_lp);
    a.emit(&[0xe6, zp::PTR1_LO]);
    let no_c2 = a.bne_fwd();
    a.emit(&[0xe6, zp::PTR1_HI]);
    a.patch_branch(no_c2);
    a.jmp(next_pkt);

    // Copy mode: write X bytes from ($00),Y, advance PTR1 by Y.
    a.patch_branch(copy_mode);
    a.emit(&[0xa0, 0x00]);
    let copy_lp = a.pc();
    a.emit(&[0xb1, zp::PTR1_LO, 0x8d, 0x07, 0x20, 0xc8, 0xca]);
    a.branch_back(0xd0, copy_lp);
    a.emit(&[0x98, 0x18, 0x65, zp::PTR1_LO, 0x85, zp::PTR1_LO]);
    let no_c3 = a.bcc_fwd();
    a.emit(&[0xe6, zp::PTR1_HI]);
    a.patch_branch(no_c3);
    a.jmp(next_pkt);

    a.patch_branch(done);
    a.emit(&[
        0x48, // Save terminator A ($FF)
        0xa5,
        zp::PPU_CTRL,
        0x29,
        0xfb,
        0x85,
        zp::PPU_CTRL,
        0x8d,
        0x00,
        0x20,
        0x68, // Restore A ($FF, N=1)
        0x60,
    ]);
}

/// Emits `WriteVRAMBuffer` ($E86A): flushes `$0302..` packets (terminated by `$FF` or `$00`) to
/// VRAM, sets `$0301 = 0`, `$0302 = $FF`, `A = 0`, `X = 0` (matching boundary observations).
fn emit_write_vram_buffer(a: &mut Asm) {
    a.emit(&[0xad, 0x02, 0x20, 0xa2, 0x00]); // LDA $2002; LDX #0
    let lp = a.pc();
    a.emit(&[0xbd, 0x02, 0x03]); // hi
    let done = a.beq_fwd();
    let done_neg = a.bmi_fwd();
    a.emit(&[0x8d, 0x06, 0x20, 0xe8, 0xbd, 0x02, 0x03, 0x8d, 0x06, 0x20, 0xe8]); // $2006 hi/lo
    a.emit(&[0xbd, 0x02, 0x03, 0x48, 0xe8]); // push flags_len
    // Set PPUCTRL +32 from bit 7.
    let inc1 = a.bpl_fwd();
    a.emit(&[0xa5, zp::PPU_CTRL, 0x09, 0x04]);
    let sctrl = a.jmp_fwd();
    a.patch_branch(inc1);
    a.emit(&[0xa5, zp::PPU_CTRL, 0x29, 0xfb]);
    a.patch_jmp(sctrl);
    a.emit(&[0x85, zp::PPU_CTRL, 0x8d, 0x00, 0x20]);

    // Pop flags_len into A -> Y = len, check bit 6 for fill.
    a.emit(&[0x68, 0x48, 0x29, 0x3f]);
    let nz = a.bne_fwd();
    a.emit(&[0xa9, 64]);
    a.patch_branch(nz);
    a.emit(&[0xa8, 0x68, 0x29, 0x40]); // Y = count; test fill bit
    let copy = a.beq_fwd();
    // Fill
    a.emit(&[0xbd, 0x02, 0x03, 0xe8]);
    let fl = a.pc();
    a.emit(&[0x8d, 0x07, 0x20, 0x88]);
    a.branch_back(0xd0, fl);
    a.jmp(lp);
    // Copy
    a.patch_branch(copy);
    let cl = a.pc();
    a.emit(&[0xbd, 0x02, 0x03, 0x8d, 0x07, 0x20, 0xe8, 0x88]);
    a.branch_back(0xd0, cl);
    a.jmp(lp);

    a.patch_branch(done);
    a.patch_branch(done_neg);
    a.emit(&[
        0xa5,
        zp::PPU_CTRL,
        0x29,
        0xfb,
        0x85,
        zp::PPU_CTRL,
        0x8d,
        0x00,
        0x20,
        0xa9,
        0xff,
        0x8d,
        0x02,
        0x03, // $0302 = $FF terminator
        0xa2,
        0x00,
        0xa9,
        0x00,
        0x8d,
        0x01,
        0x03, // $0301 = 0
        0x60,
    ]);
}

/// Emits `ReadVRAMBuffer` ($E8B3): reads `Y` entries of `(hi, lo, value)` starting at `$0300 + X`.
fn emit_read_vram_buffer(a: &mut Asm) {
    a.emit(&[0x98]);
    let non_zero = a.bne_fwd();
    a.emit(&[0x60]);
    a.patch_branch(non_zero);
    a.emit(&[0xad, 0x02, 0x20]);
    let lp = a.pc();
    a.emit(&[
        0xbd, 0x00, 0x03, 0x8d, 0x06, 0x20, 0xbd, 0x01, 0x03, 0x8d, 0x06, 0x20, 0xad, 0x07, 0x20,
        0xad, 0x07, 0x20, 0x9d, 0x02, 0x03, 0xe8, 0xe8, 0xe8, 0x88,
    ]);
    a.branch_back(0xd0, lp);
    a.emit(&[0x60]);
}

/// Emits `$E8DB`: appends a string of length `A` from `($00/$01)` to `$0302` at VRAM address
/// `($03=hi, $02=lo)`, terminates with `$FF`, updates `$0301`, returns `A = $FF`.
fn emit_prepare_vram_string_buf(a: &mut Asm) {
    a.emit(&[
        0x85,
        zp::TMP0, // len
        0xae,
        0x01,
        0x03, // LDX $0301 (current buffer end)
        0xa5,
        zp::PTR2_HI, // VRAM hi ($03)
        0x9d,
        0x02,
        0x03,
        0xe8,
        0xa5,
        zp::PTR2_LO, // VRAM lo ($02)
        0x9d,
        0x02,
        0x03,
        0xe8,
        0xa5,
        zp::TMP0, // length
        0x9d,
        0x02,
        0x03,
        0xe8,
        0xa0,
        0x00,
    ]);
    let lp = a.pc();
    a.emit(&[0xc4, zp::TMP0]);
    let done = a.beq_fwd();
    a.emit(&[0xb1, zp::PTR1_LO, 0x9d, 0x02, 0x03, 0xe8, 0xc8]);
    a.jmp(lp);
    a.patch_branch(done);
    a.emit(&[0x8e, 0x01, 0x03, 0xa9, 0xff, 0x9d, 0x02, 0x03, 0x60]);
}

/// Emits `PrepareVRAMString` ($E8D2): fetches inline direct pointer into `$00/$01` (preserving
/// `$05/$06`), stores `A` (VRAM hi) -> `$03`, `X` (VRAM lo) -> `$02`, appends `Y` bytes to
/// `$0302`, advances `$02/$03` by `+$20`, and returns `Y = len - 1`, `C = 0`, `A = $FF`.
fn emit_prepare_vram_string(a: &mut Asm, fetch_one_ptr: u16, append_buf: u16) {
    a.emit(&[0x85, zp::PTR2_HI, 0x86, zp::PTR2_LO, 0x84, zp::TMP0]);
    a.jsr(fetch_one_ptr);
    a.emit(&[0xa5, zp::TMP0]); // A = len
    a.jsr(append_buf);
    // Advance ($03:$02) by +32 ($20), matching Kick Challenger and Relics.
    a.emit(&[0x18, 0xa5, zp::PTR2_LO, 0x69, 0x20, 0x85, zp::PTR2_LO]);
    let nc = a.bcc_fwd();
    a.emit(&[0xe6, zp::PTR2_HI]);
    a.patch_branch(nc);
    a.emit(&[0xa4, zp::TMP0, 0x88, 0x18, 0xa9, 0xff, 0x60]); // LDY len; DEY; CLC; LDA #$FF; RTS
}

/// Emits `PrepareVRAMStrings` ($E8E1): fetches inline direct pointer into `$00/$01` (keeping
/// `$00/$01` unchanged). Byte 0 at `($00)` is packed `(height << 4) | width`, followed at offset
/// `1..=(height * width)` by tile bytes written as `height` rows advancing `$02/$03` by `+32`
/// per row. Uses `$04 = width`, `$05 = remaining rows` (-> 0), `$06 = remaining cols` (-> 0),
/// matching Family Composer and Nazoler Land. Ends with `Y = height * width`, `C = 0`, `A = $FF`.
fn emit_prepare_vram_strings(a: &mut Asm, fetch_one_ptr: u16) {
    a.emit(&[0x85, zp::PTR2_HI, 0x86, zp::PTR2_LO]); // $03 = hi, $02 = lo
    a.jsr(fetch_one_ptr);
    a.emit(&[
        0xa0,
        0x00,
        0xb1,
        zp::PTR1_LO, // packed byte: high nibble = height, low nibble = width
        0x48,
        0x29,
        0x0f,
        0x85,
        0x04, // $04 = width
        0x68,
        0x4a,
        0x4a,
        0x4a,
        0x4a,
        0x85,
        0x05, // $05 = remaining rows (counts down to 0)
        0xae,
        0x01,
        0x03, // LDX $0301 (current buffer end)
        0xa0,
        0x01, // Y = 1 (first tile byte)
    ]);

    let row_lp = a.pc();
    a.emit(&[0xa5, 0x05]);
    let all_done = a.beq_fwd();
    a.emit(&[
        0xc6,
        0x05, // remaining rows--
        // Write 3-byte header: VRAM hi ($03), VRAM lo ($02), width ($04).
        0xa5,
        zp::PTR2_HI,
        0x9d,
        0x02,
        0x03,
        0xe8,
        0xa5,
        zp::PTR2_LO,
        0x9d,
        0x02,
        0x03,
        0xe8,
        0xa5,
        0x04,
        0x9d,
        0x02,
        0x03,
        0xe8,
        0x85,
        0x06, // $06 = remaining cols (counts down to 0)
    ]);
    let col_lp = a.pc();
    a.emit(&[0xa5, 0x06]);
    let col_done = a.beq_fwd();
    a.emit(&[0xc6, 0x06, 0xb1, zp::PTR1_LO, 0x9d, 0x02, 0x03, 0xe8, 0xc8]);
    a.jmp(col_lp);

    a.patch_branch(col_done);
    // Advance VRAM address ($03:$02) by +32 ($20) for next row.
    a.emit(&[0x18, 0xa5, zp::PTR2_LO, 0x69, 0x20, 0x85, zp::PTR2_LO]);
    let nc = a.bcc_fwd();
    a.emit(&[0xe6, zp::PTR2_HI]);
    a.patch_branch(nc);
    a.jmp(row_lp);

    a.patch_branch(all_done);
    a.emit(&[
        0x8e, 0x01, 0x03, // STX $0301
        0xa9, 0xff, 0x9d, 0x02, 0x03, // Write $FF terminator
        0x88, // DEY (Y = height * width)
        0x18, // CLC
        0xa9, 0xff, // A = $FF (N=1, Z=0, C=0)
        0x60,
    ]);
}

/// Emits `GetVRAMBufferByte` ($E94F).
fn emit_get_vram_byte(a: &mut Asm) {
    a.emit(&[0xbd, 0x00, 0x03, 0xc5, zp::PTR1_HI]);
    let miss1 = a.bne_fwd();
    a.emit(&[0xbd, 0x01, 0x03, 0xc5, zp::PTR1_LO]);
    let miss2 = a.bne_fwd();
    a.emit(&[0xbd, 0x02, 0x03, 0x18, 0x60]);
    a.patch_branch(miss1);
    a.patch_branch(miss2);
    a.emit(&[0x38, 0x60]);
}

/// Emits `Pixel2NamConv` ($E97D).
fn emit_pixel_to_nam(a: &mut Asm) {
    a.emit(&[
        0xa5,
        zp::PTR2_LO,
        0x4a,
        0x4a,
        0x4a,
        0x4a,
        0x4a,
        0x4a,
        0x09,
        0x20,
        0x85,
        zp::PTR1_LO,
        0xa5,
        zp::PTR2_LO,
        0x29,
        0x38,
        0x0a,
        0x0a,
        0x85,
        zp::PTR1_HI,
        0xa5,
        zp::PTR2_HI,
        0x4a,
        0x4a,
        0x4a,
        0x05,
        zp::PTR1_HI,
        0x85,
        zp::PTR1_HI,
        0x60,
    ]);
}

/// Emits `Nam2PixelConv` ($E997).
fn emit_nam_to_pixel(a: &mut Asm) {
    a.emit(&[
        0xa5,
        zp::PTR1_HI,
        0x29,
        0x1f,
        0x0a,
        0x0a,
        0x0a,
        0x85,
        zp::PTR2_HI,
        0xa5,
        zp::PTR1_HI,
        0x4a,
        0x4a,
        0x29,
        0x38,
        0x85,
        zp::PTR2_LO,
        0xa5,
        zp::PTR1_LO,
        0x29,
        0x03,
        0x0a,
        0x0a,
        0x0a,
        0x0a,
        0x0a,
        0x0a,
        0x05,
        zp::PTR2_LO,
        0x85,
        zp::PTR2_LO,
        0x60,
    ]);
}

/// Emits `Random` ($E9B1): shifts `Y` bytes starting at `$00 + X`, using `$00` as scratch byte
/// (matching boundary observations on Zelda and Apple Town Monogatari).
fn emit_random(a: &mut Asm) {
    a.emit(&[
        0xb5, 0x00, // LDA $00,X
        0x29, 0x02, // AND #$02
        0x85, 0x00, // STA $00 (scratch)
        0xb5, 0x01, // LDA $01,X
        0x29, 0x02, // AND #$02
        0x45, 0x00, // EOR $00
        0x85, 0x00, // STA $00
        0x18, // CLC
    ]);
    let zero = a.beq_fwd();
    a.emit(&[0x38]); // SEC
    a.patch_branch(zero);
    let lp = a.pc();
    a.emit(&[0x76, 0x00, 0xe8, 0x88]); // ROR $00,X; INX; DEY
    a.branch_back(0xd0, lp);
    a.emit(&[0x60]);
}

/// Emits `CounterLogic` ($E9D3):
/// - `$00+X` is a 10-frame prescaler (reloaded to `$09` when 0).
/// - `$00+X+1 ..= $00+A` decrement every call if non-zero.
/// - `$00+A+1 ..= $00+Y` decrement only when `$00+X` was 0.
///
/// Stores `X` in `$00` and preserves `X` (confirmed on Zelda and Bubble Bobble).
fn emit_counter_logic(a: &mut Asm) {
    a.emit(&[
        0x86, 0x00, // STX $00 (prescaler index)
        0x48, // Save split index A on stack
        0xb5, 0x00, // LDA $00,X (check prescaler)
    ]);
    let skip_reload = a.bne_fwd();
    // Prescaler reached 0: reload to 9 and decrement ALL counters from Y down to X+1.
    a.emit(&[0xa9, 0x09, 0x95, 0x00, 0x68]); // LDA #9; STA $00,X; discard split A
    let dec_all = a.jmp_fwd();

    // Prescaler > 0: decrement prescaler, then only decrement fast counters from A down to X+1.
    a.patch_branch(skip_reload);
    a.emit(&[0xd6, 0x00, 0x68, 0xa8]); // DEC $00,X; PLA -> TAY (start from split index A)

    a.patch_jmp(dec_all);
    // Loop Y down while Y > $00 (X).
    let lp = a.pc();
    a.emit(&[0xc4, 0x00]); // CPY $00
    let done = a.beq_fwd();
    let done_lt = a.bcc_fwd();
    a.emit(&[0xb9, 0x00, 0x00]); // LDA $0000,Y
    let is_zero = a.beq_fwd();
    a.emit(&[0x38, 0xe9, 0x01, 0x99, 0x00, 0x00]); // SEC; SBC #1; STA $0000,Y
    a.patch_branch(is_zero);
    a.emit(&[0x88]); // DEY
    a.jmp(lp);

    a.patch_branch(done);
    a.patch_branch(done_lt);
    a.emit(&[0x60]);
}

/// Emits `ReadPads` ($E9EB): reads hardwired pads into `$F5/$F6` and expansion into `$F1/$F2`,
/// without clobbering `$04/$05`.
fn emit_read_pads(a: &mut Asm) {
    a.emit(&[
        0xa5,
        zp::JOY_STROBE,
        0x09,
        0x01,
        0x8d,
        0x16,
        0x40,
        0x29,
        0xfe,
        0x8d,
        0x16,
        0x40,
        0xa2,
        0x08,
    ]);
    let lp = a.pc();
    a.emit(&[
        0xad,
        0x16,
        0x40,
        0x4a,
        0x26,
        zp::PAD1,
        0x4a,
        0x26,
        zp::EXP_PAD1,
        0xad,
        0x17,
        0x40,
        0x4a,
        0x26,
        zp::PAD2,
        0x4a,
        0x26,
        zp::EXP_PAD2,
        0xca,
    ]);
    a.branch_back(0xd0, lp);
    a.emit(&[0x60]);
}

/// Emits `OrPads` ($EA0D).
fn emit_or_pads(a: &mut Asm) {
    a.emit(&[
        0xa5,
        zp::EXP_PAD1,
        0x05,
        zp::PAD1,
        0x85,
        zp::PAD1,
        0xa5,
        zp::EXP_PAD2,
        0x05,
        zp::PAD2,
        0x85,
        zp::PAD2,
        0x60,
    ]);
}

/// Computes newly-pressed (down-edge) buttons into `$F5/$F6` and stores current held buttons in
/// `$F7/$F8` (comparing new `$F5/$F6` against previous held `$F7/$F8`), without touching `$00/$01`.
/// Loops `X = 1` down to `0`, ending with `X = $FF`, `Y = held[0] ($F7)`, `A = down[0] ($F5)`
/// (confirmed on Bio Miracle, Hao-kun, and Famicom Tantei Club Part II).
fn emit_calc_down_pads(a: &mut Asm) {
    a.emit(&[0xa2, 0x01]); // LDX #1
    let lp = a.pc();
    a.emit(&[
        0xb5,
        zp::PAD1, // LDA $F5,X (new held)
        0xa8,     // TAY (save new held in Y)
        0x55,
        zp::PAD1_DOWN, // EOR $F7,X (changed bits vs previous held)
        0x35,
        zp::PAD1, // AND $F5,X (newly pressed = changed & new)
        0x95,
        zp::PAD1, // STA $F5,X (store down-edges in $F5/$F6)
        0x94,
        zp::PAD1_DOWN, // STY $F7,X (store new held in $F7/$F8)
        0xca,          // DEX
    ]);
    a.branch_back(0x10, lp); // BPL lp
    a.emit(&[0x60]);
}

fn emit_read_down_pads(a: &mut Asm, read_pads: u16, calc_down: u16) {
    a.jsr(read_pads);
    a.jmp(calc_down);
}

fn emit_read_or_down_pads(a: &mut Asm, read_pads: u16, or_pads: u16, calc_down: u16) {
    a.jsr(read_pads);
    a.jsr(or_pads);
    a.jmp(calc_down);
}

fn emit_read_verify_pads(a: &mut Asm, read_pads: u16, calc_down: u16, with_or: bool) {
    let again = a.pc();
    a.jsr(read_pads);
    if with_or {
        a.emit(&[
            0xa5,
            zp::EXP_PAD1,
            0x05,
            zp::PAD1,
            0x85,
            zp::PAD1,
            0xa5,
            zp::EXP_PAD2,
            0x05,
            zp::PAD2,
            0x85,
            zp::PAD2,
        ]);
    }
    a.emit(&[0xa5, zp::PAD2, 0x48, 0xa5, zp::PAD1, 0x48]);
    a.jsr(read_pads);
    if with_or {
        a.emit(&[
            0xa5,
            zp::EXP_PAD1,
            0x05,
            zp::PAD1,
            0x85,
            zp::PAD1,
            0xa5,
            zp::EXP_PAD2,
            0x05,
            zp::PAD2,
            0x85,
            zp::PAD2,
        ]);
    }
    a.emit(&[0x68, 0xc5, zp::PAD1]);
    let mismatch_p1 = a.bne_fwd();
    a.emit(&[0x68, 0xc5, zp::PAD2]);
    a.branch_back(0xd0, again);
    a.jmp(calc_down);
    a.patch_branch(mismatch_p1);
    a.emit(&[0x68]);
    a.jmp(again);
}

fn emit_read_down_exp_pads(a: &mut Asm, read_pads: u16, calc_down: u16) {
    a.jsr(read_pads);
    a.jmp(calc_down);
}

/// Emits `VRAMFill` ($EA84): uses `$00/$01/$02` (not `$04/$05`) and preserves both `X` and `Y`
/// (confirmed on Zelda, Adian no Tsue, and Dead Zone).
fn emit_vram_fill(a: &mut Asm) {
    a.emit(&[
        0x85,
        0x00, // $00 = VRAM hi
        0x86,
        0x01, // $01 = fill byte (preserve X!)
        0x84,
        0x02, // $02 = pages / attr byte (preserve Y!)
        0xa5,
        zp::PPU_CTRL,
        0x29,
        0xfb,
        0x85,
        zp::PPU_CTRL,
        0x8d,
        0x00,
        0x20,
        0xad,
        0x02,
        0x20, // Reset latch
        0xa5,
        0x00,
        0x8d,
        0x06,
        0x20, // $2006 hi
        0xa9,
        0x00,
        0x8d,
        0x06,
        0x20, // $2006 lo = 0
        0xa5,
        0x00,
        0xc9,
        0x20,
    ]);
    let nametable = a.bcs_fwd();
    // Pattern table fill: Y pages of 256 bytes with X.
    a.emit(&[0x8a]); // A = fill byte
    let pt_outer = a.pc();
    a.emit(&[0x48, 0xa2, 0x00]); // Save A, X=0
    let pt_inner = a.pc();
    a.emit(&[0x8d, 0x07, 0x20, 0xca]);
    a.branch_back(0xd0, pt_inner);
    a.emit(&[0x68, 0x88]); // Restore A, DEY
    a.branch_back(0xd0, pt_outer);
    a.emit(&[0x18, 0xa4, 0x02, 0xa6, 0x01, 0x60]); // CLC; LDY $02; LDX $01 (N/Z from X); RTS

    // Nametable fill: 3*256 + 192 = 960 bytes with X ($01), then 64 bytes with Y ($02).
    a.patch_branch(nametable);
    a.emit(&[0xa5, 0x01, 0xa0, 0x03]); // A = tile; Y = 3 pages
    let nt_p = a.pc();
    a.emit(&[0xa2, 0x00]);
    let nt_i = a.pc();
    a.emit(&[0x8d, 0x07, 0x20, 0xca]);
    a.branch_back(0xd0, nt_i);
    a.emit(&[0x88]);
    a.branch_back(0xd0, nt_p);
    a.emit(&[0xa2, 192]);
    let nt_r = a.pc();
    a.emit(&[0x8d, 0x07, 0x20, 0xca]);
    a.branch_back(0xd0, nt_r);
    // 64 attribute bytes with $02.
    a.emit(&[0xa5, 0x02, 0xa2, 64]);
    let nt_a = a.pc();
    a.emit(&[0x8d, 0x07, 0x20, 0xca]);
    a.branch_back(0xd0, nt_a);
    a.emit(&[0xa9, 0xc0, 0x18, 0xa4, 0x02, 0xa6, 0x01, 0x60]); // A=$C0; CLC; LDY $02; LDX $01; RTS
}

/// Emits `MemFill` ($EAD2): fills RAM pages `Y` down to `X` with `A`, using `$00/$01` only
/// (not `$04/$05`), leaving `A` intact and `X = 0` (confirmed on Adian no Tsue and Ai Senshi Nicol).
fn emit_mem_fill(a: &mut Asm) {
    a.emit(&[
        0x48, // Save fill byte A
        0x86, 0x02, // $02 = start page X (temporary; wait: avoid $02 too! Push X on stack!)
    ]);
    // Rewrite cleanly without touching $02..$05: use stack for start page & fill byte!
    a.pc -= 2; // Rewind `STX $02`
    a.emit(&[
        0x8a, // TXA
        0x48, // Push start page X (SP+1 = start_page, SP+2 = fill_byte)
        0xa9, 0x00, 0x85, 0x00, // $00 = 0
        0x84, 0x01, // $01 = Y (current page, counting downward)
    ]);
    let page_lp = a.pc();
    a.emit(&[0xba, 0xbd, 0x02, 0x01, 0xa0, 0x00]); // A = fill_byte; Y = 0
    let byte_lp = a.pc();
    a.emit(&[0x91, 0x00, 0xc8]);
    a.branch_back(0xd0, byte_lp);
    a.emit(&[0xc6, 0x01, 0xba, 0xa5, 0x01, 0xdd, 0x01, 0x01]); // DEC $01; CMP start_page
    a.branch_back(0xb0, page_lp); // BCS page_lp (while $01 >= start_page)
    a.emit(&[0x68, 0x68, 0xa2, 0x00, 0x60]); // Pop start_page; pop fill_byte -> A; LDX #0; RTS
}

/// Emits `SetScroll` ($EAEA): uses `LDA $2002` (preserving V flag!) and writes `$FD/$FC/$FF`.
fn emit_set_scroll(a: &mut Asm) {
    a.emit(&[
        0xad,
        0x02,
        0x20, // LDA $2002 (preserves V flag, confirmed on Ai Senshi Nicol & Zelda)
        0xa5,
        zp::PPU_SCROLL_X,
        0x8d,
        0x05,
        0x20,
        0xa5,
        zp::PPU_SCROLL_Y,
        0x8d,
        0x05,
        0x20,
        0xa5,
        zp::PPU_CTRL,
        0x8d,
        0x00,
        0x20,
        0x60,
    ]);
}

/// Emits `JumpEngine` ($EAFD): indexes `A * 2` into inline little-endian pointer table right
/// after `JSR $EAFD`, stores target in `$00/$01`, and jumps via `JMP ($0000)`.
fn emit_jump_engine(a: &mut Asm) {
    a.emit(&[
        0x0a, // ASL A (A * 2)
        0xa8, // TAY
        0x68, // PLA (ret_lo)
        0x85,
        zp::PTR1_LO,
        0x68, // PLA (ret_hi)
        0x85,
        zp::PTR1_HI,
        0xc8, // INY
        0xb1,
        zp::PTR1_LO,
        0xaa, // X = target_lo
        0xc8,
        0xb1,
        zp::PTR1_LO, // A = target_hi
        0x86,
        zp::PTR1_LO, // $00 = target_lo
        0x85,
        zp::PTR1_HI, // $01 = target_hi
        0x6c,
        0x00,
        0x00, // JMP ($0000)
    ]);
}

/// Emits `ReadKeyboard` ($EB13): returns `A = 0`.
fn emit_read_keyboard(a: &mut Asm) {
    a.emit(&[0xa9, 0x00, 0x60]);
}

/// Emits `LoadTileset` ($EBAF): transfers `X` tiles (`0` = 256) between CPU RAM `($00/$01)` and
/// VRAM `(Y << 8) | (A & $F0)`.
///
/// Flag bits in `A & $0F` (verified across 52 licensed FDS games):
/// - Bit 1 (`$02`): `0` = write CPU -> VRAM, `1` = read VRAM -> CPU.
/// - Bits 3..2 (`$0C`): `00` = 2BPP (16 bytes/tile); `01` (`$04`) = 1BPP plane 0;
///   `10` (`$08`) = 1BPP plane 1; `11` (`$0C`) = 1BPP both planes.
/// - Bit 0 (`$01`): 1BPP fill byte for blank plane (`0` = `$00`, `1` = `$FF`).
///
/// Leaves `$04 = A` (flags), `$02 = 0`, `$03 = 0`, `X = 0`, `Y = 0`.
fn emit_load_tileset(a: &mut Asm, fetch_one_ptr: u16) {
    a.emit(&[
        0x85, 0x04, // $04 = A (low VRAM nibble + flags)
        0x84, 0x03, // $03 = Y (high VRAM addr)
    ]);
    a.jsr(fetch_one_ptr); // Preserves A, X, $05/$06; sets $00/$01.
    // Set PPUCTRL +1 increment and PPUADDR = ($03 << 8) | ($04 & $F0).
    a.emit(&[
        0xa5,
        zp::PPU_CTRL,
        0x29,
        0xfb,
        0x85,
        zp::PPU_CTRL,
        0x8d,
        0x00,
        0x20,
        0xad,
        0x02,
        0x20, // Reset latch
        0xa5,
        0x03,
        0x8d,
        0x06,
        0x20, // VRAM hi
        0xa5,
        0x04,
        0x29,
        0xf0,
        0x8d,
        0x06,
        0x20, // VRAM lo
    ]);

    // Check direction: bit 1 ($02) == 1 => READ VRAM -> CPU.
    a.emit(&[0xa5, 0x04, 0x29, 0x02]);
    let write_vram = a.beq_fwd();

    // --- READ VRAM -> CPU ---
    a.emit(&[0xad, 0x07, 0x20]); // Dummy read
    a.emit(&[0xa5, 0x04, 0x29, 0x0c]);
    let rd_2bpp = a.beq_fwd();
    a.emit(&[0xc9, 0x0c]);
    let rd_2bpp_2 = a.beq_fwd();
    a.emit(&[0xc9, 0x08]);
    let rd_1bpp_p1 = a.beq_fwd();

    // 1BPP Plane 0 read ($06): read 8 bytes into ($00),Y then discard 8 bytes of plane 1.
    let r1p0_tile = a.pc();
    a.emit(&[0xa0, 0x00]);
    let r1p0_b = a.pc();
    a.emit(&[0xad, 0x07, 0x20, 0x91, 0x00, 0xc8, 0xc0, 8]);
    a.branch_back(0xd0, r1p0_b);
    a.emit(&[0xa0, 8]);
    let r1p0_sk = a.pc();
    a.emit(&[0xad, 0x07, 0x20, 0x88]);
    a.branch_back(0xd0, r1p0_sk);
    a.emit(&[0x18, 0xa5, 0x00, 0x69, 8, 0x85, 0x00]);
    let r1p0_nc = a.bcc_fwd();
    a.emit(&[0xe6, 0x01]);
    a.patch_branch(r1p0_nc);
    a.emit(&[0xca]); // DEX
    a.branch_back(0xd0, r1p0_tile);
    let done_r1p0 = a.jmp_fwd();

    // 1BPP Plane 1 read ($0A): discard 8 bytes of plane 0 then read 8 bytes into ($00),Y.
    a.patch_branch(rd_1bpp_p1);
    let r1p1_tile = a.pc();
    a.emit(&[0xa0, 8]);
    let r1p1_sk = a.pc();
    a.emit(&[0xad, 0x07, 0x20, 0x88]);
    a.branch_back(0xd0, r1p1_sk);
    a.emit(&[0xa0, 0x00]);
    let r1p1_b = a.pc();
    a.emit(&[0xad, 0x07, 0x20, 0x91, 0x00, 0xc8, 0xc0, 8]);
    a.branch_back(0xd0, r1p1_b);
    a.emit(&[0x18, 0xa5, 0x00, 0x69, 8, 0x85, 0x00]);
    let r1p1_nc = a.bcc_fwd();
    a.emit(&[0xe6, 0x01]);
    a.patch_branch(r1p1_nc);
    a.emit(&[0xca]); // DEX
    a.branch_back(0xd0, r1p1_tile);
    let done_r1p1 = a.jmp_fwd();

    // 2BPP read ($02): read 16 bytes/tile into ($00),Y.
    a.patch_branch(rd_2bpp);
    a.patch_branch(rd_2bpp_2);
    let rd_tile = a.pc();
    a.emit(&[0xa0, 0x00]);
    let rd_b = a.pc();
    a.emit(&[0xad, 0x07, 0x20, 0x91, 0x00, 0xc8, 0xc0, 16]);
    a.branch_back(0xd0, rd_b);
    a.emit(&[0x18, 0xa5, 0x00, 0x69, 16, 0x85, 0x00]);
    let rd_nc = a.bcc_fwd();
    a.emit(&[0xe6, 0x01]);
    a.patch_branch(rd_nc);
    a.emit(&[0xca]); // DEX
    a.branch_back(0xd0, rd_tile);
    let done_rd2 = a.jmp_fwd();

    // --- WRITE CPU -> VRAM ---
    a.patch_branch(write_vram);
    a.emit(&[0xa5, 0x04, 0x29, 0x0c]);
    let is_1bpp = a.bne_fwd();

    // 2BPP write ($00): X tiles × 16 bytes.
    let w2_tile = a.pc();
    a.emit(&[0xa0, 0x00]);
    let w2_b = a.pc();
    a.emit(&[0xb1, 0x00, 0x8d, 0x07, 0x20, 0xc8, 0xc0, 16]);
    a.branch_back(0xd0, w2_b);
    a.emit(&[0x18, 0xa5, 0x00, 0x69, 16, 0x85, 0x00]);
    let w2_nc = a.bcc_fwd();
    a.emit(&[0xe6, 0x01]);
    a.patch_branch(w2_nc);
    a.emit(&[0xca]); // DEX
    a.branch_back(0xd0, w2_tile);
    let done_w2 = a.jmp_fwd();

    // 1BPP write ($04 = P0, $08 = P1, $0C = both; bit 0 = fill $00 vs $FF for blank plane).
    a.patch_branch(is_1bpp);
    a.emit(&[0xa9, 0x00, 0x85, 0x02, 0xa5, 0x04, 0x29, 0x01]);
    let fill_zero = a.beq_fwd();
    a.emit(&[0xa9, 0xff, 0x85, 0x02]);
    a.patch_branch(fill_zero);

    let w1_tile = a.pc();
    // Plane 0 (8 bytes): copy if ($04 & $04) != 0, else write fill ($02).
    a.emit(&[0xa0, 0x00, 0xa5, 0x04, 0x29, 0x04]);
    let p0_fill = a.beq_fwd();
    let p0_cp = a.pc();
    a.emit(&[0xb1, 0x00, 0x8d, 0x07, 0x20, 0xc8, 0xc0, 8]);
    a.branch_back(0xd0, p0_cp);
    let p0_done = a.jmp_fwd();
    a.patch_branch(p0_fill);
    a.emit(&[0xa5, 0x02]);
    let p0_fl = a.pc();
    a.emit(&[0x8d, 0x07, 0x20, 0xc8, 0xc0, 8]);
    a.branch_back(0xd0, p0_fl);
    a.patch_jmp(p0_done);

    // Plane 1 (8 bytes): copy if ($04 & $08) != 0, else write fill ($02).
    a.emit(&[0xa0, 0x00, 0xa5, 0x04, 0x29, 0x08]);
    let p1_fill = a.beq_fwd();
    let p1_cp = a.pc();
    a.emit(&[0xb1, 0x00, 0x8d, 0x07, 0x20, 0xc8, 0xc0, 8]);
    a.branch_back(0xd0, p1_cp);
    let p1_done = a.jmp_fwd();
    a.patch_branch(p1_fill);
    a.emit(&[0xa5, 0x02]);
    let p1_fl = a.pc();
    a.emit(&[0x8d, 0x07, 0x20, 0xc8, 0xc0, 8]);
    a.branch_back(0xd0, p1_fl);
    a.patch_jmp(p1_done);

    // Advance ($00) by 8 bytes.
    a.emit(&[0x18, 0xa5, 0x00, 0x69, 8, 0x85, 0x00]);
    let w1_nc = a.bcc_fwd();
    a.emit(&[0xe6, 0x01]);
    a.patch_branch(w1_nc);
    a.emit(&[0xca]); // DEX
    a.branch_back(0xd0, w1_tile);

    // Common exit: clear $02, $03, Y = 0 (X is already 0, $04 holds flags).
    for p in [done_r1p0, done_r1p1, done_rd2, done_w2] {
        a.patch_jmp(p);
    }
    a.emit(&[0xa9, 0x00, 0x85, 0x02, 0x85, 0x03, 0xa8, 0x60]);
}

/// Emits `UploadObject` ($EC22): parses the 12-byte FDS BIOS object structure at `($00/$01)` and
/// populates shadow OAM (`$0200–$02FF`), using `$02–$0C` as workspace.
///
/// Object layout (NESdev Wiki *FDS BIOS*):
/// - `0`: render flag (`$00` = normal, `$01–$7F` = skip, `$80–$FF` = hide)
/// - `1`/`2`: upper-left Y / Y frac
/// - `3`/`4`: upper-left X / X frac
/// - `5`: animation frame index
/// - `6`/`7`: big-endian tile arrangement pointer (if byte `6` == 0, byte `7` is upper-left tile ID)
/// - `8`: object flags (bit 4 `$10` = H-flip, bit 0 `$01` = V-flip)
/// - `9`: palette / OAM attributes
/// - `10`: packed `(height << 4) | width`
/// - `11`: starting OAM byte offset (`$0200 + offset`)
fn emit_upload_object(a: &mut Asm) {
    // Check render flag at ($00),0: $01-$7F skips rendering; $00 and $80-$FF run the OAM upload
    // (with $80-$FF hiding sprites at Y=$F4 while still updating OAM slots and $02-$0C).
    a.emit(&[0xa0, 0x00, 0xb1, 0x00]);
    let do_render = a.beq_fwd();
    let do_render_neg = a.bmi_fwd();
    a.emit(&[0x60]); // $01-$7F: skip rendering

    a.patch_branch(do_render);
    a.patch_branch(do_render_neg);
    a.emit(&[
        // OAM pointer ($02/$03) = $0200 + byte 11.
        0xa0, 0x0b, 0xb1, 0x00, 0x85, 0x02, 0xa9, 0x02, 0x85, 0x03,
        // Dimensions byte 10: height (upper nybble) -> $04 & $0C, width (lower nybble) -> $05.
        0xa0, 0x0a, 0xb1, 0x00, 0x48, 0x29, 0x0f, 0x85, 0x05, 0x68, 0x4a, 0x4a, 0x4a, 0x4a, 0x85,
        0x04, 0x85, 0x0c,
        // Tile arrangement pointer (big-endian: byte 6 -> $08 hi, byte 7 -> $07 lo).
        0xa0, 0x06, 0xb1, 0x00, 0x85, 0x08, 0xc8, 0xb1, 0x00, 0x85, 0x07,
        // Palette/attr (byte 9 -> $09), flags (byte 8 -> H-flip $0A, V-flip $0B).
        0xa0, 0x09, 0xb1, 0x00, 0x85, 0x09, 0xa9, 0x00, 0x85, 0x0a, 0x85, 0x0b, 0x85, 0x06, 0xa0,
        0x08, 0xb1, 0x00, 0x48, 0x29, 0x10, // Bit 4: H-flip
    ]);
    let no_hflip = a.beq_fwd();
    a.emit(&[0xa9, 0x40, 0x05, 0x09, 0x85, 0x09, 0xa9, 0xff, 0x85, 0x0a]);
    a.patch_branch(no_hflip);
    a.emit(&[0x68, 0x29, 0x01]); // Bit 0: V-flip
    let no_vflip = a.beq_fwd();
    a.emit(&[0xa9, 0x80, 0x05, 0x09, 0x85, 0x09, 0xa9, 0xff, 0x85, 0x0b]);
    a.patch_branch(no_vflip);

    // Apply animation frame (byte 5): advance tile ptr ($07/$08) by frame * (height * width).
    a.emit(&[0xa0, 0x05, 0xb1, 0x00]);
    let no_frame = a.beq_fwd();
    a.emit(&[0xaa]); // X = frame count
    a.emit(&[0xa9, 0x00, 0xa4, 0x04]); // Y = height ($04)
    let mul_lp = a.pc();
    a.emit(&[0x18, 0x65, 0x05, 0x88]); // A += width ($05)
    a.branch_back(0xd0, mul_lp);
    a.emit(&[0x85, 0x06]); // $06 = height * width
    let frm_lp = a.pc();
    a.emit(&[0x18, 0xa5, 0x07, 0x65, 0x06, 0x85, 0x07]);
    let frm_nc = a.bcc_fwd();
    a.emit(&[0xa5, 0x08]);
    let frm_direct = a.beq_fwd();
    a.emit(&[0xe6, 0x08]);
    a.patch_branch(frm_direct);
    a.patch_branch(frm_nc);
    a.emit(&[0xca]);
    a.branch_back(0xd0, frm_lp);
    a.emit(&[0xa9, 0x00, 0x85, 0x06]);
    a.patch_branch(no_frame);

    // Compute starting Y (byte 1; or $F4 when render flag bit 7 is set) and X (byte 3).
    a.emit(&[0xa0, 0x00, 0xb1, 0x00]);
    let y_visible = a.bpl_fwd();
    a.emit(&[0xa9, 0xf4]);
    let y_ready = a.jmp_fwd();
    a.patch_branch(y_visible);
    a.emit(&[
        0xa0, 0x01, 0xb1, 0x00, // A = obj_y
        0x24, 0x0b, // BIT $0B (V-flip?)
    ]);
    let y_norm = a.bpl_fwd();
    a.emit(&[0xa4, 0x04, 0x88]); // Y = height - 1
    let vy_done = a.beq_fwd();
    let vy_lp = a.pc();
    a.emit(&[0x18, 0x69, 0x08, 0x48, 0xa5, zp::PPU_CTRL, 0x29, 0x20]);
    let vy_8 = a.beq_fwd();
    a.emit(&[0x68, 0x18, 0x69, 0x08, 0x48]);
    a.patch_branch(vy_8);
    a.emit(&[0x68, 0x88]);
    a.branch_back(0xd0, vy_lp);
    a.patch_branch(vy_done);
    a.patch_branch(y_norm);
    a.patch_jmp(y_ready);
    a.emit(&[0x48]); // Push cur_y (SP+2 after start_x pushed)

    a.emit(&[
        0xa0, 0x03, 0xb1, 0x00, // A = obj_x
        0x24, 0x0a, // BIT $0A (H-flip?)
    ]);
    let x_norm = a.bpl_fwd();
    a.emit(&[0xa4, 0x05, 0x88]); // Y = width - 1
    let hx_done = a.beq_fwd();
    let hx_lp = a.pc();
    a.emit(&[0x18, 0x69, 0x08, 0x88]);
    a.branch_back(0xd0, hx_lp);
    a.patch_branch(hx_done);
    a.patch_branch(x_norm);
    a.emit(&[0x48]); // Push start_x (SP+1)

    // Column-major loop: outer = width ($05), inner = height ($04 / $0C), matching Tanigawa Kouji
    // and Nazoler Land. Re-order stack pushes so SP+1 = start_y and SP+2 = cur_x:
    a.emit(&[
        0x68, 0xaa, // Pop start_x -> X
        0x68, // Pop start_y -> A
        0xa8, // Y = start_y (temp; tile index is set right after)
        0x8a, 0x48, // Push cur_x (SP+2 after start_y pushed)
        0x98, 0x48, // Push start_y (SP+1)
    ]);

    // Tile index in Y: if $08 == 0 (direct mode), Y = $07; else Y = 0 (index into ($07),Y).
    a.emit(&[0xa0, 0x00, 0xa5, 0x08]);
    let ptr_mode = a.bne_fwd();
    a.emit(&[0xa4, 0x07]);
    a.patch_branch(ptr_mode);

    // Column counter = width ($05), kept in $06 during loop so $04/$0C stay = height and $05 = width.
    a.emit(&[0xa5, 0x05, 0x85, 0x06]);
    let col_outer = a.pc();
    a.emit(&[
        0xba, 0xbd, 0x01, 0x01, 0x48, // Push cur_y = start_y (SP+1; start_y=SP+2, cur_x=SP+3)
        0xa6, 0x0c, // X = height ($0C)
    ]);
    let row_inner = a.pc();
    a.emit(&[
        0x98, 0x48, // Push tile_idx Y (SP+1; cur_y=SP+2, start_y=SP+3, cur_x=SP+4)
        0x8a,
        0x48, // Push row_cnt X (SP+1; tile_idx=SP+2, cur_y=SP+3, start_y=SP+4, cur_x=SP+5)
        // [0] = cur_y
        0xba, 0xbd, 0x03, 0x01, 0xa0, 0x00, 0x91, 0x02, // [1] = tile
        0xbd, 0x02, 0x01, 0xa8, 0xa5, 0x08,
    ]);
    let is_ptr = a.bne_fwd();
    a.emit(&[0x98]);
    let got_tile = a.jmp_fwd();
    a.patch_branch(is_ptr);
    a.emit(&[0xb1, 0x07]);
    a.patch_jmp(got_tile);
    a.emit(&[
        0xa0, 0x01, 0x91, 0x02, // OAM[1] = tile
        0xa5, 0x09, 0xc8, 0x91, 0x02, // OAM[2] = attr
        0xba, 0xbd, 0x05, 0x01, 0xc8, 0x91, 0x02, // OAM[3] = cur_x
        0x18, 0xa5, 0x02, 0x69, 0x04, 0x85, 0x02, 0x68, 0xaa, // X = row_cnt
        0x68, 0xa8, 0xc8, // Y = tile_idx + 1
        // Update cur_y on stack top (SP+1): keep $F4 if hidden, else +/- 8 or 16.
        0x98, 0x48, // Save tile_idx Y (SP+1; cur_y=SP+2)
        0xa0, 0x00, 0xb1, 0x00,
    ]);
    let y_vis_in = a.bpl_fwd();
    a.emit(&[0x68, 0xa8]); // Restore Y, leave cur_y ($F4) unchanged
    let y_in_done = a.jmp_fwd();
    a.patch_branch(y_vis_in);
    a.emit(&[0x68, 0xa8, 0x68, 0x24, 0x0b]); // Restore Y, pop cur_y -> A, BIT $0B (V-flip?)
    let y_in_add = a.bpl_fwd();
    a.emit(&[0x38, 0xe9, 0x08, 0x48, 0xa5, zp::PPU_CTRL, 0x29, 0x20]);
    let ys_in_8 = a.beq_fwd();
    a.emit(&[0x68, 0x38, 0xe9, 0x08, 0x48]);
    a.patch_branch(ys_in_8);
    a.emit(&[0x68, 0x48]); // Push updated cur_y
    let y_in_upd = a.jmp_fwd();
    a.patch_branch(y_in_add);
    a.emit(&[0x18, 0x69, 0x08, 0x48, 0xa5, zp::PPU_CTRL, 0x29, 0x20]);
    let ya_in_8 = a.beq_fwd();
    a.emit(&[0x68, 0x18, 0x69, 0x08, 0x48]);
    a.patch_branch(ya_in_8);
    a.emit(&[0x68, 0x48]); // Push updated cur_y
    a.patch_jmp(y_in_upd);
    a.patch_jmp(y_in_done);

    a.emit(&[0xca]); // DEX (row_cnt--)
    let more_in_col = a.bne_fwd();
    let col_done = a.jmp_fwd();
    a.patch_branch(more_in_col);
    a.jmp(row_inner);

    a.patch_jmp(col_done);
    // End of column: discard cur_y, pop start_y -> X, pop cur_x -> A, update cur_x (+/- 8), push back.
    a.emit(&[
        0x68, // Discard cur_y
        0x68, 0xaa, // Pop start_y -> X
        0x68, // Pop cur_x -> A
        0x24, 0x0a, // BIT $0A (H-flip?)
    ]);
    let x_out_add = a.bpl_fwd();
    a.emit(&[0x38, 0xe9, 0x08]);
    let x_out_upd = a.jmp_fwd();
    a.patch_branch(x_out_add);
    a.emit(&[0x18, 0x69, 0x08]);
    a.patch_jmp(x_out_upd);
    a.emit(&[
        0x48, // Push updated cur_x
        0x8a, 0x48, // Push start_y
        0xc6, 0x06, // remaining cols--
    ]);
    let more_cols = a.bne_fwd();
    let finish = a.jmp_fwd();
    a.patch_branch(more_cols);
    a.jmp(col_outer);

    a.patch_jmp(finish);
    a.emit(&[
        0x68, 0x68, // Discard start_y and cur_x
        0xe6, 0x02, // $02 = oam_end + 1
        0xa5, 0x02, // A = $02
        0xa2, 0x00, // X = 0
        0x60,
    ]);
}

/// Emits cold/soft RESET handler (`$EE24` / `$FFFC` vector).
/// Matches boundary-observed handoff defaults (`$F9..$FF = [FF 2F 00 00 00 06 10]`, `A=$10`,
/// `X=$00`, `Y=$FF`, `SP=$FF`, `CLI`).
fn emit_reset(a: &mut Asm, boot_disk_id: u16, boot_file_list: u16) {
    a.emit(&[
        0x78, // SEI
        0xd8, // CLD
        0xa2, 0xff, 0x9a, // LDX #$FF; TXS
        0xa9, 0x00, 0x8d, 0x00, 0x20, // PPUCTRL = 0
        0x8d, 0x01, 0x20, // PPUMASK = 0
        0x8d, 0x15, 0x40, // APU disable
        0xa9, 0x40, 0x8d, 0x17, 0x40, // APU frame IRQ disable
        0xa9, 0x00, 0x8d, 0x22, 0x40, // Timer IRQ disable
        0x8d, 0x23, 0x40, // Reset disk/sound I/O
        0xa9, 0x83, 0x8d, 0x23, 0x40, // Enable FDS disk + sound I/O
        0xa9, 0x80, 0x8d, 0x80, 0x40, // FDS audio vol = 0 (direct)
        0xa9, 0xe8, 0x8d, 0x8a, 0x40, // FDS audio env speed = $E8
    ]);

    // Wait 2 VBlanks for PPU warm-up.
    a.emit(&[0xad, 0x02, 0x20]);
    let vb1 = a.pc();
    a.emit(&[0xad, 0x02, 0x20]);
    a.branch_back(0x10, vb1);
    let vb2 = a.pc();
    a.emit(&[0xad, 0x02, 0x20]);
    a.branch_back(0x10, vb2);

    // Set backdrop palette entry $3F00 to black ($0F) so the brief disk load stays black
    // rather than showing power-on palette RAM.
    a.emit(&[
        0xad, 0x02, 0x20, // Reset PPU latch
        0xa9, 0x3f, 0x8d, 0x06, 0x20, // $2006 = $3F00
        0xa9, 0x00, 0x8d, 0x06, 0x20, //
        0xa9, 0x0f, 0x8d, 0x07, 0x20, // $3F00 = $0F (black)
        0xa9, 0x00, 0x8d, 0x06, 0x20, // Reset VRAM addr to $0000
        0x8d, 0x06, 0x20,
    ]);

    // Check soft-reset signature ($0102 == $35 && ($0103 == $AC || $0103 == $53)).
    a.emit(&[0xad, 0x02, 0x01, 0xc9, 0x35]);
    let cold1 = a.bne_fwd();
    a.emit(&[0xad, 0x03, 0x01, 0xc9, 0xac]);
    let is_soft = a.beq_fwd();
    a.emit(&[0xc9, 0x53]);
    let cold2 = a.bne_fwd();

    a.patch_branch(is_soft);
    a.emit(&[
        0xa9,
        0x53,
        0x8d,
        0x03,
        0x01, // Mark soft reset
        0xa9,
        0xc0,
        0x8d,
        0x00,
        0x01,
        0xa9,
        0x80,
        0x8d,
        0x01,
        0x01,
        0xa9,
        0xff,
        0x85,
        zp::FDS_EXT,
        0x8d,
        0x26,
        0x40,
        0xa9,
        0x2e,
        0x85,
        zp::FDS_CTRL,
        0x8d,
        0x25,
        0x40,
        0xa9,
        0x06,
        0x85,
        zp::PPU_MASK,
        0x8d,
        0x01,
        0x20,
        0xa9,
        0x10,
        0x85,
        zp::PPU_CTRL,
        0x8d,
        0x00,
        0x20,
        0xa2,
        0x00,
        0xa0,
        0xff,
        0x58, // CLI
        0x6c,
        0xfc,
        0xdf, // JMP ($DFFC)
    ]);

    // Cold boot: clear zero page & $0300-$07FF, fill OAM page $0200 with $F8.
    a.patch_branch(cold1);
    a.patch_branch(cold2);
    a.emit(&[0xa9, 0x00, 0xa2, 0x00]);
    let clr_ram = a.pc();
    a.emit(&[
        0x95, 0x00, 0x9d, 0x00, 0x03, 0x9d, 0x00, 0x04, 0x9d, 0x00, 0x05, 0x9d, 0x00, 0x06, 0x9d,
        0x00, 0x07, 0xe8,
    ]);
    a.branch_back(0xd0, clr_ram);
    a.emit(&[0xa9, 0xf8, 0xa2, 0x00]);
    let clr_oam = a.pc();
    a.emit(&[0x9d, 0x00, 0x02, 0xe8]);
    a.branch_back(0xd0, clr_oam);

    // Initialize BIOS mirrors & vectors.
    a.emit(&[
        0xa9,
        0xff,
        0x85,
        zp::FDS_EXT,
        0x8d,
        0x26,
        0x40,
        0xa9,
        0x2e,
        0x85,
        zp::FDS_CTRL,
        0x8d,
        0x25,
        0x40,
        0xa9,
        0xc0,
        0x8d,
        0x00,
        0x01,
        0xa9,
        0x80,
        0x8d,
        0x01,
        0x01,
    ]);

    // Wait for disk inserted, then load boot files.
    let wait_disk = a.pc();
    a.emit(&[0xad, 0x32, 0x40, 0x29, 0x01]);
    a.branch_back(0xd0, wait_disk);

    a.jsr(entry::LOAD_FILES);
    a.emit(&boot_disk_id.to_le_bytes());
    a.emit(&boot_file_list.to_le_bytes());
    a.emit(&[0xc9, 0x00]);
    a.branch_back(0xd0, wait_disk);

    // Set handoff state matching boundary observations across retail FDS games and launch ($DFFC).
    a.emit(&[
        0xa9,
        0x35,
        0x8d,
        0x02,
        0x01,
        0xa9,
        0xac,
        0x8d,
        0x03,
        0x01,
        0xa5,
        zp::FDS_CTRL,
        0x29,
        0x08,
        0x09,
        0x27, // $27 / $2F (stopped with motor pin high, preserving mirroring)
        0x85,
        zp::FDS_CTRL,
        0x8d,
        0x25,
        0x40,
        0xad,
        0x02,
        0x20, // Clear PPU latch
        0xa9,
        0x00,
        0x85,
        zp::PPU_SCROLL_X,
        0x85,
        zp::PPU_SCROLL_Y,
        0x8d,
        0x05,
        0x20,
        0x8d,
        0x05,
        0x20,
        0xa9,
        0x06,
        0x85,
        zp::PPU_MASK,
        0x8d,
        0x01,
        0x20,
        0xa9,
        0x10,
        0x85,
        zp::PPU_CTRL,
        0x8d,
        0x00,
        0x20,
        0xa2,
        0xff,
        0x9a, // SP = $FF
        0xa2,
        0x00, // X = $00
        0xa0,
        0xff, // Y = $FF
        0xa9,
        0x10, // A = $10
        0x58, // CLI (I = 0)
        0x6c,
        0xfc,
        0xdf, // JMP ($DFFC)
    ]);
}

/// Writes our own original clean-room 8×8 1BPP font (`0–9`, `A–Z`, punctuation; 40 glyphs × 8
/// bytes = 320 bytes) into `$E000..$E13F` for games that call `LoadTileset ($EBAF)` pointing at
/// the BIOS character set. Zero bytes from Nintendo's font are used.
fn write_clean_font(dst: &mut [u8]) {
    #[rustfmt::skip]
    const GLYPHS: [[u8; 8]; 40] = [
        [0x3c, 0x66, 0x6e, 0x76, 0x66, 0x66, 0x3c, 0x00], // 0
        [0x18, 0x38, 0x18, 0x18, 0x18, 0x18, 0x7e, 0x00], // 1
        [0x3c, 0x66, 0x06, 0x1c, 0x30, 0x60, 0x7e, 0x00], // 2
        [0x3c, 0x66, 0x06, 0x1c, 0x06, 0x66, 0x3c, 0x00], // 3
        [0x0c, 0x1c, 0x3c, 0x6c, 0x7e, 0x0c, 0x0c, 0x00], // 4
        [0x7e, 0x60, 0x7c, 0x06, 0x06, 0x66, 0x3c, 0x00], // 5
        [0x1c, 0x30, 0x60, 0x7c, 0x66, 0x66, 0x3c, 0x00], // 6
        [0x7e, 0x66, 0x0c, 0x18, 0x18, 0x18, 0x18, 0x00], // 7
        [0x3c, 0x66, 0x66, 0x3c, 0x66, 0x66, 0x3c, 0x00], // 8
        [0x3c, 0x66, 0x66, 0x3e, 0x06, 0x0c, 0x38, 0x00], // 9
        [0x18, 0x3c, 0x66, 0x7e, 0x66, 0x66, 0x66, 0x00], // A
        [0x7c, 0x66, 0x66, 0x7c, 0x66, 0x66, 0x7c, 0x00], // B
        [0x3c, 0x66, 0x60, 0x60, 0x60, 0x66, 0x3c, 0x00], // C
        [0x78, 0x6c, 0x66, 0x66, 0x66, 0x6c, 0x78, 0x00], // D
        [0x7e, 0x60, 0x60, 0x78, 0x60, 0x60, 0x7e, 0x00], // E
        [0x7e, 0x60, 0x60, 0x78, 0x60, 0x60, 0x60, 0x00], // F
        [0x3c, 0x66, 0x60, 0x6e, 0x66, 0x66, 0x3e, 0x00], // G
        [0x66, 0x66, 0x66, 0x7e, 0x66, 0x66, 0x66, 0x00], // H
        [0x3c, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3c, 0x00], // I
        [0x1e, 0x0c, 0x0c, 0x0c, 0x6c, 0x6c, 0x38, 0x00], // J
        [0x66, 0x6c, 0x78, 0x70, 0x78, 0x6c, 0x66, 0x00], // K
        [0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x7e, 0x00], // L
        [0x63, 0x77, 0x7f, 0x6b, 0x63, 0x63, 0x63, 0x00], // M
        [0x66, 0x76, 0x7e, 0x7e, 0x6e, 0x66, 0x66, 0x00], // N
        [0x3c, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3c, 0x00], // O
        [0x7c, 0x66, 0x66, 0x7c, 0x60, 0x60, 0x60, 0x00], // P
        [0x3c, 0x66, 0x66, 0x66, 0x6a, 0x6c, 0x36, 0x00], // Q
        [0x7c, 0x66, 0x66, 0x7c, 0x6c, 0x66, 0x66, 0x00], // R
        [0x3c, 0x66, 0x60, 0x3c, 0x06, 0x66, 0x3c, 0x00], // S
        [0x7e, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00], // T
        [0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3c, 0x00], // U
        [0x66, 0x66, 0x66, 0x66, 0x66, 0x3c, 0x18, 0x00], // V
        [0x63, 0x63, 0x63, 0x6b, 0x7f, 0x77, 0x63, 0x00], // W
        [0x66, 0x66, 0x3c, 0x18, 0x3c, 0x66, 0x66, 0x00], // X
        [0x66, 0x66, 0x66, 0x3c, 0x18, 0x18, 0x18, 0x00], // Y
        [0x7e, 0x06, 0x0c, 0x18, 0x30, 0x60, 0x7e, 0x00], // Z
        [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // space
        [0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x00], // .
        [0x00, 0x00, 0x00, 0x7e, 0x00, 0x00, 0x00, 0x00], // -
        [0x18, 0x18, 0x18, 0x18, 0x18, 0x00, 0x18, 0x00], // !
    ];
    for (i, glyph) in GLYPHS.iter().enumerate() {
        let start = i * 8;
        if start + 8 <= dst.len() {
            dst[start..start + 8].copy_from_slice(glyph);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bios_builds_cleanly_with_valid_hardware_vectors() {
        let rom = build_bios();
        assert_eq!(rom.len(), 0x2000);
        let nmi = u16::from_le_bytes([rom[0x1ffa], rom[0x1ffb]]);
        let reset = u16::from_le_bytes([rom[0x1ffc], rom[0x1ffd]]);
        let irq = u16::from_le_bytes([rom[0x1ffe], rom[0x1fff]]);
        assert_eq!(nmi, entry::NMI);
        assert_eq!(reset, entry::RESET);
        assert_eq!(irq, entry::IRQ);
    }
}
