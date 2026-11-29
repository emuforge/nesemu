//! The window and its picture, with OpenGL.
//!
//! The picture is a texture. It is copied four times as large without smoothing, and from there
//! to the window's size with it. That keeps dots sharp and even at any size, and needs no
//! shaders. This is the one module with `unsafe`, as every call to OpenGL is.
#![allow(unsafe_code)]

use std::error::Error;
use std::num::NonZeroU32;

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
    surface: Surface<WindowSurface>,
    context: PossiblyCurrentContext,
    pub window: Window,
}

/// Where the picture is in a window of this size: as large as it can be in its shape.
fn place(width: u32, height: u32) -> [i32; 4] {
    let shape = WIDTH as f64 * DOT_SHAPE / HEIGHT as f64;
    let (w, h) = (f64::from(width), f64::from(height));
    let (pw, ph) = if w / h > shape { (h * shape, h) } else { (w, w / shape) };
    let (x, y) = ((w - pw) / 2.0, (h - ph) / 2.0);
    [x, y, x + pw, y + ph].map(|v| v.round() as i32)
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
        let (gl, buffers, texture) = unsafe {
            let gl =
                glow::Context::from_loader_function_cstr(|name| display.get_proc_address(name));
            let mut buffers = Vec::new();
            let mut textures = Vec::new();
            for scale in [1, LARGE] {
                let texture = gl.create_texture()?;
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                gl.tex_storage_2d(
                    glow::TEXTURE_2D,
                    1,
                    glow::RGBA8,
                    WIDTH as i32 * scale,
                    HEIGHT as i32 * scale,
                );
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
            (gl, [buffers[0], buffers[1]], textures[0])
        };
        window.set_cursor_visible(!fullscreen);
        Ok(Self { gl, buffers, texture, surface, context, window })
    }

    /// Follows the window's new size.
    pub fn resize(&self, width: u32, height: u32) {
        self.surface.resize(&self.context, at_least_one(width), at_least_one(height));
    }

    pub fn toggle_fullscreen(&self) {
        let full = self.window.fullscreen().is_none();
        self.window.set_fullscreen(full.then_some(Fullscreen::Borderless(None)));
        self.window.set_cursor_visible(!full);
    }

    /// Shows the last picture, or a new one.
    pub fn show(&self, rgba: Option<&[u8]>) {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let [x0, y0, x1, y1] = place(size.width, size.height);
        let (w, h) = (WIDTH as i32, HEIGHT as i32);
        let gl = &self.gl;
        // SAFETY: the context is current, everything used was made with it, and the picture has
        // as many bytes as OpenGL reads, which is checked first.
        unsafe {
            if let Some(rgba) = rgba {
                assert_eq!(rgba.len(), WIDTH * HEIGHT * 4);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    0,
                    0,
                    w,
                    h,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(rgba)),
                );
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
        assert_eq!(place(1920, 1080), [302, 0, 1618, 1080]);
        let [x0, y0, x1, y1] = place(1000, 2000);
        assert_eq!((x0, x1), (0, 1000));
        assert!((y0 - (2000 - y1)).abs() <= 1 && y1 - y0 == 820);
    }
}
