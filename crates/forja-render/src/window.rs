use std::collections::BTreeMap;

use forja_assets::Model;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::error::gpu;
use crate::painter::Painter;
use crate::screen::Screen;
use crate::{Frame, RenderError};

/// Pictures that may wait for the screen. One is the least, so the newest picture shows soonest.
const PICTURES_WAITING: u32 = 1;

type OpenSurface = Box<dyn Fn() -> Result<wgpu::Surface<'static>, RenderError> + Send>;

/// Draws in a window. It may move to another thread after it is opened.
pub struct WindowRenderer {
    painter: Painter,
    screen: Screen,
    open_surface: OpenSurface,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
}

impl WindowRenderer {
    /// Opens the graphics device that shows pictures in `window`. With `wait_for_screen` a
    /// picture never tears, and shows up to one screen refresh later.
    ///
    /// # Errors
    /// [`RenderError::NoAdapter`] without a driver for this window, [`RenderError::Gpu`] when it
    /// refuses to start.
    pub fn new<W>(window: W, wait_for_screen: bool) -> Result<Self, RenderError>
    where
        W: HasWindowHandle + HasDisplayHandle + std::fmt::Debug + Clone + Send + Sync + 'static,
    {
        let instance = wgpu::Instance::default();
        let source = instance.clone();
        let open_surface: OpenSurface = Box::new(move || {
            let target = wgpu::SurfaceTarget::DisplayAndWindow(Box::new(window.clone()));
            let failure =
                |error: wgpu::CreateSurfaceError| RenderError::NoAdapter(error.to_string());
            source.create_surface(target).map_err(failure)
        });
        let surface = open_surface()?;
        let painter = pollster::block_on(Painter::new(&instance, Some(&surface)))?;
        let refused = || RenderError::NoAdapter("it cannot draw in this window".to_string());
        let offered = surface.get_capabilities(&painter.adapter).formats;
        let format = Screen::choose_format(&offered).ok_or_else(refused)?;
        let screen = Screen::new(&painter, format)?;
        let mut config = surface.get_default_config(&painter.adapter, 1, 1).ok_or_else(refused)?;
        config.format = format;
        config.desired_maximum_frame_latency = PICTURES_WAITING;
        config.present_mode = if wait_for_screen {
            wgpu::PresentMode::AutoVsync
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        Ok(Self { painter, screen, open_surface, surface, config })
    }

    /// Prepares models to be drawn by name, instead of the ones there were.
    ///
    /// # Errors
    /// [`RenderError::Gpu`] when they do not fit in the graphics card.
    pub fn load_models(&mut self, models: &BTreeMap<String, Model>) -> Result<(), RenderError> {
        self.painter.load_models(models)
    }

    /// Shows `frame`. `size` is the window in pixels. Returns false when the window cannot show
    /// anything now, such as when it is minimized.
    ///
    /// # Errors
    /// [`RenderError::TooMuch`], or [`RenderError::Gpu`] when the graphics driver fails.
    pub fn show(&mut self, frame: &Frame, size: (u32, u32)) -> Result<bool, RenderError> {
        let largest = self.painter.device.limits().max_texture_dimension_2d;
        let (width, height) = (size.0.min(largest), size.1.min(largest));
        if width == 0 || height == 0 {
            return Ok(false);
        }
        self.painter.check_work(frame)?;
        let scope = self.painter.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let result = self.draw(frame, width, height);
        pollster::block_on(scope.pop()).map_or(result, |error| Err(gpu(error)))
    }

    fn draw(&mut self, frame: &Frame, width: u32, height: u32) -> Result<bool, RenderError> {
        use wgpu::CurrentSurfaceTexture as Current;

        if (self.config.width, self.config.height) != (width, height) {
            (self.config.width, self.config.height) = (width, height);
            self.surface.configure(&self.painter.device, &self.config);
        }
        let texture = match self.surface.get_current_texture() {
            Current::Success(texture) | Current::Suboptimal(texture) => texture,
            Current::Timeout | Current::Occluded => return Ok(false),
            Current::Lost => {
                self.surface = (self.open_surface)()?;
                self.surface.configure(&self.painter.device, &self.config);
                return Ok(false);
            }
            Current::Outdated => {
                self.surface.configure(&self.painter.device, &self.config);
                return Ok(false);
            }
            Current::Validation => return Err(gpu("the window refused the picture")),
        };
        let mut encoder = self.painter.device.create_command_encoder(&Default::default());
        self.screen.show(&self.painter, &mut encoder, frame, &texture.texture);
        self.painter.queue.submit([encoder.finish()]);
        self.painter.queue.present(texture);
        Ok(true)
    }
}
