use forja_schema::TouchMark;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::error::gpu;
use crate::painter::Painter;
use crate::screen::Screen;
use crate::{Art, Frame, RenderError};

/// Pictures that may wait for the screen. One is the least, so the newest picture shows soonest.
const PICTURES_WAITING: u32 = 1;
/// Pictures in a row that may be lost with their surface before it counts as a failure.
const MOST_LOST_PICTURES: u32 = 120;

type OpenSurface = Box<dyn Fn() -> Result<wgpu::Surface<'static>, RenderError> + Send>;

/// Draws in a window. It may move to another thread after it is opened.
pub struct WindowRenderer {
    painter: Painter,
    instance: wgpu::Instance,
    screen: Screen,
    open_surface: OpenSurface,
    /// None after it was lost, until the next picture. A window has at most one.
    surface: Option<wgpu::Surface<'static>>,
    config: wgpu::SurfaceConfiguration,
    /// Since the last one that was shown.
    lost_pictures: u32,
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
        let open_surface = opener(&instance, window);
        let surface = open_surface()?;
        let adapter = pollster::block_on(Painter::find_adapter(&instance, Some(&surface)))?;
        // Asked before the long work, in which a phone may take the surface away.
        let refused = || RenderError::NoAdapter("it cannot draw in this window".to_string());
        let offered = surface.get_capabilities(&adapter).formats;
        let format = Screen::choose_format(&offered).ok_or_else(refused)?;
        let mut config = surface.get_default_config(&adapter, 1, 1).ok_or_else(refused)?;
        let painter = pollster::block_on(Painter::new(adapter))?;
        let screen = Screen::new(&painter, format)?;
        config.format = format;
        config.desired_maximum_frame_latency = PICTURES_WAITING;
        config.present_mode = if wait_for_screen {
            wgpu::PresentMode::AutoVsync
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        Ok(Self {
            painter,
            screen,
            instance,
            open_surface,
            surface: Some(surface),
            config,
            lost_pictures: 0,
        })
    }

    /// Goes on in another window, such as the one a phone gives after it took the first away.
    pub fn move_to<W>(&mut self, window: W)
    where
        W: HasWindowHandle + HasDisplayHandle + std::fmt::Debug + Clone + Send + Sync + 'static,
    {
        self.open_surface = opener(&self.instance, window);
        self.surface = None;
        self.lost_pictures = 0;
    }

    /// Prepares what the next frames name, instead of what there was.
    ///
    /// # Errors
    /// [`RenderError::Gpu`] when they do not fit in the graphics card.
    pub fn load(&mut self, art: &Art) -> Result<(), RenderError> {
        self.painter.load(art)
    }

    /// Shows `frame` with `marks` over it. `size` is the window in pixels. Returns false when the
    /// window cannot show anything now, such as when it is minimized.
    ///
    /// # Errors
    /// [`RenderError::TooMuch`], or [`RenderError::Gpu`] when the graphics driver fails.
    pub fn show(
        &mut self,
        frame: &Frame,
        marks: &[TouchMark],
        size: (u32, u32),
    ) -> Result<bool, RenderError> {
        let largest = self.painter.device.limits().max_texture_dimension_2d;
        let (width, height) = (size.0.min(largest), size.1.min(largest));
        if width == 0 || height == 0 {
            return Ok(false);
        }
        self.painter.check_work(frame)?;
        if self.surface.is_none() || (self.config.width, self.config.height) != (width, height) {
            (self.config.width, self.config.height) = (width, height);
            if let Err(error) = self.prepare_surface() {
                return self.lose_picture(error);
            }
        }
        let scope = self.painter.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let result = self.draw(frame, marks);
        self.painter.end(scope, result)
    }

    /// Opens the surface if there is none, and gives it the size of the window.
    fn prepare_surface(&mut self) -> Result<(), RenderError> {
        let surface = match self.surface.take() {
            Some(surface) => surface,
            None => (self.open_surface)()?,
        };
        let scope = self.painter.device.push_error_scope(wgpu::ErrorFilter::Validation);
        surface.configure(&self.painter.device, &self.config);
        self.surface = Some(surface);
        pollster::block_on(scope.pop()).map_or(Ok(()), |error| Err(gpu(error)))
    }

    /// A phone takes the surface away before it says that the game is hidden, so it is only a
    /// failure when it goes on.
    fn lose_picture(&mut self, error: RenderError) -> Result<bool, RenderError> {
        self.surface = None;
        self.lost_pictures = self.lost_pictures.saturating_add(1);
        if self.lost_pictures > MOST_LOST_PICTURES { Err(error) } else { Ok(false) }
    }

    fn draw(&mut self, frame: &Frame, marks: &[TouchMark]) -> Result<bool, RenderError> {
        use wgpu::CurrentSurfaceTexture as Current;

        let Some(surface) = &self.surface else {
            return Ok(false);
        };
        let texture = match surface.get_current_texture() {
            Current::Success(texture) | Current::Suboptimal(texture) => texture,
            Current::Timeout | Current::Occluded => return Ok(false),
            Current::Lost => return self.lose_picture(gpu("the window lost its surface")),
            Current::Outdated => {
                return match self.prepare_surface() {
                    Ok(()) => Ok(false),
                    Err(error) => self.lose_picture(error),
                };
            }
            Current::Validation => return Err(gpu("the window refused the picture")),
        };
        let mut encoder = self.painter.device.create_command_encoder(&Default::default());
        self.screen.show(&self.painter, &mut encoder, frame, marks, &texture.texture);
        self.painter.queue.submit([encoder.finish()]);
        self.painter.queue.present(texture);
        self.lost_pictures = 0;
        Ok(true)
    }
}

fn opener<W>(instance: &wgpu::Instance, window: W) -> OpenSurface
where
    W: HasWindowHandle + HasDisplayHandle + std::fmt::Debug + Clone + Send + Sync + 'static,
{
    let instance = instance.clone();
    Box::new(move || {
        let target = wgpu::SurfaceTarget::DisplayAndWindow(Box::new(window.clone()));
        let failure = |error: wgpu::CreateSurfaceError| RenderError::NoAdapter(error.to_string());
        instance.create_surface(target).map_err(failure)
    })
}
