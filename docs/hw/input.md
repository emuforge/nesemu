# Controllers and other devices

A NES 2.0 header has a number for what a game is made for. With `Plugged in` on Auto,
that is what is plugged in. With the old format, or a device that is not here, there
are two standard controllers.

| Device | Header | State |
|---|---|---|
| Two standard controllers | `$00`, `$01` | done |
| Four controllers, with the NES's adapter | `$02` | done |
| Two controllers for each player | `$1C` | four controllers are used, which is not right for each game |
| Light gun (Zapper), in the second port | `$08` | done, with the mouse |
| Power Pad, sides A and B | `$0B`, `$0C` | done, with the keyboard |
| Paddle (Vaus) for the NES, in the second port | `$0F` | done, with the mouse |

The D-pad cannot be pressed on two opposite sides at once, as on a real one: then
neither counts. Tests check what each device sends. The light gun hitting a target,
the Power Pad's keys, the paddle and four real gamepads have not been checked by a
person in the app.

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
| The Famicom's four-player adapter (`$03`) | *Spot*, *Wit's* and the *Downtown* sports game |
| Power Glove | *Bad Street Brawler* and *Super Glove Ball*. Their headers name standard controllers |
| Bandai Hyper Shot (`$0A`) | *Space Shadow* |
| Oeka Kids tablet (`$17`) | both *Oeka Kids* games |
| *Crazy Climber*'s own controller (`$1C`) | *Crazy Climber*. The first bytes that differ are of buttons, so this is the likely cause and not a proven one |
| Family BASIC keyboard (`$23`) | the *Family BASIC* cartridges, which show one colour. Why is not known |
| The Miracle Piano, and others | |

These are in the cartridge, and not here either: the Datach's barcode reader, and
the microphone and buttons of Karaoke Studio.
