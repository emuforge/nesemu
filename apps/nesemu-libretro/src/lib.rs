//! nesemu as a loadable core library: exports both libretro (`retro_*`) and emuforge C
//! (`emuforge_*`) interfaces over the core that nesemu's app plays.

use std::path::Path;

use forge_c::forge_app::files;
use forge_c::{Assets, Identity};

const ASSETS: Assets = Assets {
    system_id: "nes",
    system_name: "Nintendo Entertainment System",
    controller_svg: Some(include_str!("../../../assets/controller/nesemu-controller.svg")),
    controller_layout: Some(include_str!("../../../assets/controller/nesemu-layout.toml")),
    icon_png: Some(include_bytes!("../../../packaging/linux/nesemu.png")),
    license: "GPL-3.0-or-later",
    repository: "emuforge/nesemu",
    identify: Some(identify),
};

fn identify(path: &Path) -> Result<Identity, String> {
    let data = files::read_game(path, nesemu::EMULATOR.files)?;
    let (body, header_skip) = if data.starts_with(b"NES\x1a") || data.starts_with(b"FDS\x1a") {
        (data.get(16..).ok_or("there is no game in it")?, 16)
    } else if !data.is_empty() {
        (data.as_slice(), 0)
    } else {
        return Err("there is no game in it".into());
    };
    Ok(Identity { id: files::game_id(body), header_skip, ..Identity::default() })
}

forge_libretro::export!(nesemu::CORE);
forge_c::export!(nesemu::CORE, ASSETS);
