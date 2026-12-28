//! Add keyboard focus to Iced buttons without changing pointer handling.
use super::Msg;
use iced::advanced::{
    layout, mouse, renderer,
    widget::{operation::Focusable, tree, Operation, Tree},
    Clipboard, Layout, Renderer as _, Shell, Widget,
};
use iced::{
    keyboard::{self, key::Named, Key},
    widget::button::{Button, Status, Style},
    Element, Event, Length, Padding, Rectangle, Renderer, Size, Theme,
};

#[derive(Default)]
struct Focus(bool);
impl Focusable for Focus {
    fn is_focused(&self) -> bool {
        self.0
    }
    fn focus(&mut self) {
        self.0 = true
    }
    fn unfocus(&mut self) {
        self.0 = false
    }
}
pub(crate) struct Press<'a> {
    inner: Button<'a, Msg>,
    msg: Option<Msg>,
}
pub(crate) fn button<'a>(content: impl Into<Element<'a, Msg>>) -> Press<'a> {
    Press {
        inner: Button::new(content),
        msg: None,
    }
}
impl<'a> Press<'a> {
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.inner = self.inner.width(width);
        self
    }
    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.inner = self.inner.padding(padding);
        self
    }
    pub fn style(mut self, style: impl Fn(&Theme, Status) -> Style + 'a) -> Self {
        self.inner = self.inner.style(style);
        self
    }
    pub fn on_press(self, msg: Msg) -> Self {
        self.on_press_maybe(Some(msg))
    }
    pub fn on_press_maybe(mut self, msg: Option<Msg>) -> Self {
        self.inner = self.inner.on_press_maybe(msg.clone());
        self.msg = msg;
        self
    }
}
impl Widget<Msg, Theme, Renderer> for Press<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Focus>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Focus::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.inner as &dyn Widget<Msg, Theme, Renderer>)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.children[0].diff(&self.inner as &dyn Widget<Msg, Theme, Renderer>);
        if self.msg.is_none() {
            tree.state.downcast_mut::<Focus>().unfocus()
        }
    }
    fn size(&self) -> Size<Length> {
        self.inner.size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &Renderer, l: &layout::Limits) -> layout::Node {
        self.inner.layout(&mut tree.children[0], r, l)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _: &Renderer,
        op: &mut dyn Operation,
    ) {
        if self.msg.is_some() {
            op.focusable(None, layout.bounds(), tree.state.downcast_mut::<Focus>())
        }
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
        let focus = tree.state.downcast_mut::<Focus>();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(_)) => focus.unfocus(),
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(Named::Enter | Named::Space),
                repeat: false,
                ..
            }) if focus.0 => {
                if let Some(msg) = self.msg.clone() {
                    shell.publish(msg);
                    shell.capture_event();
                    return;
                }
            }
            _ => {}
        }
        self.inner.update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            r,
            clipboard,
            shell,
            viewport,
        )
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
        self.inner
            .draw(&tree.children[0], r, theme, style, layout, cursor, viewport);
        if tree.state.downcast_ref::<Focus>().0 {
            r.fill_quad(
                renderer::Quad {
                    bounds: layout.bounds(),
                    border: iced::border::rounded(8).width(2).color(iced::Color::WHITE),
                    ..Default::default()
                },
                iced::Color::TRANSPARENT,
            );
        }
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        r: &Renderer,
    ) -> mouse::Interaction {
        self.inner
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, r)
    }
}
impl<'a> From<Press<'a>> for Element<'a, Msg> {
    fn from(b: Press<'a>) -> Self {
        Self::new(b)
    }
}
