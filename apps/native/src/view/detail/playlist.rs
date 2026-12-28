use super::player::{meter, time};
use super::*;
use crate::view::playback::PLAYER_FACE;
use iced::{
    advanced::{layout, mouse, renderer, widget::Tree, Clipboard, Layout, Shell, Widget},
    widget::{column, tooltip},
    Event, Length, Padding, Rectangle, Renderer, Size,
};
use Control::*;

const CURRENT: Color = color!(0x84c4ff);

impl App {
    fn choose_episode(&self, index: usize) -> Msg {
        Msg::Video(if self.video.episode == Some(index) {
            Playlist
        } else {
            Play(index)
        })
    }

    pub(super) fn episode_drawer(
        &self,
        episodes: &[Episode],
        width: f32,
        reveal: f32,
    ) -> Ui<'static> {
        let query = &self.video.query;
        let matches = episodes
            .iter()
            .enumerate()
            .filter(|(_, ep)| ep.matches(query))
            .collect::<Vec<_>>();
        let count = if query.trim().is_empty() {
            episodes.len().to_string()
        } else {
            format!("{} / {}", matches.len(), episodes.len())
        };
        let heading = row![
            text(self.tr("Серии", "Episodes")).size(18).font(Font {
                weight: font::Weight::Semibold,
                ..PLAYER_FACE
            }),
            text(count)
                .font(PLAYER_FACE)
                .size(14)
                .color(Color::WHITE.scale_alpha(0.55))
        ]
        .spacing(8)
        .align_y(Center);
        let input = text_input(
            self.tr("Номер или название серии", "Episode number or title"),
            query,
        )
        .id("search")
        .font(PLAYER_FACE)
        .size(14)
        .line_height(iced::Pixels(20.))
        .padding(
            Padding::from(10)
                .left(40)
                .right(if query.is_empty() { 14 } else { 40 }),
        )
        .width(Fill)
        .on_input(|s| Msg::Video(Query(s)))
        .on_submit_maybe(matches.first().map(|(i, _)| self.choose_episode(*i)))
        .style(|theme, state| text_input::Style {
            background: Color::WHITE.scale_alpha(0.075).into(),
            border: iced::border::rounded(12).width(1).color(match state {
                text_input::Status::Focused { .. } => CURRENT.scale_alpha(0.68),
                text_input::Status::Hovered => Color::WHITE.scale_alpha(0.24),
                _ => CLEAR,
            }),
            placeholder: color!(0xb5b6bf),
            value: FG,
            ..text_input::default(theme, state)
        });
        let mut icons = row![
            glyph(
                "M18 10a8 8 0 1 1-16 0 8 8 0 1 1 16 0m-2 6 6 6",
                MUTED,
                false
            ),
            space().width(Fill)
        ]
        .align_y(Center);
        if !query.is_empty() {
            icons = icons.push(
                crate::focus::button(glyph("M6 6l12 12M6 18 18 6", MUTED, false))
                    .padding(6)
                    .on_press(Msg::Video(Query(String::new())))
                    .style(|_, s| style(CLEAR, FG, s)),
            );
        }
        let search = stack![
            input,
            container(icons)
                .center_y(Fill)
                .padding(Padding::ZERO.left(14).right(6)),
            Element::new(SearchEscape {
                clear: !query.is_empty()
            })
        ];
        let mut rows = Column::new().width(Fill);
        if matches.is_empty() {
            rows = rows.push(
                container(note(self.tr("Серии не найдены", "No episodes found"))).padding(10),
            );
        }
        for (i, ep) in matches {
            rows = rows.push(self.playlist_row(i, ep, width));
        }
        let list = scrollable(rows)
            .id("player-episodes")
            .height(Fill)
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new()
                    .width(7)
                    .scroller_width(4)
                    .spacing(8),
            ))
            .style(|theme, s| {
                let mut style = scrollable::default(theme, s);
                let ink = match s {
                    scrollable::Status::Hovered {
                        is_vertical_scrollbar_hovered: true,
                        ..
                    } => color!(0x55555e),
                    scrollable::Status::Dragged { .. } => color!(0x70707a),
                    _ => color!(0x3d3f48),
                };
                style.vertical_rail.background = Some(color!(0x191b22).into());
                style.vertical_rail.border = iced::border::rounded(99);
                style.vertical_rail.scroller.background = ink.into();
                style.vertical_rail.scroller.border = iced::border::rounded(99);
                style
            });
        let offset = 12. * (1. - reveal).powi(2);
        let head = container(column![heading, self.player_settings(), search].spacing(10))
            .padding(Padding::ZERO.left(10).right(20));
        container(column![head, crate::motion::smooth(list)].spacing(10))
            .width(width)
            .height(Fill)
            .padding(Padding::ZERO.top(8).left(2. + offset).right(4.).bottom(12))
            .into()
    }

    fn playlist_row(&self, index: usize, ep: &Episode, width: f32) -> Ui<'static> {
        let v = &self.video;
        let active = Some(index) == v.episode;
        let duration = if active && v.state.duration_sec > 0. {
            v.state.duration_sec
        } else {
            ep.duration
        };
        let ink = if active {
            CURRENT
        } else {
            Color::WHITE.scale_alpha(0.66)
        };
        let number: Ui = if active {
            glyph(PLAY_ICON, CURRENT, true)
        } else {
            text(format!("{:0>2}", ep.label))
                .font(PLAYER_FACE)
                .size(12)
                .color(ink)
                .into()
        };
        let title = if ep.name.is_empty() {
            format!("{} {}", self.tr("Серия", "Episode"), ep.label)
        } else {
            ep.name.clone()
        };
        let max_chars = ((width - 130.) / 8.).floor() as usize;
        let caption = text(short(&title, max_chars))
            .size(14)
            .wrapping(text::Wrapping::None)
            .font(Font {
                weight: if active {
                    font::Weight::Semibold
                } else {
                    font::Weight::Medium
                },
                ..PLAYER_FACE
            });
        let mut body = column![caption].width(Fill).spacing(3);
        if active {
            let pos = v.scrub.unwrap_or(v.state.position_sec);
            let mut progress = row![text(time(pos)).font(PLAYER_FACE).size(11)]
                .align_y(Center)
                .spacing(8);
            if duration > 0. {
                progress = progress.push(meter(
                    pos / duration,
                    2,
                    Color::WHITE.scale_alpha(0.2),
                    CURRENT,
                ));
            }
            body = body.push(progress);
        }
        let mut line = row![
            container(number).center_x(24),
            container(body).clip(true).width(Fill)
        ]
        .align_y(Center)
        .spacing(12)
        .height(48);
        if duration > 0. {
            line = line.push(text(time(duration)).font(PLAYER_FACE).size(12).color(ink));
        }
        let button = crate::focus::button(line)
            .width(Fill)
            .padding([0, 10])
            .on_press(self.choose_episode(index))
            .style(move |_, s| button::Style {
                background: Some(
                    match s {
                        button::Status::Hovered => Color::WHITE.scale_alpha(0.063),
                        button::Status::Pressed => Color::WHITE.scale_alpha(0.102),
                        _ => CLEAR,
                    }
                    .into(),
                ),
                text_color: if active { CURRENT } else { color!(0xefeff3) },
                border: iced::border::rounded(9),
                ..Default::default()
            });
        if title.chars().count() > max_chars {
            tooltip(
                button,
                container(text(title).size(13)).max_width(320),
                tooltip::Position::Left,
            )
            .gap(8)
            .padding(10)
            .style(|_| panel(PANEL, 10.))
            .into()
        } else {
            button.into()
        }
    }
}

// Intercept Escape before Iced's text input consumes it and drops keyboard focus.
struct SearchEscape {
    clear: bool,
}

impl Widget<Msg, Theme, Renderer> for SearchEscape {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::ZERO)
    }

    fn draw(
        &self,
        _: &Tree,
        _: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
    }

    fn update(
        &mut self,
        _: &mut Tree,
        event: &Event,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        _: &Rectangle,
    ) {
        if let Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Escape),
            repeat,
            ..
        }) = event
        {
            if !repeat {
                shell.publish(Msg::Video(if self.clear {
                    Query(String::new())
                } else {
                    Playlist
                }));
            }
            shell.capture_event();
        }
    }
}
