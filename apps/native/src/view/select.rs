//! Shared desktop selector. The popup lives above its scrollable and video layers.
use super::*;
use iced::advanced::{
    layout, mouse, overlay, renderer,
    widget::{Operation, Tree},
    Clipboard, Layout, Renderer as _, Shell,
};
use iced::{
    keyboard::{key::Named, Key},
    widget::{column, tooltip},
    Event, Point, Rectangle, Renderer, Size, Vector,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Menu {
    Sort,
    Status,
    Release,
    Season,
    Quality,
    Voice,
    Upscale,
    Speed,
}
impl Menu {
    pub fn id(self) -> iced::widget::Id {
        iced::widget::Id::new(match self {
            Menu::Sort => "select-sort",
            Menu::Status => "select-status",
            Menu::Release => "select-release",
            Menu::Season => "select-season",
            Menu::Quality => "select-quality",
            Menu::Voice => "select-voice",
            Menu::Upscale => "select-upscale",
            Menu::Speed => "select-speed",
        })
    }
}
#[derive(Clone)]
pub(crate) struct Selection {
    pub kind: Menu,
    pub current: usize,
    pub query: String,
}

impl App {
    pub(super) fn select<'a, T: PartialEq>(
        &self,
        kind: Menu,
        options: Vec<Choice<T>>,
        selected: Option<Choice<T>>,
        on_select: impl Fn(Choice<T>) -> Msg,
    ) -> Ui<'a> {
        use Menu::*;
        let player = matches!(kind, Quality | Voice | Speed);
        let label = match kind {
            Sort => self.tr("Сортировка", "Sort by"),
            Status => self.tr("Статус", "Status"),
            Release
                if self
                    .tracks
                    .get(self.track)
                    .and_then(|t| t.episodes.first())
                    .is_some_and(|e| e.provider == "anilibria") =>
            {
                self.tr("Релиз", "Release")
            }
            Release => self.tr("Озвучка", "Voice track"),
            Season => self.tr("Сезон", "Season"),
            Quality => self.tr("Качество", "Quality"),
            Voice => self.tr("Озвучка", "Voice track"),
            Upscale => "Anime4K",
            Speed => self.tr("Скорость", "Speed"),
        };
        let value = selected
            .as_ref()
            .map(|c| c.1.as_str())
            .filter(|v| !v.is_empty())
            .unwrap_or(label);
        let limit = if player {
            if self.width < 1120. {
                11
            } else {
                16
            }
        } else {
            29
        };
        let caption = text(short(value, limit))
            .size(if player { 12 } else { 13 })
            .wrapping(text::Wrapping::None);
        if options.len() < 2 {
            // A single release is information, not a choice.
            return tooltip(
                container(caption.color(MUTED)).padding([7, 10]),
                container(text(value.to_owned()).size(13)).max_width(360),
                tooltip::Position::Top,
            )
            .padding(10)
            .gap(7)
            .style(|_| panel(PANEL, 10.))
            .into();
        }
        let state = self.menu.as_ref().filter(|s| s.kind == kind);
        let open = state.is_some() && self.motion.menu.open;
        let initial = options
            .iter()
            .position(|c| Some(c) == selected.as_ref())
            .unwrap_or(0);
        let arrow = if open {
            "M5 15l7-7 7 7"
        } else {
            "M5 9l7 7 7-7"
        };
        let trigger = crate::focus::button(
            row![caption, glyph(arrow, color!(0xd5d5da), 14.)]
                .spacing(9)
                .align_y(Center)
                .height(if player { 29 } else { 35 }),
        )
        .padding([0, if player { 11 } else { 13 }])
        .style(move |_, s| button::Style {
            background: Some(
                if open || s != button::Status::Active {
                    color!(0x39393f)
                } else {
                    color!(0x252529)
                }
                .into(),
            ),
            text_color: FG,
            border: iced::border::rounded(if player { 20 } else { 12 }),
            ..Default::default()
        })
        .on_press(Msg::ShowMenu(kind, initial));
        let Some(state) = state else {
            return trigger.into();
        };
        let search = kind == Voice || kind == Release && options.len() >= 6;
        let query = state.query.trim().to_lowercase();
        let width = match kind {
            Release | Voice => 320.,
            Sort => 216.,
            Status => 192.,
            _ => 178.,
        };
        let mut list = Column::new().width(Fill);
        let mut actions = vec![];
        for item in options
            .into_iter()
            .filter(|c| query.is_empty() || c.1.to_lowercase().contains(&query))
        {
            let checked = selected.as_ref() == Some(&item);
            let active = state.current == actions.len();
            let mut line = row![text(item.1.clone())
                .line_height(iced::Pixels(16.))
                .size(13)
                .width(Fill)
                .wrapping(text::Wrapping::WordOrGlyph)]
            .spacing(12)
            .align_y(Center);
            if checked {
                line = line.push(glyph("M5 12l5 5L20 7", FG, 16.))
            }
            let action = if checked {
                Msg::CloseMenu
            } else {
                Msg::Pick(Box::new(on_select(item)))
            };
            actions.push(action.clone());
            list = list.push(
                button(
                    container(line)
                        .center_y(iced::Length::Shrink)
                        .padding([2, 0]),
                )
                .padding([7, 10])
                .width(Fill)
                .on_press(action)
                .style(move |_, s| {
                    let hover = s != button::Status::Active;
                    button::Style {
                        background: Some(
                            if hover {
                                color!(0x3c3c42)
                            } else if checked {
                                color!(0x303035)
                            } else {
                                Color::TRANSPARENT
                            }
                            .into(),
                        ),
                        border: iced::border::rounded(10)
                            .width(if active && !checked { 1. } else { 0. })
                            .color(color!(0x96969c)),
                        text_color: if checked || hover {
                            FG
                        } else {
                            color!(0xd9d9df)
                        },
                        ..Default::default()
                    }
                }),
            );
        }
        if actions.is_empty() {
            list = list.push(
                container(note(self.tr("Ничего не найдено", "No matches")).size(13)).padding(10),
            )
        }
        let heading: Ui = if search {
            text_input(self.tr("Найти…", "Search…"), &state.query)
                .id("select-search")
                .on_input(Msg::MenuQuery)
                .size(13)
                .padding([9, 11])
                .style(|theme, s| text_input::Style {
                    background: PANEL.into(),
                    border: iced::border::rounded(10),
                    ..text_input::default(theme, s)
                })
                .into()
        } else {
            container(text(label).size(12).color(color!(0xb6b6bf)))
                .padding([6, 10])
                .into()
        };
        let body = container(
            column![
                heading,
                crate::motion::smooth(
                    scrollable(list)
                        .id("select-list")
                        .direction(scrollable::Direction::Vertical(
                            scrollable::Scrollbar::new().width(4).scroller_width(4)
                        ))
                        .height(iced::Length::Shrink)
                )
            ]
            .spacing(5),
        )
        .padding(7)
        .width(Fill)
        .style(|_| container::Style {
            background: Some(color!(0x1b1b20).into()),
            border: iced::border::rounded(17)
                .width(1)
                .color(Color::WHITE.scale_alpha(0.10)),
            shadow: iced::Shadow {
                color: Color::BLACK.scale_alpha(0.43),
                offset: Vector::new(0., 10.),
                blur_radius: 28.,
            },
            ..Default::default()
        });
        trigger
            .with_popup(Popup {
                reveal: self.motion.menu.value(),
                closing: !self.motion.menu.open,
                body: body.into(),
                width,
                actions,
                current: state.current,
            })
            .into()
    }
}

pub(crate) struct Popup<'a> {
    pub(super) reveal: f32,
    pub(super) closing: bool,
    pub body: Ui<'a>,
    pub(super) width: f32,
    pub(super) actions: Vec<Msg>,
    pub(super) current: usize,
}

struct Layer<'a, 'b> {
    popup: &'a mut Popup<'b>,
    tree: &'a mut Tree,
    anchor: Rectangle,
}

impl<'b> Popup<'b> {
    pub fn layer<'a>(
        &'a mut self,
        tree: &'a mut Tree,
        anchor: Rectangle,
    ) -> overlay::Element<'a, Msg, Theme, Renderer> {
        overlay::Element::new(Box::new(Layer {
            popup: self,
            tree,
            anchor,
        }))
    }
}

fn placement(anchor: Rectangle, bounds: Size, width: f32) -> (Size, bool) {
    let below = bounds.height - anchor.y - anchor.height - 21.;
    let above = anchor.y - 21.;
    let up = below < 375. && above > below;
    (
        Size::new(
            width.max(anchor.width).min(bounds.width - 24.),
            (if up { above } else { below }).clamp(0., 375.),
        ),
        up,
    )
}
// Keep the panel at full size and move it behind the trigger edge.
// The overlay itself is just the exposed area, including its hit target.
fn popup_layout(
    anchor: Rectangle,
    x: f32,
    node: layout::Node,
    up: bool,
    reveal: f32,
) -> layout::Node {
    let size = node.size();
    let shown = size.height * reveal.clamp(0., 1.);
    let gap = 9. * reveal.min(1.) + (reveal - 1.).max(0.) * size.height.min(110.);
    let (top, inside) = if up {
        (anchor.y - gap - shown, 0.)
    } else {
        (anchor.y + anchor.height + gap, shown - size.height)
    };
    layout::Node::with_children(
        Size::new(size.width, shown),
        vec![node.move_to(Point::new(0., inside))],
    )
    .move_to(Point::new(x, top))
}

impl overlay::Overlay<Msg, Theme, Renderer> for Layer<'_, '_> {
    fn layout(&mut self, r: &Renderer, bounds: Size) -> layout::Node {
        let a = self.anchor;
        let (size, up) = placement(a, bounds, self.popup.width);
        let node = self.popup.body.as_widget_mut().layout(
            self.tree,
            r,
            &layout::Limits::new(Size::ZERO, size),
        );
        let x = (a.x + a.width - size.width).clamp(12., (bounds.width - size.width - 12.).max(12.));
        popup_layout(a, x, node, up, self.popup.reveal)
    }
    fn draw(
        &self,
        r: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        l: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let visible = l.bounds();
        let content = l.children().next().unwrap();
        let draw = |r: &mut Renderer| {
            self.popup
                .body
                .as_widget()
                .draw(self.tree, r, theme, style, content, cursor, &visible)
        };
        if self.popup.reveal >= 1. {
            draw(r);
        } else if visible.height > 0. {
            r.with_layer(visible, draw);
        }
    }
    fn operate(&mut self, l: Layout<'_>, r: &Renderer, op: &mut dyn Operation) {
        self.popup
            .body
            .as_widget_mut()
            .operate(self.tree, l.children().next().unwrap(), r, op)
    }
    fn mouse_interaction(
        &self,
        l: Layout<'_>,
        cursor: mouse::Cursor,
        r: &Renderer,
    ) -> mouse::Interaction {
        if self.popup.closing || !cursor.is_over(l.bounds()) {
            return mouse::Interaction::None;
        }
        self.popup.body.as_widget().mouse_interaction(
            self.tree,
            l.children().next().unwrap(),
            cursor,
            &l.bounds(),
            r,
        )
    }
    fn update(
        &mut self,
        event: &Event,
        l: Layout<'_>,
        cursor: mouse::Cursor,
        r: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
    ) {
        // Continue updating visual states while exiting, without accepting input.
        if self.popup.closing
            && !matches!(
                event,
                Event::Window(iced::window::Event::RedrawRequested(_))
            )
        {
            return;
        }
        let inside = !self.popup.closing && cursor.is_over(l.bounds());
        let cursor = if inside {
            cursor
        } else {
            mouse::Cursor::Unavailable
        };
        let count = self.popup.actions.len();
        let i = self.popup.current;
        let command =
            match event {
                Event::Mouse(
                    mouse::Event::ButtonPressed(_) | mouse::Event::WheelScrolled { .. },
                ) if !inside => Some(Msg::CloseMenu),
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(key),
                    ..
                }) => match key {
                    Named::Escape | Named::Tab => Some(Msg::ReturnToMenu),
                    Named::Enter if count > 0 => self.popup.actions.get(i).cloned(),
                    Named::ArrowDown if count > 0 => Some(Msg::MenuMove((i + 1) % count)),
                    Named::ArrowUp if count > 0 => Some(Msg::MenuMove((i + count - 1) % count)),
                    Named::Home if count > 0 => Some(Msg::MenuMove(0)),
                    Named::End if count > 0 => Some(Msg::MenuMove(count - 1)),
                    _ => None,
                },
                _ => None,
            };
        if let Some(msg) = command {
            shell.publish(msg);
            shell.capture_event();
            return;
        }
        self.popup.body.as_widget_mut().update(
            self.tree,
            event,
            l.children().next().unwrap(),
            cursor,
            r,
            clipboard,
            shell,
            &l.bounds(),
        );
        if (inside && matches!(event, Event::Mouse(_))) || matches!(event, Event::Keyboard(_)) {
            shell.capture_event()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_retracts_as_one_surface_into_its_trigger() {
        let anchor = Rectangle {
            x: 300.,
            y: 390.,
            width: 100.,
            height: 36.,
        };
        for up in [false, true] {
            for height in [72., 200., 375.] {
                for amount in [1., 0.8, 0.5, 0.1, 0.] {
                    let panel = layout::Node::new(Size::new(240., height));
                    let mask = popup_layout(anchor, 160., panel, up, amount);
                    let viewport = Layout::new(&mask);
                    let bounds = viewport.bounds();
                    let body = viewport.children().next().unwrap().bounds();
                    assert_eq!(body.height, height);
                    assert_eq!(bounds.height, height * amount);
                    if up {
                        assert_eq!(body.y, bounds.y);
                        assert!(
                            (bounds.y + bounds.height - (anchor.y - 9. * amount)).abs() < 0.001
                        );
                    } else {
                        assert!((body.y + body.height - bounds.y - bounds.height).abs() < 0.001);
                        assert!((bounds.y - anchor.y - anchor.height - 9. * amount).abs() < 0.001);
                    }
                }
            }
        }
    }

    #[test]
    fn opens_away_from_window_edges() {
        let window = Size::new(960., 640.);
        let button = Rectangle {
            x: 810.,
            y: 568.,
            width: 105.,
            height: 35.,
        };
        let (size, up) = placement(button, window, 320.);
        assert!(up);
        assert_eq!(size.width, 320.);
        assert!(button.y - 9. - size.height >= 12.);
        let top = Rectangle { y: 72., ..button };
        let (size, up) = placement(top, window, 80.);
        assert!(!up);
        assert_eq!(size.width, top.width);
        assert!(top.y + top.height + 9. + size.height <= window.height - 12.);
    }
    #[test]
    fn short_window_limits_menu_on_the_chosen_side() {
        let button = Rectangle {
            x: 20.,
            y: 296.,
            width: 120.,
            height: 35.,
        };
        let (size, up) = placement(button, Size::new(960., 640.), 192.);
        assert!(!up);
        assert_eq!(size.height, 288.);
    }
}
