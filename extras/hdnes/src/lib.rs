//! Mesen-style HDNes pack loader and framebuffer processor for `nesemu`.
//!
//! Reads `hires.txt` along with referenced image sheets and audio replacement tracks through a
//! companion-file lookup closure (connecting seamlessly to `forge-app`'s `Start::companions()`
//! on desktop, libretro, ZIP bundles, and WebAssembly).
//!
//! Zero external dependencies, `#![forbid(unsafe_code)]`, and a strict zero-cost no-op whenever
//! disabled or when no `hires.txt` pack is present alongside the ROM.
#![forbid(unsafe_code)]

use std::sync::Arc;

/// Parsed `<overscan>` margins declared in `hires.txt`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PackOverscan {
    /// Pixels to crop from the top edge.
    pub top: usize,
    /// Pixels to crop from the right edge.
    pub right: usize,
    /// Pixels to crop from the bottom edge.
    pub bottom: usize,
    /// Pixels to crop from the left edge.
    pub left: usize,
}

/// An image sheet referenced by `<img>` in `hires.txt`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageAsset {
    /// Relative path declared in `hires.txt`.
    pub path: String,
    /// Raw file bytes (e.g. PNG) when present in companions.
    pub bytes: Option<Arc<[u8]>>,
    /// Image dimensions parsed from PNG IHDR when available.
    pub dimensions: Option<(u32, u32)>,
}

/// A tile replacement rule parsed from `<tile>` in `hires.txt`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TileRule {
    /// Index into [`HdNesPack::images`].
    pub image_index: usize,
    /// Tile identifier (CHR index or raw tile hex key).
    pub tile_key: String,
    /// Comma-separated NES palette indices.
    pub palette_key: String,
    /// X coordinate in pixels inside the sheet.
    pub x: u32,
    /// Y coordinate in pixels inside the sheet.
    pub y: u32,
    /// Brightness multiplier in percent (default `100`).
    pub brightness: u16,
    /// Whether this entry is the default fallback tile (`Y`).
    pub is_default: bool,
}

/// A `<bgm>` or `<sfx>` audio replacement entry parsed from `hires.txt`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioTrack {
    /// Album/track ID or sound effect index.
    pub id: String,
    /// Relative audio filename declared in `hires.txt`.
    pub filename: String,
    /// Whether this entry is a looping background track (`true`) or SFX (`false`).
    pub is_bgm: bool,
    /// Raw audio bytes if mounted as a companion file.
    pub bytes: Option<Arc<[u8]>>,
}

/// Parsed Mesen / HDNes pack metadata and loaded companion assets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HdNesPack {
    /// Pack format version from `<ver>` (defaults to `100`).
    pub version: u32,
    /// Upscale factor from `<scale>` clamped to `1..=4`.
    pub scale: usize,
    /// Image sheets declared via `<img>`.
    pub images: Vec<ImageAsset>,
    /// Tile replacement entries declared via `<tile>`.
    pub tiles: Vec<TileRule>,
    /// Background music and sound effect replacement tracks (`<bgm>` / `<sfx>`).
    pub audio_tracks: Vec<AudioTrack>,
    /// Optional overscan margins declared via `<overscan>`.
    pub overscan: PackOverscan,
    /// Optional `<options>` flags.
    pub options: Vec<String>,
}

impl HdNesPack {
    /// Loads a Mesen-style HDNes pack from companion files using `list` and `read`.
    ///
    /// Returns `None` with zero allocations when no `hires.txt` file exists in companions.
    #[must_use]
    pub fn from_companions<L, R>(list: L, mut read: R) -> Option<Self>
    where
        L: FnOnce() -> Vec<String>,
        R: FnMut(&str) -> Option<Arc<[u8]>>,
    {
        let (hires_path, hires_bytes) = if let Some(bytes) = read("hires.txt") {
            ("hires.txt".to_owned(), bytes)
        } else {
            let found =
                list().into_iter().find(|name| basename_eq_ignore_ascii_case(name, "hires.txt"))?;
            let bytes = read(&found)?;
            (found, bytes)
        };
        let prefix = dir_prefix(&hires_path);
        let text = std::str::from_utf8(&hires_bytes).ok()?;
        Some(Self::parse(text, |rel| {
            if !prefix.is_empty() {
                let joined = format!("{prefix}/{rel}");
                if let Some(bytes) = read(&joined) {
                    return Some(bytes);
                }
            }
            read(rel)
        }))
    }

    /// Parses a `hires.txt` manifest and resolves referenced assets via `read_asset`.
    #[must_use]
    pub fn parse<R>(text: &str, mut read_asset: R) -> Self
    where
        R: FnMut(&str) -> Option<Arc<[u8]>>,
    {
        let mut pack = Self {
            version: 100,
            scale: 1,
            images: Vec::new(),
            tiles: Vec::new(),
            audio_tracks: Vec::new(),
            overscan: PackOverscan::default(),
            options: Vec::new(),
        };

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = strip_tag(line, "<ver>") {
                if let Ok(v) = rest.trim().parse::<u32>() {
                    pack.version = v;
                }
                continue;
            }
            if let Some(rest) = strip_tag(line, "<scale>") {
                if let Ok(s) = rest.trim().parse::<usize>() {
                    pack.scale = s.clamp(1, 4);
                }
                continue;
            }
            if let Some(rest) = strip_tag(line, "<img>") {
                let path = rest.trim().to_owned();
                if !path.is_empty() {
                    let bytes = read_asset(&path);
                    let dimensions = bytes.as_deref().and_then(parse_png_dimensions);
                    pack.images.push(ImageAsset { path, bytes, dimensions });
                }
                continue;
            }
            if let Some(rest) = strip_tag(line, "<tile>") {
                if let Some(rule) = parse_tile_rule(rest) {
                    pack.tiles.push(rule);
                }
                continue;
            }
            if let Some(rest) = strip_tag(line, "<bgm>") {
                if let Some(mut track) = parse_audio_track(rest, true) {
                    track.bytes = read_asset(&track.filename);
                    pack.audio_tracks.push(track);
                }
                continue;
            }
            if let Some(rest) = strip_tag(line, "<sfx>") {
                if let Some(mut track) = parse_audio_track(rest, false) {
                    track.bytes = read_asset(&track.filename);
                    pack.audio_tracks.push(track);
                }
                continue;
            }
            if let Some(rest) = strip_tag(line, "<overscan>") {
                let mut parts = rest.split(',').filter_map(|p| p.trim().parse::<usize>().ok());
                if let (Some(top), Some(right), Some(bottom), Some(left)) =
                    (parts.next(), parts.next(), parts.next(), parts.next())
                {
                    pack.overscan = PackOverscan { top, right, bottom, left };
                }
                continue;
            }
            if let Some(rest) = strip_tag(line, "<options>") {
                for flag in rest.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    pack.options.push(flag.to_owned());
                }
            }
        }

        pack
    }

    /// Number of image sheets whose companion bytes were successfully resolved.
    #[must_use]
    pub fn loaded_image_count(&self) -> usize {
        self.images.iter().filter(|img| img.bytes.is_some()).count()
    }
}

/// Runtime HDNes pack controller.
///
/// Strictly zero-cost when disabled or when no pack is present.
#[derive(Clone, Debug, Default)]
pub struct HdNes {
    enabled: bool,
    pack: Option<HdNesPack>,
}

impl HdNes {
    /// Creates an inactive controller with no loaded pack.
    #[must_use]
    pub const fn new() -> Self {
        Self { enabled: false, pack: None }
    }

    /// Loads a pack from companion files if `hires.txt` is present.
    #[must_use]
    pub fn from_companions<L, R>(list: L, read: R) -> Self
    where
        L: FnOnce() -> Vec<String>,
        R: FnMut(&str) -> Option<Arc<[u8]>>,
    {
        Self { enabled: false, pack: HdNesPack::from_companions(list, read) }
    }

    /// Turns HD pack processing on or off.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Returns `true` only when enabled AND a valid pack is loaded.
    #[inline]
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.enabled && self.pack.is_some()
    }

    /// Returns the loaded pack metadata, if any.
    #[must_use]
    pub const fn pack(&self) -> Option<&HdNesPack> {
        self.pack.as_ref()
    }

    /// Active integer scale factor (`1` when disabled or no pack is loaded).
    #[inline]
    #[must_use]
    pub fn scale(&self) -> usize {
        if self.enabled { self.pack.as_ref().map_or(1, |p| p.scale) } else { 1 }
    }

    /// Processes an RGBA8 frame when an HD pack is active and scales above `1x`.
    ///
    /// Returns `None` immediately with zero allocations when disabled, when no pack is loaded,
    /// or when the pack scale is `1`.
    pub fn apply_rgba(
        &self,
        src: &[u8],
        width: usize,
        height: usize,
        dst: &mut Vec<u8>,
    ) -> Option<(usize, usize)> {
        if !self.enabled {
            return None;
        }
        let pack = self.pack.as_ref()?;
        let scale = pack.scale;
        if scale <= 1 || width == 0 || height == 0 {
            return None;
        }
        let required = width.checked_mul(height)?.checked_mul(4)?;
        if src.len() < required {
            return None;
        }

        let out_w = width * scale;
        let out_h = height * scale;
        dst.clear();
        dst.resize(out_w * out_h * 4, 0);

        let src_stride = width * 4;
        let dst_stride = out_w * 4;
        for y in 0..height {
            let src_row = &src[y * src_stride..(y + 1) * src_stride];
            let first_out_row = y * scale * dst_stride;
            let row_slice = &mut dst[first_out_row..first_out_row + dst_stride];
            for (x, px) in src_row.as_chunks::<4>().0.iter().enumerate() {
                let base = x * scale * 4;
                for s in 0..scale {
                    let off = base + s * 4;
                    row_slice[off..off + 4].copy_from_slice(px);
                }
            }
            for sy in 1..scale {
                let dst_off = (y * scale + sy) * dst_stride;
                dst.copy_within(first_out_row..first_out_row + dst_stride, dst_off);
            }
        }
        Some((out_w, out_h))
    }
}

fn strip_tag<'a>(line: &'a str, tag: &str) -> Option<&'a str> {
    if line.len() >= tag.len() && line[..tag.len()].eq_ignore_ascii_case(tag) {
        Some(&line[tag.len()..])
    } else {
        None
    }
}

fn basename_eq_ignore_ascii_case(path: &str, expected: &str) -> bool {
    let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
    base.eq_ignore_ascii_case(expected)
}

fn dir_prefix(path: &str) -> &str {
    path.rsplit_once(['/', '\\']).map_or("", |(dir, _)| dir)
}

fn parse_tile_rule(rest: &str) -> Option<TileRule> {
    let parts: Vec<&str> = rest.split(',').map(str::trim).collect();
    if parts.len() < 5 {
        return None;
    }
    let image_index = parts[0].parse::<usize>().ok()?;
    let tile_key = parts[1].to_owned();
    let palette_key = parts[2].to_owned();
    let x = parts[3].parse::<u32>().ok()?;
    let y = parts[4].parse::<u32>().ok()?;
    let brightness = parts
        .get(5)
        .and_then(|s| s.parse::<f32>().ok())
        .map_or(100, |b| (b * 100.0).round().clamp(0.0, 200.0) as u16);
    let is_default = parts.get(6).is_some_and(|s| s.eq_ignore_ascii_case("Y"));
    Some(TileRule { image_index, tile_key, palette_key, x, y, brightness, is_default })
}

fn parse_audio_track(rest: &str, is_bgm: bool) -> Option<AudioTrack> {
    let parts: Vec<&str> = rest.split(',').map(str::trim).collect();
    if parts.len() < 2 {
        return None;
    }
    let id = parts[0].to_owned();
    let filename = parts.last()?.to_owned();
    if id.is_empty() || filename.is_empty() {
        return None;
    }
    Some(AudioTrack { id, filename: filename.to_string(), is_bgm, bytes: None })
}

/// Parses `(width, height)` from a PNG IHDR chunk without any external crates.
fn parse_png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.len() < 24 || bytes[..8] != PNG_SIG || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    (width > 0 && height > 0).then_some((width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_png(width: u32, height: u32) -> Arc<[u8]> {
        let mut data = Vec::with_capacity(24);
        data.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        data.extend_from_slice(&13u32.to_be_bytes());
        data.extend_from_slice(b"IHDR");
        data.extend_from_slice(&width.to_be_bytes());
        data.extend_from_slice(&height.to_be_bytes());
        Arc::from(data)
    }

    #[test]
    fn missing_hires_txt_is_none_and_zero_cost() {
        let hd = HdNes::from_companions(Vec::new, |_| None);
        assert!(!hd.is_active());
        assert_eq!(hd.scale(), 1);
        let src = [1, 2, 3, 255];
        let mut dst = Vec::new();
        assert_eq!(hd.apply_rgba(&src, 1, 1, &mut dst), None);
        assert_eq!(dst.capacity(), 0);
    }

    #[test]
    fn parses_hires_manifest_images_tiles_audio_and_scales_only_when_enabled() {
        let manifest = "\
# Sample Mesen HDNes pack
<ver>106
<scale>2
<img>sheet0.png
<overscan>8,0,8,0
<options>disableSpriteLimit
<tile>0,1A,0F010203,16,32,1,Y
<bgm>1,0,title.ogg
<sfx>2,jump.ogg
";
        let png = fake_png(256, 256);
        let bgm = Arc::from(&b"OggS"[..]);
        let mut hd = HdNes::from_companions(
            || vec!["pack/hires.txt".into(), "pack/sheet0.png".into(), "pack/title.ogg".into()],
            |name| match name {
                "pack/hires.txt" => Some(Arc::from(manifest.as_bytes())),
                "pack/sheet0.png" => Some(Arc::clone(&png)),
                "pack/title.ogg" => Some(Arc::clone(&bgm)),
                _ => None,
            },
        );

        let pack = hd.pack().expect("pack loaded");
        assert_eq!(pack.version, 106);
        assert_eq!(pack.scale, 2);
        assert_eq!(pack.loaded_image_count(), 1);
        assert_eq!(pack.images[0].dimensions, Some((256, 256)));
        assert_eq!(pack.tiles.len(), 1);
        assert!(pack.tiles[0].is_default);
        assert_eq!(pack.audio_tracks.len(), 2);
        assert!(pack.audio_tracks[0].is_bgm);
        assert!(pack.audio_tracks[0].bytes.is_some());
        assert!(!pack.audio_tracks[1].is_bgm);
        assert_eq!(pack.overscan, PackOverscan { top: 8, right: 0, bottom: 8, left: 0 });
        assert_eq!(pack.options, vec!["disableSpriteLimit"]);

        // Disabled by default: zero allocations, no-op.
        let src = [10, 20, 30, 255, 40, 50, 60, 255];
        let mut dst = Vec::new();
        assert!(!hd.is_active());
        assert_eq!(hd.apply_rgba(&src, 2, 1, &mut dst), None);
        assert_eq!(dst.capacity(), 0);

        // Enabled: scales 2x cleanly.
        hd.set_enabled(true);
        assert!(hd.is_active());
        assert_eq!(hd.apply_rgba(&src, 2, 1, &mut dst), Some((4, 2)));
        assert_eq!(dst.len(), 4 * 2 * 4);
        assert_eq!(&dst[0..8], &[10, 20, 30, 255, 10, 20, 30, 255]);
        assert_eq!(&dst[8..16], &[40, 50, 60, 255, 40, 50, 60, 255]);
        assert_eq!(&dst[16..32], &dst[0..16]);
    }
}
