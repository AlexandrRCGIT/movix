use super::*;
use iced::widget::{column, stack, Stack};

const CLEAR: Color = Color::TRANSPARENT;
const SKY: Color = color!(0xa7d3ff);
const PLAY_ICON: &str = "M6 3.5 21 12 6 20.5Z";
const BACK_ICON: &str = "m12 5-7 7 7 7 M5 12h15";

fn glyph<'a>(path: &str, ink: Color, filled: bool) -> Ui<'a> {
    let fill = if filled { "white" } else { "none" };
    let data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="{fill}" stroke="white" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="{path}"/></svg>"#
    );
    svg(svg::Handle::from_memory(data.into_bytes()))
        .width(16)
        .height(16)
        .style(move |_, _| svg::Style { color: Some(ink) })
        .into()
}

fn pill<'a>(label: &str, path: &str, filled: bool, bg: Color, ink: Color, msg: Msg) -> Ui<'a> {
    let mut line = row![glyph(path, ink, filled)].align_y(Center).spacing(8);
    if !label.is_empty() {
        line = line.push(text(label.to_owned()).size(14));
    }
    crate::focus::button(line)
        .padding(if label.is_empty() { [9, 9] } else { [9, 14] })
        .style(move |_, state| button::Style {
            background: Some(
                match state {
                    button::Status::Hovered | button::Status::Pressed if bg == Color::WHITE => {
                        color!(0xdadade)
                    }
                    button::Status::Hovered | button::Status::Pressed => color!(0x424248),
                    _ => bg,
                }
                .into(),
            ),
            text_color: ink,
            border: iced::border::rounded(99),
            ..Default::default()
        })
        .on_press(msg)
        .into()
}

fn gradient<'a>(angle: f32, stops: &[(f32, Color)], radius: f32) -> Ui<'a> {
    let mut gradient = iced::gradient::Linear::new(iced::Degrees(angle));
    for (offset, color) in stops {
        gradient = gradient.add_stop(*offset, *color);
    }
    container(space())
        .width(Fill)
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(gradient.into()),
            border: iced::border::rounded(radius),
            ..Default::default()
        })
        .into()
}

impl App {
    fn detail_art<'a>(&self, urls: &[&str], radius: f32) -> Option<Ui<'a>> {
        self.artwork_view(urls, Fill, Fill, radius)
    }

    pub(super) fn card(&self) -> Ui<'_> {
        let t = &self.selected;
        let record = self.record(string(&t["id"]));
        let saved = record["favorite"] == true;
        let inset = (self.width * 0.04).round();
        let width = self.width.min(1280.) - inset * 2.;
        let mut info = column![bold(
            self.name(t),
            (self.width * 0.03).clamp(28., 46.) as u32
        )]
        .spacing(13)
        .width(Fill);
        let alternate = string(&t[if self.en { "title_ru" } else { "title_en" }]);
        if !alternate.is_empty() && alternate != self.name(t) {
            info = info.push(note(alternate).size(16));
        }
        let mut ratings = Row::new().spacing(8);
        let mut has_ratings = false;
        for rating in list(&t["ratings"]) {
            let score = &rating["score"];
            let Some(score) = score
                .as_f64()
                .or_else(|| string(score).parse().ok())
                .filter(|s| *s > 0.)
            else {
                continue;
            };
            let label = match string(&rating["source"]) {
                "imdb" => "IMDb",
                "kinopoisk" => "Кинопоиск",
                "shikimori" => "Shikimori",
                "mydramalist" => "MyDramaList",
                other => other,
            };
            has_ratings = true;
            ratings = ratings.push(
                container(
                    row![
                        text("★").color(color!(0xffcd56)).size(16),
                        bold(score.to_string(), 18),
                        text(label).size(13)
                    ]
                    .spacing(5)
                    .align_y(Center),
                )
                .padding([4, 9])
                .style(|_| panel(Color::BLACK.scale_alpha(0.6), 9.)),
            );
        }
        if has_ratings {
            info = info.push(ratings.wrap());
        }
        let mut tags = Row::new().spacing(7);
        let year = number(&t["year"]);
        if !year.is_empty() {
            tags = tags.push(
                container(text(year).size(12))
                    .padding([4, 10])
                    .style(|_| panel(PANEL, 8.)),
            );
        }
        for g in list(&t["genres"]) {
            tags = tags.push(
                container(text(string(g)).size(12).color(SKY))
                    .padding([4, 10])
                    .style(|_| panel(Color::WHITE.scale_alpha(0.065), 8.)),
            );
        }
        if !t["year"].is_null() || !list(&t["genres"]).is_empty() {
            info = info.push(tags.wrap());
        }
        let details = &self.detail;
        let meta = [
            string(&details["age"]["label"]),
            string(&details["status"]),
            string(&details["format"]),
        ]
        .into_iter()
        .chain(list(&details["studios"]).iter().map(string))
        .chain(list(&details["countries"]).iter().map(string))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        if !meta.is_empty() {
            info = info.push(note(meta).size(12));
        }
        if let Some(desc) = details["synopsis"]
            .as_str()
            .or(t["synopsis"].as_str())
            .filter(|s| !s.is_empty())
        {
            info = info.push(
                container(
                    text(desc)
                        .size(14)
                        .color(color!(0xd4d4d8))
                        .line_height(1.55),
                )
                .max_width(672),
            );
        }
        let track = self.tracks.get(self.track);
        let mut controls = Row::new().spacing(10).align_y(Center);
        if let Some(track) = track {
            let resume = track.episodes.iter().position(|e| {
                e.resume(record) > 0. && number(&record["progress"]["episode"]) == e.label
            });
            controls = controls.push(pill(
                if resume.is_some() {
                    self.tr("Продолжить", "Resume")
                } else {
                    self.tr("Смотреть", "Play")
                },
                PLAY_ICON,
                true,
                Color::WHITE,
                BG,
                Msg::Video(Control::Play(resume.unwrap_or(0))),
            ));
        }
        let statuses: Vec<_> = [
            ("", "Без статуса", "No status"),
            ("planned", "В планах", "Planned"),
            ("watching", "Смотрю", "Watching"),
            ("completed", "Просмотрено", "Completed"),
            ("on_hold", "Отложено", "On hold"),
            ("dropped", "Брошено", "Dropped"),
        ]
        .into_iter()
        .map(|(id, ru, en)| Choice(id, self.tr(ru, en).to_owned()))
        .collect();
        let selected = statuses
            .iter()
            .find(|c| c.0 == string(&record["status"]))
            .cloned();
        controls = controls
            .push(self.select(Menu::Status, statuses, selected, |c| Msg::StatusChange(c.0)))
            .push(
                crate::focus::button(
                    row![
                        self.bookmark_icon(string(&t["id"]), saved),
                        text(if saved {
                            self.tr("В избранном", "In favorites")
                        } else {
                            self.tr("В избранное", "Add to favorites")
                        })
                        .size(14)
                        .width(if self.en { 106 } else { 98 })
                    ]
                    .spacing(6)
                    .align_y(Center),
                )
                .padding([6, 12])
                .style(move |_, status| {
                    super::pill(
                        if saved { color!(0x1b3654) } else { PANEL },
                        if saved { SKY } else { FG },
                        status,
                    )
                })
                .on_press(Msg::Bookmark(t.clone())),
            );
        info = info.push(controls.wrap());
        let mut presentation = Row::new().spacing(24);
        if !string(&t["poster_url"]).is_empty() {
            presentation = presentation.push(self.poster(t, 208.));
        }
        let back = crate::focus::button(
            row![
                glyph(BACK_ICON, MUTED, false),
                note(self.tr("Назад", "Back"))
            ]
            .spacing(8)
            .align_y(Center),
        )
        .padding([2, 0])
        .style(|_, s| style(CLEAR, MUTED, s))
        .on_press(Msg::Back);
        let mut body = column![back, presentation.push(info)].spacing(24);
        if self.detail.is_null() {
            if self.error.is_none() {
                body = body.push(note(self.tr("Загрузка…", "Loading…")));
            }
        } else {
            body = body.push(self.detail_episodes(width));
        }
        let content = container(body).padding([32., inset]).width(Fill);
        let mut result = Stack::new().push(content).width(Fill);
        if let Some(art) = self.detail_art(&[string(&t["backdrop"]), string(&t["poster_url"])], 0.)
        {
            let backdrop = stack![
                art,
                gradient(
                    90.,
                    &[
                        (0., BG.scale_alpha(0.93)),
                        (0.48, BG.scale_alpha(0.73)),
                        (1., BG.scale_alpha(0.27))
                    ],
                    0.
                ),
                gradient(
                    180.,
                    &[
                        (0., BG.scale_alpha(0.)),
                        (0.3, BG.scale_alpha(0.04)),
                        (0.75, BG.scale_alpha(0.66)),
                        (1., BG)
                    ],
                    0.
                )
            ]
            .height((self.width * 0.4).clamp(420., 590.))
            .width(Fill);
            result = result.push_under(backdrop);
        }
        container(container(result).max_width(1280))
            .center_x(Fill)
            .into()
    }

    fn detail_episodes(&self, width: f32) -> Ui<'_> {
        let active = self.tracks.get(self.track);
        let all = active.map(|t| t.episodes.as_slice()).unwrap_or_default();
        let matches: Vec<_> = all
            .iter()
            .enumerate()
            .filter(|(_, e)| e.matches(&self.find))
            .collect();
        let mut toolbar = row![bold(self.tr("Серии", "Episodes"), 21)]
            .spacing(10)
            .align_y(Center);
        if !all.is_empty() {
            toolbar = toolbar.push(note(if self.find.trim().is_empty() {
                all.len().to_string()
            } else {
                format!("{} / {}", matches.len(), all.len())
            }));
        }
        toolbar = toolbar.push(
            container(space())
                .width(1)
                .height(18)
                .style(|_| panel(PANEL, 0.)),
        );
        let provider = all.first().map(|e| e.provider.as_str());
        let torrents: Vec<_> = list(&self.detail["sources"])
            .iter()
            .filter(|s| s["available"] == true && s["provider"] == "anilibria")
            .flat_map(|s| list(&s["torrents"]))
            .collect();
        for (id, label) in [
            ("anilibria", "AniLibria"),
            ("kodik", "Kodik"),
            ("torrent", self.tr("Торрент", "Torrent")),
        ] {
            let index = if id == "torrent" {
                (!torrents.is_empty()).then_some(usize::MAX)
            } else {
                self.tracks
                    .iter()
                    .position(|t| t.episodes.first().is_some_and(|e| e.provider == id))
            };
            if let Some(i) = index {
                let on = provider == Some(id) || (id == "torrent" && active.is_none());
                toolbar = toolbar.push(
                    crate::focus::button(
                        column![
                            text(label).size(13),
                            container(space())
                                .height(2)
                                .width(label.chars().count() as f32 * 6.7)
                                .style(move |_| panel(if on { FG } else { CLEAR }, 1.))
                        ]
                        .spacing(6),
                    )
                    .padding([3, 5])
                    .style(move |_, s| style(CLEAR, if on { FG } else { MUTED }, s))
                    .on_press(Msg::Track(i)),
                );
            }
        }
        let mut selectors = Row::new().spacing(10).align_y(Center);
        if let Some(ep) = all.first() {
            let mut releases = Vec::new();
            for (i, t) in self.tracks.iter().enumerate() {
                let first = &t.episodes[0];
                if first.provider == ep.provider
                    && !releases.iter().any(|c: &Choice<usize>| {
                        self.tracks[c.0].episodes[0].release == first.release
                    })
                {
                    let name = t
                        .title
                        .split_once(" · ")
                        .map_or(t.title.as_str(), |(_, name)| name);
                    releases.push(Choice(i, name.to_owned()));
                }
            }
            let current = releases
                .iter()
                .find(|c| self.tracks[c.0].episodes[0].release == ep.release)
                .cloned();
            if !releases.is_empty() {
                selectors = selectors
                    .push(self.select(Menu::Release, releases, current, |c| Msg::Track(c.0)));
            }
            let seasons: Vec<_> = self
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, t)| {
                    t.episodes[0].provider == ep.provider && t.episodes[0].release == ep.release
                })
                .map(|(i, t)| {
                    Choice(
                        i,
                        format!("{} {}", self.tr("Сезон", "Season"), t.episodes[0].season),
                    )
                })
                .collect();
            if seasons.len() > 1 {
                let current = seasons.iter().find(|c| c.0 == self.track).cloned();
                selectors = selectors
                    .push(self.select(Menu::Season, seasons, current, |c| Msg::Track(c.0)));
            }
            selectors = selectors.push(
                text_input(
                    self.tr("Номер или название серии", "Episode number or title"),
                    &self.find,
                )
                .id("search")
                .padding([9, 12])
                .size(13)
                .width(225)
                .on_input(Msg::Find)
                .on_submit_maybe(matches.first().map(|(i, _)| Msg::Video(Control::Play(*i))))
                .style(|theme, s| {
                    let mut field = text_input::default(theme, s);
                    field.background = SIDE.into();
                    field.border = iced::border::rounded(11).width(1).color(PANEL);
                    field
                }),
            );
        }
        let mut body = Column::new().spacing(16);
        if width < 820. {
            body = body.push(toolbar).push(selectors.wrap());
        } else {
            body = body.push(row![toolbar, space().width(Fill), selectors].align_y(Center));
        }
        if active.is_none() && !torrents.is_empty() {
            if self.torrent_loading {
                body = body.push(note(self.tr("Поиск пиров…", "Looking for peers…")));
            }
            if let Some(files) = &self.files {
                for (i, file) in files.files.iter().enumerate() {
                    body = body.push(action(&file.name, Msg::TorrentFile(i), false));
                }
            } else {
                for item in torrents {
                    if let Some(id) = item["id"].as_u64() {
                        body = body.push(action(
                            string(&item["label"]),
                            (!self.torrent_loading).then_some(Msg::Torrent(id)),
                            false,
                        ));
                    }
                }
            }
        } else if matches.is_empty() {
            body = body.push(note(if active.is_none() {
                self.tr("Нет доступных серий.", "No episodes available.")
            } else {
                self.tr("Серии не найдены.", "No matching episodes.")
            }));
        } else {
            let columns = if self.width >= 1280. {
                4
            } else if self.width >= 1024. {
                3
            } else if self.width >= 640. {
                2
            } else {
                1
            };
            let card_w = ((width - 14. * (columns - 1) as f32) / columns as f32)
                .floor()
                .max(1.);
            for batch in matches.chunks(columns) {
                let mut line = Row::new().spacing(14);
                for &(i, e) in batch {
                    line = line.push(self.episode_card(i, e, card_w));
                }
                body = body.push(line);
            }
        }
        container(body).padding(iced::Padding::ZERO.top(16)).into()
    }

    fn episode_card<'a>(&self, i: usize, ep: &Episode, width: f32) -> Ui<'a> {
        let art = self
            .detail_art(
                &[
                    &ep.preview,
                    string(&self.selected["backdrop"]),
                    string(&self.selected["poster_url"]),
                ],
                14.,
            )
            .unwrap_or_else(|| {
                container(space())
                    .height(Fill)
                    .width(Fill)
                    .style(|_| panel(PANEL, 14.))
                    .into()
            });
        let mut caption =
            column![bold(format!("{} {}", self.tr("Серия", "Episode"), ep.label), 13).color(SKY)]
                .spacing(2);
        if !ep.name.is_empty() {
            caption = caption.push(text(short(&ep.name, (width / 7.) as usize)).size(12));
        }
        let mut face = stack![
            art,
            gradient(
                180.,
                &[
                    (0., CLEAR),
                    (0.5, Color::BLACK.scale_alpha(0.18)),
                    (1., Color::BLACK.scale_alpha(0.86))
                ],
                14.
            ),
            container(caption)
                .padding([10, 12])
                .align_bottom(Fill)
                .width(Fill)
        ];
        if ep.duration > 0. {
            face = face.push(
                container(
                    container(text(clock(ep.duration)).size(11))
                        .padding([2, 5])
                        .style(|_| panel(Color::BLACK.scale_alpha(0.72), 5.)),
                )
                .padding(8)
                .align_right(Fill),
            );
        }
        crate::focus::button(face.width(width).height(width * 9. / 16.))
            .padding(0)
            .style(|_, s| style(CLEAR, FG, s))
            .on_press(Msg::Video(Control::Play(i)))
            .into()
    }
}

mod player;
mod playlist;
mod seek_bar;
