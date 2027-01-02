//! What the graphics driver says when something was wrong. A computer waits for its answer. A browser
//! gives it later, when the game has given the thread back, so there it is kept for the next one who
//! asks: a mistake is always reported, one picture late.

#[cfg(target_arch = "wasm32")]
use std::{
    sync::{Arc, Mutex, PoisonError},
    task::{Poll, Waker},
};

#[cfg(not(target_arch = "wasm32"))]
use std::cell::RefCell;

use crate::RenderError;
use crate::error::gpu;

/// The first mistake that nobody has asked for. A page has one graphics device.
#[cfg(target_arch = "wasm32")]
static KEPT: Mutex<Option<String>> = Mutex::new(None);

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    /// The first mistake of the threads that worked for this one.
    static BROUGHT: RefCell<Option<RenderError>> = const { RefCell::new(None) };
}

/// Keeps for the next [`Watch`] of this thread that ends the first mistake that others found for it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn bring(found: impl IntoIterator<Item = Result<(), RenderError>>) {
    if let Some(mistake) = found.into_iter().find_map(Result::err) {
        BROUGHT.with_borrow_mut(|it| {
            it.get_or_insert(mistake);
        });
    }
}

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
        let own = pollster::block_on(self.scope.pop()).map(gpu);
        BROUGHT.take().or(own).map_or(Ok(()), Err)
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

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::device::{Device, Known};
    use crate::late::{LatePipeline, Shader, get_ready};

    #[test]
    fn what_goes_wrong_in_another_thread_is_told_to_who_asked() {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, _queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let device = Device::new(device, Known::default());
        let shader = Shader::new(&device, "depth", include_str!("depth.wgsl").to_string());
        let late = |entry: &'static str| {
            let device = device.clone();
            LatePipeline::new(&shader, move |shader| {
                let program = (shader, entry, &[][..]);
                crate::finish::create_pipeline(&device, program, crate::painter::COLOR, (None, 1))
            })
        };
        let watch = Watch::start(&device, wgpu::ErrorFilter::Validation);
        get_ready(&device, &["none", "nothing", "no", "never"].map(late));
        assert!(watch.end().is_err());
        let watch = Watch::start(&device, wgpu::ErrorFilter::Validation);
        assert!(watch.end().is_ok(), "a mistake is told once");
    }
}
