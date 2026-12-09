//! Famicom Disk System (FDS) disk image parsing, physical bitstream layout, and Ricoh 2C33 CRC-16.
//!
//! Supports `.fds` files (with or without the 16-byte fwNES `"FDS\x1a"` header, 65,500 bytes per
//! side) and `.qd` files (65,536 bytes per side with stored CRCs). Physical side layout and CRC-16
//! follow Nestopia's `NstFds.cpp` and the NESdev Wiki's FDS disk format documentation.

use crate::board::LoadError;

/// Logical bytes per side in a `.fds` image (blocks without gaps or CRCs).
pub const SIDE_FDS_SIZE: usize = 65_500;
/// Logical bytes per side in a `.qd` image (blocks with 2-byte CRCs, without gaps).
pub const SIDE_QD_SIZE: usize = 65_536;
/// Lead-in gap before Block 1: ~28,300 zero bits (~3,538 bytes).
pub const LEAD_IN_GAP: usize = 3_538;
/// Gap between consecutive blocks: ~976 zero bits (~122 bytes).
pub const INTER_BLOCK_GAP: usize = 122;
/// Minimum physical byte capacity of one disk side (leaves room for file appends).
pub const PHYSICAL_SIDE_LEN: usize = 80_000;
/// Standard FDS Block 1 verification signature (`*NINTENDO-HVC*`).
const DISK_SIG: &[u8; 15] = b"\x01*NINTENDO-HVC*";

/// Advances the Ricoh 2C33 hardware CRC-16 shift register by one byte (LSB-first, poly `0x8408`).
#[inline]
#[must_use]
pub fn crc16_step(mut crc: u16, byte: u8) -> u16 {
    for bit_index in 0..8 {
        let bit = u16::from((byte >> bit_index) & 1);
        let carry = crc & 1 != 0;
        crc = (crc >> 1) | (bit << 15);
        if carry {
            crc ^= 0x8408;
        }
    }
    crc
}

/// Computes the 16-bit FDS block CRC (including the leading `$80` gap-end marker and 2 zero flush
/// bytes). Feeding `0x80`, `data`, `crc as u8`, `(crc >> 8) as u8` into [`crc16_step`] starting
/// from `0` yields `0`.
#[must_use]
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc = crc16_step(0, 0x80);
    for &byte in data {
        crc = crc16_step(crc, byte);
    }
    crc = crc16_step(crc, 0);
    crc16_step(crc, 0)
}

/// Whether `file` is a recognized FDS (`.fds` headered/headerless) or Quick Disk (`.qd`) image.
#[must_use]
pub fn is_fds(file: &[u8]) -> bool {
    if file.starts_with(b"FDS\x1a") {
        return file.len() >= 16 + SIDE_FDS_SIZE;
    }
    if file.len() >= SIDE_FDS_SIZE
        && file.len().is_multiple_of(SIDE_FDS_SIZE)
        && file.starts_with(DISK_SIG)
    {
        return true;
    }
    file.len() >= SIDE_QD_SIZE
        && file.len().is_multiple_of(SIDE_QD_SIZE)
        && file.starts_with(DISK_SIG)
}

/// Returns the disk image data without any 16-byte fwNES `"FDS\x1a"` header, for game ID hashing.
#[must_use]
pub fn body(file: &[u8]) -> &[u8] {
    if file.starts_with(b"FDS\x1a") { file.get(16..).unwrap_or_default() } else { file }
}

/// A parsed multi-sided FDS disk image in physical byte-stream form.
#[derive(Clone, Debug)]
pub struct DiskImage {
    /// Physical byte streams for each disk side (Disk 1 Side A = 0, Side B = 1, ...).
    pub sides: Vec<Vec<u8>>,
}

impl DiskImage {
    /// Parses a `.fds` (headered or headerless) or `.qd` file into physical disk sides.
    ///
    /// # Errors
    /// Returns [`LoadError::NotACartridge`] if the file is not an FDS/QD image, or
    /// [`LoadError::TooShort`] if the file is truncated.
    pub fn parse(file: &[u8]) -> Result<Self, LoadError> {
        let (raw_body, side_size, has_crc, expected_sides) = if file.starts_with(b"FDS\x1a") {
            let (header, rest) = file.split_at_checked(16).ok_or(LoadError::TooShort)?;
            let declared = usize::from(header[4]);
            let count = if declared > 0 { declared } else { rest.len() / SIDE_FDS_SIZE };
            if count == 0 || rest.len() < count * SIDE_FDS_SIZE {
                return Err(LoadError::TooShort);
            }
            (rest, SIDE_FDS_SIZE, false, count)
        } else if file.len() >= SIDE_FDS_SIZE
            && file.len().is_multiple_of(SIDE_FDS_SIZE)
            && file.starts_with(DISK_SIG)
        {
            (file, SIDE_FDS_SIZE, false, file.len() / SIDE_FDS_SIZE)
        } else if file.len() >= SIDE_QD_SIZE
            && file.len().is_multiple_of(SIDE_QD_SIZE)
            && file.starts_with(DISK_SIG)
        {
            (file, SIDE_QD_SIZE, true, file.len() / SIDE_QD_SIZE)
        } else {
            return Err(LoadError::NotACartridge);
        };

        let mut sides = Vec::with_capacity(expected_sides);
        for index in 0..expected_sides {
            let start = index * side_size;
            let slice = &raw_body[start..start + side_size];
            sides.push(build_physical_side(slice, has_crc));
        }
        Ok(Self { sides })
    }

    /// Rebuilds the logical `.fds` bytes (`sides.len() * SIDE_FDS_SIZE`) for save persistence.
    #[must_use]
    pub fn to_fds_sides(sides: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::with_capacity(sides.len() * SIDE_FDS_SIZE);
        for side in sides {
            out.extend_from_slice(&extract_logical_side(side));
        }
        out
    }

    /// Rebuilds physical disk sides from a saved logical `.fds` buffer.
    #[must_use]
    pub fn from_fds_sides(saved: &[u8], count: usize) -> Option<Vec<Vec<u8>>> {
        if saved.len() != count * SIDE_FDS_SIZE {
            return None;
        }
        let mut sides = Vec::with_capacity(count);
        for chunk in saved.as_chunks::<SIDE_FDS_SIZE>().0 {
            sides.push(build_physical_side(chunk, false));
        }
        Some(sides)
    }
}

/// Converts one logical `.fds` or `.qd` side into a physical byte stream with gaps, `$80` block
/// start markers, and 16-bit CRCs.
#[must_use]
pub fn build_physical_side(src: &[u8], has_crc: bool) -> Vec<u8> {
    let mut raw = Vec::with_capacity(PHYSICAL_SIDE_LEN);
    raw.resize(LEAD_IN_GAP, 0);

    let mut pos = 0usize;
    let mut last_file_size = 0usize;
    let crc_extra = if has_crc { 2 } else { 0 };

    while pos < src.len() {
        let block_type = src[pos];
        let block_len = match block_type {
            0x01 => 56,
            0x02 => 2,
            0x03 => 16,
            0x04 => 1 + last_file_size,
            _ => break,
        };
        let available = src.len().saturating_sub(pos + crc_extra);
        if block_len == 0 || block_len > available {
            break;
        }
        let block = &src[pos..pos + block_len];
        if block_type == 0x03 {
            last_file_size = usize::from(u16::from_le_bytes([block[13], block[14]]));
        }

        raw.push(0x80);
        raw.extend_from_slice(block);
        if has_crc {
            let stored = &src[pos + block_len..pos + block_len + 2];
            if stored == [0, 0] {
                raw.extend_from_slice(&crc16(block).to_le_bytes());
            } else {
                raw.extend_from_slice(stored);
            }
        } else {
            raw.extend_from_slice(&crc16(block).to_le_bytes());
        }
        raw.resize(raw.len() + INTER_BLOCK_GAP, 0);
        pos += block_len + crc_extra;
    }

    let target_len = PHYSICAL_SIDE_LEN.max(raw.len() + 256);
    raw.resize(target_len, 0);
    raw
}

/// Extracts logical `.fds` block data (65,500 bytes, without gaps or CRCs) from a physical stream.
#[must_use]
pub fn extract_logical_side(raw: &[u8]) -> [u8; SIDE_FDS_SIZE] {
    let mut out = [0u8; SIDE_FDS_SIZE];
    let mut out_pos = 0usize;
    let mut pos = 0usize;
    let mut last_file_size = 0usize;

    while pos < raw.len() && out_pos < SIDE_FDS_SIZE {
        // Skip zero gap bytes until the `$80` block-start marker.
        while pos < raw.len() && raw[pos] == 0 {
            pos += 1;
        }
        if pos >= raw.len() {
            break;
        }
        if raw[pos] != 0x80 {
            pos += 1;
            continue;
        }
        pos += 1;
        if pos >= raw.len() {
            break;
        }
        let block_type = raw[pos];
        let block_len = match block_type {
            0x01 => 56,
            0x02 => 2,
            0x03 => 16,
            0x04 => 1 + last_file_size,
            _ => break,
        };
        if pos + block_len > raw.len() || out_pos + block_len > SIDE_FDS_SIZE {
            break;
        }
        let block = &raw[pos..pos + block_len];
        if block_type == 0x03 {
            last_file_size = usize::from(u16::from_le_bytes([block[13], block[14]]));
        }
        out[out_pos..out_pos + block_len].copy_from_slice(block);
        out_pos += block_len;
        // Skip block + 2-byte CRC.
        pos = (pos + block_len + 2).min(raw.len());
    }
    out
}

/// Reads the display label for a disk side index (`"Disk 1 Side A"`, `"Disk 1 Side B"`, ...).
#[must_use]
pub fn side_label(index: usize) -> String {
    let disk = index / 2 + 1;
    let side = if index.is_multiple_of(2) { 'A' } else { 'B' };
    format!("Disk {disk} Side {side}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc16_checks_to_zero_when_shifted_with_stored_bytes() {
        let mut block1 = [0u8; 56];
        block1[..15].copy_from_slice(DISK_SIG);
        block1[15] = 0x01; // Nintendo
        block1[16..20].copy_from_slice(b"ZEL ");

        let expected = crc16(&block1);
        assert_ne!(expected, 0);

        let mut check = crc16_step(0, 0x80);
        for &b in &block1 {
            check = crc16_step(check, b);
        }
        let [lo, hi] = expected.to_le_bytes();
        check = crc16_step(check, lo);
        check = crc16_step(check, hi);
        assert_eq!(check, 0);
    }

    #[test]
    fn fds_side_roundtrips_through_physical_stream() {
        let mut logical = vec![0u8; SIDE_FDS_SIZE];
        logical[..15].copy_from_slice(DISK_SIG);
        logical[56] = 0x02;
        logical[57] = 0x01;
        logical[58] = 0x03;
        logical[58 + 13] = 4; // size = 4
        logical[58 + 14] = 0;
        logical[74] = 0x04;
        logical[75..79].copy_from_slice(&[0xde, 0xad, 0xbe, 0xef]);

        let phys = build_physical_side(&logical, false);
        assert_eq!(phys[LEAD_IN_GAP], 0x80);
        assert_eq!(&phys[LEAD_IN_GAP + 1..LEAD_IN_GAP + 16], DISK_SIG);

        let roundtrip = extract_logical_side(&phys);
        assert_eq!(&roundtrip[..79], &logical[..79]);
    }

    #[test]
    fn parses_headered_and_headerless_fds_images() {
        let mut raw = vec![0u8; 16 + SIDE_FDS_SIZE];
        raw[..4].copy_from_slice(b"FDS\x1a");
        raw[4] = 1;
        raw[16..31].copy_from_slice(DISK_SIG);
        assert!(is_fds(&raw));
        assert!(is_fds(&raw[16..]));

        let parsed_h = DiskImage::parse(&raw).unwrap();
        let parsed_no_h = DiskImage::parse(&raw[16..]).unwrap();
        assert_eq!(parsed_h.sides.len(), 1);
        assert_eq!(parsed_h.sides, parsed_no_h.sides);
    }
}
