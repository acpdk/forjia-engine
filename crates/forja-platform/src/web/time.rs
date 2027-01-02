use std::time::Duration;

/// The clock of the page. The one of the standard library does not work in a browser.
#[derive(Clone, Copy, Debug)]
pub struct Instant(Duration);

impl Instant {
    /// This moment. It never goes back.
    pub fn now() -> Self {
        let clock = web_sys::window().and_then(|it| it.performance());
        let milliseconds = clock.map_or(0.0, |it| it.now());
        Self::at(milliseconds)
    }

    /// The moment that the page tells as these `milliseconds`.
    pub(crate) fn at(milliseconds: f64) -> Self {
        Self(Duration::try_from_secs_f64(milliseconds / 1_000.0).unwrap_or_default())
    }

    /// In milliseconds.
    pub(crate) fn since_the_page_opened(self) -> u64 {
        u64::try_from(self.0.as_millis()).unwrap_or(u64::MAX)
    }

    /// Time since this moment.
    pub fn elapsed(&self) -> Duration {
        Self::now().0.saturating_sub(self.0)
    }
}
