//! Import the completed CGL frame on Iced's own Metal device. Never submit
//! work on a second Metal queue: recycling follows wgpu submission order.
use super::{Stream, GAMMA};
use iced_wgpu::wgpu::{self, hal, BindGroup, Device, Queue, Texture};
use metal::{
    foreign_types::ForeignType,
    objc::{runtime::Sel, Message},
};
use movex_desktop_core::player::SharedFrame;
use std::sync::atomic::{AtomicBool, Ordering};

static DISABLED: AtomicBool = AtomicBool::new(false);

pub(super) fn available() -> bool {
    !DISABLED.load(Ordering::Relaxed)
}

pub(super) fn disable(reason: &str) {
    if !DISABLED.swap(true, Ordering::Relaxed) {
        eprintln!("IOSurface unavailable, switching to RGBA: {reason}");
    }
}

struct Slot {
    address: usize,
    binding: BindGroup,
    // Retains the underlying IOSurface even if the GL pool changes on resize.
    _texture: Texture,
}

struct Lease {
    frame: Option<SharedFrame>,
    queue: Queue,
    index: usize,
}

impl Drop for Lease {
    fn drop(&mut self) {
        // Replaced during prepare of the NEXT frame (or an idle trim), after
        // Iced submitted every pass which sampled this surface.
        if let Some(frame) = self.frame.take() {
            self.queue.on_submitted_work_done(move || drop(frame));
        }
    }
}

#[derive(Default)]
pub(super) struct Imports {
    current: Option<Lease>,
    slots: Vec<Slot>,
}

impl Imports {
    pub fn binding(&self) -> Option<&BindGroup> {
        self.current.as_ref().map(|l| &self.slots[l.index].binding)
    }

    pub fn prepare(
        &mut self,
        stream: &Stream,
        device: &Device,
        queue: &Queue,
        frame: &SharedFrame,
    ) -> bool {
        if self
            .current
            .as_ref()
            .and_then(|l| l.frame.as_ref())
            .is_some_and(|last| last.id() == frame.id())
        {
            return true;
        }
        let address = frame.as_ptr() as usize;
        let index = if let Some(i) = self.slots.iter().position(|s| s.address == address) {
            i
        } else {
            let Some(texture) = import(device, frame) else {
                return false;
            };
            let binding = stream.bind(device, &texture);
            let slot = Slot {
                address,
                binding,
                _texture: texture,
            };
            if self.slots.len() == 4 {
                self.slots.clear();
            }
            self.slots.push(slot);
            self.slots.len() - 1
        };
        self.current = Some(Lease {
            frame: Some(frame.clone()),
            queue: queue.clone(),
            index,
        });
        true
    }
}

fn import(device: &Device, frame: &SharedFrame) -> Option<Texture> {
    let (format, pixel) = if GAMMA {
        (
            wgpu::TextureFormat::Bgra8UnormSrgb,
            metal::MTLPixelFormat::BGRA8Unorm_sRGB,
        )
    } else {
        (
            wgpu::TextureFormat::Bgra8Unorm,
            metal::MTLPixelFormat::BGRA8Unorm,
        )
    };
    let size = wgpu::Extent3d {
        width: frame.width(),
        height: frame.height(),
        depth_or_array_layers: 1,
    };
    let desc = metal::TextureDescriptor::new();
    desc.set_texture_type(metal::MTLTextureType::D2);
    desc.set_width(size.width as _);
    desc.set_height(size.height as _);
    desc.set_pixel_format(pixel);
    desc.set_storage_mode(metal::MTLStorageMode::Shared);
    desc.set_usage(metal::MTLTextureUsage::ShaderRead);
    // SAFETY: the retained IOSurface has one initialized BGRA plane. The
    // selector returns a +1 MTLTexture (or nil), exactly the ownership needed
    // by Texture::from_ptr. Release wgpu's device guard before re-entering it.
    let raw = unsafe {
        let hal = device.as_hal::<hal::api::Metal>()?;
        let native = hal.raw_device().lock();
        let texture: *mut metal::MTLTexture = native
            .as_ref()
            .send_message(
                Sel::register("newTextureWithDescriptor:iosurface:plane:"),
                (desc.as_ptr(), frame.as_ptr(), 0 as metal::NSUInteger),
            )
            .ok()?;
        if texture.is_null() {
            return None;
        }
        metal::Texture::from_ptr(texture)
    };
    // SAFETY: both descriptors describe the same single-sample, single-level
    // texture on the device above. wgpu can only sample it.
    Some(unsafe {
        let imported = hal::metal::Device::texture_from_raw(
            raw,
            format,
            metal::MTLTextureType::D2,
            1,
            1,
            size.into(),
        );
        device.create_texture_from_hal::<hal::api::Metal>(
            imported,
            &wgpu::TextureDescriptor {
                label: Some("AnimeView IOSurface"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
        )
    })
}
