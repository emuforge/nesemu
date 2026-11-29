//! nesemu's standalone mode: forge's window, sound, menu and keys around the core, and a
//! command line.
//!
//! Everything but the sound device's callback is on one thread. It wakes once a frame, at the
//! console's own rate. While the menu is open, it does so only to look at gamepads, and draws
//! only what has changed.
#![forbid(unsafe_code)]

mod args;
mod controls;
mod settings;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use forge_app::audio::Audio;
use forge_app::basics::{self, Action, Clicks, Line, Rate};
use forge_app::files::{self, Battery};
use forge_app::logger;
use forge_app::overlay::{Change, Overlay};
use forge_app::slots::Slots;
use forge_app::video::Video;
use forge_menu::{Menu, Navigator, Outcome, Press};
use gilrs::{Button, EventType, GamepadId, Gilrs};
use nesemu_core::board::Cartridge;
use nesemu_core::console::{self, Nes};
use nesemu_core::input::{Controllers, Input};
use nesemu_core::ppu::{HEIGHT, WIDTH};
use nesemu_core::sound;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::WindowId;

use args::{Command, Options};
use controls::Controls;
use settings::{CONTROLLERS, FULLSCREEN, QUIT, RESET, SHAPE, SHOW_FPS, Settings, VOLUME, VSYNC};

/// 39375000 / 655171 frames a second.
const FRAME: Duration = Duration::from_nanos(16_639_266);
/// How often the menu looks for new gamepads while there are none.
const NO_GAMEPAD: Duration = Duration::from_millis(100);
/// How often a save that changed is written, in frames.
const KEEP_EVERY: u64 = 120;
/// How many frames are run for each one shown, when they go fast.
const FAST: u32 = 4;

/// What the mouse does when it is a light gun or a paddle.
#[derive(Default)]
struct Mouse {
    /// Where it is in the window, if it is there.
    at: Option<(f64, f64)>,
    /// Whether the left and the right button are held.
    held: [bool; 2],
    /// Whether they were pressed since the last frame, however short that was.
    pressed: [bool; 2],
}

impl Mouse {
    fn button(&mut self, button: usize, pressed: bool) {
        self.held[button] = pressed;
        self.pressed[button] |= pressed;
    }

    /// Adds what it does to the players' input, when it is at this dot of the picture.
    fn add_to(&mut self, input: &mut Input, dot: Option<(i32, i32)>) {
        let pressed = std::mem::take(&mut self.pressed);
        let [left, right] = [0, 1].map(|i| pressed[i] || self.held[i]);
        input.trigger = left || right;
        input.aim = dot
            .filter(|_| !right)
            .and_then(|(x, y)| Some((x.try_into().ok()?, y.try_into().ok()?)))
            .filter(|&(_, y): &(u8, u8)| usize::from(y) < HEIGHT);
        // The whole picture is the whole way of the paddle.
        let across = dot.map_or(WIDTH as i32 / 2, |(x, _)| x.clamp(0, WIDTH as i32 - 1));
        input.paddle = (32 + across * 144 / (WIDTH as i32 - 1)) as u8;
        input.paddle_button = left;
    }
}
struct App {
    options: Options,
    /// The game's name.
    name: String,
    data_dir: PathBuf,
    game: Vec<u8>,
    nes: Box<dyn Nes>,
    battery: Option<Battery>,
    slots: Slots,
    /// The game's id.
    id: String,
    slot: usize,
    /// What is used now, and what the file has: the command line changes only the first.
    settings: Settings,
    saved: Settings,
    controls: Controls,
    menu: Menu,
    navigator: Navigator,
    navigated: Instant,
    /// What gamepads held for the menu, when it was last looked at.
    nav: u8,
    clicks: Clicks,
    mouse: Mouse,
    /// What the game is made for.
    made_for: Controllers,
    keys: Vec<KeyCode>,
    modifiers: ModifiersState,
    gamepads: Option<Gilrs>,
    /// Which gamepad each player has.
    players: [Option<GamepadId>; 4],
    /// The buttons that the game does not see until they are let go, as they were the menu's.
    /// They are taken when the next frame begins.
    hidden: [u8; 4],
    hide: bool,
    audio: Option<Audio>,
    video: Option<Video>,
    colors: [[u8; 4]; 512],
    rgba: Vec<u8>,
    line: Line,
    overlay: Overlay,
    rate: Rate,
    next: Instant,
    frames: u64,
    late: u64,
    fast: bool,
    quit: bool,
    failed: bool,
}

impl App {
    /// What each player holds.
    fn buttons(&self) -> [u8; 4] {
        let keys = self.keys.iter().fold(0, |all, &key| all | self.controls.key(key));
        let mut buttons = [keys, 0, 0, 0];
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
        let mut seen = [0; 4];
        for i in 0..4 {
            self.hidden[i] &= held[i];
            seen[i] = held[i] & !self.hidden[i];
        }
        let mut input = Input { pads: seen, ..Input::default() };
        let mat = controls::MAT.iter().enumerate().filter(|(_, key)| self.keys.contains(key));
        input.mat = mat.fold(0, |all, (i, _)| all | 1 << i);
        let dot = self.mouse.at.zip(self.video.as_ref()).map(|(at, video)| video.dot_at(at));
        self.mouse.add_to(&mut input, dot);
        for _ in 0..if self.fast { FAST } else { 1 } {
            self.nes.run_frame(input);
        }
        self.frames += 1;
        if let Some(audio) = &mut self.audio {
            audio.play(self.nes.sound());
        }
        for (out, &dot) in self.rgba.as_chunks_mut::<4>().0.iter_mut().zip(self.nes.picture()) {
            *out = self.colors[usize::from(dot & 511)];
        }
        if self.rate.frame(Instant::now())
            && let Some(video) = &self.video
        {
            video.window.set_title(&basics::window_title("nesemu", &self.name, self.rate.fps));
        }
        self.update_overlay();
        if let Some(video) = &self.video {
            video.show(Some(&self.rgba));
        }
        if self.options.screenshot_at == Some(self.frames) {
            self.screenshot();
        }
        if self.frames.is_multiple_of(KEEP_EVERY) {
            self.keep_battery();
        }
    }

    /// Brings what is over the picture up to date, and says whether it changed.
    fn update_overlay(&mut self) -> bool {
        let Some(video) = &mut self.video else { return false };
        let fps = self.settings.is_on(SHOW_FPS).then_some(self.rate.fps);
        let line = self.line.text(Instant::now(), fps);
        match self.overlay.update(&mut self.menu, &line, video.overlay_size()) {
            Change::None => return false,
            Change::Hide => video.set_overlay(None),
            Change::Show(pixels, size) => video.set_overlay(Some((pixels, size))),
        }
        true
    }

    /// Shows what has changed while the game is paused.
    fn refresh(&mut self) {
        if self.menu.is_open()
            && self.update_overlay()
            && let Some(video) = &self.video
        {
            video.show(None);
        }
    }

    /// Shows the last picture again, as the window has changed.
    fn redraw(&mut self) {
        self.update_overlay();
        if let Some(video) = &self.video {
            video.show(None);
        }
    }

    fn say(&mut self, what: impl Into<String>) {
        self.line.say(what, Instant::now());
    }

    fn keep_battery(&mut self) {
        if let (Some(battery), Some(now)) = (&mut self.battery, self.nes.battery()) {
            battery.keep(now);
        }
    }

    /// Writes one of the app's own files.
    fn keep(&mut self, name: &str, text: &str) {
        if let Err(e) = files::replace(&self.data_dir.join(name), text.as_bytes()) {
            log::warn!(target: "app", "cannot write {name}: {e}");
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
                held |= basics::gamepad_nav(&pad, self.nav);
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
        self.nav = held;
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
        self.show_slots();
        self.menu.set_fps(self.rate.fps);
        self.menu.open();
        self.keep_battery();
        if let Some(audio) = &self.audio {
            audio.pause(true);
        }
        self.refresh();
    }

    fn show_slots(&mut self) {
        self.menu.set_slots(self.slots.shown(), "");
    }

    /// The menu has closed, and the game goes on.
    fn resume(&mut self) {
        self.hide = true;
        self.mouse = Mouse { at: self.mouse.at, ..Mouse::default() };
        self.next = Instant::now();
        self.rate.restart(self.next);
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
        self.refresh();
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
                video.set_shape(self.settings.shape());
                self.redraw();
            }
            (VSYNC, Some(video), _) => video.set_vsync(value != 0),
            (VOLUME, _, Some(audio)) => audio.set_volume(value as u8),
            (CONTROLLERS, ..) => self.plug_in(),
            _ => {}
        }
    }

    fn plug_in(&mut self) {
        self.nes.plug_in(self.settings.controllers(self.made_for));
    }

    /// Whether the game uses the mouse. Then there is no double click, in the menu either.
    fn uses_mouse(&self) -> bool {
        matches!(self.nes.controllers(), Controllers::LightGun | Controllers::Paddle)
    }

    /// Turns the console off and on. What the battery keeps stays.
    fn reset(&mut self) {
        match console::load(&self.game, 0) {
            Ok(mut nes) => {
                if let Some(kept) = self.nes.battery() {
                    nes.load_battery(kept);
                }
                self.nes = nes;
                self.plug_in();
            }
            Err(e) => self.say(e.to_string()),
        }
    }

    fn save_state(&mut self) {
        let (slot, state) = (self.slot, self.nes.save());
        match self.slots.save(slot, &state, (WIDTH as u32, HEIGHT as u32), &self.rgba) {
            Ok(()) => {
                log::info!(target: "state", "state saved to slot {slot}");
                self.say(format!("Saved to slot {slot}"));
            }
            Err(e) => {
                log::warn!(target: "state", "slot {slot} not saved: {e}");
                self.say(format!("Slot {slot} not saved"));
            }
        }
        // They are read from the disk, so only when they are seen.
        if self.menu.is_open() {
            self.show_slots();
        }
    }

    /// Goes on from a state, and says whether the battery had another save. It is the state's
    /// from now on, as the game works with that memory too, and the one before is kept.
    fn go_on_from(&mut self, state: &[u8]) -> Result<bool, String> {
        let before = self.nes.battery().map(<[u8]>::to_vec);
        let undo = self.nes.save();
        self.nes.load(state)?;
        let (Some(before), Some(battery)) = (before, &self.battery) else { return Ok(false) };
        if self.nes.battery() == Some(&*before) {
            return Ok(false);
        }
        if let Err(e) = battery.back_up(&before) {
            self.nes.load(&undo)?;
            return Err(format!("the save cannot be kept: {e}"));
        }
        Ok(true)
    }

    fn load_state(&mut self) {
        let slot = self.slot;
        match self.slots.load(slot).and_then(|state| self.go_on_from(&state)) {
            Ok(differs) => {
                log::info!(target: "state", "state loaded from slot {slot}");
                let note = if differs { " (saved games differ)" } else { "" };
                self.say(format!("Loaded slot {slot}{note}"));
                // It is seen behind the menu too.
                if let Some((size, rgba)) = self.slots.picture(slot)
                    && size == (WIDTH as u32, HEIGHT as u32)
                {
                    self.rgba = rgba;
                    if let Some(video) = &self.video {
                        video.show(Some(&self.rgba));
                    }
                }
            }
            Err(why) => {
                log::warn!(target: "state", "slot {slot} not loaded: {why}");
                self.say(format!("Slot {slot}: {why}"));
            }
        }
    }

    fn choose_slot(&mut self, forward: bool) {
        self.slot = basics::step_slot(self.slot, forward);
        self.say(basics::slot_message(self.slot, self.slots.is_used(self.slot)));
    }

    /// Saves what is in the window: the picture, and what is over it.
    fn screenshot(&mut self) {
        let Some((size, rgb)) = self.video.as_ref().and_then(Video::capture) else { return };
        let default = || self.data_dir.join("screenshots");
        let folder = self.options.screenshot_dir.clone().unwrap_or_else(default);
        let name = format!("nesemu-{}-{:06}", &self.id[..8], self.frames);
        match files::screenshot(&folder, &name, size, &rgb) {
            Ok(path) => log::info!(target: "app", "screenshot {}", path.display()),
            Err(e) => {
                log::warn!(target: "app", "no screenshot: {e}");
                self.say("No screenshot");
            }
        }
    }

    fn toggle_fullscreen(&mut self) {
        let full = i32::from(!self.video.as_ref().is_some_and(Video::is_fullscreen));
        self.set(FULLSCREEN, full);
        self.menu.set_value(FULLSCREEN, full);
    }

    /// The app's own keys work while the menu is open, too.
    fn act(&mut self, action: Action) {
        match action {
            Action::Menu => self.toggle_menu(),
            Action::SaveState => self.save_state(),
            Action::LoadState => self.load_state(),
            Action::SlotBefore => self.choose_slot(false),
            Action::NextSlot => self.choose_slot(true),
            Action::Fullscreen => self.toggle_fullscreen(),
            Action::Screenshot => self.screenshot(),
        }
        self.refresh();
    }

    fn key(&mut self, key: KeyCode, pressed: bool, repeat: bool) {
        let listens = self.menu.listens();
        let action = basics::action(key, self.modifiers).filter(|_| listens.is_none());
        // What is held is followed in the menu too, so that it can be hidden after it. The
        // game never sees a press that is the app's.
        if !repeat {
            self.keys.retain(|held| *held != key);
            if pressed && action.is_none() {
                self.keys.push(key);
            }
            if key == KeyCode::Tab {
                self.fast = pressed;
            }
        }
        if !pressed {
            return;
        }
        if let Some((button, device)) = listens {
            if repeat {
                return;
            }
            if matches!(key, KeyCode::Escape | KeyCode::F1) {
                self.menu.heard();
            } else if device == 1 && self.controls.set_key(button, key) {
                self.controls_changed();
            }
            return self.refresh();
        }
        if let Some(action) = action {
            if !repeat {
                self.act(action);
            }
        } else if self.menu.is_open()
            && let Some(press) = basics::menu_press(key)
        {
            let moves = matches!(press, Press::Up | Press::Down | Press::Left | Press::Right);
            if moves || !repeat {
                self.press(press);
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.video.is_some() {
            return;
        }
        let title = format!("{} - nesemu", self.name);
        let size = (WIDTH as u32, HEIGHT as u32);
        match Video::new(events, &title, size, self.settings.is_on(FULLSCREEN)) {
            Ok(video) => {
                self.video = Some(video);
                self.apply(SHAPE);
                self.apply(VSYNC);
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
                }
                self.redraw();
            }
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::CursorMoved { position, .. } => {
                self.clicks.moved(position.x, position.y);
                self.mouse.at = Some((position.x, position.y));
            }
            WindowEvent::CursorLeft { .. } => self.mouse.at = None,
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
                match button {
                    // Two quick shots are not a double click.
                    MouseButton::Left if pressed && !self.uses_mouse() => {
                        if self.clicks.pressed(Instant::now()) {
                            self.act(Action::Fullscreen);
                        }
                    }
                    // A press in the menu is forgotten when it closes.
                    MouseButton::Left => self.mouse.button(0, pressed),
                    MouseButton::Right => self.mouse.button(1, pressed),
                    _ => {}
                }
            }
            WindowEvent::ModifiersChanged(new) => self.modifiers = new.state(),
            // Keys that are let go in another window are never heard of here.
            WindowEvent::Focused(false) => {
                self.keys.clear();
                self.mouse.held = [false; 2];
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
                self.refresh();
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
    let data_dir = options.data_dir.clone().or_else(|| files::default_data_dir("nesemu"));
    let data_dir = data_dir.ok_or("there is no home folder: use --data-dir")?;
    let game = files::read_game(&options.game, &["nes"])?;
    let mut nes = console::load(&game, 0).map_err(|e| e.to_string())?;
    let made_for = nes.controllers();
    let id = files::game_id(game.get(16..).unwrap_or_default());
    let save = data_dir.join("saves").join(format!("{id}.sav"));
    let battery = match nes.battery().map(<[u8]>::to_vec) {
        Some(now) => Some(Battery::open(save, &now, |kept| nes.load_battery(kept))?),
        None => None,
    };
    let path = data_dir.join("controls.txt");
    if !path.exists()
        && let Err(e) = files::replace(&path, controls::DEFAULTS.as_bytes())
    {
        log::warn!(target: "app", "cannot write {}: {e}", path.display());
    }
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let controls = Controls::read(&text).map_err(|e| format!("{}, {e}", path.display()))?;
    // An old version is kept as the new one, so that it is brought up to date only once.
    if text.contains("controls, version 1.")
        && let Err(e) = files::replace(&path, controls.write().as_bytes())
    {
        log::warn!(target: "app", "cannot write {}: {e}", path.display());
    }
    let text = std::fs::read_to_string(data_dir.join("settings.txt")).unwrap_or_default();
    let mut saved = Settings::read(&text);
    if options.fullscreen && !saved.is_on(FULLSCREEN) {
        saved.0[FULLSCREEN] = 1;
        if let Err(e) = files::replace(&data_dir.join("settings.txt"), saved.write().as_bytes()) {
            log::warn!(target: "app", "cannot write settings.txt: {e}");
        }
    }
    let mut settings = saved;
    if let Some(volume) = options.volume {
        settings.0[VOLUME] = volume.into();
    }
    let report = |what: &str, e: String| log::warn!(target: "app", "no {what}: {e}");
    let audio =
        Audio::open(sound::RATE, settings.0[VOLUME] as u8).map_err(|e| report("sound", e)).ok();
    let gamepads = Gilrs::new().map_err(|e| report("gamepads", e.to_string())).ok();
    let name = options.game.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let board = Cartridge::read(&game).map_err(|e| e.to_string())?;
    let board = format!("{}, mapper {}", board.board(), board.mapper);
    let mut menu = Menu::new("nesemu", &settings::MENU, &settings.0);
    menu.set_status([("Title", name.clone()), ("Board", board)]);
    menu.set_controls(controls.shown());
    let events = EventLoop::new().map_err(|e| format!("there is no display: {e}"))?;
    let now = Instant::now();
    let mut app = App {
        name,
        slots: Slots::new(&data_dir, "nesemu", &id),
        id,
        data_dir,
        game,
        nes,
        battery,
        slot: 0,
        settings,
        saved,
        controls,
        menu,
        navigator: Navigator::default(),
        navigated: now,
        nav: 0,
        clicks: Clicks::default(),
        mouse: Mouse::default(),
        made_for,
        keys: Vec::new(),
        modifiers: ModifiersState::empty(),
        gamepads,
        players: [None; 4],
        hidden: [0; 4],
        hide: false,
        audio,
        video: None,
        colors: nesemu_core::palette::colors().map(|[r, g, b]| [r, g, b, 0xff]),
        rgba: vec![0; WIDTH * HEIGHT * 4],
        line: Line::default(),
        overlay: Overlay::default(),
        rate: Rate::new(now),
        next: now,
        frames: 0,
        late: 0,
        fast: false,
        quit: false,
        failed: false,
        options,
    };
    log::info!(target: "app", "{}", args::version());
    log::info!(target: "core", "running '{}' ({})", app.name, &app.id[..8]);
    if let Some(name) = app.options.state.clone() {
        match app.slots.load_named(&name).and_then(|state| app.go_on_from(&state)) {
            Ok(_) => log::info!(target: "state", "started from the savestate {name}"),
            Err(why) => {
                log::warn!(target: "state", "--state {name}: {why}; starting from the beginning");
            }
        }
    }
    app.plug_in();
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
            println!("{}", args::version());
            return ExitCode::SUCCESS;
        }
        Ok(Command::Run(options)) => {
            logger::init(options.log);
            start(options)
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn input(mouse: &mut Mouse, dot: Option<(i32, i32)>) -> Input {
        let mut input = Input::default();
        mouse.add_to(&mut input, dot);
        input
    }

    #[test]
    fn a_click_between_two_frames_is_a_shot_in_one_of_them() {
        let mut mouse = Mouse::default();
        mouse.button(0, true);
        mouse.button(0, false);
        let shots = [(); 2].map(|()| input(&mut mouse, Some((10, 20))));
        assert_eq!(shots.map(|shot| shot.trigger), [true, false]);
        assert_eq!(shots.map(|shot| shot.aim), [Some((10, 20)); 2]);
    }

    #[test]
    fn the_gun_points_at_nothing_beside_the_picture_or_with_the_right_button() {
        let mut mouse = Mouse::default();
        for dot in [None, Some((-1, 5)), Some((256, 5)), Some((5, -1)), Some((5, 240))] {
            assert_eq!(input(&mut mouse, dot).aim, None, "{dot:?}");
        }
        mouse.button(1, true);
        let shot = input(&mut mouse, Some((10, 20)));
        assert_eq!((shot.trigger, shot.aim, shot.paddle_button), (true, None, false));
    }

    #[test]
    fn the_paddle_goes_all_the_way_across_the_picture_and_no_further() {
        let mut mouse = Mouse::default();
        let at = |mouse: &mut Mouse, x| input(mouse, Some((x, 100))).paddle;
        let places = [-50, 0, 255, 400].map(|x| at(&mut mouse, x));
        assert_eq!(places, [32, 32, 176, 176]);
    }
}
