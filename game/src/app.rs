//! Window/event-loop glue: owns the scene and the renderer and wires input to them.

use std::sync::Arc;

use anyhow::{Error, Result};
use glam::{DVec2, Vec2};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::cli::Options;
use crate::hud_state;
use crate::input::{Drag, Input};
use crate::renderer::{Frame, Renderer};
use crate::scene::Scene;
use crate::text::batch::TextBatch;
use crate::ui::canvas::Canvas;
use crate::ui::hud;
use crate::ui::menu::{Action, Hit, Layout};

const WINDOW_TITLE: &str = "map  |  TAB: menu";
/// Pixel scroll deltas (trackpads) are divided by this to get "steps".
const PIXELS_PER_SCROLL_STEP: f64 = 40.0;
/// Screen pixels per interface font pixel on a display with scale factor 1.
const UI_PIXELS_PER_FONT_PIXEL: f64 = 2.0;

struct App {
    renderer: Option<Renderer>,
    scene: Scene,
    input: Input,
    menu_open: bool,
    /// Last cursor position in window pixels.
    cursor: Vec2,
    error: Option<Error>,
}

/// Opens the window and runs until it is closed. `options.data` is an optional `.mtiles` archive to show.
pub fn run(options: &Options) -> Result<()> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        renderer: None,
        scene: Scene::new(options)?,
        input: Input::default(),
        menu_open: options.menu,
        cursor: Vec2::ZERO,
        error: None,
    };
    event_loop.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}

impl App {
    fn handle_key(&mut self, event_loop: &ActiveEventLoop, key: KeyCode) {
        if let Some(action) = Action::for_key(key) {
            self.scene.apply(action);
            return;
        }
        match key {
            KeyCode::Tab => self.menu_open = !self.menu_open,
            KeyCode::Escape if self.menu_open => self.menu_open = false,
            KeyCode::Escape => event_loop.exit(),
            _ => {}
        }
    }

    /// Screen pixels per interface font pixel.
    fn ui_scale(&self) -> f32 {
        let factor = self
            .renderer
            .as_ref()
            .map_or(1.0, |r| r.window().scale_factor());
        (UI_PIXELS_PER_FONT_PIXEL * factor).round().max(1.0) as f32
    }

    /// What the cursor is over, if the menu is open.
    fn menu_hit(&self) -> Hit {
        if self.menu_open {
            Layout::new(self.ui_scale()).hit(self.cursor)
        } else {
            Hit::Outside
        }
    }

    /// A left click: the menu takes it if it hits the menu, otherwise it starts a pan.
    fn handle_mouse_button(&mut self, button: MouseButton, state: ElementState) {
        if button == MouseButton::Left && state == ElementState::Pressed {
            match self.menu_hit() {
                Hit::Row(action) => return self.scene.apply(action),
                Hit::Panel => return,
                Hit::Outside => {}
            }
        }
        if let Some(click) = self.input.mouse_button(button, state) {
            self.scene.click(click.as_vec2());
        }
    }

    fn handle_drag(&mut self, drag: Drag, viewport_height: f64) {
        match drag {
            Drag::Pan(px) => self.scene.camera.pan(px, viewport_height),
            Drag::Rotate(px) => self.scene.camera.rotate(px),
        }
    }

    fn redraw(&mut self) {
        let scale = self.ui_scale();
        let hover = match self.menu_hit() {
            Hit::Row(action) => Some(action),
            _ => None,
        };
        let Some(renderer) = &mut self.renderer else {
            return;
        };
        let viewport = renderer.viewport();
        let view = self.scene.camera.view(viewport);
        let update = self.scene.stream(&view);
        for (id, chunk) in &update.uploads {
            renderer.upload_tile(*id, chunk);
        }
        for id in &update.evictions {
            renderer.remove_tile(*id);
        }
        self.scene
            .refresh_highlight(&update.draw)
            .apply(|chunk| renderer.set_highlight(chunk));

        let mut interface = Canvas::new(viewport.as_vec2());
        let mut names = TextBatch::new(viewport.as_vec2());
        self.scene
            .paint_names(&update.draw, &view, scale, &mut names);
        let state = hud_state::of(&self.scene, &view, self.menu_open, hover, scale);
        hud::paint(
            &mut interface,
            &state,
            &self.scene.settings.theme.theme().ui,
        );
        renderer.render(&Frame {
            view: &view,
            settings: self.scene.settings,
            tiles: &update.draw,
            text: &names,
            interface: &interface,
        });
        renderer.window().request_redraw();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.renderer.is_some() {
            return;
        }
        let created = event_loop
            .create_window(Window::default_attributes().with_title(WINDOW_TITLE))
            .map_err(Error::from)
            .and_then(|window| Renderer::new(Arc::new(window)));
        match created {
            Ok(renderer) => self.renderer = Some(renderer),
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(size.width, size.height);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.handle_mouse_button(button, state);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = Vec2::new(position.x as f32, position.y as f32);
                let height = self.renderer.as_ref().map_or(1.0, |r| r.viewport().y);
                if let Some(drag) = self.input.cursor_moved(DVec2::new(position.x, position.y)) {
                    self.handle_drag(drag, height);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y),
                    MouseScrollDelta::PixelDelta(p) => p.y / PIXELS_PER_SCROLL_STEP,
                };
                self.scene.camera.zoom(steps);
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    self.handle_key(event_loop, key);
                }
            }
            WindowEvent::RedrawRequested => self.redraw(),
            _ => {}
        }
    }
}
