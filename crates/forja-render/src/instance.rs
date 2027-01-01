/// Opens what finds the graphics devices.
pub(crate) fn open() -> wgpu::Instance {
    wgpu::Instance::new(asked_for())
}

/// The shaders are optimised also in a build for tests, so that they are those that players get: without it,
/// the software driver of Windows sometimes never ended a long one or crashed. What is asked of the device
/// is checked as in any other build for tests.
fn asked_for() -> wgpu::InstanceDescriptor {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.flags.remove(wgpu::InstanceFlags::DEBUG);
    descriptor
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_for_tests_draws_with_the_shaders_that_players_get() {
        let flags = asked_for().flags;
        assert!(!flags.contains(wgpu::InstanceFlags::DEBUG));
        assert_eq!(flags.contains(wgpu::InstanceFlags::VALIDATION), cfg!(debug_assertions));
    }
}
