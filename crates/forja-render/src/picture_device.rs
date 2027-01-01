use std::cell::RefCell;
use std::ops::Deref;

use crate::device::Device;

/// The graphics device, with the textures that only serve while a picture is drawn. The next picture
/// uses them again, because a driver may take longer to find memory for them than to draw.
pub(crate) struct PictureDevice {
    device: Device,
    /// Nothing while no texture can be used again.
    kept: RefCell<Option<Vec<Kept>>>,
}

struct Kept {
    texture: wgpu::Texture,
    is_taken: bool,
}

impl PictureDevice {
    pub(crate) fn new(device: Device) -> Self {
        Self { device, kept: RefCell::default() }
    }

    /// Begins a picture, which may take the textures of the last one. They are never used again if
    /// `outlive`, because then something of this picture is read in the next.
    pub(crate) fn begin(&self, outlive: bool) {
        let mut kept = self.kept.borrow_mut();
        if outlive {
            *kept = None;
            return;
        }
        let kept = kept.get_or_insert_default();
        // Those that the last picture had no use for were of another size or of another scene.
        kept.retain(|it| it.is_taken);
        kept.iter_mut().for_each(|it| it.is_taken = false);
    }

    /// A texture that nothing else of this picture uses. It has anything in it, so it is filled
    /// before it is read.
    pub(crate) fn take(
        &self,
        format: wgpu::TextureFormat,
        extra_usage: wgpu::TextureUsages,
        (width, height): (u32, u32),
    ) -> wgpu::Texture {
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | extra_usage;
        let create = || {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("picture"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let mut kept = self.kept.borrow_mut();
        let Some(kept) = kept.as_mut() else {
            return create();
        };
        let serves = |it: &&mut Kept| {
            let texture = &it.texture;
            !it.is_taken
                && (texture.format(), texture.size(), texture.usage()) == (format, size, usage)
        };
        if let Some(found) = kept.iter_mut().find(serves) {
            found.is_taken = true;
            return found.texture.clone();
        }
        let texture = create();
        kept.push(Kept { texture: texture.clone(), is_taken: true });
        texture
    }

    /// One that a step writes and another reads.
    pub(crate) fn take_step(
        &self,
        format: wgpu::TextureFormat,
        size: (u32, u32),
    ) -> wgpu::TextureView {
        self.take(format, wgpu::TextureUsages::TEXTURE_BINDING, size)
            .create_view(&Default::default())
    }

    /// One that `other` can be copied to.
    pub(crate) fn take_like(&self, other: &wgpu::TextureView) -> wgpu::TextureView {
        let other = other.texture();
        let usage = wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST;
        self.take(other.format(), usage, (other.width(), other.height()))
            .create_view(&Default::default())
    }
}

impl Deref for PictureDevice {
    type Target = Device;

    fn deref(&self) -> &Device {
        &self.device
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Known;
    use crate::painter::{DEPTH, LIGHT};
    use crate::turns::Turn;

    #[test]
    fn a_picture_uses_the_textures_of_the_last_one() {
        let _turn = Turn::to_open();
        let adapter =
            pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default()))
                .unwrap();
        let (device, _) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let device = PictureDevice::new(Device::new(device, Known::default()));
        let take = |format, side| device.take(format, wgpu::TextureUsages::empty(), (side, side));
        device.begin(false);
        let first = [take(LIGHT, 8), take(LIGHT, 8), take(DEPTH, 8)];
        assert_ne!(first[0], first[1], "two of the same picture");
        device.begin(false);
        assert_eq!([take(LIGHT, 8), take(LIGHT, 8), take(DEPTH, 8)], first);
        device.begin(false);
        let larger = take(LIGHT, 16);
        device.begin(false);
        assert!(!first.contains(&take(LIGHT, 8)), "what a picture does not use is not kept");
        device.begin(true);
        let outlives = take(LIGHT, 16);
        device.begin(false);
        let after = take(LIGHT, 16);
        assert!(after != outlives && after != larger, "what is read later is not used again");
    }
}
