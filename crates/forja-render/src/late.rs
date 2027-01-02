use std::ops::Deref;
#[cfg(target_arch = "wasm32")]
use std::rc::Rc as Shared;
use std::sync::OnceLock;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Arc as Shared, Mutex, PoisonError};

use crate::device::Device;
#[cfg(not(target_arch = "wasm32"))]
use crate::mistakes::{Watch, bring};

/// The code of a shader that lights things. It is compiled when it is first used, with only what the game
/// needs, and again with all of it if a picture needs more, as [`Device::knows_all`] says.
#[derive(Clone)]
pub(crate) struct Shader(Shared<Code>);

struct Code {
    device: Device,
    label: &'static str,
    source: String,
    /// First the one with only what the game needs.
    made: [OnceLock<wgpu::ShaderModule>; 2],
}

/// Nothing of a browser may go to another thread.
#[cfg(not(target_arch = "wasm32"))]
type Create = dyn Fn(&wgpu::ShaderModule) -> wgpu::RenderPipeline + Send + Sync;
#[cfg(target_arch = "wasm32")]
type Create = dyn Fn(&wgpu::ShaderModule) -> wgpu::RenderPipeline;

/// A pipeline made when it is first used, because a game without rooms should not wait for theirs.
pub(crate) struct LatePipeline(Shared<Late>);

struct Late {
    shader: Shader,
    create: Box<Create>,
    /// As in [`Code::made`].
    made: [OnceLock<wgpu::RenderPipeline>; 2],
}

/// The pipelines of a game that are in use, to make them again in another thread with all that a picture
/// may need, before one does.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Default)]
pub(crate) struct Used(Shared<Mutex<Vec<Shared<Late>>>>);

impl Shader {
    /// `source` already has what all shaders share.
    pub(crate) fn new(device: &Device, label: &'static str, source: String) -> Self {
        Self(Shared::new(Code { device: device.clone(), label, source, made: Default::default() }))
    }

    fn module(&self, knows_all: bool) -> &wgpu::ShaderModule {
        let Code { device, label, source, made: [lean, whole] } = &*self.0;
        (if knows_all { whole } else { lean }).get_or_init(|| {
            let source =
                wgpu::ShaderSource::Wgsl((source.clone() + &device.source(knows_all)).into());
            device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source })
        })
    }
}

impl LatePipeline {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn new<F>(shader: &Shader, create: F) -> Self
    where
        F: Fn(&wgpu::ShaderModule) -> wgpu::RenderPipeline + Send + Sync + 'static,
    {
        Self::with(shader, Box::new(create))
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn new<F>(shader: &Shader, create: F) -> Self
    where
        F: Fn(&wgpu::ShaderModule) -> wgpu::RenderPipeline + 'static,
    {
        Self::with(shader, Box::new(create))
    }

    fn with(shader: &Shader, create: Box<Create>) -> Self {
        Self(Shared::new(Late { shader: shader.clone(), create, made: Default::default() }))
    }

    /// Makes it now, if it is not made.
    pub(crate) fn force(it: &Self) -> &wgpu::RenderPipeline {
        let device = &it.0.shader.0.device;
        let knows_all = device.knows_all();
        #[cfg(not(target_arch = "wasm32"))]
        if !knows_all && it.0.made[0].get().is_none() {
            device.used.lock().push(Shared::clone(&it.0));
        }
        it.0.get(knows_all)
    }
}

/// Makes them now with every core, and not when they are first used.
#[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "a browser says it to all"))]
pub(crate) fn get_ready<'a>(
    device: &wgpu::Device,
    pipelines: impl IntoIterator<Item = &'a LatePipeline>,
) {
    let all: Vec<_> = pipelines.into_iter().collect();
    #[cfg(not(target_arch = "wasm32"))]
    bring(forja_assets::in_parallel(&all, |it| {
        // Each thread has its own mistakes.
        let watch = Watch::start(device, wgpu::ErrorFilter::Validation);
        LatePipeline::force(it);
        watch.end()
    }));
    #[cfg(target_arch = "wasm32")]
    for it in all {
        LatePipeline::force(it);
    }
}

impl Late {
    fn get(&self, knows_all: bool) -> &wgpu::RenderPipeline {
        let [lean, whole] = &self.made;
        let made = if knows_all { whole } else { lean };
        made.get_or_init(|| (self.create)(self.shader.module(knows_all)))
    }
}

impl Deref for LatePipeline {
    type Target = wgpu::RenderPipeline;

    fn deref(&self) -> &wgpu::RenderPipeline {
        Self::force(self)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Used {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Shared<Late>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Makes those used since the last call again with all that a picture may need, in another thread.
    pub(crate) fn complete(&self) {
        let used = std::mem::take(&mut *self.lock());
        if used.is_empty() {
            return;
        }
        let work = move || {
            for it in used {
                // Nobody else has it: its game ended.
                if Shared::strong_count(&it) > 1 {
                    let device = &it.shader.0.device;
                    let watch = Watch::start(device, wgpu::ErrorFilter::Validation);
                    it.get(true);
                    // The picture that uses it tells what is wrong.
                    drop(watch.end());
                }
            }
        };
        // Without a thread, a picture that needs them waits for them.
        drop(std::thread::Builder::new().name("pipelines".into()).spawn(work));
    }
}
