use super::*;
use iced::advanced::Renderer as _;

/// The content keeps its full layout while a changing viewport exposes it.
/// This prevents text reflow and scrollbar jumps during the transition.
struct Reveal<'a> {
    body: Element<'a, Msg>,
    amount: f32,
    drawer_width: Option<f32>,
    interactive: bool,
}

pub fn fold<'a>(
    body: impl Into<Element<'a, Msg>>,
    amount: f32,
    interactive: bool,
) -> Element<'a, Msg> {
    Element::new(Reveal {
        body: body.into(),
        amount,
        drawer_width: None,
        interactive,
    })
}

pub fn drawer<'a>(
    body: impl Into<Element<'a, Msg>>,
    width: f32,
    amount: f32,
    interactive: bool,
) -> Element<'a, Msg> {
    Element::new(Reveal {
        body: body.into(),
        amount,
        drawer_width: Some(width),
        interactive,
    })
}

impl Widget<Msg, Theme, Renderer> for Reveal<'_> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.body)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.body));
    }
    fn size(&self) -> Size<Length> {
        match self.drawer_width {
            Some(w) => Size::new(Length::Fixed(w * self.amount), Length::Fill),
            None => Size::new(Length::Fill, Length::Shrink),
        }
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        let mut max = limits.max();
        if let Some(width) = self.drawer_width {
            max.width = width;
        }
        let child = self.body.as_widget_mut().layout(
            &mut tree.children[0],
            r,
            &layout::Limits::new(Size::ZERO, max),
        );
        let mut size = child.size();
        if self.drawer_width.is_some() {
            size.width *= self.amount;
        } else {
            size.height *= self.amount;
        }
        layout::Node::with_children(size, vec![child])
    }
    fn operate(&mut self, tree: &mut Tree, l: Layout<'_>, r: &Renderer, op: &mut dyn Operation) {
        if self.interactive {
            self.body.as_widget_mut().operate(
                &mut tree.children[0],
                l.children().next().unwrap(),
                r,
                op,
            )
        }
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        l: Layout<'_>,
        cursor: mouse::Cursor,
        r: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        viewport: &Rectangle,
    ) {
        if !self.interactive && !matches!(event, Event::Window(window::Event::RedrawRequested(_))) {
            return;
        }
        if let Some(clip) = l.bounds().intersection(viewport) {
            let pointer = if self.interactive && cursor.is_over(clip) {
                cursor
            } else {
                mouse::Cursor::Unavailable
            };
            self.body.as_widget_mut().update(
                &mut tree.children[0],
                event,
                l.children().next().unwrap(),
                pointer,
                r,
                clipboard,
                shell,
                &clip,
            );
        }
    }
    fn draw(
        &self,
        tree: &Tree,
        r: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        l: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if let Some(clip) = l.bounds().intersection(viewport) {
            r.with_layer(clip, |r| {
                self.body.as_widget().draw(
                    &tree.children[0],
                    r,
                    theme,
                    style,
                    l.children().next().unwrap(),
                    cursor,
                    &clip,
                )
            });
        }
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        l: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        r: &Renderer,
    ) -> mouse::Interaction {
        if !self.interactive || !cursor.is_over(l.bounds()) {
            return mouse::Interaction::None;
        }
        self.body.as_widget().mouse_interaction(
            &tree.children[0],
            l.children().next().unwrap(),
            cursor,
            viewport,
            r,
        )
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        l: Layout<'b>,
        r: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Msg, Theme, Renderer>> {
        if !self.interactive || self.amount < 1. {
            return None;
        }
        self.body.as_widget_mut().overlay(
            &mut tree.children[0],
            l.children().next().unwrap(),
            r,
            viewport,
            translation,
        )
    }
}
