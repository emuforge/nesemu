//! The window and its picture, with OpenGL.
//!
//! The picture is a texture. It is copied four times as large without smoothing, and from there
//! to the window's size with it. That keeps dots sharp and even at any size, and needs no
//! shaders. The menu is a small picture of its own, shown at a whole number of times its size.
//! This is the one module with `unsafe`, as every call to OpenGL is.
#![allow(unsafe_code)]

use std::error::Error;
use std::num::NonZeroU32;

use forge_menu::{Area, HEIGHT as GRID_HEIGHT, WIDTH as GRID_WIDTH};
use glow::HasContext;
use glutin::config::ConfigTemplateBuilder;
use glutin::context::{ContextApi, ContextAttributesBuilder, PossiblyCurrentContext};
use glutin::display::GetGlDisplay;
use glutin::prelude::*;
use glutin::surface::{Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use glutin_winit::DisplayBuilder;
use nesemu_core::ppu::{HEIGHT, WIDTH};
use winit::dpi::LogicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::raw_window_handle::HasWindowHandle;
use winit::window::{Fullscreen, Window};

/// A dot of an NTSC picture is this much wider than it is high.
const DOT_SHAPE: f64 = 8.0 / 7.0;
const LARGE: i32 = 4;

pub struct Video {
    gl: glow::Context,
    /// The picture's own size, and four times that.
    buffers: [glow::Framebuffer; 2],
    texture: glow::Texture,
    /// The menu or a note, and which part of it is shown. Only the menu is in the middle.
    overlay: (glow::Framebuffer, glow::Texture),
    shown: Option<(Area, bool)>,
    /// Which of the menu's shapes the picture has.
    shape: i32,
    surface: Surface<WindowSurface>,
    context: PossiblyCurrentContext,
    pub window: Window,
}

/// Where the picture is in a window of this size: as large as it can be in its shape, which is
/// a television's (0), that of square dots (1), or the window's (2).
fn place(width: u32, height: u32, shape: i32) -> [i32; 4] {
    let dot = match shape {
        0 => DOT_SHAPE,
        1 => 1.0,
        _ => return [0, 0, width as i32, height as i32],
    };
    let shape = WIDTH as f64 * dot / HEIGHT as f64;
    let (w, h) = (f64::from(width), f64::from(height));
    let (pw, ph) = if w / h > shape { (h * shape, h) } else { (w, w / shape) };
    let (x, y) = ((w - pw) / 2.0, (h - ph) / 2.0);
    [x, y, x + pw, y + ph].map(|v| v.round() as i32)
}

/// Where a part of the grid is in a window, and how many times its size. The menu's grid is in
/// the middle of the window. A note is at the top left of the picture.
fn place_overlay(width: u32, height: u32, area: Area, middle: bool, corner: [i32; 2]) -> [i32; 4] {
    let scale = (width / GRID_WIDTH).min(height / GRID_HEIGHT).max(1) as i32;
    let [x, y] = if middle {
        [(width, GRID_WIDTH), (height, GRID_HEIGHT)]
            .map(|(window, grid)| (window as i32 - grid as i32 * scale) / 2)
    } else {
        corner.map(|c| c + 4 * scale)
    };
    let (x, y) = (x + area.x * scale, y + area.y * scale);
    [x, y, x + area.width * scale, y + area.height * scale]
}

impl Video {
    pub fn new(
        events: &ActiveEventLoop,
        title: &str,
        fullscreen: bool,
    ) -> Result<Self, Box<dyn Error>> {
        let attributes = Window::default_attributes()
            .with_title(title)
            .with_inner_size(LogicalSize::new(878, 720))
            .with_fullscreen(fullscreen.then_some(Fullscreen::Borderless(None)));
        let (window, config) = DisplayBuilder::new()
            .with_window_attributes(Some(attributes))
            .build(events, ConfigTemplateBuilder::new(), |mut all| {
                all.next().expect("glutin gives at least one configuration")
            })?;
        let window = window.ok_or("no window")?;
        let handle = window.window_handle()?.as_raw();
        let display = config.display();
        let desktop = ContextAttributesBuilder::new().build(Some(handle));
        let embedded = ContextAttributesBuilder::new()
            .with_context_api(ContextApi::Gles(None))
            .build(Some(handle));
        let size = window.inner_size();
        let [width, height] = [size.width, size.height].map(at_least_one);
        let attributes =
            SurfaceAttributesBuilder::<WindowSurface>::new().build(handle, width, height);
        // SAFETY: the handle is this window's, which is dropped after the surface and the
        // context: fields are dropped in the order they are declared.
        let (context, surface) = unsafe {
            let context = display
                .create_context(&config, &desktop)
                .or_else(|_| display.create_context(&config, &embedded))?;
            (context, display.create_window_surface(&config, &attributes)?)
        };
        let context = context.make_current(&surface)?;
        // The game keeps the time, and not the screen.
        if let Err(e) = surface.set_swap_interval(&context, SwapInterval::DontWait) {
            eprintln!("nesemu: the screen's rate cannot be ignored, which can slow games: {e}");
        }
        // SAFETY: the context is current on this thread, and stays so. What is made here is only
        // used with it.
        let (gl, buffers, textures) = unsafe {
            let gl =
                glow::Context::from_loader_function_cstr(|name| display.get_proc_address(name));
            let mut buffers = Vec::new();
            let mut textures = Vec::new();
            let sizes = [1, LARGE].map(|scale| (WIDTH as i32 * scale, HEIGHT as i32 * scale));
            for (w, h) in sizes.into_iter().chain([(GRID_WIDTH as i32, GRID_HEIGHT as i32)]) {
                let texture = gl.create_texture()?;
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::RGBA8, w, h);
                let buffer = gl.create_framebuffer()?;
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(buffer));
                gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::TEXTURE_2D,
                    Some(texture),
                    0,
                );
                if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                    return Err("OpenGL cannot draw to a texture".into());
                }
                buffers.push(buffer);
                textures.push(texture);
            }
            gl.bind_texture(glow::TEXTURE_2D, Some(textures[0]));
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            (gl, buffers, textures)
        };
        window.set_cursor_visible(!fullscreen);
        Ok(Self {
            gl,
            buffers: [buffers[0], buffers[1]],
            texture: textures[0],
            overlay: (buffers[2], textures[2]),
            shown: None,
            shape: 0,
            surface,
            context,
            window,
        })
    }

    /// Follows the window's new size.
    pub fn resize(&self, width: u32, height: u32) {
        self.surface.resize(&self.context, at_least_one(width), at_least_one(height));
    }

    /// Sets the picture's shape: see [`place`].
    pub fn set_shape(&mut self, shape: i32) {
        self.shape = shape;
    }

    /// Shows a part of the menu's grid from now on, or nothing. `middle` is for the menu.
    pub fn set_overlay(&mut self, overlay: Option<(&[u8], Area, bool)>) {
        self.shown = overlay.map(|(_, area, middle)| (area, middle));
        let Some((grid, ..)) = overlay else { return };
        assert_eq!(grid.len(), (GRID_WIDTH * GRID_HEIGHT * 4) as usize);
        // SAFETY: the context is current, the texture was made with it, and the grid has as
        // many bytes as OpenGL reads.
        unsafe { self.upload(self.overlay.1, GRID_WIDTH, GRID_HEIGHT, grid) };
    }

    /// # Safety
    /// The texture has to be one of this context's, of this size, and the picture has to have
    /// four bytes for each dot.
    unsafe fn upload(&self, texture: glow::Texture, width: u32, height: u32, rgba: &[u8]) {
        // SAFETY: the caller sees to it.
        unsafe {
            self.gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            self.gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                width as i32,
                height as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(rgba)),
            );
        }
    }

    pub fn is_fullscreen(&self) -> bool {
        self.window.fullscreen().is_some()
    }

    pub fn set_fullscreen(&self, full: bool) {
        self.window.set_fullscreen(full.then_some(Fullscreen::Borderless(None)));
        self.window.set_cursor_visible(!full);
    }

    /// Shows the last picture, or a new one.
    pub fn show(&self, rgba: Option<&[u8]>) {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let [x0, y0, x1, y1] = place(size.width, size.height, self.shape);
        let (w, h) = (WIDTH as i32, HEIGHT as i32);
        let gl = &self.gl;
        // SAFETY: the context is current, everything used was made with it, and the picture has
        // as many bytes as OpenGL reads, which is checked first.
        unsafe {
            if let Some(rgba) = rgba {
                assert_eq!(rgba.len(), WIDTH * HEIGHT * 4);
                self.upload(self.texture, WIDTH as u32, HEIGHT as u32, rgba);
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.buffers[0]));
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.buffers[1]));
                let (lw, lh) = (w * LARGE, h * LARGE);
                gl.blit_framebuffer(
                    0,
                    0,
                    w,
                    h,
                    0,
                    0,
                    lw,
                    lh,
                    glow::COLOR_BUFFER_BIT,
                    glow::NEAREST,
                );
            }
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.buffers[1]));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, None);
            gl.clear(glow::COLOR_BUFFER_BIT);
            // The picture's first line is its top one, and OpenGL's is the window's bottom one.
            gl.blit_framebuffer(
                0,
                h * LARGE,
                w * LARGE,
                0,
                x0,
                y0,
                x1,
                y1,
                glow::COLOR_BUFFER_BIT,
                glow::LINEAR,
            );
            if let Some((area, middle)) = self.shown {
                // Window places are from the top here, and from the bottom for OpenGL.
                let top = size.height as i32;
                let corner = [x0, top - y1];
                let [ox0, oy0, ox1, oy1] =
                    place_overlay(size.width, size.height, area, middle, corner);
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.overlay.0));
                gl.blit_framebuffer(
                    area.x,
                    area.y,
                    area.x + area.width,
                    area.y + area.height,
                    ox0,
                    top - oy0,
                    ox1,
                    top - oy1,
                    glow::COLOR_BUFFER_BIT,
                    glow::NEAREST,
                );
            }
        }
        self.window.pre_present_notify();
        if let Err(e) = self.surface.swap_buffers(&self.context) {
            eprintln!("nesemu: cannot show the picture: {e}");
        }
    }

    /// Whether OpenGL has had an error, for checks.
    pub fn error(&self) -> Option<u32> {
        // SAFETY: the context is current.
        match unsafe { self.gl.get_error() } {
            glow::NO_ERROR => None,
            e => Some(e),
        }
    }
}

fn at_least_one(n: u32) -> NonZeroU32 {
    NonZeroU32::new(n).unwrap_or(NonZeroU32::MIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_is_in_the_middle_in_its_shape() {
        assert_eq!(place(1920, 1080, 0), [302, 0, 1618, 1080]);
        assert_eq!(place(1920, 1080, 1), [384, 0, 1536, 1080]);
        assert_eq!(place(1920, 1080, 2), [0, 0, 1920, 1080]);
        let [x0, y0, x1, y1] = place(1000, 2000, 0);
        assert_eq!((x0, x1), (0, 1000));
        assert!((y0 - (2000 - y1)).abs() <= 1 && y1 - y0 == 820);
    }

    #[test]
    fn the_menu_is_in_the_middle_and_a_whole_number_of_times_its_size() {
        let panel = forge_menu::PANEL;
        let [x0, y0, x1, y1] = place_overlay(1920, 1080, panel, true, [0, 0]);
        assert_eq!((x1 - x0, y1 - y0), (panel.width * 4, panel.height * 4));
        assert_eq!((x0 + x1, y0 + y1), (1920, 1080));
        let [x0, _, x1, _] = place_overlay(200, 100, panel, true, [0, 0]);
        assert_eq!(x1 - x0, panel.width, "a window that is too small shows its middle");
    }
}
