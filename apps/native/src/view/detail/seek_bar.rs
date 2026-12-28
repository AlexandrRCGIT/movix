use super::*;
use iced::{
    advanced::{
        layout, mouse, renderer, widget::Tree, Clipboard, Layout, Renderer as _, Shell, Widget,
    },
    Event, Length, Rectangle, Renderer, Size,
};

/// Only a pointer drag defers seeking. Keyboard shortcuts seek directly.
struct SeekBar {
    position: f64,
    duration: f64,
    buffered: f64,
    markers: Vec<f32>,
    dragging: bool,
}

impl App {
    pub(super) fn timeline(&self, position: f64) -> Ui<'static> {
        let s = &self.video.state;
        Element::new(SeekBar {
            position,
            duration: s.duration_sec,
            buffered: s.position_sec + s.cache_duration_sec,
            markers: self.markers(),
            dragging: self.video.scrub.is_some(),
        })
    }
}

fn seek_time(bounds: Rectangle, x: f32, duration: f64) -> f64 {
    let fraction = ((x - bounds.x) / bounds.width.max(1.)).clamp(0., 1.);
    let seconds = f64::from(fraction) * duration;
    if fraction == 1. {
        duration
    } else {
        ((seconds * 2.).round() / 2.).min(duration)
    }
}

impl Widget<Msg, Theme, Renderer> for SeekBar {
    fn size(&self) -> Size<Length> {
        Size::new(Fill, Length::Fixed(24.))
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Fill, 24)
    }

    fn update(
        &mut self,
        _: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        _: &Rectangle,
    ) {
        let bounds = layout.bounds();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if cursor.is_over(bounds) =>
            {
                self.dragging = true
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if self.dragging => {}
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Window(window::Event::Unfocused)
                if self.dragging =>
            {
                self.dragging = false;
                shell.publish(Msg::Video(Control::CommitSeek));
                return;
            }
            _ => return,
        }
        if let Some(point) = cursor.land().position() {
            shell.publish(Msg::Video(Control::Scrub(seek_time(
                bounds,
                point.x,
                self.duration,
            ))));
            shell.capture_event();
        }
    }

    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        if self.dragging || cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let x = bounds.x;
        let width = bounds.width;
        let span = |t: f64| width * (t / self.duration).clamp(0., 1.) as f32;
        let mut paint = |x, w: f32, h: f32, radius: f32, color| {
            if w > 0. {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x,
                            y: bounds.center_y() - h / 2.,
                            width: w,
                            height: h,
                        },
                        border: iced::border::rounded(radius),
                        ..Default::default()
                    },
                    color,
                );
            }
        };
        paint(x, width, 4., 2., Color::WHITE.scale_alpha(0.25));
        paint(
            x,
            span(self.buffered),
            4.,
            2.,
            Color::WHITE.scale_alpha(0.35),
        );
        paint(x, span(self.position), 4., 2., color!(0x60a5fa));
        for fraction in &self.markers {
            paint(x + fraction * width - 1., 2., 4., 0., BG);
        }
        if self.dragging || cursor.is_over(bounds) {
            paint(x + span(self.position) - 6., 12., 12., 6., Color::WHITE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_rounds_to_half_seconds_and_clamps_to_media_edges() {
        let bounds = Rectangle {
            x: 24.,
            y: 0.,
            width: 100.,
            height: 24.,
        };
        assert_eq!(seek_time(bounds, 1., 60.2), 0.);
        assert_eq!(seek_time(bounds, 74., 60.2), 30.);
        assert_eq!(seek_time(bounds, 75., 60.2), 30.5);
        assert_eq!(seek_time(bounds, 125., 60.2), 60.2);
    }
}
