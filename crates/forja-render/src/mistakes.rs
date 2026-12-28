//! What the graphics driver says when something was wrong. A computer waits for its answer. A browser
//! gives it later, when the game has given the thread back, so there it is kept for the next one who
//! asks: a mistake is always reported, one picture late.

#[cfg(target_arch = "wasm32")]
use std::{
    sync::{Arc, Mutex, PoisonError},
    task::{Poll, Waker},
};

use crate::RenderError;
use crate::error::gpu;

/// The first mistake that nobody has asked for. A page has one graphics device.
#[cfg(target_arch = "wasm32")]
static KEPT: Mutex<Option<String>> = Mutex::new(None);

/// Everything asked to a device between its start and its end.
#[must_use]
pub(crate) struct Watch {
    #[cfg(not(target_arch = "wasm32"))]
    scope: wgpu::ErrorScopeGuard,
}

impl Watch {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn start(device: &wgpu::Device, filter: wgpu::ErrorFilter) -> Self {
        Self { scope: device.push_error_scope(filter) }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn start(_: &wgpu::Device, _: wgpu::ErrorFilter) -> Self {
        Self {}
    }

    /// The mistake, if there was one.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn end(self) -> Result<(), RenderError> {
        pollster::block_on(self.scope.pop()).map_or(Ok(()), |error| Err(gpu(error)))
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn end(self) -> Result<(), RenderError> {
        let mistake = KEPT.lock().unwrap_or_else(PoisonError::into_inner).take();
        mistake.map_or(Ok(()), |text| Err(RenderError::Gpu(text)))
    }
}

/// Waits until the graphics card has done `work`, or everything, which also frees what it no longer
/// needs. A browser cannot wait, and frees it later by itself.
pub(crate) fn wait_for(
    device: &wgpu::Device,
    work: Option<wgpu::SubmissionIndex>,
) -> Result<(), RenderError> {
    if cfg!(target_arch = "wasm32") {
        return Ok(());
    }
    let wait = wgpu::PollType::Wait { submission_index: work, timeout: None };
    device.poll(wait).map(drop).map_err(gpu)
}

/// Begins to keep the mistakes of a device.
#[cfg(target_arch = "wasm32")]
pub(crate) fn keep(device: &wgpu::Device) {
    let note = |text: String| {
        KEPT.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert(text);
    };
    device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| note(error.to_string())));
    device.set_device_lost_callback(move |reason, text| {
        if reason != wgpu::DeviceLostReason::Destroyed {
            note(format!("the browser took the graphics card away: {text}"));
        }
    });
}

/// Ends when the graphics card has done everything it was asked until now.
#[cfg(target_arch = "wasm32")]
pub(crate) fn all_done(queue: &wgpu::Queue) -> impl Future<Output = ()> + use<> {
    #[derive(Default)]
    struct State {
        is_done: bool,
        waker: Option<Waker>,
    }
    let state = Arc::new(Mutex::new(State::default()));
    let told = Arc::clone(&state);
    queue.on_submitted_work_done(move || {
        let mut state = told.lock().unwrap_or_else(PoisonError::into_inner);
        state.is_done = true;
        if let Some(waker) = state.waker.take() {
            waker.wake();
        }
    });
    std::future::poll_fn(move |context| {
        let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
        state.waker = Some(context.waker().clone());
        if state.is_done { Poll::Ready(()) } else { Poll::Pending }
    })
}
