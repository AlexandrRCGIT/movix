use super::*;
use iced::{advanced::Renderer as _, border, color, gradient::Linear, Color, Fill};
use std::sync::OnceLock;

// Animate only visible placeholders. A slow image must not rebuild the whole view.
struct Loading {
    size: Size<Length>,
    radius: f32,
    start: Instant,
    done: Option<Instant>,
    header: bool,
    overlay: bool,
}

pub fn shimmer(
    width: impl Into<Length>,
    height: impl Into<Length>,
    radius: f32,
    overlay: bool,
) -> Element<'static, Msg> {
    static CLOCK: OnceLock<Instant> = OnceLock::new();
    Element::new(Loading {
        size: Size::new(width.into(), height.into()),
        radius,
        start: *CLOCK.get_or_init(Instant::now),
        done: None,
        header: false,
        overlay,
    })
}

pub fn bar(start: Instant, done: Option<Instant>) -> Element<'static, Msg> {
    Element::new(Loading {
        size: Size::new(Fill, Length::Fixed(3.)),
        radius: 2.,
        start,
        done,
        header: true,
        overlay: false,
    })
}

impl Widget<Msg, Theme, Renderer> for Loading {
    fn size(&self) -> Size<Length> {
        self.size
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, self.size.width, self.size.height)
    }
    fn update(
        &mut self,
        _: &mut Tree,
        event: &Event,
        l: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        viewport: &Rectangle,
    ) {
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            if self.done.is_none() && l.bounds().intersection(viewport).is_some() {
                shell.request_redraw_at(
                    *now + Duration::from_millis(if self.header { 16 } else { 32 }),
                );
            }
        }
    }
    fn draw(
        &self,
        _: &Tree,
        r: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        l: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let mut bounds = l.bounds();
        if bounds.intersection(viewport).is_none() {
            return;
        }
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.start).as_secs_f32();
        let (base, light, phase) = if self.header {
            let finish = self.done.map_or(0., opacity);
            let loading = 0.07 + 0.83 * (1. - (-2.2 * elapsed).exp());
            bounds.width *= loading + (1. - loading) * finish;
            let alpha = 1. - finish.powi(4);
            (
                color!(0x4197ff).scale_alpha(alpha),
                color!(0xa7ddff).scale_alpha(alpha),
                elapsed * 1.35,
            )
        } else {
            let base = if self.overlay {
                Color::TRANSPARENT
            } else {
                color!(0x25252b)
            };
            let light = if self.overlay {
                Color::WHITE.scale_alpha(0.13)
            } else {
                color!(0x393941)
            };
            (base, light, elapsed * 0.76)
        };
        let f = phase.fract();
        let peak = 0.001 + 0.998 * f;
        let intensity = (f * std::f32::consts::PI).sin();
        let highlight = Color::from_rgba(
            base.r + (light.r - base.r) * intensity,
            base.g + (light.g - base.g) * intensity,
            base.b + (light.b - base.b) * intensity,
            base.a + (light.a - base.a) * intensity,
        );
        let gradient =
            Linear::new(std::f32::consts::FRAC_PI_2 + if self.header { 0. } else { 0.25 })
                .add_stop((peak - 0.42).max(0.), base)
                .add_stop(peak, highlight)
                .add_stop((peak + 0.42).min(1.), base);
        r.fill_quad(
            renderer::Quad {
                bounds,
                border: border::rounded(self.radius),
                ..Default::default()
            },
            gradient,
        );
    }
}
