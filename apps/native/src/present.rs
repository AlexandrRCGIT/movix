//! A single streaming video plane. Catalog images still use Iced's image atlas.
use crate::Msg;
use iced::{
    advanced::{
        image::{Handle, Image, Renderer as _},
        layout, mouse,
        widget::Tree,
        Layout, Renderer as _, Widget,
    },
    ContentFit, Element, Fill, Length, Rectangle, Renderer, Size, Theme,
};
use iced_wgpu::{
    graphics::Viewport,
    primitive::{Pipeline, Primitive, Renderer as _},
    wgpu::*,
};

pub fn view(frame: Handle, cover: bool) -> Element<'static, Msg> {
    Element::new(Plane(
        frame,
        if cover {
            ContentFit::Cover
        } else {
            ContentFit::Contain
        },
    ))
}

struct Plane(Handle, ContentFit);

impl Widget<Msg, Theme, Renderer> for Plane {
    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Fill, Fill)
    }
    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &iced::advanced::renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let Handle::Rgba { width, height, .. } = &self.0 else {
            return;
        };
        let bounds = layout.bounds();
        if bounds.width <= 0. || bounds.height <= 0. {
            return;
        }
        let size = self
            .1
            .fit(Size::new(*width as f32, *height as f32), bounds.size());
        let image = Rectangle {
            x: bounds.center_x() - size.width / 2.,
            y: bounds.center_y() - size.height / 2.,
            width: size.width,
            height: size.height,
        };
        if let Renderer::Primary(gpu) = renderer {
            if let Some(visible) = bounds.intersection(&image) {
                let crop = [visible.width / image.width, visible.height / image.height];
                gpu.with_layer(bounds, |gpu| {
                    gpu.draw_primitive(visible, Frame(self.0.clone(), crop))
                });
            }
        } else {
            renderer.draw_image(Image::new(self.0.clone()), image, bounds);
        }
    }
}

#[derive(Debug)]
struct Frame(Handle, [f32; 2]);

struct Stream {
    pipeline: RenderPipeline,
    sampler: Sampler,
    crop: Buffer,
    scale: [f32; 2],
    surface: Option<SurfaceFrame>,
    used: bool,
}

struct SurfaceFrame {
    texture: Texture,
    binding: BindGroup,
    id: iced::advanced::image::Id,
}

impl Pipeline for Stream {
    fn new(device: &Device, _: &Queue, format: TextureFormat) -> Self {
        let module = device.create_shader_module(include_wgsl!("present.wgsl"));
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("video plane"),
            layout: None,
            vertex: VertexState {
                module: &module,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("fs"),
                targets: &[Some(format.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        Self {
            pipeline,
            sampler: device.create_sampler(&SamplerDescriptor {
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                ..Default::default()
            }),
            crop: device.create_buffer(&BufferDescriptor {
                label: Some("video crop"),
                size: 8,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            scale: [0.; 2],
            surface: None,
            used: false,
        }
    }
    fn trim(&mut self) {
        // Release the full-size texture on the first frame outside the player.
        if !std::mem::take(&mut self.used) {
            self.surface = None;
        }
    }
}

impl Primitive for Frame {
    type Pipeline = Stream;
    fn prepare(
        &self,
        stream: &mut Stream,
        device: &Device,
        queue: &Queue,
        _: &Rectangle,
        _: &Viewport,
    ) {
        let Handle::Rgba {
            id,
            width,
            height,
            pixels,
        } = &self.0
        else {
            return;
        };
        stream.used = true;
        if stream.scale != self.1 {
            stream.scale = self.1;
            let [x, y] = self.1;
            queue.write_buffer(
                &stream.crop,
                0,
                &[x.to_ne_bytes(), y.to_ne_bytes()].concat(),
            );
        }
        let size = Extent3d {
            width: *width,
            height: *height,
            depth_or_array_layers: 1,
        };
        if let Some(surface) = &mut stream.surface {
            if surface.id == *id {
                return;
            }
            if surface.texture.size() == size {
                surface.id = *id;
            } else {
                stream.surface = None;
            }
        }
        let surface = stream.surface.get_or_insert_with(|| {
            let texture = device.create_texture(&TextureDescriptor {
                label: Some("video RGBA"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: if iced_wgpu::graphics::color::GAMMA_CORRECTION {
                    TextureFormat::Rgba8UnormSrgb
                } else {
                    TextureFormat::Rgba8Unorm
                },
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let binding = device.create_bind_group(&BindGroupDescriptor {
                label: Some("video plane"),
                layout: &stream.pipeline.get_bind_group_layout(0),
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(&view),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::Sampler(&stream.sampler),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: stream.crop.as_entire_binding(),
                    },
                ],
            });
            SurfaceFrame {
                texture,
                binding,
                id: *id,
            }
        });
        queue.write_texture(
            surface.texture.as_image_copy(),
            pixels,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            size,
        );
    }
    fn draw(&self, stream: &Stream, pass: &mut RenderPass<'_>) -> bool {
        if let Some(surface) = &stream.surface {
            pass.set_pipeline(&stream.pipeline);
            pass.set_bind_group(0, &surface.binding, &[]);
            pass.draw(0..3, 0..1);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::{advanced::renderer::Headless, Color, Font};

    #[tokio::test]
    #[ignore = "requires a wgpu adapter"]
    async fn video_plane_preserves_pixels_and_handles_crop_and_resize() {
        let mut renderer = Renderer::Primary(
            <iced_wgpu::Renderer as Headless>::new(Font::default(), 14.into(), None)
                .await
                .expect("wgpu"),
        );
        let mut render = |frame: Handle, fit| {
            let size = Size::new(64., 32.);
            let bounds = Rectangle::with_size(size);
            renderer.reset(bounds);
            let node = layout::Node::new(size);
            Plane(frame, fit).draw(
                &Tree::empty(),
                &mut renderer,
                &Theme::Dark,
                &Default::default(),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &bounds,
            );
            renderer.screenshot(Size::new(64, 32), 1., Color::BLACK)
        };
        let mut pixels = vec![];
        for i in 0..64 * 32 {
            pixels.extend_from_slice(&[(i % 256) as u8, (i / 64 * 7) as u8, 108, 255]);
        }
        let frame = Handle::from_rgba(64, 32, pixels.clone());
        for _ in 0..2 {
            let actual = render(frame.clone(), ContentFit::Contain);
            assert!(actual.iter().zip(&pixels).all(|(a, b)| a.abs_diff(*b) <= 1));
        }
        let red = [255u8, 0, 0, 255];
        assert_eq!(
            render(
                Handle::from_rgba(64, 32, red.repeat(64 * 32)),
                ContentFit::Cover
            ),
            red.repeat(64 * 32)
        );
        let square = Handle::from_rgba(32, 32, red.repeat(32 * 32));
        let fit = render(square.clone(), ContentFit::Contain);
        assert_eq!(fit[..4], [0, 0, 0, 255]);
        assert_eq!(fit[128..132], red);
        assert_eq!(render(square, ContentFit::Cover), red.repeat(64 * 32));
    }
}
