use crate::{video::Setting, Msg};
use iced::{
    advanced::{
        layout, mouse, overlay, renderer,
        widget::{operation::scrollable, tree, Id, Operation, Tree},
        Clipboard, Layout, Shell, Widget,
    },
    animation::Easing,
    window, Animation, Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector,
};
use std::time::{Duration, Instant};

pub mod loading;
mod reveal;
pub use reveal::{drawer, fold};

/// Ease out with a small overshoot. Reversals start at the current position.
#[derive(Default)]
pub struct Spring {
    start: Option<Instant>,
    from: f32,
    pub open: bool,
}

const OPEN_DURATION: Duration = Duration::from_millis(310);

impl Spring {
    fn duration(&self) -> Duration {
        if self.open {
            OPEN_DURATION
        } else {
            Duration::from_millis(175)
        }
    }
    fn at(&self, now: Instant) -> f32 {
        let target = if self.open { 1. } else { 0. };
        let Some(start) = self.start else {
            return target;
        };
        let t = (now.saturating_duration_since(start).as_secs_f32()
            / self.duration().as_secs_f32())
        .min(1.);
        let u = t - 1.;
        let eased = if self.open {
            1. + 2. * u * u * u + u * u
        } else {
            t * t * (3. - 2. * t)
        };
        (self.from + (target - self.from) * eased).max(0.)
    }
    pub fn to(&mut self, open: bool) {
        if self.open == open {
            return;
        }
        self.redirect(open, Instant::now());
    }

    fn redirect(&mut self, open: bool, now: Instant) {
        self.from = self.at(now);
        self.start = Some(now);
        self.open = open;
    }
    pub fn value(&self) -> f32 {
        self.at(Instant::now())
    }
    pub fn visible(&self) -> bool {
        self.open || self.start.is_some()
    }
    pub fn finish(&mut self, now: Instant) {
        if self
            .start
            .is_some_and(|s| now.saturating_duration_since(s) >= self.duration())
        {
            self.start = None;
        }
    }
}

const SLIDE: Duration = Duration::from_millis(320);
const BOOKMARK: Duration = Duration::from_millis(390);
const FADE: Duration = Duration::from_millis(180);

#[derive(Default)]
pub struct Motion {
    pub menu: Spring,
    pub filters: Spring,
    pub detail_started: Option<Instant>,
    pub detail_done: Option<Instant>,
    bookmarks: std::collections::HashMap<String, Instant>,
    switches: [Transition; 3],
    pub layout: Transition,
    pub slide: Option<(usize, Instant)>,
    artwork_until: Option<Instant>,
}

#[derive(Default)]
pub struct Transition(Option<Animation<bool>>);

impl Transition {
    pub fn to(&mut self, on: bool) {
        self.0
            .get_or_insert_with(|| {
                Animation::new(!on)
                    .duration(Duration::from_millis(235))
                    .easing(Easing::EaseOutBack)
            })
            .go_mut(on, Instant::now());
    }

    pub fn value(&self, on: bool) -> f32 {
        self.0.as_ref().map_or(if on { 1. } else { 0. }, |a| {
            a.interpolate(0., 1., Instant::now())
        })
    }
}

fn bookmark_scale(elapsed: Duration) -> f32 {
    // Compress, pop, then settle without moving the surrounding controls.
    let t = elapsed.as_secs_f32() / BOOKMARK.as_secs_f32();
    let (a, b, u) = if t < 0.16 {
        (1., 0.78, t / 0.16)
    } else if t < 0.45 {
        (0.78, 1.34, (t - 0.16) / 0.29)
    } else if t < 0.73 {
        (1.34, 0.94, (t - 0.45) / 0.28)
    } else {
        (0.94, 1., ((t - 0.73) / 0.27).min(1.))
    };
    a + (b - a) * u * u * (3. - 2. * u)
}

impl Motion {
    pub fn bookmark(&mut self, id: String) {
        self.bookmarks.insert(id, Instant::now());
    }

    pub fn bookmark_size(&self, id: &str) -> f32 {
        17. * self
            .bookmarks
            .get(id)
            .map_or(1., |start| bookmark_scale(start.elapsed()))
    }

    pub fn toggle(&mut self, setting: Setting, on: bool) {
        self.switches[setting as usize].to(on);
    }
    pub fn switch(&self, setting: Setting, on: bool) -> f32 {
        self.switches[setting as usize].value(on)
    }
    pub fn artwork(&mut self) -> Instant {
        let start = Instant::now();
        self.artwork_until = Some(start + FADE);
        start
    }
    pub fn slide_progress(&self) -> Option<(usize, f32)> {
        self.slide.map(|(from, start)| {
            let t = (start.elapsed().as_secs_f32() / SLIDE.as_secs_f32()).min(1.);
            (from, t * t * (3. - 2. * t))
        })
    }
    pub fn active(&self) -> bool {
        !self.bookmarks.is_empty()
            || self.menu.start.is_some()
            || self.filters.start.is_some()
            || self.detail_done.is_some()
            || self.slide.is_some()
            || self.artwork_until.is_some()
            || self.layout.0.is_some()
            || self.switches.iter().any(|slot| slot.0.is_some())
    }
    pub fn finish_frame(&mut self, now: Instant) {
        self.bookmarks
            .retain(|_, start| now.saturating_duration_since(*start) < BOOKMARK);
        self.menu.finish(now);
        self.filters.finish(now);
        if self
            .detail_done
            .is_some_and(|done| now.saturating_duration_since(done) >= FADE)
        {
            self.detail_started = None;
            self.detail_done = None;
        }

        self.slide = self
            .slide
            .filter(|(_, start)| now.saturating_duration_since(*start) < SLIDE);
        self.artwork_until = self.artwork_until.filter(|until| *until > now);
        for slot in self.switches.iter_mut().chain([&mut self.layout]) {
            if slot.0.as_ref().is_some_and(|a| !a.is_animating(now)) {
                slot.0 = None;
            }
        }
    }
}

pub fn opacity(start: Instant) -> f32 {
    let t = (start.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.);
    t * (2. - t)
}

// Only discrete wheel notches need easing. Pixel deltas already carry platform inertia.
#[derive(Default)]
struct Wheel {
    pending: f32,
    last: Option<Instant>,
    in_genres: bool,
}
impl Wheel {
    fn push(&mut self, lines: f32, now: Instant) -> f32 {
        if self.pending * lines < 0. {
            self.pending = 0.;
        }
        let first = lines * 0.2;
        self.pending += lines - first;
        self.last.get_or_insert(now);
        first
    }
    fn advance(&mut self, now: Instant) -> f32 {
        let Some(last) = self.last else {
            return 0.;
        };
        let dt = now.saturating_duration_since(last).as_secs_f32();
        let before = self.pending;
        self.pending *= (-dt / 0.038).exp();
        if self.pending.abs() < 0.005 {
            *self = Self::default();
        } else {
            self.last = Some(now.max(last));
        }
        before - self.pending
    }
}

// Iced may keep a wheel transaction on the outer view even after the pointer
// enters the genre list. Route directly to its actual layout bounds, including
// the parent offset, and consume overscroll at both ends.
struct GenreScroll {
    pointer: mouse::Cursor,
    offset: Vector,
    dy: f32,
    hit: bool,
}

impl Operation for GenreScroll {
    fn traverse(&mut self, visit: &mut dyn FnMut(&mut dyn Operation)) {
        if !self.hit {
            visit(self);
        }
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        state: &mut dyn scrollable::Scrollable,
    ) {
        if id == Some(&Id::new("main")) {
            self.offset = translation;
        } else if id == Some(&Id::new("genre-list")) && (self.pointer + self.offset).is_over(bounds)
        {
            self.hit = true;
            state.scroll_by(
                scrollable::AbsoluteOffset { x: 0., y: self.dy },
                bounds,
                content,
            );
        }
    }
}

#[derive(Default)]
struct PageScroll {
    wheel: Wheel,
    expanded: bool,
    center: Option<(Instant, f32)>,
}

impl PageScroll {
    fn should_center(&mut self, expanded: bool, event: &Event) -> bool {
        let opening = expanded && !self.expanded;
        if self.expanded != expanded {
            self.wheel = Wheel::default();
            self.center = None;
            self.expanded = expanded;
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(_) | mouse::Event::WheelScrolled { .. })
            | Event::Keyboard(iced::keyboard::Event::KeyPressed { .. })
            | Event::Touch(_)
            | Event::Window(window::Event::Unfocused) => {
                self.center = None;
                false
            }
            _ => {
                opening
                    || (self.center.is_some()
                        && matches!(event, Event::Window(window::Event::RedrawRequested(_))))
            }
        }
    }
}

#[derive(Default)]
struct FilterBounds {
    offset: f32,
    promo: f32,
    panel: Option<Rectangle>,
}

impl FilterBounds {
    fn target(&self, viewport: Rectangle) -> Option<f32> {
        // The banner above the filters is collapsing during the same transition.
        Some((self.panel?.center_y() - self.promo - viewport.center_y()).max(0.))
    }
}

impl Operation for FilterBounds {
    fn traverse(&mut self, visit: &mut dyn FnMut(&mut dyn Operation)) {
        if self.panel.is_none() {
            visit(self);
        }
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        _: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn scrollable::Scrollable,
    ) {
        if id == Some(&Id::new("main")) {
            self.offset = translation.y;
        }
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(&Id::new("catalog-promo")) {
            self.promo = bounds.height;
        } else if id == Some(&Id::new("filter-panel")) {
            self.panel = Some(bounds);
        }
    }
}

struct Smooth<'a>(Element<'a, Msg>, bool);

pub fn smooth<'a>(content: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    smooth_page(content, false)
}

pub fn smooth_page<'a>(content: impl Into<Element<'a, Msg>>, genres: bool) -> Element<'a, Msg> {
    Element::new(Smooth(content.into(), genres))
}

fn wheel_event(y: f32) -> Event {
    Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Lines { x: 0., y },
    })
}

impl Widget<Msg, Theme, Renderer> for Smooth<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<PageScroll>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(PageScroll::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.0)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.children[0].diff(&self.0);
    }
    fn size(&self) -> Size<Length> {
        self.0.as_widget().size()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.0
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        r: &Renderer,
        op: &mut dyn Operation,
    ) {
        self.0
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, r, op);
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        r: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        viewport: &Rectangle,
    ) {
        let page = tree.state.downcast_mut::<PageScroll>();
        let child = self.0.as_widget_mut();
        let state = &mut tree.children[0];
        if page.should_center(self.1, event) {
            let mut bounds = FilterBounds::default();
            child.operate(state, layout, r, &mut bounds);
            if let Some(target) = bounds.target(layout.bounds()) {
                let (start, from) = *page
                    .center
                    .get_or_insert_with(|| (Instant::now(), bounds.offset));
                let t = (start.elapsed().as_secs_f32() / OPEN_DURATION.as_secs_f32()).min(1.);
                let y = from + (target - from) * t * t * (3. - 2. * t);
                let mut scroll = scrollable::scroll_by::<()>(
                    Id::new("main"),
                    scrollable::AbsoluteOffset {
                        x: 0.,
                        y: y - bounds.offset,
                    },
                );
                child.operate(state, layout, r, &mut scroll);
                if t < 1. {
                    shell.request_redraw();
                } else {
                    page.center = None;
                }
            } else {
                page.center = None;
            }
        }

        let wheel = &mut page.wheel;
        let mut scroll_genres = |dy| {
            if !self.1 || !cursor.is_over(layout.bounds()) {
                return false;
            }
            let mut op = GenreScroll {
                pointer: cursor,
                offset: Vector::ZERO,
                dy,
                hit: false,
            };
            child.operate(state, layout, r, &mut op);
            op.hit
        };
        let first;
        let mut event = event;
        match event {
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Lines { x, y },
            }) if *x == 0. && *y != 0. && cursor.is_over(layout.bounds()) => {
                let step = wheel.push(*y, Instant::now());
                wheel.in_genres = scroll_genres(-step * 60.);
                if wheel.in_genres {
                    shell.capture_event();
                    shell.request_redraw();
                    return;
                }
                first = wheel_event(step);
                event = &first;
            }
            Event::Window(window::Event::RedrawRequested(now)) if wheel.last.is_some() => {
                let in_genres = wheel.in_genres;
                let step = wheel.advance(*now);
                if in_genres {
                    if !scroll_genres(-step * 60.) {
                        *wheel = Wheel::default();
                    }
                } else if step != 0. {
                    // A consumed scroll must not capture RedrawRequested for the rest of the window.
                    let mut messages = Vec::new();
                    let mut local = Shell::new(&mut messages);
                    child.update(
                        state,
                        &wheel_event(step),
                        layout,
                        cursor,
                        r,
                        clipboard,
                        &mut local,
                        viewport,
                    );
                    if !local.is_event_captured() {
                        *wheel = Wheel::default();
                    }
                    for msg in messages {
                        shell.publish(msg);
                    }
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels { y, .. },
            }) if scroll_genres(-*y) => {
                *wheel = Wheel::default();
                shell.capture_event();
                shell.request_redraw();
                return;
            }
            Event::Mouse(
                mouse::Event::ButtonPressed(_)
                | mouse::Event::WheelScrolled { .. }
                | mouse::Event::CursorLeft,
            )
            | Event::Keyboard(_)
            | Event::Touch(_)
            | Event::Window(window::Event::Unfocused) => *wheel = Wheel::default(),
            _ => {}
        }
        child.update(state, event, layout, cursor, r, clipboard, shell, viewport);
        if matches!(event, Event::Mouse(mouse::Event::WheelScrolled { .. }))
            && !shell.is_event_captured()
        {
            *wheel = Wheel::default();
        }
        if wheel.last.is_some() {
            shell.request_redraw();
        }
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.0
            .as_widget()
            .draw(&tree.children[0], r, theme, style, layout, cursor, viewport);
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        r: &Renderer,
    ) -> mouse::Interaction {
        self.0
            .as_widget()
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, r)
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        r: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        self.0
            .as_widget_mut()
            .overlay(&mut tree.children[0], layout, r, viewport, translation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_target_excludes_collapsing_banner_and_header() {
        let viewport = Rectangle {
            y: 66.,
            height: 574.,
            ..Rectangle::default()
        };
        for promo in [280., 120., 0.] {
            let bounds = FilterBounds {
                promo,
                panel: Some(Rectangle {
                    y: 199. + promo,
                    height: 530.,
                    ..Rectangle::default()
                }),
                ..FilterBounds::default()
            };
            assert_eq!(bounds.target(viewport), Some(111.));
        }
    }

    #[test]
    fn manual_scroll_cancels_centering_until_reopened() {
        let mut page = PageScroll::default();
        let redraw = Event::Window(window::Event::RedrawRequested(Instant::now()));
        assert!(page.should_center(true, &redraw));
        page.center = Some((Instant::now(), 50.));
        assert!(!page.should_center(true, &wheel_event(1.)));
        assert!(!page.should_center(true, &redraw));
        assert!(!page.should_center(false, &redraw));
        assert!(page.should_center(true, &redraw));
    }

    #[test]
    fn wheel_preserves_distance_and_stops_at_different_refresh_rates() {
        for hz in [30., 60., 120., 144.] {
            let start = Instant::now();
            let mut wheel = Wheel::default();
            let mut moved = wheel.push(-1., start);
            for frame in 1..=90 {
                let now = start + Duration::from_secs_f32(frame as f32 / hz);
                if frame == 2 {
                    moved += wheel.push(-2., now);
                }
                let step = wheel.advance(now);
                assert!(step <= 0.);
                moved += step;
            }
            assert!((moved + 3.).abs() < 0.00001);
            assert!(wheel.last.is_none());
        }
    }

    #[test]
    fn reversing_wheel_discards_old_momentum() {
        let start = Instant::now();
        let mut wheel = Wheel::default();
        wheel.push(4., start);
        assert!(wheel.push(-1., start) < 0.);
        assert!(wheel.advance(start + Duration::from_millis(16)) < 0.);
    }

    #[test]
    fn switches_and_overlapping_loads_return_to_idle() {
        let mut motion = Motion::default();
        motion.toggle(Setting::Opening, true);
        motion.layout.to(true);
        assert_eq!(motion.switch(Setting::Ending, false), 0.);
        motion.toggle(Setting::Opening, false);
        let last = motion.artwork();
        motion.finish_frame(last + Duration::from_millis(170));
        assert!(motion.active());
        motion.finish_frame(last + Duration::from_millis(250));
        assert!(!motion.active());
        assert_eq!(motion.switch(Setting::Opening, false), 0.);
        assert_eq!(motion.layout.value(true), 1.);
    }
}

#[cfg(test)]
mod genre_tests {
    use super::*;

    #[derive(Default)]
    struct List(f32);

    impl scrollable::Scrollable for List {
        fn snap_to(&mut self, _: scrollable::RelativeOffset<Option<f32>>) {
            unreachable!()
        }
        fn scroll_to(&mut self, _: scrollable::AbsoluteOffset<Option<f32>>) {
            unreachable!()
        }
        fn scroll_by(
            &mut self,
            delta: scrollable::AbsoluteOffset,
            bounds: Rectangle,
            content: Rectangle,
        ) {
            self.0 = (self.0 + delta.y).clamp(0., content.height - bounds.height);
        }
    }

    #[test]
    fn nested_wheel_stays_in_translated_genres_at_both_limits() {
        let mut main = List(250.);
        let mut list = List::default();
        let bounds = Rectangle {
            x: 20.,
            y: 500.,
            width: 800.,
            height: 260.,
        };
        let content = Rectangle {
            height: 840.,
            ..bounds
        };
        for (y, dy, hit, expected) in [
            (425., 3000., true, 580.),
            (425., 3000., true, 580.),
            (425., -3000., true, 0.),
            (425., -3000., true, 0.),
            (525., 100., false, 0.),
            (225., 100., false, 0.),
        ] {
            let mut op = GenreScroll {
                pointer: mouse::Cursor::Available(iced::Point::new(300., y)),
                offset: Vector::ZERO,
                dy,
                hit: false,
            };
            op.scrollable(
                Some(&Id::new("main")),
                bounds,
                content,
                Vector::new(0., main.0),
                &mut main,
            );
            op.scrollable(
                Some(&Id::new("genre-list")),
                bounds,
                content,
                Vector::ZERO,
                &mut list,
            );
            assert_eq!(op.hit, hit);
            assert_eq!(list.0, expected);
            assert_eq!(main.0, 250.);
        }
    }
}

#[cfg(test)]
mod spring_tests {
    use super::*;

    #[test]
    fn opening_settles_after_one_small_overshoot() {
        let start = Instant::now();
        let mut s = Spring::default();
        s.redirect(true, start);
        let mut peak = 0f32;
        for i in 0..=310 {
            peak = peak.max(s.at(start + Duration::from_millis(i)));
        }
        assert!((1.03..1.04).contains(&peak));
        let end = start + s.duration();
        s.finish(end);
        assert!(s.visible());
        assert_eq!(s.at(end), 1.);
        assert!(s.start.is_none());
    }

    #[test]
    fn reversing_does_not_jump_or_leave_an_invisible_panel() {
        let mut s = Spring::default();
        let start = Instant::now();
        s.redirect(true, start);
        let mid = start + Duration::from_millis(58);
        let before = s.at(mid);
        s.redirect(false, mid);
        assert_eq!(before, s.at(mid));
        assert!(s.visible());
        let next = mid + Duration::from_millis(54);
        let during = s.at(next);
        assert!(during > 0. && during < before);
        s.redirect(true, next);
        assert_eq!(s.at(next), during);
        let last = next + Duration::from_millis(90);
        s.redirect(false, last);
        s.finish(last + s.duration());
        assert!(!s.visible());
    }

    #[test]
    fn bookmark_animation_is_scoped_and_finishes_at_rest() {
        let mut motion = Motion::default();
        motion.bookmark("selected".into());
        assert_eq!(motion.bookmark_size("other"), 17.);
        assert!(bookmark_scale(Duration::from_millis(60)) < 0.8);
        assert!(bookmark_scale(Duration::from_millis(175)) > 1.3);
        assert_eq!(bookmark_scale(BOOKMARK), 1.);
        motion.finish_frame(Instant::now() + BOOKMARK);
        assert!(!motion.active());
        assert_eq!(motion.bookmark_size("selected"), 17.);
    }
    #[test]
    fn title_bar_finishes_and_stops_requesting_frames() {
        let now = Instant::now();
        let mut m = Motion {
            detail_started: Some(now),
            detail_done: Some(now),
            ..Default::default()
        };
        assert!(m.active());
        m.finish_frame(now + FADE);
        assert!(!m.active());
        assert!(m.detail_started.is_none());
    }
}
