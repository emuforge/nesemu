//! nesemu's standalone mode: a window, sound, gamepads, the menu and a command line around the
//! core.
//!
//! Everything but the sound device's callback is on one thread. It wakes once a frame, at the
//! console's own rate. While the menu is open, it does so only to look at gamepads, and draws
//! only what has changed.
#![deny(unsafe_code)]

mod args;
mod audio;
mod controls;
mod files;
mod settings;
mod video;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use forge_menu::canvas::Canvas;
use forge_menu::{Menu, Navigator, Outcome, PANEL, Press, SLOTS, Slot, draw_note};
use gilrs::{Button, EventType, GamepadId, Gilrs};
use nesemu_core::console::{self, Nes};
use nesemu_core::ppu::{HEIGHT, WIDTH};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::WindowId;

use args::{Command, Options};
use audio::Audio;
use controls::Controls;
use files::Battery;
use settings::{FULLSCREEN, QUIT, RESET, SHAPE, SHOW_FPS, Settings, VOLUME};
use video::Video;

/// 39375000 / 655171 frames a second.
const FRAME: Duration = Duration::from_nanos(16_639_266);
/// How often the menu looks for new gamepads while there are none.
const NO_GAMEPAD: Duration = Duration::from_millis(100);
/// How long a note is shown.
const NOTE: Duration = Duration::from_millis(2500);
/// How often a save that changed is written, in frames.
const KEEP_EVERY: u64 = 120;
/// How many frames are run for each one shown, when they go fast.
const FAST: u32 = 4;
const SLOTS_NOTE: &str = "Kept until nesemu is closed";

/// A savestate. It is only kept in memory.
struct State {
    nes: Box<dyn Nes>,
    picture: Vec<u8>,
    at: Instant,
}

struct App {
    options: Options,
    title: String,
    data_dir: PathBuf,
    game: Vec<u8>,
    nes: Box<dyn Nes>,
    battery: Option<Battery>,
    states: [Option<State>; SLOTS],
    slot: usize,
    /// What is used now, and what the file has: the command line changes only the first.
    settings: Settings,
    saved: Settings,
    controls: Controls,
    menu: Menu,
    navigator: Navigator,
    navigated: Instant,
    keys: Vec<KeyCode>,
    modifiers: ModifiersState,
    gamepads: Option<Gilrs>,
    /// Which gamepad each player has.
    players: [Option<GamepadId>; 2],
    /// The buttons that the game does not see until they are let go, as they were the menu's.
    /// They are taken when the next frame begins.
    hidden: [u8; 2],
    hide: bool,
    audio: Option<Audio>,
    video: Option<Video>,
    colors: [[u8; 4]; 512],
    rgba: Vec<u8>,
    /// What the menu and notes are drawn on.
    grid: Vec<u8>,
    note: Option<(String, Instant)>,
    /// The note that is shown.
    noted: String,
    /// Since when frames are counted, how many there were, and the last result.
    fps: (Instant, u64, String),
    next: Instant,
    frames: u64,
    late: u64,
    fast: bool,
    quit: bool,
    failed: bool,
}

impl App {
    /// What each player holds.
    fn buttons(&self) -> [u8; 2] {
        let keys = self.keys.iter().fold(0, |all, &key| all | self.controls.key(key));
        let mut buttons = [keys, 0];
        if let Some(gamepads) = &self.gamepads {
            for (buttons, id) in buttons.iter_mut().zip(self.players) {
                if let Some(pad) = id.and_then(|id| gamepads.connected_gamepad(id)) {
                    *buttons |= self.controls.gamepad(&pad);
                }
            }
        }
        buttons
    }

    fn run_frame(&mut self) {
        let held = self.buttons();
        if std::mem::take(&mut self.hide) {
            self.hidden = held;
        }
        let mut seen = [0; 2];
        for i in 0..2 {
            self.hidden[i] &= held[i];
            seen[i] = held[i] & !self.hidden[i];
        }
        for _ in 0..if self.fast { FAST } else { 1 } {
            self.nes.run_frame(seen);
        }
        self.frames += 1;
        if let Some(audio) = &mut self.audio {
            audio.play(self.nes.sound());
        }
        for (out, &dot) in self.rgba.as_chunks_mut::<4>().0.iter_mut().zip(self.nes.picture()) {
            *out = self.colors[usize::from(dot & 511)];
        }
        self.count_frame();
        self.update_note();
        if let Some(video) = &self.video {
            video.show(Some(&self.rgba));
        }
        if self.frames.is_multiple_of(KEEP_EVERY) {
            self.keep_battery();
        }
    }

    fn count_frame(&mut self) {
        let (since, count, shown) = &mut self.fps;
        *count += 1;
        let time = since.elapsed();
        if time >= Duration::from_secs(1) {
            *shown = format!("{:.0} fps", *count as f64 / time.as_secs_f64());
            (*since, *count) = (Instant::now(), 0);
        }
    }

    /// Shows the note there is, or the frame rate if it is on. It is drawn when it changes.
    fn update_note(&mut self) {
        self.note.take_if(|(_, at)| at.elapsed() >= NOTE);
        let text = match &self.note {
            Some((note, _)) => note,
            None if self.settings.is_on(SHOW_FPS) => &self.fps.2,
            None => "",
        };
        if *text == self.noted {
            return;
        }
        self.noted = text.to_owned();
        let Some(video) = &mut self.video else { return };
        if text.is_empty() {
            return video.set_overlay(None);
        }
        let Some(mut canvas) = canvas(&mut self.grid) else { return };
        let area = draw_note(&mut canvas, text);
        video.set_overlay(Some((&self.grid, area, false)));
    }

    /// Draws the menu if it has changed.
    fn update_menu(&mut self) {
        if !self.menu.is_open() || !self.menu.take_dirty() {
            return;
        }
        let Some(video) = &mut self.video else { return };
        if let Some(mut canvas) = canvas(&mut self.grid) {
            self.menu.render(&mut canvas);
        }
        video.set_overlay(Some((&self.grid, PANEL, true)));
        video.show(None);
    }

    fn say(&mut self, what: impl Into<String>) {
        self.note = Some((what.into(), Instant::now()));
    }

    fn keep_battery(&mut self) {
        if let (Some(battery), Some(now)) = (&mut self.battery, self.nes.battery()) {
            battery.keep(now);
        }
    }

    /// Writes one of the app's own files.
    fn keep(&mut self, name: &str, text: &str) {
        if let Err(e) = files::replace(&self.data_dir.join(name), text.as_bytes()) {
            eprintln!("nesemu: cannot write {name}: {e}");
            self.say(format!("cannot write {name}"));
        }
    }

    fn poll_gamepads(&mut self) {
        let mut toggle = false;
        // A button that was just made one of the console's is not a press in the menu as well.
        let mut taken = false;
        let mut held = 0;
        let mut pressed = Vec::new();
        if let Some(gamepads) = &mut self.gamepads {
            while let Some(event) = gamepads.next_event() {
                match event.event {
                    EventType::ButtonPressed(Button::Mode, _) => toggle = !toggle,
                    EventType::ButtonPressed(button, _) => pressed.push(button),
                    EventType::Disconnected => {
                        for player in self.players.iter_mut().filter(|p| **p == Some(event.id)) {
                            *player = None;
                        }
                    }
                    _ => {}
                }
            }
            for (id, pad) in gamepads.gamepads() {
                held |= controls::gamepad_nav(&pad);
                if !self.players.contains(&Some(id))
                    && let Some(free) = self.players.iter_mut().find(|p| p.is_none())
                {
                    *free = Some(id);
                }
            }
        }
        if let Some((button, 0)) = self.menu.listens()
            && let Some(&to) = pressed.first()
        {
            taken = true;
            if self.controls.set_pad(button, to) {
                self.controls_changed();
            }
        }
        // It is told what is held while the menu is closed, too.
        let since = self.navigated.elapsed();
        self.navigated = Instant::now();
        let press = self.navigator.update(held, since);
        if toggle {
            self.toggle_menu();
        } else if let Some(press) = press
            && !taken
        {
            self.press(press);
        }
    }

    fn toggle_menu(&mut self) {
        if self.menu.listens().is_some() {
            return self.menu.heard();
        }
        if self.menu.is_open() {
            return self.press(Press::Close);
        }
        let slots = std::array::from_fn(|i| {
            let state = self.states[i].as_ref()?;
            let picture = (WIDTH as u32, HEIGHT as u32, state.picture.clone());
            Some(Slot { when: ago(state.at.elapsed()), picture })
        });
        self.menu.set_slots(slots, SLOTS_NOTE);
        self.menu.open();
        self.keep_battery();
        if let Some(audio) = &self.audio {
            audio.pause(true);
        }
        // The game is darker behind the menu.
        let dark: Vec<u8> = self.rgba.iter().map(|&c| (u16::from(c) * 5 / 8) as u8).collect();
        self.update_menu();
        if let Some(video) = &self.video {
            video.show(Some(&dark));
        }
    }

    /// The menu has closed, and the game goes on.
    fn resume(&mut self) {
        self.hide = true;
        self.next = Instant::now();
        self.fps.0 = self.next;
        self.fps.1 = 0;
        // The menu was drawn over the note, so whatever is next is drawn again.
        self.noted.clear();
        if let Some(video) = &mut self.video {
            video.set_overlay(None);
        }
        if let Some(audio) = &self.audio {
            audio.pause(false);
        }
    }

    fn press(&mut self, press: Press) {
        let was_open = self.menu.is_open();
        let outcome = self.menu.press(press);
        if was_open && !self.menu.is_open() {
            self.resume();
        }
        match outcome {
            Outcome::None | Outcome::Closed | Outcome::Listen(..) => {}
            Outcome::Changed(setting, value) => self.set(setting, value),
            Outcome::Save(slot) => {
                self.slot = slot;
                self.save_state();
            }
            Outcome::Load(slot) => {
                self.slot = slot;
                self.load_state();
            }
            Outcome::Do(RESET) => self.reset(),
            Outcome::Do(QUIT) => self.quit = true,
            Outcome::Do(_) => {}
            Outcome::DefaultControls => {
                if let Ok(defaults) = Controls::read("") {
                    self.controls = defaults;
                    self.controls_changed();
                }
            }
        }
        self.update_menu();
    }

    fn controls_changed(&mut self) {
        self.menu.heard();
        self.menu.set_controls(self.controls.shown());
        let text = self.controls.write();
        self.keep("controls.txt", &text);
    }

    /// Changes a setting, and keeps it.
    fn set(&mut self, setting: usize, value: i32) {
        self.settings.0[setting] = value;
        self.apply(setting);
        if self.saved.0[setting] != value {
            self.saved.0[setting] = value;
            let text = self.saved.write();
            self.keep("settings.txt", &text);
        }
    }

    fn apply(&mut self, setting: usize) {
        let value = self.settings.0[setting];
        match (setting, &mut self.video, &mut self.audio) {
            (FULLSCREEN, Some(video), _) => video.set_fullscreen(value != 0),
            (SHAPE, Some(video), _) => {
                video.set_shape(value);
                video.show(None);
            }
            (VOLUME, _, Some(audio)) => audio.set_volume(value as u8),
            _ => {}
        }
    }

    /// Turns the console off and on. What the battery keeps stays.
    fn reset(&mut self) {
        match console::load(&self.game, 0) {
            Ok(mut nes) => {
                if let Some(kept) = self.nes.battery() {
                    nes.load_battery(kept);
                }
                self.nes = nes;
            }
            Err(e) => self.say(e.to_string()),
        }
    }

    fn save_state(&mut self) {
        self.states[self.slot] =
            Some(State { nes: self.nes.copy(), picture: self.rgba.clone(), at: Instant::now() });
        self.say(format!("saved state {}", self.slot));
    }

    fn load_state(&mut self) {
        let Some(state) = &self.states[self.slot] else {
            return self.say(format!("state {} is empty", self.slot));
        };
        // The player's own save stays as it is now: a state never takes it back.
        let mut nes = state.nes.copy();
        if let Some(now) = self.nes.battery() {
            nes.load_battery(now);
        }
        self.nes = nes;
        self.say(format!("loaded state {}", self.slot));
    }

    fn choose_slot(&mut self, by: usize) {
        self.slot = (self.slot + by) % SLOTS;
        let what = if self.states[self.slot].is_some() { "" } else { " (empty)" };
        self.say(format!("state {}{what}", self.slot));
    }

    fn screenshot(&mut self) {
        let folder = self.data_dir.join("screenshots");
        let note = match files::screenshot(&folder, (WIDTH, HEIGHT), &self.rgba) {
            Ok(path) => path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            Err(e) => format!("no screenshot: {e}"),
        };
        self.say(note);
    }

    fn key(&mut self, key: KeyCode, pressed: bool, repeat: bool) {
        // What is held is followed in the menu too, so that it can be hidden after it.
        if !repeat {
            self.keys.retain(|held| *held != key);
            if pressed {
                self.keys.push(key);
            }
            if key == KeyCode::Tab {
                self.fast = pressed;
            }
        }
        if !pressed {
            return;
        }
        if let Some((button, device)) = self.menu.listens() {
            if repeat {
                return;
            }
            if matches!(key, KeyCode::Escape | KeyCode::F1) {
                self.menu.heard();
            } else if device == 1 && self.controls.set_key(button, key) {
                self.controls_changed();
            }
            return self.update_menu();
        }
        let alt_enter = key == KeyCode::Enter && self.modifiers.alt_key();
        if !repeat && (key == KeyCode::F11 || alt_enter) {
            let full = self.video.as_ref().is_some_and(Video::is_fullscreen);
            self.keys.retain(|held| *held != key);
            self.set(FULLSCREEN, i32::from(!full));
            self.menu.set_value(FULLSCREEN, i32::from(!full));
            return self.update_menu();
        }
        if !repeat && matches!(key, KeyCode::F1 | KeyCode::Escape) {
            return self.toggle_menu();
        }
        if self.menu.is_open() {
            let press = match key {
                KeyCode::ArrowUp => Press::Up,
                KeyCode::ArrowDown => Press::Down,
                KeyCode::ArrowLeft => Press::Left,
                KeyCode::ArrowRight => Press::Right,
                _ if repeat => return,
                KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::KeyZ => Press::Select,
                KeyCode::Backspace | KeyCode::KeyX => Press::Back,
                KeyCode::KeyC => Press::Save,
                _ => return,
            };
            return self.press(press);
        }
        match key {
            _ if repeat => {}
            KeyCode::F2 => self.save_state(),
            KeyCode::F4 => self.load_state(),
            KeyCode::F6 => self.choose_slot(SLOTS - 1),
            KeyCode::F7 => self.choose_slot(1),
            KeyCode::F12 => self.screenshot(),
            _ => {}
        }
    }
}

/// An empty canvas on the grid.
fn canvas(grid: &mut [u8]) -> Option<Canvas<'_>> {
    grid.fill(0);
    Canvas::new(grid, forge_menu::WIDTH, forge_menu::HEIGHT)
}

/// How long ago something was, in few letters.
fn ago(time: Duration) -> String {
    match time.as_secs() {
        0..60 => "just now".into(),
        s @ 60..3600 => format!("{} min ago", s / 60),
        s => format!("{} h ago", s / 3600),
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.video.is_some() {
            return;
        }
        match Video::new(events, &self.title, self.settings.is_on(FULLSCREEN)) {
            Ok(video) => {
                self.video = Some(video);
                self.apply(SHAPE);
            }
            Err(e) => {
                eprintln!("nesemu: cannot open a window: {e}");
                self.failed = true;
                events.exit();
            }
        }
        self.next = Instant::now();
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Resized(size) => {
                if let Some(video) = &self.video {
                    video.resize(size.width, size.height);
                    video.show(None);
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(video) = &self.video {
                    video.show(None);
                }
            }
            WindowEvent::ModifiersChanged(new) => self.modifiers = new.state(),
            // Keys that are let go in another window are never heard of here.
            WindowEvent::Focused(false) => {
                self.keys.clear();
                self.fast = false;
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    self.key(key, event.state == ElementState::Pressed, event.repeat);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if self.video.is_none() {
            return;
        }
        let now = Instant::now();
        if now >= self.next {
            self.poll_gamepads();
            if self.menu.is_open() {
                self.update_menu();
                let gamepad = self.players.iter().any(Option::is_some);
                self.next = now + if gamepad { FRAME } else { NO_GAMEPAD };
            } else {
                self.run_frame();
                self.next += FRAME;
                // After a long stop, it does not run fast to catch up.
                if now > self.next + 2 * FRAME {
                    self.late += 1;
                    self.next = now + FRAME;
                }
            }
        }
        if self.quit || self.options.frames.is_some_and(|last| self.frames >= last) {
            return events.exit();
        }
        events.set_control_flow(ControlFlow::WaitUntil(self.next));
    }
}

fn start(options: Options) -> Result<bool, String> {
    let data_dir = options.data_dir.clone().or_else(files::default_data_dir);
    let data_dir = data_dir.ok_or("there is no home folder: use --data-dir")?;
    let game = files::read_game(&options.game)?;
    let mut nes = console::load(&game, 0).map_err(|e| e.to_string())?;
    let save = data_dir.join("saves").join(files::game_id(&game) + ".sav");
    let battery = match nes.battery().map(<[u8]>::to_vec) {
        Some(now) => Some(Battery::open(save, &now, |kept| nes.load_battery(kept))?),
        None => None,
    };
    let path = data_dir.join("controls.txt");
    if !path.exists()
        && let Err(e) = files::replace(&path, controls::DEFAULTS.as_bytes())
    {
        eprintln!("nesemu: cannot write {}: {e}", path.display());
    }
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let controls = Controls::read(&text).map_err(|e| format!("{}, {e}", path.display()))?;
    let text = std::fs::read_to_string(data_dir.join("settings.txt")).unwrap_or_default();
    let saved = Settings::read(&text);
    let mut settings = saved;
    if options.fullscreen {
        settings.0[FULLSCREEN] = 1;
    }
    if let Some(volume) = options.volume {
        settings.0[VOLUME] = volume.into();
    }
    let report = |what: &str, e: String| eprintln!("nesemu: no {what}: {e}");
    let audio = Audio::open(settings.0[VOLUME] as u8).map_err(|e| report("sound", e)).ok();
    let gamepads = Gilrs::new().map_err(|e| report("gamepads", e.to_string())).ok();
    let name = options.game.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut menu = Menu::new("nesemu", &name, &settings::MENU, &settings.0);
    menu.set_controls(controls.shown());
    let events = EventLoop::new().map_err(|e| format!("there is no display: {e}"))?;
    let now = Instant::now();
    let mut app = App {
        title: format!("{name} - nesemu"),
        data_dir,
        game,
        nes,
        battery,
        states: Default::default(),
        slot: 0,
        settings,
        saved,
        controls,
        menu,
        navigator: Navigator::default(),
        navigated: now,
        keys: Vec::new(),
        modifiers: ModifiersState::empty(),
        gamepads,
        players: [None; 2],
        hidden: [0; 2],
        hide: false,
        audio,
        video: None,
        colors: nesemu_core::palette::colors().map(|[r, g, b]| [r, g, b, 0xff]),
        rgba: vec![0; WIDTH * HEIGHT * 4],
        grid: vec![0; (forge_menu::WIDTH * forge_menu::HEIGHT * 4) as usize],
        note: None,
        noted: String::new(),
        fps: (now, 0, String::new()),
        next: now,
        frames: 0,
        late: 0,
        fast: false,
        quit: false,
        failed: false,
        options,
    };
    let began = Instant::now();
    let result = events.run_app(&mut app);
    app.keep_battery();
    if app.options.frames.is_some() {
        let pads = app.players.iter().flatten().count();
        eprintln!(
            "nesemu: {} frames in {:.2} s, {} late; sound {}, {} gamepad(s), OpenGL error {:?}",
            app.frames,
            began.elapsed().as_secs_f64(),
            app.late,
            app.audio.as_ref().map_or("off".into(), |a| format!("short {} times", a.short())),
            pads,
            app.video.as_ref().and_then(Video::error),
        );
    }
    result.map_err(|e| e.to_string())?;
    Ok(!app.failed)
}

fn main() -> ExitCode {
    let result = match args::parse(std::env::args_os().skip(1)) {
        Ok(Command::Help) => {
            print!("{}", args::USAGE);
            return ExitCode::SUCCESS;
        }
        Ok(Command::Version) => {
            println!("nesemu {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Ok(Command::Run(options)) => start(options),
        Err(e) => {
            eprintln!("nesemu: {e}\n\n{}", args::USAGE);
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("nesemu: {e}");
            ExitCode::FAILURE
        }
    }
}
