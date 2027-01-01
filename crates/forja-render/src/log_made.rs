//! Experiment: says each pipeline and shader that is made, on the error output, with FORJA_MADE=1.
use std::time::Instant;
fn say(kind: &str, label: Option<&str>, entry: &str, start: Instant) {
    if std::env::var_os("FORJA_MADE").is_some() {
        eprintln!("MADE {kind} {:?} {entry} {:.2}", label.unwrap_or(""), start.elapsed().as_secs_f64() * 1e3);
    }
}
pub(crate) fn render(device: &wgpu::Device, it: &wgpu::RenderPipelineDescriptor<'_>) -> wgpu::RenderPipeline {
    let start = Instant::now();
    let made = device.create_render_pipeline(it);
    let f = it.fragment.as_ref().and_then(|f| f.entry_point).unwrap_or("-");
    say("render", it.label, &format!("{}/{f}", it.vertex.entry_point.unwrap_or("-")), start);
    made
}
pub(crate) fn compute(device: &wgpu::Device, it: &wgpu::ComputePipelineDescriptor<'_>) -> wgpu::ComputePipeline {
    let start = Instant::now();
    let made = device.create_compute_pipeline(it);
    say("compute", it.label, it.entry_point.unwrap_or("-"), start);
    made
}
pub(crate) fn module(device: &wgpu::Device, it: wgpu::ShaderModuleDescriptor<'_>) -> wgpu::ShaderModule {
    let start = Instant::now();
    let label = it.label.map(str::to_string);
    let made = device.create_shader_module(it);
    say("module", label.as_deref(), "-", start);
    made
}
