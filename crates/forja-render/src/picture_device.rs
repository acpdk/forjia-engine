use std::cell::RefCell;
use std::ops::Deref;

use crate::device::Device;

/// The graphics device, with the textures that only serve while a picture is drawn. The next picture
/// uses them again, because a driver may take longer to find memory for them than to draw.
pub(crate) struct PictureDevice {
    device: Device,
    lent: RefCell<Vec<Lent>>,
}

struct Lent {
    texture: wgpu::Texture,
    /// Pictures that still need it, with the one that is drawn.
    pictures: u8,
}

impl PictureDevice {
    pub(crate) fn new(device: Device) -> Self {
        Self { device, lent: RefCell::default() }
    }

    /// Begins a picture, which may take the textures of the last one.
    pub(crate) fn begin(&self) {
        let mut lent = self.lent.borrow_mut();
        // Those that the last picture had no use for were of another size or of another scene.
        lent.retain(|it| it.pictures > 0);
        lent.iter_mut().for_each(|it| it.pictures = it.pictures.saturating_sub(1));
    }

    /// Nobody writes in what was taken for `view` until the next picture ends, because that one reads it.
    pub(crate) fn keep(&self, view: &wgpu::TextureView) {
        let mut lent = self.lent.borrow_mut();
        lent.iter_mut().filter(|it| it.texture == *view.texture()).for_each(|it| it.pictures = 2);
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
        let mut lent = self.lent.borrow_mut();
        let serves = |it: &&mut Lent| {
            let texture = &it.texture;
            it.pictures == 0
                && (texture.format(), texture.size(), texture.usage()) == (format, size, usage)
        };
        if let Some(found) = lent.iter_mut().find(serves) {
            found.pictures = 1;
            return found.texture.clone();
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        lent.push(Lent { texture: texture.clone(), pictures: 1 });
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
        device.begin();
        let first = [take(LIGHT, 8), take(LIGHT, 8), take(DEPTH, 8)];
        assert_ne!(first[0], first[1], "two of the same picture");
        device.begin();
        assert_eq!([take(LIGHT, 8), take(LIGHT, 8), take(DEPTH, 8)], first);
        device.begin();
        let larger = take(LIGHT, 16);
        device.begin();
        assert!(!first.contains(&take(LIGHT, 8)), "what a picture does not use is not kept");
        device.begin();
        let before = device.take_step(LIGHT, (16, 16));
        device.keep(&before);
        for is_free in [false, true] {
            device.begin();
            let after = device.take_step(LIGHT, (16, 16));
            assert_eq!(after.texture() == before.texture(), is_free, "the next picture reads it");
        }
        assert_ne!(*before.texture(), larger);
    }
}
