//! Cartridges: the file's header, and the boards.

use crate::cpu::{Clock, Wires};
use crate::four_players;
use crate::ppu::View;
use crate::region::Region;
use crate::sound::Played;
use forge_state::StateIo;
use std::fmt;

/// Where the part of the program starts whose reads can change what the PPU sees. Only Maxi 15's
/// board has any.
pub const READS_ACT: u16 = 0xff80;

/// A cartridge's board. It is a type parameter of the console, so that each board gets code of
/// its own with direct calls.
pub trait Board: Clone + Send + 'static {
    /// The kind of console that it is in. [`Abroad`] changes it.
    const REGION: Region = Region::Ntsc;
    /// How long a cycle of the processor is, in master clocks.
    const CYCLE: Clock = Self::REGION.cycle();
    /// How long a dot is, in master clocks.
    const DOT: Clock = Self::REGION.dot();
    /// Whether the PPU has to keep up with each instruction, as the board watches its addresses.
    const WATCHES: bool = false;
    /// Whether the board counts the processor's cycles, and so has to see each instruction's end.
    const COUNTS: bool = false;
    /// Whether all that the board watches the PPU for is to count when address line 12 rises. It
    /// then says how many rises it needs ([`Board::rises_left`]), and the PPU can fall behind.
    const LINES: bool = false;
    /// Whether a board that counts cycles says when it can interrupt ([`Board::interrupts_from`]),
    /// and can count many of them at once. If so, it does not have to see each instruction's end.
    const TIMED: bool = false;
    /// Whether reading patterns and name tables changes nothing, so that where they are can be
    /// found once a line.
    const STEADY: bool = false;
    /// Whether name tables and patterns only change when the PPU writes them or other banks are
    /// shown, and [`Board::places`] says which are. Then a line can be known to be the same.
    const KEYED: bool = false;
    /// Whether, besides that, reading the program changes nothing, and nothing has to run
    /// between instructions.
    const PLAIN: bool = false;
    /// Whether the board has to know what the PPU does.
    const SEES_PPU: bool = false;
    /// Reads the program, at `$8000-$FFFF`.
    fn program(&mut self, address: u16) -> u8;
    /// Four bytes of the program from this address on, if they are in one bank. It is only asked
    /// when [`Board::PLAIN`] is set.
    #[inline(always)]
    fn program_ahead(&self, _address: u16) -> Option<&[u8; 4]> {
        None
    }
    /// The name table that has this address, and the KiB of patterns that has this one. They
    /// are only asked for when [`Board::STEADY`] is set.
    fn name_table(&self, _address: u16) -> &[u8; 0x400] {
        unreachable!()
    }
    /// See [`Board::name_table`].
    fn pattern_bank(&self, _address: u16) -> &[u8; 0x400] {
        unreachable!()
    }
    /// Which name tables are at this address and beside it, and which KiB of memory the four of
    /// this pattern table are. They are only asked for when [`Board::KEYED`] is set.
    fn places(&self, _address: u16, _table: u16) -> ([u8; 2], [u32; 4]) {
        unreachable!()
    }
    /// Reads `$4020-$7FFF`, or nothing when nothing answers there.
    #[inline(always)]
    fn read(&mut self, _wires: &mut Wires, _address: u16) -> Option<u8> {
        None
    }
    /// How many dots ahead of now the PPU has to be before this write, if the write can change
    /// what it sees.
    #[inline(always)]
    fn before_write(&self, _now: Clock, _address: u16, _data: u8) -> Option<Clock> {
        None
    }
    /// The same before the program is read. Only boards without [`Board::PLAIN`] are asked, and
    /// only for addresses from [`READS_ACT`] on.
    #[inline(always)]
    fn before_read(&self, _address: u16) -> Option<Clock> {
        None
    }
    /// Writes to `$4020-$FFFF`.
    #[inline(always)]
    fn write(&mut self, _wires: &mut Wires, _address: u16, _data: u8) {}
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
    /// After a rise, there were more that came too soon to count. This is when the last one was.
    #[inline(always)]
    fn rose_again(&mut self, _wires: &Wires, _at: Clock) {}
    /// How many more rises of address line 12 have to count before it can interrupt, or
    /// `u32::MAX` when it cannot. It can be too few, and never too many.
    #[inline(always)]
    fn rises_left(&self) -> u32 {
        0
    }
    /// Dot 257 of a line that is drawn.
    #[inline(always)]
    fn sprites_start(&mut self, _wires: &mut Wires) {}
    /// Dot 320 of a line that is drawn, and of the one before the first.
    #[inline(always)]
    fn sprites_end(&mut self, _wires: &mut Wires) {}
    /// What the PPU is like now. It comes before what can depend on it, if the board asks.
    fn see_ppu(&mut self, _view: View) {}
    /// Whether the PPU has to catch up before the board counts until now.
    fn needs_ppu(&self, _now: Clock) -> bool {
        false
    }
    /// `$2001` is about to be written, and whether the PPU draws then.
    fn mask_written(&mut self, _on: bool) {}
    /// Counts the processor's cycles until now.
    fn count_cycles(&mut self, _wires: &mut Wires) {}
    /// When its cycles can next interrupt, if nothing is written until then. It can be too early,
    /// and never too late. A cycle is this long.
    #[inline(always)]
    fn interrupts_from(&self, _cycle: Clock) -> Clock {
        0
    }
    /// Adds the cartridge's own sound to this frame's samples, which end now.
    fn add_sound(&mut self, _now: Clock, _samples: &mut [i16]) {}
    /// Caps expansion-chip audio synthesis to the real-time frame boundary during CPU overclock.
    fn set_sound_limit(&mut self, _limit: Clock) {}
    /// Starts counting from the next frame.
    #[inline(always)]
    fn end_frame(&mut self, _frame: Clock) {}
    /// The reset button was pressed, and time starts again. Most boards cannot tell: their
    /// registers and memory stay.
    fn reset(&mut self) {
        self.end_frame(Clock::MAX);
    }
    /// Saves or loads what the board and its memory have. What cannot change is not in it. This
    /// is version 1, and never changes.
    fn state(&mut self, io: &mut StateIo);
    /// The version of what is saved. Each board has its own, so that what is added to one does
    /// not change the others.
    fn state_version(&self) -> u32 {
        1
    }
    /// Saves or loads what came after version 1. For a state from before it, `version` is less
    /// than [`Board::state_version`], and nothing of it is there. It starts again, and
    /// sound does so where the console's is.
    fn added_state(&mut self, _io: &mut StateIo, _version: u32, _played: Played) {}
    /// The memory that a battery keeps, if there is any.
    fn battery(&self) -> Option<&[u8]> {
        None
    }
    /// The same, to put back what was kept.
    fn battery_mut(&mut self) -> Option<&mut [u8]> {
        None
    }
    /// Restores battery/disk save data. Defaults to copying into [`Board::battery_mut`].
    fn load_battery(&mut self, kept: &[u8]) -> bool {
        match self.battery_mut() {
            Some(memory) if memory.len() == kept.len() => {
                memory.copy_from_slice(kept);
                true
            }
            _ => false,
        }
    }
    /// Number of FDS disk sides (0 for cartridge boards).
    fn fds_side_count(&self) -> usize {
        0
    }
    /// Active FDS disk side (`None` if ejected or not an FDS board).
    fn fds_side(&self) -> Option<usize> {
        None
    }
    /// Switches the active FDS disk side (`None` = eject).
    fn set_fds_side(&mut self, _side: Option<usize>) {}
    /// Enables or disables FDS fast loading.
    fn set_fds_fast_loading(&mut self, _on: bool) {}
    /// Enables or disables automatic FDS side flipping in unattended runs.
    fn set_fds_auto_flip(&mut self, _on: bool) {}
    /// Records a non-fetch data read of `$E000–$FFFF` during `forge-firmware` watching.
    #[cfg(feature = "firmware")]
    fn note_data_read(&mut self, _address: u16) {}
}

/// Why a game cannot be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// The file has no iNES or NES 2.0 header.
    NotACartridge,
    /// The file is shorter than its header says.
    TooShort,
    /// The cartridge's board is not emulated yet.
    Mapper(u16),
    /// The cartridge has an amount of memory that its board cannot have.
    Size,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotACartridge => write!(f, "This is not an NES game (it has no iNES header)."),
            Self::TooShort => write!(f, "This game's file is incomplete."),
            Self::Mapper(n) => write!(f, "This game's cartridge (mapper {n}) does not work yet."),
            Self::Size => write!(f, "This game's cartridge has an unexpected amount of memory."),
        }
    }
}

impl std::error::Error for LoadError {}

/// What is in a game's file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cartridge {
    /// The number of its kind of board.
    pub mapper: u16,
    /// Which variant of that board, if the header says so.
    pub submapper: u8,
    /// Whether the header is NES 2.0. An old one names no variant, so a submapper of 0 says nothing.
    pub is_nes2: bool,
    /// Whether the two name tables are side by side, and not one above the other.
    pub side_by_side: bool,
    /// Whether the cartridge has memory for four name tables.
    pub four_screens: bool,
    /// The program.
    pub program: Vec<u8>,
    /// The patterns. A cartridge without any has memory for them.
    pub patterns: Vec<u8>,
    /// How much memory there is for patterns, if there are none.
    pub pattern_ram: usize,
    /// How much memory there is at `$6000-$7FFF`, in all its banks.
    pub work: usize,
    /// Whether a battery keeps that memory.
    pub battery: bool,
    /// The number of what players use, if the header says so.
    pub device: u8,
    /// The kind of console that the header says it is for. For both NTSC and PAL, or with the
    /// old format, it is NTSC.
    pub region: Region,
}

/// How large a ROM is, by its byte of the header and four more bits. They are its number of
/// units, or, when the bits are all set, a power of two times 1, 3, 5 or 7.
fn rom_size(low: u8, high: u8, unit: usize) -> Option<usize> {
    if high < 15 {
        return Some((usize::from(high) << 8 | usize::from(low)) * unit);
    }
    // Larger ones are not those of any cartridge, and may not fit.
    let power = u32::from(low >> 2);
    (power < 28).then(|| (1 << power) * (usize::from(low & 3) * 2 + 1))
}

impl Cartridge {
    /// The name of its kind of board.
    pub fn board(&self) -> &'static str {
        match self.mapper {
            0 => "NROM",
            1 => "MMC1",
            2 => "UxROM",
            3 => "CNROM",
            4 => "MMC3",
            5 => "MMC5",
            7 => "AxROM",
            9 => "MMC2",
            10 => "MMC4",
            11 => "Color Dreams",
            13 => "CPROM",
            16 | 159 => "FCG or LZ93D50",
            18 => "SS88006",
            19 => "Namco 163",
            21 | 25 => "VRC4",
            22 => "VRC2",
            23 if matches!(self.submapper, 1 | 2) => "VRC4",
            23 => "VRC2",
            24 | 26 => "VRC6",
            27 => "Mi Hun Che",
            32 => "G-101",
            33 => "TC0190FMC",
            34 if self.is_bnrom() => "BNROM",
            34 => "NINA-001",
            36 => "TXC 01-22000-400",
            37 => "ZZ",
            38 => "74*161/138",
            41 => "Caltron 6-in-1",
            46 => "Rumble Station",
            47 => "QJ",
            48 => "TC0190FMC with PAL16R4",
            64 | 158 => "RAMBO-1",
            65 => "H3001",
            66 => "GxROM",
            67 => "Sunsoft-3",
            68 => "Sunsoft-4",
            69 => "FME-7",
            70 => "74*161/161/32",
            71 => "BF9093 or BF9097",
            72 => "JF-17",
            73 => "VRC3",
            74 => "43-393 (Waixing)",
            75 => "VRC1",
            76 => "Namco 3446",
            77 => "LROG017",
            78 if self.submapper == 3 => "Holy Diver (Irem)",
            78 => "JF-16",
            79 => "NINA-003 or NINA-006",
            80 => "X1-005",
            81 => "N715021",
            82 | 552 => "X1-017",
            228 => "Action 52",
            232 => "BF9096",
            234 => "D-1012",
            290 => "NTD-03",
            299 => "MGC-023",
            533 => "Sachen 3014",
            547 => "QTa",
            553 => "Sachen 3013",
            558 => "YC-03-09",
            85 => "VRC7",
            86 => "JF-13",
            87 => "74*139/74",
            88 => "Namco 3433 or 3443",
            89 => "Sunsoft-2 (3R)",
            92 => "JF-19",
            93 => "Sunsoft-2 (3B)",
            94 => "UN1ROM",
            95 => "Namco 3425",
            96 => "Oeka Kids",
            97 => "Kaiketsu (Irem)",
            104 => "Golden Five",
            112 => "NTDEC or Asder",
            113 => "HES",
            115 => "SFC-02B, SFC-03 or SFC-004 (Kasheng)",
            118 => "TxSROM",
            119 => "TQROM",
            132 => "TXC 01-22111-100",
            133 => "SA-72008",
            136 => "Sachen 3011",
            137 => "Sachen 8259D",
            138 => "Sachen 8259B",
            139 => "Sachen 8259C",
            140 => "JF-11 or JF-14",
            141 => "Sachen 8259A",
            143 => "TC-A01",
            144 => "AGCI 50282",
            145 => "SA-72007",
            147 => "Sachen 3018",
            148 => "SA-0037 or Tengen 800008",
            150 => "Sachen 74LS374N",
            152 => "74*161/161/32 with one name table",
            154 => "Namco 3453",
            153 => "LZ93D50 with memory",
            155 => "MMC1A",
            156 => "DIS23C01",
            157 => "Datach",
            163 => "FC-001",
            164 => "cy2000-3",
            172 => "P-4070",
            173 => "Idea-Tek with 05-00002-010",
            176 => "8025",
            177 => "Hengge Dianzi",
            178 => "FS305",
            180 => "UNROM M5",
            184 => "Sunsoft-1",
            185 => "CNROM with protection",
            188 => "Karaoke Studio",
            189 => "01-22017-000 or 01-22018-400 (TXC)",
            190 => "Magic Kid Googoo",
            192 => "FS308 (Waixing)",
            193 => "TC-112",
            206 => "DxROM",
            207 => "X1-005 with banks of name tables",
            210 if self.submapper == 1 => "Namco 175",
            208 => "Gouder 37017",
            210 => "Namco 340",
            212 => "Super HiK",
            216 => "GS-2015",
            224 => "KT-008",
            227 => "810449-C-A1",
            240 => "Jing Ke Xin Zhuan",
            241 => "BNROM with memory",
            242 => "ET-113",
            244 => "Decathlon",
            246 => "G0151-1",
            249 => "T9552 (Waixing)",
            250 => "Nitra",
            258 => "158B",
            262 => "Street Heroes (Sachen)",
            268 => "AA6023",
            334 => "5/20-in-1 1993 Copyright",
            512 => "Zhongguo Daheng (Sachen)",
            516 => "Cocoma Pack",
            521 => "DREAMTECH01",
            _ => "unknown",
        }
    }

    /// Whether mapper 34 is BNROM and not NINA-001. If the header does not say it, only a NINA-001
    /// has more than 8 KiB of patterns. See <https://www.nesdev.org/wiki/INES_Mapper_034>.
    pub(crate) fn is_bnrom(&self) -> bool {
        match self.submapper {
            1 => false,
            2 => true,
            _ => self.patterns.len() <= 0x2000,
        }
    }

    /// Reads a file with an iNES or NES 2.0 header.
    pub fn read(file: &[u8]) -> Result<Self, LoadError> {
        let (header, rest) = file.split_at_checked(16).ok_or(LoadError::NotACartridge)?;
        if !header.starts_with(b"NES\x1a") {
            return Err(LoadError::NotACartridge);
        }
        let new = header[7] & 0x0c == 0x08;
        let mut mapper = u16::from(header[6] >> 4 | header[7] & 0xf0);
        if new {
            mapper |= u16::from(header[8] & 0x0f) << 8;
        }
        let high = if new { header[9] } else { 0 };
        let program = rom_size(header[4], high & 15, 0x4000).ok_or(LoadError::Size)?;
        let patterns = rom_size(header[5], high >> 4, 0x2000).ok_or(LoadError::Size)?;
        let rest = if header[6] & 4 != 0 { rest.get(512..).unwrap_or(&[]) } else { rest };
        let (program, rest) = rest.split_at_checked(program).ok_or(LoadError::TooShort)?;
        let patterns = rest.get(..patterns).ok_or(LoadError::TooShort)?;
        // A size of 64 bytes, doubled this many times. Zero is none.
        let size = |shift: u8| if shift & 15 == 0 { 0 } else { 64usize << (shift & 15) };
        let (work, pattern_ram) = if new {
            (size(header[10]) + size(header[10] >> 4), size(header[11]) + size(header[11] >> 4))
        } else {
            // The old format hardly ever says how much there is, so it has 8 KiB unless it does.
            // NROM has none, unless there is a battery for it.
            let least = usize::from(mapper != 0 || header[6] & 2 != 0);
            (usize::from(header[8]).max(least) * 0x2000, 0x2000)
        };
        Ok(Self {
            mapper,
            submapper: if new { header[8] >> 4 } else { 0 },
            is_nes2: new,
            side_by_side: header[6] & 1 != 0,
            four_screens: header[6] & 8 != 0,
            program: program.to_vec(),
            patterns: patterns.to_vec(),
            pattern_ram,
            work,
            battery: header[6] & 2 != 0,
            device: match if new { header[15] & 0x3f } else { 0 } {
                // It says nothing, or only standard controllers.
                device @ (0 | 1) => four_players::device(program, patterns).unwrap_or(device),
                device => device,
            },
            region: match header[12] & 3 {
                1 if new => Region::Pal,
                3 if new => Region::Dendy,
                _ => Region::Ntsc,
            },
        })
    }
}

/// What name tables have when the console is turned on. On hardware it varies. This is the
/// base's choice, and games that read them before they write them can show it: Lunar Pool adds
/// what it reads to a number that it keeps.
pub const NAMES_AT_POWER_ON: u8 = 0xff;

/// A board in a console that is not NTSC: PAL, or with `DENDY` a Dendy. It has code of its own for
/// each, so that none has to ask which console it is in.
#[derive(Clone, Debug)]
pub struct Abroad<B, const DENDY: bool>(pub B);

impl<B: Board, const DENDY: bool> Board for Abroad<B, DENDY> {
    const REGION: Region = if DENDY { Region::Dendy } else { Region::Pal };
    const WATCHES: bool = B::WATCHES;
    const COUNTS: bool = B::COUNTS;
    const LINES: bool = B::LINES;
    const TIMED: bool = B::TIMED;
    const STEADY: bool = B::STEADY;
    const KEYED: bool = B::KEYED;
    const PLAIN: bool = B::PLAIN;
    const SEES_PPU: bool = B::SEES_PPU;

    #[inline(always)]
    fn name_table(&self, address: u16) -> &[u8; 0x400] {
        self.0.name_table(address)
    }
    #[inline(always)]
    fn pattern_bank(&self, address: u16) -> &[u8; 0x400] {
        self.0.pattern_bank(address)
    }
    #[inline(always)]
    fn places(&self, address: u16, table: u16) -> ([u8; 2], [u32; 4]) {
        self.0.places(address, table)
    }
    #[inline(always)]
    fn program(&mut self, address: u16) -> u8 {
        self.0.program(address)
    }
    #[inline(always)]
    fn program_ahead(&self, address: u16) -> Option<&[u8; 4]> {
        self.0.program_ahead(address)
    }
    #[inline(always)]
    fn read(&mut self, wires: &mut Wires, address: u16) -> Option<u8> {
        self.0.read(wires, address)
    }
    #[inline(always)]
    fn before_write(&self, now: Clock, address: u16, data: u8) -> Option<Clock> {
        self.0.before_write(now, address, data)
    }
    #[inline(always)]
    fn before_read(&self, address: u16) -> Option<Clock> {
        self.0.before_read(address)
    }
    #[inline(always)]
    fn write(&mut self, wires: &mut Wires, address: u16, data: u8) {
        self.0.write(wires, address, data);
    }
    #[inline(always)]
    fn pattern(&mut self, address: u16) -> u8 {
        self.0.pattern(address)
    }
    fn write_pattern(&mut self, address: u16, data: u8) {
        self.0.write_pattern(address, data);
    }
    #[inline(always)]
    fn name(&mut self, address: u16) -> u8 {
        self.0.name(address)
    }
    fn write_name(&mut self, address: u16, data: u8) {
        self.0.write_name(address, data);
    }
    #[inline(always)]
    fn address_changed(&mut self, wires: &mut Wires, address: u16, at: Clock) {
        self.0.address_changed(wires, address, at);
    }
    #[inline(always)]
    fn rose_again(&mut self, wires: &Wires, at: Clock) {
        self.0.rose_again(wires, at);
    }
    #[inline(always)]
    fn rises_left(&self) -> u32 {
        self.0.rises_left()
    }
    #[inline(always)]
    fn sprites_start(&mut self, wires: &mut Wires) {
        self.0.sprites_start(wires);
    }
    #[inline(always)]
    fn sprites_end(&mut self, wires: &mut Wires) {
        self.0.sprites_end(wires);
    }
    fn see_ppu(&mut self, view: View) {
        self.0.see_ppu(view);
    }
    fn needs_ppu(&self, now: Clock) -> bool {
        self.0.needs_ppu(now)
    }
    fn mask_written(&mut self, on: bool) {
        self.0.mask_written(on);
    }
    fn count_cycles(&mut self, wires: &mut Wires) {
        self.0.count_cycles(wires);
    }
    #[inline(always)]
    fn interrupts_from(&self, cycle: Clock) -> Clock {
        self.0.interrupts_from(cycle)
    }
    fn add_sound(&mut self, now: Clock, samples: &mut [i16]) {
        self.0.add_sound(now, samples);
    }
    fn set_sound_limit(&mut self, limit: Clock) {
        self.0.set_sound_limit(limit);
    }
    fn end_frame(&mut self, frame: Clock) {
        self.0.end_frame(frame);
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn state(&mut self, io: &mut StateIo) {
        self.0.state(io);
    }
    fn state_version(&self) -> u32 {
        self.0.state_version()
    }
    fn added_state(&mut self, io: &mut StateIo, version: u32, played: Played) {
        self.0.added_state(io, version, played);
    }
    fn battery(&self) -> Option<&[u8]> {
        self.0.battery()
    }
    fn battery_mut(&mut self) -> Option<&mut [u8]> {
        self.0.battery_mut()
    }
    fn load_battery(&mut self, kept: &[u8]) -> bool {
        self.0.load_battery(kept)
    }
    fn fds_side_count(&self) -> usize {
        self.0.fds_side_count()
    }
    fn fds_side(&self) -> Option<usize> {
        self.0.fds_side()
    }
    fn set_fds_side(&mut self, side: Option<usize>) {
        self.0.set_fds_side(side);
    }
    fn set_fds_fast_loading(&mut self, on: bool) {
        self.0.set_fds_fast_loading(on);
    }
    fn set_fds_auto_flip(&mut self, on: bool) {
        self.0.set_fds_auto_flip(on);
    }
}

/// NROM, mapper 0: 8, 16 or 32 KiB of program, and 8 KiB of patterns.
#[derive(Clone, Debug)]
pub struct Nrom {
    program: Box<[u8; 0x8000]>,
    patterns: Box<[u8; 0x2000]>,
    patterns_are_ram: bool,
    names: Box<[u8; 0x800]>,
    /// Which bit of a name table's address chooses between the two.
    name_bit: u32,
}

impl Nrom {
    /// The board with this in it.
    pub fn new(cartridge: &Cartridge) -> Result<Self, LoadError> {
        let mut program = Box::new([0; 0x8000]);
        match cartridge.program.len() {
            0x2000 | 0x4000 | 0x8000 => {
                for half in program.chunks_exact_mut(cartridge.program.len()) {
                    half.copy_from_slice(&cartridge.program);
                }
            }
            _ => return Err(LoadError::Size),
        }
        let mut patterns = Box::new([0; 0x2000]);
        match cartridge.patterns.len() {
            0 => {}
            0x2000 => patterns.copy_from_slice(&cartridge.patterns),
            _ => return Err(LoadError::Size),
        }
        Ok(Self {
            program,
            patterns,
            patterns_are_ram: cartridge.patterns.is_empty(),
            names: Box::new([NAMES_AT_POWER_ON; 0x800]),
            name_bit: if cartridge.side_by_side { 10 } else { 11 },
        })
    }

    #[inline(always)]
    fn name_at(&self, address: u16) -> usize {
        usize::from(address & 0x3ff | (address >> self.name_bit & 1) << 10)
    }
}

impl Board for Nrom {
    const STEADY: bool = true;
    const KEYED: bool = true;
    const PLAIN: bool = true;

    #[inline(always)]
    fn name_table(&self, address: u16) -> &[u8; 0x400] {
        let at = self.name_at(address & !0x3ff);
        self.names[at..].first_chunk().expect("a whole table")
    }
    #[inline(always)]
    fn pattern_bank(&self, address: u16) -> &[u8; 0x400] {
        let at = usize::from(address & 0x1c00);
        self.patterns[at..].first_chunk().expect("a whole bank")
    }
    #[inline(always)]
    fn places(&self, address: u16, table: u16) -> ([u8; 2], [u32; 4]) {
        let names = [address, address ^ 0x400].map(|a| (self.name_at(a) >> 10) as u8);
        (names, [0, 1, 2, 3].map(|i| u32::from(table >> 10 & 4) + i))
    }
    #[inline(always)]
    fn program(&mut self, address: u16) -> u8 {
        self.program[usize::from(address & 0x7fff)]
    }
    #[inline(always)]
    fn program_ahead(&self, address: u16) -> Option<&[u8; 4]> {
        self.program[usize::from(address & 0x7fff)..].first_chunk()
    }
    #[inline(always)]
    fn pattern(&mut self, address: u16) -> u8 {
        self.patterns[usize::from(address & 0x1fff)]
    }
    fn write_pattern(&mut self, address: u16, data: u8) {
        if self.patterns_are_ram {
            self.patterns[usize::from(address & 0x1fff)] = data;
        }
    }
    #[inline(always)]
    fn name(&mut self, address: u16) -> u8 {
        self.names[self.name_at(address)]
    }
    fn write_name(&mut self, address: u16, data: u8) {
        let at = self.name_at(address);
        self.names[at] = data;
    }
    fn state(&mut self, io: &mut StateIo) {
        io.io(&mut self.names);
        if self.patterns_are_ram {
            io.io(&mut self.patterns);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(program: u8, patterns: u8, flags: [u8; 2]) -> Vec<u8> {
        let mut file = vec![b'N', b'E', b'S', 0x1a, program, patterns, flags[0], flags[1]];
        file.resize(16 + usize::from(program) * 0x4000 + usize::from(patterns) * 0x2000, 0x11);
        file[8..16].fill(0);
        file
    }

    #[test]
    fn a_header_names_the_mapper_in_both_formats() {
        assert_eq!(Cartridge::read(&file(1, 1, [0x10, 0x40])).map(|c| c.mapper), Ok(0x41));
        let mut new = file(1, 1, [0x10, 0x48]);
        new[8] = 2;
        assert_eq!(Cartridge::read(&new).map(|c| c.mapper), Ok(0x241));
    }

    #[test]
    fn only_a_new_header_says_that_a_game_is_for_pal_or_dendy_alone() {
        for (format, timing, only) in [
            (8, 0, Region::Ntsc),
            (8, 1, Region::Pal),
            (8, 2, Region::Ntsc),
            (8, 3, Region::Dendy),
            (0, 1, Region::Ntsc),
        ] {
            let mut game = file(1, 1, [0, format]);
            game[12] = timing;
            assert_eq!(Cartridge::read(&game).map(|c| c.region), Ok(only));
        }
    }

    #[test]
    fn files_that_are_not_whole_games_are_errors_and_not_panics() {
        let whole = file(2, 1, [4, 0]);
        for length in 0..40 {
            assert!(Cartridge::read(&whole[..length]).is_err());
        }
        assert_eq!(Cartridge::read(&whole), Err(LoadError::TooShort), "its trainer is missing");
        assert_eq!(Cartridge::read(&[0; 100]), Err(LoadError::NotACartridge));
    }

    #[test]
    fn a_new_header_can_have_more_units_or_a_power_of_two() {
        assert_eq!(rom_size(2, 0, 0x4000), Some(0x8000));
        assert_eq!(rom_size(2, 1, 0x4000), Some(0x102 * 0x4000));
        // 2 to the 13th, and 3 and 7 times 2 to the 14th.
        let sizes = [0x34, 0x39, 0x3b].map(|low| rom_size(low, 15, 0x4000));
        assert_eq!(sizes, [Some(0x2000), Some(0xc000), Some(0x1_c000)]);
        assert!((0..=255).all(|low| rom_size(low, 15, 1).is_none_or(|size| size < 1 << 31)));
        assert_eq!(rom_size(0xff, 15, 1), None);
        // The smallest game, which is there four times.
        let mut game = file(0, 1, [0, 8]);
        game.extend([0x22; 0x2000]);
        (game[4], game[9]) = (0x34, 0x0f);
        let cartridge = Cartridge::read(&game).unwrap();
        assert_eq!((cartridge.program.len(), cartridge.patterns.len()), (0x2000, 0x2000));
        let mut board = Nrom::new(&cartridge).unwrap();
        assert_eq!(board.program(0x8005), board.program(0xe005));
        // The old format has no such bits.
        game[7] = 0;
        assert_eq!(Cartridge::read(&game), Err(LoadError::TooShort));
    }

    #[test]
    fn a_small_program_is_there_twice() {
        let mut cartridge = Cartridge::read(&file(1, 1, [0, 0])).unwrap();
        cartridge.program[5] = 0x99;
        let mut board = Nrom::new(&cartridge).unwrap();
        assert_eq!((board.program(0x8005), board.program(0xc005)), (0x99, 0x99));
    }

    #[test]
    fn name_tables_are_where_the_cartridge_puts_them() {
        for (side_by_side, same) in [(true, 0x800), (false, 0x400)] {
            let cartridge = Cartridge::read(&file(1, 1, [u8::from(side_by_side), 0])).unwrap();
            let mut board = Nrom::new(&cartridge).unwrap();
            board.write_name(0x2003, 7);
            assert_eq!(board.name(0x2003 + same), 7);
            assert_eq!(board.name(0x2003 + (0xc00 - same)), NAMES_AT_POWER_ON);
        }
    }

    #[test]
    fn name_tables_have_what_the_base_gives_them_when_the_console_is_turned_on() {
        let mut board = Nrom::new(&Cartridge::read(&file(1, 1, [0, 0])).unwrap()).unwrap();
        assert!((0x2000..0x3000).all(|address| board.name(address) == 0xff));
    }

    #[test]
    fn patterns_can_be_written_only_if_they_are_memory() {
        for (patterns, read) in [(1, 0x11), (0, 5)] {
            let mut board =
                Nrom::new(&Cartridge::read(&file(1, patterns, [0, 0])).unwrap()).unwrap();
            board.write_pattern(0x10, 5);
            assert_eq!(board.pattern(0x10), read);
        }
    }
}
