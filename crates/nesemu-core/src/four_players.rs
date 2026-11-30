//! Games for four players, for files whose header cannot say so or only names standard
//! controllers. A header that names another device is believed.
//!
//! These are the CRC-32s of the program and patterns. The games come from NES 2.0 headers, and
//! two are only in the base's list (`ATTRIBUTION.md`): Championship Bowling and Soccer Hen. Their
//! headers name standard controllers, and no test showed which is right, so this is what the
//! base does.

/// The number that a NES 2.0 header has for the NES's adapter.
pub const NES: u8 = 0x02;
/// The one for the Famicom's.
pub const FAMICOM: u8 = 0x03;

/// Games for the NES's adapter.
#[rustfmt::skip]
const NES_GAMES: &[u32] = &[
    0xeac38105, // Championship Bowling (USA)
    0x0b8f8128, // Smash T.V. (Europe)
    0x6ee94d32, // Smash T.V. (USA)
    0x1ebb5b42, // Bomberman II (USA)
    0xf99e37eb, // Chris Evert & Ivan Lendl in Top Players' Tennis (USA)
    0x27ca0679, // Danny Sullivan's Indy Heat (Europe)
    0xc1b43207, // Danny Sullivan's Indy Heat (USA)
    0x34bb757b, // Dynablaster (Europe)
    0x48b8ee58, // Four Players' Tennis (Europe)
    0x79f688bc, // Gauntlet II (Europe)
    0x1b71ccdb, // Gauntlet II (USA)
    0x1352f1b9, // Greg Norman's Golf Power (USA)
    0x2e6ee98d, // Harlem Globetrotters (USA)
    0x05104517, // Ivan 'Ironman' Stewart's Super Off Road (Europe)
    0x4b041b6b, // Ivan 'Ironman' Stewart's Super Off Road (USA)
    0xf54b34bd, // Kings of the Beach - Professional Beach Volleyball (USA)
    0x0939852f, // M.U.L.E. (USA)
    0xc6c2edb5, // Magic Johnson's Fast Break (USA)
    0x9747ac09, // Monopoly (USA)
    0x2f698c4d, // Monster Truck Rally (USA)
    0xb9b4d9e0, // NES Play Action Football (USA)
    0xda2cb59a, // Nightmare on Elm Street, A (USA)
    0x8da6667d, // Nintendo World Cup (Europe)
    0x7c16f819, // Nintendo World Cup (Europe) (Rev 1)
    0x7f08d0d9, // Nintendo World Cup (Europe) (Rev 2)
    0xa22657fa, // Nintendo World Cup (USA)
    0xff8203d5, // Nintendo World Cup (USA) (Rev 1)
    0x308da987, // R.C. Pro-Am II (Europe)
    0x9edd2159, // R.C. Pro-Am II (USA)
    0x8fa6e92c, // Rackets & Rivals (Europe)
    0x476e022b, // Rock 'n' Ball (USA)
    0xad0394f0, // Roundball - 2-on-2 Challenge (Europe)
    0x6e4dcfd2, // Roundball - 2-on-2 Challenge (USA)
    0xcfae9dfa, // Spot - The Video Game (USA)
    0xcf4487a2, // Super Jeopardy! (USA)
    0x73298c87, // Super Mario Bros. + Tetris + Nintendo World Cup (Europe)
    0xf46ef39a, // Super Mario Bros. + Tetris + Nintendo World Cup (Europe) (Rev 1)
    0xc05a63b2, // Super Spike V'Ball (Europe)
    0xe840fd21, // Super Spike V'Ball (USA)
    0x407d6ffd, // Super Spike V'Ball + Nintendo World Cup (USA)
    0xd153caf6, // Swords and Serpents (Europe)
    0x46135141, // Swords and Serpents (France)
    0x3417ec46, // Swords and Serpents (USA)
];

/// Games for the Famicom's adapter.
#[rustfmt::skip]
const FAMICOM_GAMES: &[u32] = &[
    0x64fd3ba6, // Nekketsu Koukou Dodgeball-bu - Soccer Hen (Japan)
    0x0c401790, // Bomberman II (Japan)
    0x3e470fe0, // Downtown - Nekketsu Koushinkyoku - Soreyuke Daiundoukai (Japan)
    0x4f032933, // Ike Ike! Nekketsu Hockey-bu - Subette Koronde Dairantou (Japan)
    0x4b5177e9, // Kunio-kun no Nekketsu Soccer League (Japan)
    0x9f03b11f, // Moero TwinBee - Cinnamon Hakase o Sukue! (Japan)
    0x37e24797, // Nekketsu Kakutou Densetsu (Japan)
    0x62c67984, // Nekketsu Koukou Dodgeball-bu (Japan)
    0x88062d9a, // Nekketsu! Street Basket - Ganbare Dunk Heroes (Japan)
    0x0abdd5ca, // Spot (Japan)
    0x213cb3fb, // U.S. Championship V'Ball (Japan)
    0xb1b16b8a, // Wit's (Japan)
];

/// The device of a game for four players, or none when it is not in the list.
pub fn device(program: &[u8], patterns: &[u8]) -> Option<u8> {
    let sum = !crc32(crc32(!0, program), patterns);
    if NES_GAMES.contains(&sum) {
        Some(NES)
    } else {
        FAMICOM_GAMES.contains(&sum).then_some(FAMICOM)
    }
}

const TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut sum = i as u32;
        let mut bit = 0;
        while bit < 8 {
            sum = if sum & 1 != 0 { sum >> 1 ^ 0xedb8_8320 } else { sum >> 1 };
            bit += 1;
        }
        table[i] = sum;
        i += 1;
    }
    table
};

/// Goes on with a CRC-32, which starts as all ones and is inverted at its end.
fn crc32(sum: u32, data: &[u8]) -> u32 {
    data.iter().fold(sum, |sum, &byte| sum >> 8 ^ TABLE[usize::from(sum as u8 ^ byte)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Cartridge;

    #[test]
    fn the_sum_is_the_usual_one_and_can_be_made_in_parts() {
        assert_eq!(!crc32(!0, b"123456789"), 0xcbf4_3926);
        assert_eq!(!crc32(crc32(!0, b"1234"), b"56789"), 0xcbf4_3926);
    }

    #[test]
    fn no_game_is_in_the_list_twice() {
        let mut all = [NES_GAMES, FAMICOM_GAMES].concat();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);
        assert_eq!(device(&[1, 2], &[3]), None);
    }

    /// Ends this game so that its sum is this one, and reads it with these parts of a header.
    fn read(sum: u32, format: u8, device: u8) -> u8 {
        let mut game = vec![0; 16 + 0x4000];
        game[..8].copy_from_slice(b"NES\x1a\x01\0\0\0");
        (game[7], game[15]) = (format, device);
        let at = game.len() - 4;
        let before = crc32(!0, &game[16..at]);
        let mut end = !sum;
        for _ in 0..4 {
            let i = TABLE.iter().position(|entry| entry >> 24 == end >> 24).unwrap();
            end = (end ^ TABLE[i]) << 8 | i as u32;
        }
        game[at..].copy_from_slice(&(end ^ before).to_le_bytes());
        assert_eq!(!crc32(!0, &game[16..]), sum);
        Cartridge::read(&game).unwrap().device
    }

    #[test]
    fn the_list_is_for_headers_that_name_no_other_device() {
        for (list, device) in [(NES_GAMES, NES), (FAMICOM_GAMES, FAMICOM)] {
            for &sum in [list[0], list[list.len() - 1]].iter() {
                assert_eq!(read(sum, 0, 0), device, "the old format says nothing");
                assert_eq!(read(sum, 0, 8), device, "in the old format, that is no device");
                assert_eq!([0, 1].map(|standard| read(sum, 8, standard)), [device; 2]);
                assert_eq!([2, 3, 8].map(|other| read(sum, 8, other)), [2, 3, 8]);
                assert_eq!(read(sum ^ 1, 8, 1), 1, "it is not in the list");
            }
        }
    }
}
