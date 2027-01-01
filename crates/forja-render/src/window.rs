use forja_schema::TouchMark;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

use crate::error::gpu;
use crate::mistakes::Watch;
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
    /// The place of the next picture in the window, if [`Self::begin`] took it.
    place: Option<wgpu::SurfaceTexture>,
    config: wgpu::SurfaceConfiguration,
    /// Since the last one that was shown.
    lost_pictures: u32,
    /// The work of the last picture.
    drawing: Option<wgpu::SubmissionIndex>,
    /// A picture that is drawn and not given to the screen yet.
    ready: Option<wgpu::SurfaceTexture>,
}

impl WindowRenderer {
    /// Opens the graphics device that shows pictures in `window`. With `wait_for_screen` a
    /// picture never tears, and shows up to one screen refresh later.
    ///
    /// # Errors
    /// [`RenderError::NoAdapter`] without a driver for this window, [`RenderError::Gpu`] when it
    /// refuses to start.
    pub async fn open<W>(window: W, wait_for_screen: bool) -> Result<Self, RenderError>
    where
        W: HasWindowHandle + HasDisplayHandle + std::fmt::Debug + Clone + Send + Sync + 'static,
    {
        #[cfg(not(target_arch = "wasm32"))]
        let _turn = crate::turns::Turn::to_open();
        let instance = wgpu::Instance::default();
        let open_surface = opener(&instance, window);
        let surface = open_surface()?;
        let adapter = Painter::find_adapter(&instance, Some(&surface)).await?;
        // Asked before the long work, in which a phone may take the surface away.
        let refused = || RenderError::NoAdapter("it cannot draw in this window".to_string());
        let offered = surface.get_capabilities(&adapter).formats;
        let format = Screen::choose_format(&offered).ok_or_else(refused)?;
        let mut config = surface.get_default_config(&adapter, 1, 1).ok_or_else(refused)?;
        let painter = Painter::new(adapter, false).await?;
        let screen = Screen::new(&painter, format)?;
        config.format = format;
        config.desired_maximum_frame_latency = PICTURES_WAITING;
        config.present_mode = if wait_for_screen {
            // Not `AutoVsync`, which tears a picture that comes late.
            wgpu::PresentMode::Fifo
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        Ok(Self {
            painter,
            screen,
            instance,
            open_surface,
            surface: Some(surface),
            place: None,
            config,
            lost_pictures: 0,
            drawing: None,
            ready: None,
        })
    }

    /// Goes on in another window, such as the one a phone gives after it took the first away.
    pub fn move_to<W>(&mut self, window: W)
    where
        W: HasWindowHandle + HasDisplayHandle + std::fmt::Debug + Clone + Send + Sync + 'static,
    {
        self.open_surface = opener(&self.instance, window);
        (self.place, self.surface) = (None, None);
        self.lost_pictures = 0;
    }

    /// Prepares what the next frames name, instead of what there was.
    ///
    /// # Errors
    /// [`RenderError::Gpu`] when they do not fit in the graphics card.
    pub fn load(&mut self, art: &Art) -> Result<(), RenderError> {
        self.painter.load(art)
    }

    /// Draws `frame` for a window of `size` where nobody sees it, and waits for it, so that the game does not
    /// begin before the first picture is ready.
    ///
    /// # Errors
    /// The same as [`Self::show`].
    pub fn get_ready(&mut self, frame: &Frame, size: (u32, u32)) -> Result<(), RenderError> {
        let largest = self.painter.device.limits().max_texture_dimension_2d;
        let size = (size.0.clamp(1, largest), size.1.clamp(1, largest));
        self.painter.check_work(frame, size)?;
        let watch = Watch::start(&self.painter.device, wgpu::ErrorFilter::Validation);
        let mut encoder = self.painter.device.create_command_encoder(&Default::default());
        self.screen.draw(&self.painter, &mut encoder, (frame, false), size);
        self.drawing = self.painter.queue.submit([encoder.finish()]);
        self.painter.end(watch, Ok(()))?;
        #[cfg(not(target_arch = "wasm32"))]
        self.wait()?;
        Ok(())
    }

    /// The share of the width and height at which `frame` asks to be drawn. Nothing if its pixels should
    /// stay as they are: in pixel art, and in a look without smooth edges.
    pub fn resolution(&self, frame: &Frame) -> Option<f32> {
        self.painter.resolution_that_may_change(frame)
    }

    /// Draws the next frames at `most` of the width and height or at what they ask for, if it is less, and
    /// enlarges them. Texts and pixel art keep every pixel.
    pub fn limit_resolution(&mut self, most: f32) {
        self.painter.most_resolution = most;
    }

    /// Whether the last picture had work that [`Quality::spread`](crate::Quality::spread) shares out.
    pub fn had_shared_work(&self) -> bool {
        self.painter.has_shared.get()
    }

    /// Waits until the window has a place for another picture, which without tearing is when the screen
    /// takes the one before. A frame that is chosen after this is newer than one chosen before it.
    ///
    /// # Errors
    /// [`RenderError::Gpu`] when the graphics driver fails.
    pub fn begin(&mut self) -> Result<(), RenderError> {
        use wgpu::CurrentSurfaceTexture as Current;

        let (None, Some(surface)) = (&self.place, &self.surface) else { return Ok(()) };
        let watch = Watch::start(&self.painter.device, wgpu::ErrorFilter::Validation);
        // Without a place, `show` asks again and says what is wrong.
        self.place = match surface.get_current_texture() {
            Current::Success(texture) => Some(texture),
            _ => None,
        };
        watch.end()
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
        let is_drawn = self.draw(frame, marks, size)?;
        self.present()?;
        Ok(is_drawn)
    }

    /// The same as [`Self::show`], but the picture has nothing of those before, as those of
    /// [`Renderer::render`].
    ///
    /// # Errors
    /// The same as [`Self::show`].
    ///
    /// [`Renderer::render`]: crate::Renderer::render
    pub fn show_alone(
        &mut self,
        frame: &Frame,
        marks: &[TouchMark],
        size: (u32, u32),
    ) -> Result<bool, RenderError> {
        let is_drawn = self.draw_picture((frame, true), marks, size)?;
        self.present()?;
        Ok(is_drawn)
    }

    /// The first half of [`Self::show`]: draws, and [`Self::present`] gives it to the screen. Between them
    /// [`Self::wait`] tells when it is drawn, whatever the screen does.
    ///
    /// # Errors
    /// The same as [`Self::show`].
    pub fn draw(
        &mut self,
        frame: &Frame,
        marks: &[TouchMark],
        size: (u32, u32),
    ) -> Result<bool, RenderError> {
        self.draw_picture((frame, false), marks, size)
    }

    fn draw_picture(
        &mut self,
        (frame, is_alone): (&Frame, bool),
        marks: &[TouchMark],
        size: (u32, u32),
    ) -> Result<bool, RenderError> {
        let largest = self.painter.device.limits().max_texture_dimension_2d;
        let (width, height) = (size.0.min(largest), size.1.min(largest));
        if width == 0 || height == 0 {
            return Ok(false);
        }
        self.painter.check_work(frame, (width, height))?;
        if self.surface.is_none() || (self.config.width, self.config.height) != (width, height) {
            (self.config.width, self.config.height) = (width, height);
            if let Err(error) = self.prepare_surface() {
                return self.lose_picture(error);
            }
        }
        let watch = Watch::start(&self.painter.device, wgpu::ErrorFilter::Validation);
        let result = self.draw_in_place((frame, is_alone), marks);
        self.painter.end(watch, result)
    }

    /// Gives the picture of [`Self::draw`] to the screen, if there is one. Some systems wait here until
    /// the screen has taken the one before.
    ///
    /// # Errors
    /// [`RenderError::Gpu`] when the graphics driver fails.
    pub fn present(&mut self) -> Result<(), RenderError> {
        let Some(ready) = self.ready.take() else { return Ok(()) };
        let watch = Watch::start(&self.painter.device, wgpu::ErrorFilter::Validation);
        self.painter.queue.present(ready);
        watch.end()
    }

    /// Waits until the graphics card has drawn the last picture, so that the next one is never asked for
    /// too early, with input that gets old. A browser cannot wait.
    ///
    /// # Errors
    /// [`RenderError::Gpu`] when the graphics driver fails.
    pub fn wait(&self) -> Result<(), RenderError> {
        crate::mistakes::wait_for(&self.painter.device, self.drawing.clone())
    }

    /// Ends when every picture asked for until now is in the window.
    #[cfg(target_arch = "wasm32")]
    pub fn all_shown(&self) -> impl Future<Output = ()> + use<> {
        crate::mistakes::all_done(&self.painter.queue)
    }

    /// Opens the surface if there is none, and gives it the size of the window.
    fn prepare_surface(&mut self) -> Result<(), RenderError> {
        // It is of the size before.
        self.place = None;
        let surface = match self.surface.take() {
            Some(surface) => surface,
            None => (self.open_surface)()?,
        };
        let watch = Watch::start(&self.painter.device, wgpu::ErrorFilter::Validation);
        surface.configure(&self.painter.device, &self.config);
        self.surface = Some(surface);
        watch.end()
    }

    /// A phone takes the surface away before it says that the game is hidden, so it is only a
    /// failure when it goes on.
    fn lose_picture(&mut self, error: RenderError) -> Result<bool, RenderError> {
        (self.place, self.surface) = (None, None);
        self.lost_pictures = self.lost_pictures.saturating_add(1);
        if self.lost_pictures > MOST_LOST_PICTURES { Err(error) } else { Ok(false) }
    }

    fn draw_in_place(
        &mut self,
        frame: (&Frame, bool),
        marks: &[TouchMark],
    ) -> Result<bool, RenderError> {
        use wgpu::CurrentSurfaceTexture as Current;

        let Some(surface) = &self.surface else {
            return Ok(false);
        };
        let place = self.place.take().map(Current::Success);
        let texture = match place.unwrap_or_else(|| surface.get_current_texture()) {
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
        let size = (self.config.width, self.config.height);
        self.screen.draw(&self.painter, &mut encoder, frame, size);
        // Apart, because the place in the window may not be free yet.
        self.drawing = self.painter.queue.submit([encoder.finish()]);
        let mut encoder = self.painter.device.create_command_encoder(&Default::default());
        self.screen.copy(&self.painter, &mut encoder, marks, &texture.texture);
        self.painter.queue.submit([encoder.finish()]);
        self.ready = Some(texture);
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
