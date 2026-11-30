//! Chips that are MMC3 with registers of their own, which choose the part of a large cartridge
//! that MMC3's banks are in: the 8025 (mapper 176) and the AA6023 (mappers 224 and 268).
//!
//! The base has only a part of them (`NstBoardBmcFk23c`, `NstBoardBmcSuper24in1` and
//! `NstBoardWaixing`, see `ATTRIBUTION.md`). What it does not have is as in the hardware
//! documentation that each type names.

/// The 8025, mapper 176. Its registers are at `$5000-$5FFF`. Which address lines they need differs
/// between boards, and those here work with every file: see
/// <https://www.nesdev.org/wiki/INES_Mapper_176>.
///
/// An old header says no submapper. The base then chooses by the size of the program, and so does
/// this one. The base has a third board for 128 KiB of program, whose registers are two of these.
///
/// That a write to the program changes only the latch while there is one is a guess, as in the
/// base for submapper 1.
#[derive(Clone, Copy, Debug)]
pub struct C8025 {
    /// `$5xx0` to `$5xx7`. Number 4 is `$4800`, which only submapper 5 has.
    registers: [u8; 8],
    /// What was last written to the program while there is a latch.
    latch: u8,
    /// Which version it is. It never changes.
    submapper: u8,
}

forge_state::state_fields!(C8025 { registers, latch });

impl C8025 {
    /// The chip when it is turned on, if there is such a submapper. Without one it depends on the
    /// size of the program.
    pub fn of(submapper: u8, is_nes2: bool, program: usize) -> Option<Self> {
        let by_size = if program > 0x2_0000 && program < 0x20_0000 { 1 } else { 0 };
        let submapper = if is_nes2 { submapper } else { by_size };
        (submapper < 6).then_some(Self { registers: [0; 8], latch: 0, submapper })
    }

    /// Forgets its registers, as after a reset.
    pub fn reset(&mut self) {
        (self.registers, self.latch) = ([0; 8], 0);
    }

    /// Whether this is a write to `$A001` that sets up the memory, if it is like this now.
    /// Only submapper 2 has that.
    fn has_memory(self, protect: u8) -> bool {
        self.submapper == 2 && protect & 0x20 != 0
    }

    /// Which 8 KiB of memory are at `$6000`, when `$A001` is like this.
    pub fn work_bank(self, protect: u8) -> usize {
        if self.has_memory(protect) { usize::from(protect & 3) } else { 0 }
    }

    /// Whether the memory cannot be written.
    pub fn is_protected(self, protect: u8) -> bool {
        protect & 0x40 != 0 && !self.has_memory(protect)
    }

    /// Where in memory this address is, if it is memory and not the registers: the second half of
    /// the third 8 KiB.
    pub fn memory_at(self, protect: u8, address: u16) -> Option<usize> {
        (self.has_memory(protect) && protect & 0x40 == 0 && address & 0xf000 == 0x5000)
            .then(|| 0x5000 | usize::from(address & 0xfff))
    }

    /// Whether one name table can be seen everywhere.
    pub fn has_one_screen(self, protect: u8) -> bool {
        self.has_memory(protect)
    }

    /// Writes one of its registers, and says whether there is one.
    pub fn write(&mut self, protect: u8, address: u16, data: u8) -> bool {
        let last = if self.submapper == 3 { 7 } else { 3 };
        let register = match address {
            0x5000..0x6000 if self.memory_at(protect, address).is_some() => return false,
            0x5000..0x6000 if address & 0x10 != 0 => address & last,
            0x4800..0x5000 if self.submapper == 5 => 4,
            _ => return false,
        };
        self.registers[usize::from(register)] = data;
        true
    }

    /// Whether the four more registers for banks are there, and so MMC3's fixed banks are not.
    pub fn is_extended(self) -> bool {
        matches!(self.submapper, 1 | 2) && self.registers[3] & 2 != 0
    }

    /// Whether writes to the program go to a latch, and not to MMC3.
    pub fn has_latch(self) -> bool {
        let mode = self.registers[0];
        mode & 7 == 5 && !self.is_extended() || self.submapper == 1 && mode & 0x40 != 0
    }

    /// Writes the latch.
    pub fn write_latch(&mut self, data: u8) {
        self.latch = data;
    }

    /// Which 8 KiB of the program is here, when MMC3 chooses this one.
    pub fn program(self, slot: usize, bank: u8) -> usize {
        let [mode, program, pattern, ..] = self.registers.map(usize::from);
        let (base, above) = match self.submapper {
            2 => {
                let low = mode >> 3 & 1 | mode >> 6 & 2;
                (program & 0x7f, (low | pattern >> 4 & 0xc | pattern >> 1 & 0x10) << 7)
            }
            3 => (program & 0x7f, usize::from(self.registers[5] & 0xf) << 7),
            4 => (program & 0x7f, pattern >> 7 << 7),
            5 => (program & 0x1f, usize::from(self.registers[4] & 0x3f) << 5),
            _ => (program & 0x7f, 0),
        };
        // Both are banks of 16 KiB.
        let base = base | above;
        let wide = self.is_extended() || matches!(self.submapper, 1 | 3);
        let of_mmc3 = |mask: usize| (base << 1) & !mask | usize::from(bank) & mask;
        let latched = if slot < 2 { usize::from(self.latch & 7) } else { 7 };
        match mode & 7 {
            _ if self.is_extended() => of_mmc3(0xff),
            0 => of_mmc3(if wide { 0xff } else { 0x3f }),
            1 => of_mmc3(0x1f),
            2 => of_mmc3(0x0f),
            3 => base << 1 | slot & 1,
            4 => (base & !1) << 1 | slot,
            // The last two are not known.
            _ => (base & !7 | latched) << 1 | slot & 1,
        }
    }

    /// Which KiB of the patterns is here, when MMC3 chooses this one, and whether that is of the
    /// memory.
    pub fn pattern(self, protect: u8, slot: usize, bank: u8) -> (bool, usize) {
        let [mode, _, base, ..] = self.registers.map(usize::from);
        let small = mode & 0x10 != 0;
        let base = base << 3;
        let bank = if mode & 0x40 == 0 {
            let mask = if small { 0x7f } else { 0xff };
            base & !mask | usize::from(bank) & mask
        } else {
            let latched = self.submapper == 1 && mode & 0x20 == 0;
            let mask = if !latched {
                0
            } else if small {
                0x08
            } else {
                0x18
            };
            base & !mask | usize::from(self.latch) << 3 & mask | slot
        };
        let high = if self.submapper == 3 { usize::from(self.registers[6] & 0xf) << 11 } else { 0 };
        let memory = match self.submapper {
            0 | 1 => mode & 0x20 != 0,
            _ => self.has_memory(protect) && protect & 4 != 0 && bank < 8,
        };
        (memory, high | bank)
    }
}

/// The AA6023 (SMD132 and SMD133), mapper 268, and 224, which has it too. Its registers are beside
/// or over the memory, and do not change it: see <https://www.nesdev.org/wiki/NES_2.0_Mapper_268>.
///
/// Submappers 6 to 9 are not here: patterns choose the program's chip, or can be protected. Nor are
/// the modes that no game is known to use, where MMC3's fixed banks are 0 or it chooses as UNROM
/// does, and memory at `$5000`. How the mask of `$xxx2` applies is the page's word for it, and no
/// game showed it.
#[derive(Clone, Copy, Debug)]
pub struct Aa6023 {
    registers: [u8; 8],
    /// Which version it is. It never changes.
    submapper: u8,
}

forge_state::state_fields!(Aa6023 { registers });

impl Aa6023 {
    /// The chip when it is turned on, if this submapper is here.
    pub fn of(submapper: u8) -> Option<Self> {
        matches!(submapper, 0..6 | 10 | 11).then_some(Self { registers: [0; 8], submapper })
    }

    /// Forgets its registers, as after a reset.
    pub fn reset(&mut self) {
        self.registers = [0; 8];
    }

    /// Writes one of its registers, if there is one at this address, and says whether it did.
    pub fn write(&mut self, address: u16, data: u8) -> bool {
        let there = match self.submapper {
            s if s & 1 != 0 => 0x5000,
            2 => 0x7000,
            _ => 0x6000,
        };
        let register = usize::from(address & 7);
        if address & 0xf000 != there
            || register != 2 && self.registers[3] & 0x90 == 0x80
            || register > 5
        {
            return false;
        }
        self.registers[register] = match self.registers[register] {
            // These bits are locked.
            old if register == 2 && old & 0x80 != 0 => old & 0xf0 | data & 0x0f,
            _ => data,
        };
        true
    }

    /// Whether it chooses the banks itself, and MMC3 does not.
    fn is_direct(self) -> bool {
        self.registers[3] & 0x10 != 0
    }

    /// Two bits that choose a part of both ROMs. Submappers 10 and 11 have something else there.
    fn above(self) -> usize {
        if self.submapper < 10 { usize::from(self.registers[0] >> 4 & 3) } else { 0 }
    }

    /// Which 8 KiB of the program is here, when MMC3 chooses this one.
    pub fn program(self, slot: usize, bank: u8) -> usize {
        let [first, second, _, third, ..] = self.registers.map(usize::from);
        // Address lines 20, and 21 to 24.
        let above = self.above();
        let (line_20, above, whole) = match self.submapper {
            2 | 3 => {
                let above = second >> 2 & 1 | second & 2 | above << 2;
                (second >> 3 & 1, above, second & 0x10 == 0)
            }
            4 | 5 => (first >> 4 & 1, first >> 5 & 1, second & 2 != 0),
            _ => (second >> 4 & 1, second >> 2 & 3 | above << 2, second & 2 != 0),
        };
        let offset = (first & 7 | line_20 << 3) << 4;
        let mask = (first >> 6 & 1 | second >> 6 & 2 | !second >> 4 & 4 | !second >> 2 & 8) << 4;
        let mut bank = above << 8 | usize::from(bank) & !mask | offset & mask;
        if self.is_direct() {
            let half = if whole { slot >> 1 } else { third >> 1 & 1 };
            bank = bank & !0xf | third & 0xc | half << 1 | slot & 1;
        }
        bank
    }

    /// Which KiB of the patterns is here, when MMC3 chooses this one, and whether that is of the
    /// memory.
    pub fn pattern(self, slot: usize, bank: u8) -> (bool, usize) {
        let [first, _, second, third, fourth, ..] = self.registers.map(usize::from);
        let mixed = fourth & 1 != 0 && (usize::from(bank) ^ fourth) & 0xfe == 0;
        let mut bank = usize::from(bank);
        if first & 0x80 != 0 {
            bank = bank & 0x7f | (first & 8) << 4;
        }
        if third & 0x10 != 0 {
            let allowed = second >> 3 & 0xe | 1;
            bank = bank & 0x80 | (second & 0xf & allowed) << 3 | slot;
        }
        let mut above = self.above();
        if matches!(self.submapper, 4 | 5) {
            above |= (first >> 1 & 3) << 2;
        }
        (mixed, above << 8 | bank)
    }

    /// Which name table is seen everywhere, if one is.
    pub fn one_screen(self) -> Option<u8> {
        (self.submapper >= 10 && self.registers[0] & 0x20 == 0)
            .then_some(self.registers[0] >> 4 & 1)
    }
}
