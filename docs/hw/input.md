# Controllers and other devices

A NES 2.0 header has a number for what a game is made for. With `Plugged in` on Auto,
that is what is plugged in. With the old format, or a device that is not here, there
are two standard controllers, unless the game [is for four players](#four-players).

| Device | Header | State |
|---|---|---|
| Two standard controllers | `$00`, `$01` | done |
| Four controllers, with the NES's adapter | `$02` | done |
| Four controllers, with the Famicom's adapter | `$03` | done |
| Two controllers for each player | `$1C` | four controllers are used, which is not right for each game |
| Light gun (Zapper), in the second port | `$08` | done, with the mouse |
| Power Pad, sides A and B | `$0B`, `$0C` | done, with the keyboard |
| Family BASIC keyboard | `$23` | done, without its data recorder. *Family BASIC* and *Playbox BASIC* stay on one colour without it. In *Family BASIC*, letters, digits, Space, Return and F1 were tried. Player one's buttons are read beside it |
| Paddle (Vaus) for the NES, in the second port | `$0F` | done, with the mouse |

The D-pad cannot be pressed on two opposite sides at once, as on a real one: then
neither counts. Tests check what each device sends. The light gun hitting a target,
the Power Pad's keys, the paddle and four real gamepads have not been checked by a
person in the app.

## Four players

**Nothing has to be set.** A game for four players gets its adapter, and each gamepad
that is connected is the next player. The keyboard is the first player's too.

| Adapter | How it works |
|---|---|
| NES | after the first controller's 8 buttons, a port sends the third or fourth one's, and then which side it is |
| Famicom | a port sends the third or fourth controller at the same time, in bit 1 |

**A file with an old header cannot name an adapter, so `four_players.rs` has a list of
games** by their checksums, without the header. It is also used for a header that names
standard controllers. A header with any other device is believed. `Plugged in` can
choose either adapter for any game.

The list has the 40 releases whose header has `$02`, the 12 with `$03`, both *Smash
T.V.*, and two more: *Championship Bowling* (USA) and *Nekketsu Koukou Dodgeball-bu -
Soccer Hen* (Japan). **Whether those two are for four players was not proved.** Their headers
name standard controllers, and the base's list says four. In 7,200 frames of random
buttons, the first one never read more than the first 8 buttons of a port. The other
one took the third player's buttons for the first one's. Some games whose headers
name an adapter did the same, as they may use it only in a mode that was not reached.

All 40 games with `$02` and all 12 with `$03` agree with the base in memory and in
every picture, in 3,600 frames without the third and the fourth player's buttons. So do
those two and *Smash T.V.* Tests check what each adapter sends.

## What is not emulated

**Most of these plug into the Famicom's expansion port.** Their games start, but can
wait for the device or ignore what you press. All of the games in this table
differ from the base in memory. **The device is the likely reason, but for most of
them nobody has proved it.**

| Device | Games that were seen to need it |
|---|---|
| Famicom paddle (`$10`, `$11`) | *Arkanoid* and *Arkanoid II*. *Taito Chase H.Q.* has its number in its header too |
| Family Trainer mat (`$0D`, `$0E`) | the ten *Family Trainer* games |
| Konami Hyper Shot (`$12`) | *Hyper Olympic* and *Hyper Sports* |
| Pachinko controller (`$13`) | *Pachinko Daisakusen* and *Pachio-kun* |
| Mahjong controller (`$15`) | the *Ide Yousuke Meijin no Jissen Mahjong* games |
| `$16`, `$1A`, `$1B` and `$22` | *Gimmi a Break* and *The Gorilla Man*; *Pokkun Mogurar*; *Top Rider*; *Shancara* |
| Power Glove | *Bad Street Brawler* and *Super Glove Ball*. Their headers name standard controllers |
| Bandai Hyper Shot (`$0A`) | *Space Shadow* |
| Oeka Kids tablet (`$17`) | both *Oeka Kids* games |
| *Crazy Climber*'s own controller (`$1C`) | *Crazy Climber*. The first bytes that differ are of buttons, so this is the likely cause and not a proven one |
| Data recorder, with the keyboard | *Family BASIC*, to save programs |
| The Miracle Piano, and others | |

These are in the cartridge, and not here either: the Datach's barcode reader, and
the microphone and buttons of Karaoke Studio.
