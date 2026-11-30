//! The window: forwards mouse and keyboard to the game and shows its picture. Software rendering,
//! no GPU. It draws only when the game says something changed, so an idle game uses no CPU.

use super::raster;
use crate::game::{Button, Game, Key};
use crate::geom::Point;
use softbuffer::{Context, Surface};
use std::error::Error;
use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key as WinitKey, NamedKey};
use winit::window::{Window, WindowId};

const TITLE: &str = "Light";
const START_SIZE: (f64, f64) = (1280.0, 800.0);
/// The frame rate is what the last frames would allow, averaged over this many.
const FPS_FRAMES: usize = 10;
/// Touchpads report pixels instead of wheel notches.
const PIXELS_PER_NOTCH: f32 = 40.0;

/// Opens the window and plays until it is closed.
pub fn run(game: Game) -> Result<(), Box<dyn Error>> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App { game, shift: false, screen: None, frame_times: VecDeque::new() };
    event_loop.run_app(&mut app)?;
    Ok(())
}

struct Screen {
    window: Rc<Window>,
    surface: Surface<Rc<Window>, Rc<Window>>,
}

struct App {
    game: Game,
    shift: bool,
    screen: Option<Screen>,
    /// How long the last few pictures took to make and show.
    frame_times: VecDeque<Duration>,
}

impl App {
    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Box<dyn Error>> {
        let attributes = Window::default_attributes()
            .with_title(TITLE)
            .with_inner_size(LogicalSize::new(START_SIZE.0, START_SIZE.1));
        let window = Rc::new(event_loop.create_window(attributes)?);
        let context = Context::new(window.clone())?;
        let surface = Surface::new(&context, window.clone())?;
        let size = window.inner_size();
        self.game.resize(size.width as f32, size.height as f32);
        self.screen = Some(Screen { window, surface });
        Ok(())
    }

    fn paint(&mut self) -> Result<(), Box<dyn Error>> {
        let started = Instant::now();
        let Some(screen) = &mut self.screen else { return Ok(()) };
        let size = screen.window.inner_size();
        let (Some(width), Some(height)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Ok(()); // minimised
        };
        let image = raster::render(&self.game.draw(), size.width, size.height).ok_or("no pixels to paint")?;
        screen.surface.resize(width, height)?;
        let mut buffer = screen.surface.buffer_mut()?;
        for (target, pixel) in buffer.iter_mut().zip(image.pixels()) {
            *target = u32::from(pixel.red()) << 16 | u32::from(pixel.green()) << 8 | u32::from(pixel.blue());
        }
        buffer.present()?;
        self.record_frame(started.elapsed());
        Ok(())
    }

    /// Remembers how long a picture took and tells the game the frame rate that follows from it.
    fn record_frame(&mut self, took: Duration) {
        self.frame_times.push_back(took);
        if self.frame_times.len() > FPS_FRAMES {
            self.frame_times.pop_front();
        }
        let average = self.frame_times.iter().sum::<Duration>().as_secs_f32() / self.frame_times.len() as f32;
        self.game.set_fps((1.0 / average.max(1e-4)).round() as u32);
    }

    fn keyboard(&mut self, key: &WinitKey, text: Option<&str>) {
        match key {
            WinitKey::Named(NamedKey::Enter) => self.game.key(Key::Enter),
            WinitKey::Named(NamedKey::Escape) => self.game.key(Key::Escape),
            WinitKey::Named(NamedKey::Backspace) => self.game.key(Key::Backspace),
            _ => {}
        }
        if let Some(text) = text {
            self.game.text(text);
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
            WindowEvent::Resized(size) => self.game.resize(size.width as f32, size.height as f32),
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.paint() {
                    eprintln!("error: cannot paint: {error}");
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => self.shift = modifiers.state().shift_key(),
            WindowEvent::CursorMoved { position, .. } => {
                self.game.cursor_moved(Point::new(position.x as f32, position.y as f32));
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    MouseButton::Left => Button::Left,
                    MouseButton::Middle => Button::Middle,
                    _ => return,
                };
                self.game.button(button, state == ElementState::Pressed, self.shift);
            }
            WindowEvent::MouseWheel { delta, .. } => self.game.wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => y,
                MouseScrollDelta::PixelDelta(p) => p.y as f32 / PIXELS_PER_NOTCH,
            }),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.keyboard(&event.logical_key, event.text.as_deref());
            }
            _ => {}
        }
        if self.game.take_dirty()
            && let Some(screen) = &self.screen
        {
            screen.window.request_redraw();
        }
    }
}
