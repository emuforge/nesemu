//! nesemu's standalone mode: a window, sound, gamepads and a command line around the core.
//!
//! Everything but the sound device's callback is on one thread. It wakes once a frame, at the
//! console's own rate, and ten times a second while the game is paused.
#![deny(unsafe_code)]

mod args;
mod audio;
mod controls;
mod files;
mod video;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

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
use video::Video;

/// 39375000 / 655171 frames a second.
const FRAME: Duration = Duration::from_nanos(16_639_266);
/// How often a paused game looks at gamepads.
const PAUSED: Duration = Duration::from_millis(100);
/// How often a save that changed is written, in frames.
const KEEP_EVERY: u64 = 120;
/// How many frames are run for each one shown, when they go fast.
const FAST: u32 = 4;
const SLOTS: usize = 10;

struct App {
    options: Options,
    title: String,
    data_dir: PathBuf,
    nes: Box<dyn Nes>,
    battery: Option<Battery>,
    states: [Option<Box<dyn Nes>>; SLOTS],
    slot: usize,
    controls: Controls,
    keys: u8,
    held_keys: Vec<KeyCode>,
    modifiers: ModifiersState,
    gamepads: Option<Gilrs>,
    /// Which gamepad each player has.
    players: [Option<GamepadId>; 2],
    audio: Option<Audio>,
    video: Option<Video>,
    colors: [[u8; 4]; 512],
    rgba: Vec<u8>,
    next: Instant,
    frames: u64,
    late: u64,
    paused: bool,
    fast: bool,
    failed: bool,
}

impl App {
    fn run_frame(&mut self) {
        let mut buttons = [self.keys, 0];
        if let Some(gamepads) = &self.gamepads {
            for (buttons, id) in buttons.iter_mut().zip(self.players) {
                if let Some(pad) = id.and_then(|id| gamepads.connected_gamepad(id)) {
                    *buttons |= self.controls.gamepad(&pad);
                }
            }
        }
        for _ in 0..if self.fast { FAST } else { 1 } {
            self.nes.run_frame(buttons);
        }
        self.frames += 1;
        if let Some(audio) = &mut self.audio {
            audio.play(self.nes.sound());
        }
        for (out, &dot) in self.rgba.as_chunks_mut::<4>().0.iter_mut().zip(self.nes.picture()) {
            *out = self.colors[usize::from(dot & 511)];
        }
        if let Some(video) = &self.video {
            video.show(Some(&self.rgba));
        }
        if self.frames.is_multiple_of(KEEP_EVERY) {
            self.keep_battery();
        }
    }

    fn keep_battery(&mut self) {
        if let (Some(battery), Some(now)) = (&mut self.battery, self.nes.battery()) {
            battery.keep(now);
        }
    }

    fn poll_gamepads(&mut self) {
        let mut pause = false;
        if let Some(gamepads) = &mut self.gamepads {
            while let Some(event) = gamepads.next_event() {
                match event.event {
                    EventType::ButtonPressed(Button::Mode, _) => pause = !pause,
                    EventType::Disconnected => {
                        for player in self.players.iter_mut().filter(|p| **p == Some(event.id)) {
                            *player = None;
                        }
                    }
                    _ => {}
                }
            }
            for (id, _) in gamepads.gamepads() {
                if !self.players.contains(&Some(id))
                    && let Some(free) = self.players.iter_mut().find(|p| p.is_none())
                {
                    *free = Some(id);
                }
            }
        }
        if pause {
            self.toggle_pause();
        }
    }

    fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        self.next = Instant::now();
        if let Some(audio) = &self.audio {
            audio.pause(self.paused);
        }
        self.keep_battery();
        self.say(if self.paused { "paused" } else { "" });
    }

    /// Says something in the window's title.
    fn say(&self, what: &str) {
        if let Some(video) = &self.video {
            let dash = if what.is_empty() { "" } else { " - " };
            video.window.set_title(&format!("{}{dash}{what}", self.title));
        }
    }

    fn save_state(&mut self) {
        self.states[self.slot] = Some(self.nes.copy());
        self.say(&format!("saved state {}, until nesemu is closed", self.slot));
    }

    fn load_state(&mut self) {
        let Some(state) = &self.states[self.slot] else {
            return self.say(&format!("state {} is empty", self.slot));
        };
        // The player's own save stays as it is now: a state never takes it back.
        let mut nes = state.copy();
        if let Some(now) = self.nes.battery() {
            nes.load_battery(now);
        }
        self.nes = nes;
        self.say(&format!("loaded state {}", self.slot));
    }

    fn choose_slot(&mut self, by: usize) {
        self.slot = (self.slot + by) % SLOTS;
        self.say(&format!("state {}", self.slot));
    }

    fn key(&mut self, key: KeyCode, pressed: bool, repeat: bool) {
        if repeat {
            return;
        }
        let alt_enter = key == KeyCode::Enter && self.modifiers.alt_key();
        match key {
            KeyCode::Tab => self.fast = pressed,
            _ if !pressed => {}
            KeyCode::F1 | KeyCode::Escape => self.toggle_pause(),
            KeyCode::F2 => self.save_state(),
            KeyCode::F4 => self.load_state(),
            KeyCode::F6 => self.choose_slot(SLOTS - 1),
            KeyCode::F7 => self.choose_slot(1),
            KeyCode::F12 => {
                let folder = self.data_dir.join("screenshots");
                match files::screenshot(&folder, (WIDTH, HEIGHT), &self.rgba) {
                    Ok(path) => self.say(&format!("saved {}", path.display())),
                    Err(e) => self.say(&format!("cannot save a screenshot: {e}")),
                }
            }
            _ if key == KeyCode::F11 || alt_enter => {
                if let Some(video) = &self.video {
                    video.toggle_fullscreen();
                }
                return;
            }
            _ => {}
        }
        self.held_keys.retain(|held| *held != key);
        if pressed {
            self.held_keys.push(key);
        }
        self.keys = self.held_keys.iter().fold(0, |all, &key| all | self.controls.key(key));
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.video.is_some() {
            return;
        }
        match Video::new(events, &self.title, self.options.fullscreen) {
            Ok(video) => self.video = Some(video),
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
                self.held_keys.clear();
                self.keys = 0;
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
            if self.paused {
                self.next = now + PAUSED;
            } else {
                self.run_frame();
                self.next += FRAME;
                // After a long stop, it does not run fast to catch up.
                if now > self.next + 2 * FRAME {
                    self.late += 1;
                    self.next = now + FRAME;
                }
            }
            if self.options.frames.is_some_and(|last| self.frames >= last) {
                return events.exit();
            }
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
    let report = |what: &str, e: String| eprintln!("nesemu: no {what}: {e}");
    let audio = Audio::open(options.volume).map_err(|e| report("sound", e)).ok();
    let gamepads = Gilrs::new().map_err(|e| report("gamepads", e.to_string())).ok();
    let name = options.game.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let events = EventLoop::new().map_err(|e| format!("there is no display: {e}"))?;
    let mut app = App {
        title: format!("{name} - nesemu"),
        data_dir,
        nes,
        battery,
        states: Default::default(),
        slot: 0,
        controls,
        keys: 0,
        held_keys: Vec::new(),
        modifiers: ModifiersState::empty(),
        gamepads,
        players: [None; 2],
        audio,
        video: None,
        colors: nesemu_core::palette::colors().map(|[r, g, b]| [r, g, b, 0xff]),
        rgba: vec![0; WIDTH * HEIGHT * 4],
        next: Instant::now(),
        frames: 0,
        late: 0,
        paused: false,
        fast: false,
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
