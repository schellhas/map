//! The window: forwards mouse and keyboard to the shell and shows its picture. Software rendering,
//! no GPU. It draws only when something changed, so an idle game uses no CPU, and no more often
//! than the frame rate limit of the settings allows. It also applies the settings (full screen,
//! window size) and keeps the settings file.

use super::raster::Renderer;
use crate::game::{Button, Key};
use crate::geom::Point;
use crate::menu;
use crate::pacing;
use crate::settings::{self, Settings};
use crate::shell::Shell;
use softbuffer::{Context, Surface};
use std::collections::VecDeque;
use std::error::Error;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key as WinitKey, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

/// The frame rate is what the last frames would allow, averaged over this many.
const FPS_FRAMES: usize = 10;
/// Touchpads report pixels instead of wheel notches.
const PIXELS_PER_NOTCH: f32 = 40.0;

/// Opens the window and plays until it is closed. Changed settings are saved to `settings_file`.
pub fn run(shell: Shell, settings_file: Option<PathBuf>) -> Result<(), Box<dyn Error>> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let applied = *shell.settings();
    let mut app = App {
        shell,
        applied,
        settings_file,
        shift: false,
        screen: None,
        renderer: Renderer::new(),
        frame_times: VecDeque::new(),
        needs_redraw: true,
        last_frame: Instant::now(),
    };
    event_loop.run_app(&mut app)?;
    Ok(())
}

struct Screen {
    window: Rc<Window>,
    surface: Surface<Rc<Window>, Rc<Window>>,
}

struct App {
    shell: Shell,
    /// The settings the window has been set up with.
    applied: Settings,
    settings_file: Option<PathBuf>,
    shift: bool,
    screen: Option<Screen>,
    renderer: Renderer,
    /// How long the last few pictures took to make and show.
    frame_times: VecDeque<Duration>,
    /// Something changed and a picture is due (it waits for the frame rate limit).
    needs_redraw: bool,
    last_frame: Instant,
}

impl App {
    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Box<dyn Error>> {
        let s = *self.shell.settings();
        let mut attributes = Window::default_attributes().with_title(menu::TITLE).with_inner_size(PhysicalSize::new(s.resolution.0, s.resolution.1));
        if s.fullscreen {
            attributes = attributes.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        let window = Rc::new(event_loop.create_window(attributes)?);
        let context = Context::new(window.clone())?;
        let surface = Surface::new(&context, window.clone())?;
        let size = window.inner_size();
        self.shell.resize(size.width as f32, size.height as f32);
        self.screen = Some(Screen { window, surface });
        Ok(())
    }

    /// Puts changed settings into effect: full screen and the size of the window. (The font, the
    /// frame rate limit and the frame rate counter are read when they are needed.)
    fn apply(&mut self, new: Settings) {
        if let Some(screen) = &self.screen {
            if new.fullscreen != self.applied.fullscreen {
                screen.window.set_fullscreen(new.fullscreen.then_some(Fullscreen::Borderless(None)));
            }
            // The size only matters in a window; in full screen it comes back when it is left.
            let leaves_fullscreen = self.applied.fullscreen && !new.fullscreen;
            if !new.fullscreen && (new.resolution != self.applied.resolution || leaves_fullscreen) {
                let _ = screen.window.request_inner_size(PhysicalSize::new(new.resolution.0, new.resolution.1));
            }
        }
        self.applied = new;
    }

    fn save(&self, settings: &Settings) {
        if let Some(path) = &self.settings_file
            && let Err(error) = settings::save(settings, path)
        {
            eprintln!("error: {error}");
        }
    }

    fn paint(&mut self) -> Result<(), Box<dyn Error>> {
        let started = Instant::now();
        let font = self.shell.settings().font;
        let Some(screen) = &mut self.screen else { return Ok(()) };
        let size = screen.window.inner_size();
        let (Some(width), Some(height)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Ok(()); // minimised
        };
        let image = self.renderer.render(&self.shell.draw(), size.width, size.height, font).ok_or("no pixels to paint")?;
        screen.surface.resize(width, height)?;
        let mut buffer = screen.surface.buffer_mut()?;
        for (target, pixel) in buffer.iter_mut().zip(image.pixels()) {
            *target = u32::from(pixel.red()) << 16 | u32::from(pixel.green()) << 8 | u32::from(pixel.blue());
        }
        buffer.present()?;
        self.last_frame = Instant::now();
        self.record_frame(started.elapsed());
        Ok(())
    }

    /// Remembers how long a picture took and tells the shell the frame rate that follows from it.
    fn record_frame(&mut self, took: Duration) {
        self.frame_times.push_back(took);
        if self.frame_times.len() > FPS_FRAMES {
            self.frame_times.pop_front();
        }
        let average = self.frame_times.iter().sum::<Duration>() / self.frame_times.len() as u32;
        self.shell.set_fps(pacing::shown_fps(average, self.shell.settings().fps_limit()));
    }

    fn keyboard(&mut self, key: &WinitKey, text: Option<&str>) {
        match key {
            WinitKey::Named(NamedKey::Enter) => self.shell.key(Key::Enter),
            WinitKey::Named(NamedKey::Escape) => self.shell.key(Key::Escape),
            // The Delete key does what Backspace does: it deletes (a character, or the selection).
            WinitKey::Named(NamedKey::Backspace | NamedKey::Delete) => self.shell.key(Key::Backspace),
            WinitKey::Named(NamedKey::ArrowUp) => self.shell.key(Key::Up),
            WinitKey::Named(NamedKey::ArrowDown) => self.shell.key(Key::Down),
            WinitKey::Named(NamedKey::ArrowLeft) => self.shell.key(Key::Left),
            WinitKey::Named(NamedKey::ArrowRight) => self.shell.key(Key::Right),
            _ => {}
        }
        if let Some(text) = text {
            self.shell.text(text);
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.screen.is_none()
            && let Err(error) = self.open(event_loop)
        {
            eprintln!("error: cannot open the window: {error}");
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _window: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => self.shell.resize(size.width as f32, size.height as f32),
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.paint() {
                    eprintln!("error: cannot paint: {error}");
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => self.shift = modifiers.state().shift_key(),
            WindowEvent::CursorMoved { position, .. } => {
                self.shell.cursor_moved(Point::new(position.x as f32, position.y as f32));
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    MouseButton::Left => Button::Left,
                    MouseButton::Middle => Button::Middle,
                    _ => return,
                };
                self.shell.button(button, state == ElementState::Pressed, self.shift);
            }
            WindowEvent::MouseWheel { delta, .. } => self.shell.wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => y,
                MouseScrollDelta::PixelDelta(p) => p.y as f32 / PIXELS_PER_NOTCH,
            }),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.keyboard(&event.logical_key, event.text.as_deref());
            }
            _ => {}
        }
        if let Some(changed) = self.shell.take_settings_change() {
            self.apply(changed);
            self.save(&changed);
        }
        if self.shell.wants_quit() {
            event_loop.exit();
            return;
        }
        self.needs_redraw |= self.shell.take_dirty();
    }

    /// A picture that is due is painted once the frame rate limit allows it.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::Wait);
        if !self.needs_redraw {
            return;
        }
        let wait = pacing::wait_for_next_frame(self.shell.settings().fps_limit(), self.last_frame.elapsed());
        if wait.is_zero() {
            if let Some(screen) = &self.screen {
                screen.window.request_redraw();
            }
            self.needs_redraw = false;
        } else {
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + wait));
        }
    }
}
