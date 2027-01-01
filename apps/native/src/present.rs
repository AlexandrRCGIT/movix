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

#[cfg(target_os = "macos")]
mod interop;
const GAMMA: bool = iced_wgpu::graphics::color::GAMMA_CORRECTION;

#[derive(Clone, Debug)]
pub enum VideoFrame {
    Pixels(Handle),
    #[cfg(target_os = "macos")]
    Shared(movex_desktop_core::player::SharedFrame),
}

impl VideoFrame {
    pub fn read(
        player: &movex_desktop_core::player::PlayerController,
        width: u32,
        height: u32,
        force: bool,
        gpu: bool,
    ) -> Result<Option<Self>, String> {
        #[cfg(target_os = "macos")]
        let force = if gpu
            && interop::available()
            && std::env::var("MOVEX_GL_READBACK").as_deref() != Ok("1")
        {
            match player.frame_shared(width, height, force) {
                Ok(frame) => return Ok(frame.map(Self::Shared)),
                Err(reason) => {
                    // Temporary backpressure during a resize only affects this frame.
                    if reason != movex_desktop_core::player::SharedFrame::POOL_BUSY {
                        interop::disable(&reason);
                    }
                    true
                }
            }
        } else {
            force
        };
        #[cfg(not(target_os = "macos"))]
        let _ = gpu;
        Ok(player.frame_rgba(width, height, force)?.map(|pixels| {
            let bytes = iced::advanced::graphics::core::Bytes::from_owner(pixels);
            Self::Pixels(Handle::from_rgba(width, height, bytes))
        }))
    }
    fn dimensions(&self) -> (u32, u32) {
        match self {
            Self::Pixels(Handle::Rgba { width, height, .. }) => (*width, *height),
            Self::Pixels(_) => unreachable!("video frames must be RGBA"),
            #[cfg(target_os = "macos")]
            Self::Shared(frame) => (frame.width(), frame.height()),
        }
    }
    pub(crate) fn rgba(&self) -> Result<Handle, String> {
        match self {
            Self::Pixels(h) => Ok(h.clone()),
            #[cfg(target_os = "macos")]
            Self::Shared(f) => Ok(Handle::from_rgba(f.width(), f.height(), f.to_rgba()?)),
        }
    }
}

pub fn view(frame: VideoFrame, cover: bool) -> Element<'static, Msg> {
    Element::new(Plane(
        frame,
        if cover {
            ContentFit::Cover
        } else {
            ContentFit::Contain
        },
    ))
}

struct Plane(VideoFrame, ContentFit);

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
        let (width, height) = self.0.dimensions();
        let bounds = layout.bounds();
        if bounds.width <= 0. || bounds.height <= 0. {
            return;
        }
        let size = self
            .1
            .fit(Size::new(width as f32, height as f32), bounds.size());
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
            #[cfg(target_os = "macos")]
            if matches!(self.0, VideoFrame::Shared(_)) {
                interop::disable("software compositor");
            }
            if let Ok(handle) = self.0.rgba() {
                renderer.draw_image(Image::new(handle), image, bounds);
            }
        }
    }
}

#[derive(Debug)]
struct Frame(VideoFrame, [f32; 2]);

struct Stream {
    pipeline: RenderPipeline,
    sampler: Sampler,
    crop: Buffer,
    scale: [f32; 2],
    surface: Option<SurfaceFrame>,
    #[cfg(target_os = "macos")]
    imports: interop::Imports,
    used: bool,
}

struct SurfaceFrame {
    texture: Texture,
    binding: BindGroup,
    id: iced::advanced::image::Id,
}

impl Stream {
    fn bind(&self, device: &Device, texture: &Texture) -> BindGroup {
        let view = texture.create_view(&Default::default());
        device.create_bind_group(&BindGroupDescriptor {
            label: Some("video plane"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&self.sampler),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: self.crop.as_entire_binding(),
                },
            ],
        })
    }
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
            #[cfg(target_os = "macos")]
            imports: Default::default(),
            used: false,
        }
    }
    fn trim(&mut self) {
        // Release the full-size texture on the first frame outside the player.
        if !std::mem::take(&mut self.used) {
            self.surface = None;
            #[cfg(target_os = "macos")]
            {
                self.imports = Default::default();
            }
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
        #[cfg(target_os = "macos")]
        {
            if let VideoFrame::Shared(frame) = &self.0 {
                let mut imports = std::mem::take(&mut stream.imports);
                if imports.prepare(stream, device, queue, frame) {
                    stream.imports = imports;
                    stream.surface = None;
                    return;
                }
                interop::disable("Metal could not import the OpenGL surface");
            } else {
                stream.imports = Default::default();
            }
        }
        let Ok(handle) = self.0.rgba() else { return };
        let Handle::Rgba {
            id,
            width,
            height,
            pixels,
        } = &handle
        else {
            return;
        };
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
        if stream.surface.is_none() {
            let texture = device.create_texture(&TextureDescriptor {
                label: Some("video RGBA"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: if GAMMA {
                    TextureFormat::Rgba8UnormSrgb
                } else {
                    TextureFormat::Rgba8Unorm
                },
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let binding = stream.bind(device, &texture);
            stream.surface = Some(SurfaceFrame {
                texture,
                binding,
                id: *id,
            });
        }
        let surface = stream.surface.as_ref().unwrap();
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
        let binding = stream.surface.as_ref().map(|s| &s.binding);
        #[cfg(target_os = "macos")]
        let binding = stream.imports.binding().or(binding);
        if let Some(binding) = binding {
            pass.set_pipeline(&stream.pipeline);
            pass.set_bind_group(0, binding, &[]);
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
            Plane(VideoFrame::Pixels(frame), fit).draw(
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

    #[cfg(target_os = "macos")]
    #[tokio::test]
    #[ignore = "requires Metal, libmpv, and MOVEX_TEST_VIDEO (moving silent clip, 5s+)"]
    async fn metal_samples_shared_frames_without_readback() {
        use movex_desktop_core::player::PlayerController;
        let mut renderer = Renderer::Primary(
            <iced_wgpu::Renderer as Headless>::new(Font::default(), 14.into(), None)
                .await
                .expect("Metal renderer"),
        );
        let mut render = |frame: VideoFrame| {
            let (w, h) = frame.dimensions();
            let size = Size::new(w as f32, h as f32);
            let bounds = Rectangle::with_size(size);
            renderer.reset(bounds);
            let node = layout::Node::new(size);
            Plane(frame, ContentFit::Contain).draw(
                &Tree::empty(),
                &mut renderer,
                &Theme::Dark,
                &Default::default(),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &bounds,
            );
            renderer.screenshot(Size::new(w, h), 1., Color::BLACK)
        };
        let player = PlayerController::new();
        assert!(player.init_video_surface().unwrap());
        player
            .load_url(
                &std::env::var("MOVEX_TEST_VIDEO").unwrap(),
                1,
                0.,
                false,
                |_| {},
            )
            .unwrap();
        let shaders = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../desktop/src-tauri/resources/shaders/anime4k");
        let mut previous = Vec::new();
        for &preset in &crate::video::PRESETS {
            player.set_anime4k(preset, Some(&shaders)).unwrap();
            let mut last = None;
            for i in 0..10 {
                let (w, h) = if i < 8 { (640, 360) } else { (960, 540) };
                let shared = tokio::time::timeout(std::time::Duration::from_secs(5), async {
                    loop {
                        player.wait_for_frame().await;
                        if let Some(frame) = player.frame_shared(w, h, false).unwrap() {
                            break frame;
                        }
                    }
                })
                .await
                .expect("missing video notification");
                let pixels = render(VideoFrame::Shared(shared.clone()));
                assert!(interop::available(), "unexpected CPU fallback");
                if i == 9 {
                    last = Some((shared, pixels));
                }
            }
            let (shared, pixels) = last.unwrap();
            let reference = render(VideoFrame::Pixels(Handle::from_rgba(
                shared.width(),
                shared.height(),
                shared.to_rgba().unwrap(),
            )));
            assert!(
                pixels
                    .iter()
                    .zip(&reference)
                    .all(|(a, b)| a.abs_diff(*b) <= 1),
                "Metal changed colors or orientation for {preset}"
            );
            assert!(pixels != previous, "stale {preset} frame");
            previous = pixels;
        }
        player.stop(1).unwrap();
    }
}
