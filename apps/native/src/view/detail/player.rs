use super::*;
use iced::widget::{column, mouse_area, tooltip};
use iced::Padding;
use Control::*;

const NEXT: &str = "M5 5 16 12 5 19z M19 5v14";
const BUTTON: Color = color!(0x1c1c1e);
const DIM: Color = color!(0xccccd2);

pub(super) fn time(seconds: f64) -> String {
    if !seconds.is_finite() {
        return "0:00".into();
    }
    let t = seconds.max(0.) as u64;
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        clock(seconds)
    }
}

pub(super) fn meter(value: f64, height: u32, bg: Color, fg: Color) -> Ui<'static> {
    progress_bar(0.0..=1., value.clamp(0., 1.) as f32)
        .girth(height)
        .style(move |_| progress_bar::Style {
            background: bg.into(),
            bar: fg.into(),
            border: iced::border::rounded(4),
        })
        .into()
}

fn icon_button(path: &str, label: &str, control: Control, top: bool) -> Ui<'static> {
    let primary = matches!(control, Pause);
    let bg = if primary {
        FG
    } else if top {
        BUTTON
    } else {
        CLEAR
    };
    let ink = if primary { BG } else { DIM };
    let button = crate::focus::button(glyph(path, ink, primary))
        .padding(if primary { 12 } else { 8 })
        .on_press(Msg::Video(control))
        .style(move |_, s| {
            let paint = match s {
                button::Status::Hovered | button::Status::Pressed if primary => color!(0xdadade),
                button::Status::Hovered | button::Status::Pressed => color!(0x343438),
                _ => bg,
            };
            button::Style {
                background: Some(paint.into()),
                border: iced::border::rounded(99),
                ..Default::default()
            }
        });
    tooltip(
        button,
        text(label.to_owned()).size(12),
        if top {
            tooltip::Position::Bottom
        } else {
            tooltip::Position::Top
        },
    )
    .padding(8)
    .gap(6)
    .style(|_| panel(BUTTON, 9.))
    .into()
}

impl App {
    pub(in crate::view) fn player(&self) -> Ui<'_> {
        let v = &self.video;
        let episode = v.episode.and_then(|i| self.episode(i));
        let episodes = self
            .tracks
            .get(self.track)
            .filter(|t| episode.is_some() && t.episodes.len() > 1)
            .map(|t| t.episodes.as_slice())
            .unwrap_or_default();
        let drawer = v.drawer.visible() && !episodes.is_empty();
        let visible = v.chrome() || self.menu.is_some();
        let mut stage = stack![self.video_surface(episode)].width(Fill).height(Fill);
        let width = (self.width * 0.28).clamp(328., 392.);
        let reveal = v.drawer.value();
        if drawer {
            let shade = |alpha| color!(0x080c13).scale_alpha(alpha * reveal.min(1.));
            let w = width * reveal + 190.;
            stage = stage.push(
                container(
                    container(gradient(
                        90.,
                        &[
                            (0., CLEAR),
                            (44. / w, shade(0.125)),
                            (150. / w, shade(0.74)),
                            (190. / w, shade(0.86)),
                            (1., shade(0.97)),
                        ],
                        0.,
                    ))
                    .width(w),
                )
                .align_right(Fill)
                .height(Fill),
            );
        }

        // Keep the click target separate from the toolbars and the episode list.
        let mut surface = stack![space().width(Fill).height(Fill)];
        if v.failed || v.frame.is_none() || v.state.buffering {
            surface = surface.push(
                container(self.loading_view(episode))
                    .padding(24)
                    .center(Fill),
            );
        }
        if let Some(msg) = &v.notice {
            surface = surface.push(
                container(
                    container(text(msg).size(13).color(GOLD))
                        .max_width(500)
                        .padding([10, 16])
                        .style(|_| panel(SIDE, 14.)),
                )
                .center_x(Fill)
                .padding(10),
            );
        }
        if let Some(action) = self.next_action() {
            surface = surface.push(
                container(action)
                    .padding([16, 24])
                    .align_bottom(Fill)
                    .align_right(Fill),
            );
        }

        let mut middle = row![mouse_area(surface)
            .on_press(Msg::Video(if v.drawer.open {
                Playlist
            } else if v.ready() {
                Pause
            } else {
                Wake
            }))
            .on_double_click(Msg::Video(Fullscreen))]
        .height(Fill);
        if drawer {
            middle = middle.push(motion::drawer(
                self.episode_drawer(episodes, width),
                width,
                reveal,
                v.drawer.open,
            ));
        }
        let mut controls = Column::new().width(Fill).height(Fill);
        if visible {
            controls = controls.push(self.video_header(episode, !episodes.is_empty()));
        }
        controls = controls.push(middle);
        if visible && v.ready() {
            controls = controls.push(self.video_footer());
        }
        stage = stage.push(controls);
        mouse_area(container(stage).style(|_| panel(Color::BLACK, 0.)))
            .interaction(if visible {
                iced::mouse::Interaction::None
            } else {
                iced::mouse::Interaction::Hidden
            })
            .on_move(|_| Msg::Video(Wake))
            .into()
    }

    fn video_surface(&self, episode: Option<&Episode>) -> Ui<'static> {
        let v = &self.video;
        if let Some(frame) = v.frame.as_ref().filter(|_| !v.failed) {
            return crate::present::view(frame.clone(), v.cover);
        }
        let art = episode
            .and_then(|e| {
                self.detail_art(
                    &[
                        &e.preview,
                        string(&self.selected["backdrop"]),
                        string(&self.selected["poster_url"]),
                    ],
                    0.,
                )
            })
            .unwrap_or_else(|| {
                gradient(
                    160.,
                    &[
                        (0., color!(0x17273c)),
                        (0.65, color!(0x090c12)),
                        (1., color!(0x050608)),
                    ],
                    0.,
                )
            });
        let navy = color!(0x060913);
        stack![
            art,
            gradient(
                180.,
                &[
                    (0., navy.scale_alpha(0.81)),
                    (0.45, navy.scale_alpha(0.67)),
                    (1., navy.scale_alpha(0.84))
                ],
                0.
            )
        ]
        .width(Fill)
        .height(Fill)
        .into()
    }

    fn loading_view(&self, episode: Option<&Episode>) -> Ui<'static> {
        let v = &self.video;
        if v.failed {
            let alternative = episode
                .and_then(|current| {
                    self.tracks.iter().enumerate().find(|(i, track)| {
                        *i != self.track
                            && track
                                .episodes
                                .iter()
                                .any(|e| e.label == current.label && e.season == current.season)
                    })
                })
                .map(|(index, _)| {
                    action(
                        self.tr("Другая озвучка", "Try another dub"),
                        Msg::Video(Voice(index)),
                        false,
                    )
                });
            return container(
                column![
                    bold(
                        self.tr("Не удалось загрузить видео", "Video unavailable"),
                        20
                    ),
                    note(self.tr(
                        "Проверьте источник и установку libmpv.",
                        "Check the source and libmpv installation."
                    )),
                    row![
                        action(self.tr("Повторить", "Retry"), Msg::Video(Retry), true),
                        alternative,
                        action(self.tr("Назад", "Back"), Msg::Video(Stop), false)
                    ]
                    .spacing(10)
                ]
                .align_x(Center)
                .spacing(14),
            )
            .padding([20, 24])
            .style(|_| panel(Color::BLACK.scale_alpha(0.74), 16.))
            .into();
        }
        let compact = v.frame.is_some();
        let mut body = Column::new().spacing(14).align_x(Center);
        if !compact {
            let title = if let Some(e) = episode {
                body = body.push(
                    bold(format!("{} {}", self.tr("СЕРИЯ", "EPISODE"), e.label), 12).color(SKY),
                );
                if e.name.is_empty() {
                    self.name(&self.selected)
                } else {
                    &e.name
                }
            } else {
                &v.name
            };
            body = body.push(bold(short(title, 64), 30).align_x(Center));
        }
        let spinner = svg(svg::Handle::from_memory(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24"><path d="M21 12a9 9 0 1 1-9-9" fill="none" stroke="white" stroke-width="2.5" stroke-linecap="round"/></svg>"#
            .as_slice()
        )).width(16).height(16).rotation(v.loading_since.elapsed().as_secs_f32()*6.);
        body = body.push(
            row![
                spinner,
                text(self.tr("Буферизация", "Buffering"))
                    .size(14)
                    .color(DIM)
            ]
            .spacing(8)
            .align_y(Center),
        );
        if !compact {
            body = body.push(
                container(meter(
                    v.state.cache_duration_sec / v.state.target_sec.max(1.),
                    3,
                    Color::WHITE.scale_alpha(0.19),
                    BLUE,
                ))
                .width(200),
            );
        }
        container(body)
            .max_width(620)
            .padding([14, 20])
            .style(move |_| {
                panel(
                    if compact {
                        color!(0x07090e).scale_alpha(0.85)
                    } else {
                        CLEAR
                    },
                    20.,
                )
            })
            .into()
    }

    fn next_action(&self) -> Option<Ui<'static>> {
        let v = &self.video;
        if let Some(sec) = v.countdown {
            let label = if self.en {
                format!("Next episode in {sec}s")
            } else {
                format!("Следующая серия через {sec}с")
            };
            return Some(
                container(
                    row![
                        text(label).size(13),
                        pill(
                            self.tr("Следующая", "Next"),
                            "M3 5l9 7-9 7z M12 5l9 7-9 7z",
                            false,
                            FG,
                            BG,
                            Msg::Video(NextNow)
                        ),
                        action(self.tr("Отмена", "Cancel"), Msg::Video(CancelNext), false)
                    ]
                    .align_y(Center)
                    .spacing(12),
                )
                .padding([12, 16])
                .style(|_| panel(BG.scale_alpha(0.94), 16.))
                .into(),
            );
        }
        if self.menu.is_some() {
            return None;
        }
        let (opening, _) = v.skip?;
        let label = if opening {
            self.tr("Пропустить опенинг", "Skip Opening")
        } else {
            self.tr("Пропустить эндинг", "Skip Ending")
        };
        Some(
            crate::focus::button(
                row![bold(label, 13), glyph(NEXT, FG, false)]
                    .spacing(6)
                    .align_y(Center),
            )
            .padding([8, 16])
            .style(|_, s| super::super::pill(PANEL.scale_alpha(0.9), FG, s))
            .on_press(Msg::Video(SkipChapter))
            .into(),
        )
    }

    fn video_header(&self, episode: Option<&Episode>, has_list: bool) -> Ui<'static> {
        let v = &self.video;
        let title = if episode.is_some() {
            self.name(&self.selected)
        } else {
            &v.name
        };
        let mut names = row![bold(
            short(
                title,
                ((self.width - 420.) / if has_list { 17. } else { 12. }) as usize
            ),
            15
        )
        .wrapping(text::Wrapping::None)]
        .spacing(10)
        .align_y(Center);
        if let Some(e) = episode {
            let mut label = format!("{} {}", self.tr("Серия", "Episode"), e.label);
            if !e.name.is_empty() {
                label.push_str(&format!(" • {}", e.name));
            }
            names = names.push(
                note(short(&label, 36))
                    .size(13)
                    .wrapping(text::Wrapping::None),
            );
        }
        let mut header = row![
            pill(
                self.tr("Назад", "Back"),
                "m15 6-6 6 6 6",
                false,
                BUTTON,
                FG,
                Msg::Video(Stop)
            ),
            container(space())
                .width(1)
                .height(16)
                .style(|_| panel(PANEL, 0.)),
            container(names).width(Fill).clip(true)
        ]
        .spacing(10)
        .align_y(Center);
        if v.streams.iter().any(|(q, _)| !q.is_empty()) {
            let choices = v
                .streams
                .iter()
                .enumerate()
                .map(|(i, (q, _))| Choice(i, q.clone()))
                .collect::<Vec<_>>();
            let current = choices.get(v.quality).cloned();
            header = header.push(self.select(Menu::Quality, choices, current, |c| {
                Msg::Video(Quality(c.0))
            }));
        }
        if let Some((w, h)) = v.state.source_size {
            let label = v.streams.get(v.quality).map(|(q, _)| q.as_str());
            if label.and_then(playback::quality_height) != Some(h) {
                header = header.push(note(format!("{w}×{h}")).size(12));
            }
        }
        if has_list {
            header = header.push(pill(
                self.tr("Серии", "Episodes"),
                if v.drawer.open {
                    "M6 6l12 12M6 18 18 6"
                } else {
                    "M3 5h18M3 12h8M3 19h8M16 10l6 5-6 5z"
                },
                false,
                if v.drawer.open {
                    color!(0x293d54)
                } else {
                    BUTTON
                },
                if v.drawer.open { SKY } else { FG },
                Msg::Video(Playlist),
            ));
        }
        header = header
            .push(if v.cover {
                icon_button(
                    "M3 8V5q0-2 2-2h3M16 3h3q2 0 2 2v3M21 16v3q0 2-2 2h-3M8 21H5q-2 0-2-2v-3",
                    self.tr("Показать весь кадр", "Show full frame"),
                    Fit,
                    true,
                )
            } else {
                icon_button(
                    "M6 2v14q0 2 2 2h14M2 6h14q2 0 2 2v14",
                    self.tr("Заполнить окно", "Fill window"),
                    Fit,
                    true,
                )
            })
            .push(if v.full {
                icon_button(
                    "M21 3l-7 7m0-6v6h6M3 21l7-7m0 6v-6H4",
                    self.tr("Выйти из полного экрана (F)", "Exit fullscreen (F)"),
                    Fullscreen,
                    true,
                )
            } else {
                icon_button(
                    "M14 3h7v7M21 3l-7 7M3 14v7h7M3 21l7-7",
                    self.tr("На весь экран (F)", "Fullscreen (F)"),
                    Fullscreen,
                    true,
                )
            });
        stack![
            gradient(
                180.,
                &[(0., Color::BLACK.scale_alpha(0.8)), (1., CLEAR)],
                0.
            ),
            container(header)
                .padding([12, 24])
                .center_y(Fill)
                .width(Fill)
        ]
        .height(64)
        .width(Fill)
        .into()
    }

    fn video_footer(&self) -> Ui<'static> {
        let v = &self.video;
        let s = &v.state;
        let mut transport = Row::new().spacing(6).align_y(Center);
        if v.episode.is_some_and(|i| i > 0) {
            transport = transport.push(icon_button(
                "M19 5 8 12l11 7z M5 5v14",
                self.tr("Предыдущая серия", "Previous episode"),
                Step(-1),
                false,
            ));
        }
        transport = transport
            .push(icon_button(
                "M3 4v5h5 M3 9a9 9 0 1 1 0 7",
                self.tr("Назад на 10 секунд (←)", "Rewind 10 seconds (←)"),
                Skip(-10.),
                false,
            ))
            .push(if s.paused || s.eof_reached {
                icon_button(
                    PLAY_ICON,
                    self.tr("Воспроизвести (K)", "Play (K)"),
                    Pause,
                    false,
                )
            } else {
                icon_button(
                    "M6 4h4v16H6z M14 4h4v16h-4z",
                    self.tr("Пауза (K)", "Pause (K)"),
                    Pause,
                    false,
                )
            })
            .push(icon_button(
                "M21 4v5h-5 M21 9a9 9 0 1 0 0 7",
                self.tr("Вперёд на 10 секунд (→)", "Forward 10 seconds (→)"),
                Skip(10.),
                false,
            ));
        if v.episode.is_some_and(|i| self.episode(i + 1).is_some()) {
            transport = transport.push(icon_button(
                NEXT,
                self.tr("Следующая серия", "Next episode"),
                Step(1),
                false,
            ));
        }
        let volume = if v.muted {
            0.
        } else {
            s.volume.clamp(0., 100.)
        };
        transport = transport
            .push(space().width(2))
            .push(if volume > 0. {
                icon_button(
                    "M3 9h4l5-4v14l-5-4H3z M16 8a6 6 0 0 1 0 8 M19 5a10 10 0 0 1 0 14",
                    self.tr("Выключить звук (M)", "Mute (M)"),
                    Mute,
                    false,
                )
            } else {
                icon_button(
                    "M3 9h4l5-4v14l-5-4H3z M16 9l5 6m0-6-5 6",
                    self.tr("Включить звук (M)", "Unmute (M)"),
                    Mute,
                    false,
                )
            })
            .push(
                slider(0.0..=100., volume, |n| Msg::Video(Volume(n)))
                    .width(80)
                    .height(22)
                    .style(|theme, s| {
                        let mut style = slider::default(theme, s).with_circular_handle(5);
                        style.rail.backgrounds = (FG.into(), color!(0x48484a).into());
                        style.rail.width = 4.;
                        style.handle.background = FG.into();
                        style
                    }),
            )
            .push(space().width(Fill));
        if let Some(voice) = self.voice_picker() {
            transport = transport.push(voice);
        }
        let speeds = [50u16, 75, 100, 125, 150, 175, 200]
            .map(|n| Choice(n, format!("{}×", n as f64 / 100.)))
            .to_vec();
        let current = speeds
            .iter()
            .find(|c| c.0 == (s.speed * 100.).round() as u16)
            .cloned();
        transport = transport.push(self.upscale_picker()).push(self.select(
            Menu::Speed,
            speeds,
            current,
            |c| Msg::Video(Speed(c.0 as f64 / 100.)),
        ));
        let pos = v.scrub.unwrap_or(s.position_sec);
        let chapter = match v.chapters.skip(pos, s.duration_sec) {
            Some((true, _)) => self.tr("Опенинг", "Opening"),
            Some((false, _)) => self.tr("Эндинг", "Ending"),
            None => self.tr("Основная часть", "Main feature"),
        };
        let stamp = |seconds| {
            text(time(seconds))
                .font(Font::MONOSPACE)
                .size(12)
                .color(DIM)
        };
        let labels = row![
            container(stamp(pos)).width(Fill),
            bold(chapter, 11),
            container(stamp(s.duration_sec)).align_right(Fill)
        ]
        .align_y(Center);
        let footer = column![labels, self.timeline(pos), transport];
        Stack::new()
            .push(
                container(footer)
                    .padding(Padding::new(24.).top(12).bottom(20))
                    .width(Fill),
            )
            .push_under(gradient(
                180.,
                &[
                    (0., CLEAR),
                    (0.35, Color::BLACK.scale_alpha(0.69)),
                    (1., Color::BLACK.scale_alpha(0.9)),
                ],
                0.,
            ))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::time;

    #[test]
    fn player_time_uses_hours_for_long_videos() {
        assert_eq!(time(f64::NAN), "0:00");
        assert_eq!(time(-4.), "0:00");
        assert_eq!(time(3599.8), "59:59");
        assert_eq!(time(3600.), "1:00:00");
        assert_eq!(time(7352.), "2:02:32");
    }
}
