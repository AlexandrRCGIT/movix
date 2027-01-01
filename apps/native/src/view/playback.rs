use super::select::Popup;
use super::*;
use crate::video::Setting;
use iced::{
    widget::{column, mouse_area},
    Shadow, Vector,
};

pub(super) const PLAYER_FACE: Font = Font::with_name(if cfg!(target_os = "macos") {
    "System Font"
} else {
    "Segoe UI"
});

impl App {
    pub(super) fn player_settings(&self) -> Ui<'static> {
        let prefs = self.video.prefs;
        let mut toggles = Column::new().spacing(3);
        for (setting, on, label) in [
            (
                Setting::Autoplay,
                prefs.autoplay,
                self.tr("Следующая серия", "Play next episode"),
            ),
            (
                Setting::Opening,
                prefs.auto_opening,
                self.tr("Пропускать опенинг", "Skip opening"),
            ),
            (
                Setting::Ending,
                prefs.auto_ending,
                self.tr("Пропускать эндинг", "Skip ending"),
            ),
        ] {
            let thumb = container(space())
                .width(12)
                .height(12)
                .style(|_| panel(Color::WHITE, 9.));
            let t = self.motion.switch(setting, on);
            let track = container(thumb)
                .padding(iced::Padding::from(3).left(3. + 12. * t).right(1.))
                .width(30)
                .height(18)
                .style(move |_| {
                    let t = t.clamp(0., 1.);
                    let off = color!(0x555b64);
                    let on = color!(0x2786ed);
                    panel(
                        Color::from_rgb(
                            off.r + (on.r - off.r) * t,
                            off.g + (on.g - off.g) * t,
                            off.b + (on.b - off.b) * t,
                        ),
                        20.,
                    )
                });
            toggles = toggles.push(
                crate::focus::button(
                    row![text(label).font(PLAYER_FACE).size(14).width(Fill), track]
                        .align_y(Center)
                        .spacing(10),
                )
                .padding([3, 5])
                .width(Fill)
                .on_press(Msg::Video(Control::Toggle(setting)))
                .style(|_, s| button::Style {
                    text_color: FG,
                    background: Some(
                        Color::WHITE
                            .scale_alpha(if s == button::Status::Active {
                                0.
                            } else {
                                0.09
                            })
                            .into(),
                    ),
                    border: iced::border::rounded(7),
                    ..Default::default()
                }),
            );
        }
        toggles.into()
    }

    pub(super) fn voice_picker(&self) -> Option<Ui<'static>> {
        let episode = self.episode(self.video.episode?)?;
        let mut items = Vec::new();
        for (i, t) in self.tracks.iter().enumerate() {
            if !t
                .episodes
                .iter()
                .any(|e| e.label == episode.label && e.season == episode.season)
            {
                continue;
            }
            let name = if t.episodes[0].provider == "anilibria" {
                "AniLibria"
            } else {
                t.title.split_once(" · ").map_or(&*t.title, |(_, n)| n)
            };
            if !items.iter().any(|c: &Choice<usize>| c.1 == name) || i == self.track {
                items.retain(|c| c.1 != name);
                items.push(Choice(i, name.to_owned()))
            }
        }
        let current = items.iter().find(|c| c.0 == self.track).cloned();
        (items.len() > 1).then(|| {
            self.select(Menu::Voice, items, current, |c| {
                Msg::Video(Control::Voice(c.0))
            })
        })
    }

    pub(super) fn upscale_picker(&self) -> Ui<'static> {
        let v = &self.video;
        let current = v.preset;
        let modes = [
            self.tr("Без обработки", "Original"),
            self.tr("Чёткие линии", "Crisp lines"),
            self.tr("Мягкие линии", "Soft lines"),
            self.tr("Детализация", "Fine detail"),
            self.tr("Шумоподавление", "Denoise"),
        ];
        let open = self.menu.as_ref().filter(|s| s.kind == Menu::Upscale);
        let arrow = if open.is_some() {
            "M5 15l7-7 7 7"
        } else {
            "M5 9l7 7 7-7"
        };
        let spark="M10 3l2.4 6.6L19 12l-6.6 2.4L10 21l-2.4-6.6L1 12l6.6-2.4z M19 2v6 M16 5h6 M20 17v4 M18 19h4";
        let trigger = crate::focus::button(
            row![
                glyph(spark, if current == 0 { FG } else { BLUE }, 15.),
                text(modes[current]).size(12),
                glyph(arrow, FG, 13.)
            ]
            .spacing(8)
            .height(29)
            .align_y(Center),
        )
        .padding([0, 12])
        .on_press(Msg::ShowMenu(Menu::Upscale, current))
        .style(|_, s| button::Style {
            background: Some(
                if s == button::Status::Active {
                    color!(0x292a30, 0.93)
                } else {
                    color!(0x42434b)
                }
                .into(),
            ),
            border: iced::border::rounded(20),
            text_color: FG,
            ..Default::default()
        });
        let Some(menu) = open else {
            return trigger.into();
        };
        let mut body = column![container(
            row![
                bold("Anime4K", 13).width(Fill),
                note(self.tr("Нагрузка на GPU", "GPU workload")).size(12)
            ]
            .align_y(Center)
        )
        .padding([7, 10])]
        .spacing(2);
        let source = v.state.source_size;
        let label = v.streams.get(v.quality).map(|(q, _)| q.as_str());
        let (width, height) = estimate_size(source, label);
        let speed = if v.state.speed > 0. {
            v.state.speed
        } else {
            1.
        };
        let (out_w, out_h) =
            video::render_size(self.width, self.height, self.scale, self.video.cover, true);
        let scale = (out_w as f64 / width).min(out_h as f64 / height);
        let load = workload(width, height, speed, scale);
        let available = v.anime4k_available();
        let mut actions = vec![];
        for (i, mode) in modes.into_iter().enumerate() {
            let selected = i == current;
            let focused = menu.current == i && !selected;
            let allowed = i == 0 || available;
            let ink = if !allowed {
                MUTED
            } else if selected {
                color!(0xacd7ff)
            } else {
                FG
            };
            let msg = if selected {
                Msg::CloseMenu
            } else {
                Msg::Pick(Box::new(Msg::Video(Control::Preset(i))))
            };
            actions.push(if allowed { msg.clone() } else { Msg::CloseMenu });
            let mark = if selected {
                glyph("M5 12l5 5L20 7", ink, 14.)
            } else {
                space().width(14).into()
            };
            let estimate = if i == 0 || !allowed {
                "—".to_string()
            } else {
                let n = format!("≈ {:.1}×", load[i]);
                if self.en {
                    n
                } else {
                    n.replace('.', ",")
                }
            };
            body = body.push(
                mouse_area(
                    button(
                        row![
                            mark,
                            text(mode).size(13).width(Fill),
                            note(estimate).size(12)
                        ]
                        .spacing(8)
                        .align_y(Center),
                    )
                    .on_press_maybe(allowed.then_some(msg))
                    .width(Fill)
                    .padding([8, 10])
                    .style(move |_, status| button::Style {
                        background: Some(
                            if selected {
                                color!(0x1b3654)
                            } else if focused || status == button::Status::Hovered {
                                color!(0x303139)
                            } else {
                                Color::TRANSPARENT
                            }
                            .into(),
                        ),
                        text_color: ink,
                        border: iced::border::rounded(9),
                        ..Default::default()
                    }),
                )
                .on_enter(Msg::Video(Control::Hint(i))),
            );
        }
        let hint = if !available {
            self.tr(
                "Anime4K недоступен. Требуются поддержка OpenGL и файлы шейдеров.",
                "Anime4K unavailable. OpenGL and shader files are required.",
            )
        } else {
            match menu.current {
                1 => self.tr(
                    "Подчёркивает контуры и восстанавливает мелкие детали рисунка.",
                    "Sharpens outlines and restores fine details.",
                ),
                2 => self.tr(
                    "Смягчает резкие края и сохраняет плавные линии. Подходит для 720p.",
                    "Softens edges and preserves smooth lines. Good for 720p.",
                ),
                3 => self.tr(
                    "Восстанавливает текстуры и тонкие линии. Требует больше ресурсов видеокарты.",
                    "Restores textures and thin lines with a more demanding GPU filter.",
                ),
                4 if scale > 1.2 => self.tr(
                    "Убирает шум и следы сжатия при увеличении старых записей.",
                    "Reduces noise and compression artifacts when enlarging older footage.",
                ),
                4 => self.tr(
                    "Для шумоподавления увеличьте окно или снизьте разрешение видео.",
                    "Enlarge the window or lower the video resolution to enable denoising.",
                ),
                _ => self.tr(
                    "Исходное видео. Выберите этот режим, если воспроизведение тормозит.",
                    "Original video. Choose this if playback stutters.",
                ),
            }
        };
        let resolution = match source {
            Some((w, h)) => format!("{w}×{h}"),
            None => format!("{}{height}p", self.tr("Расчёт для ", "Assuming ")),
        };
        let foot = format!(
            "{resolution} → {out_w}×{out_h} · {speed}×\n{}",
            self.tr(
                "За 1× приняты «Чёткие линии» в 1080p без увеличения.",
                "1× is Crisp lines at 1080p without scaling."
            )
        );
        body = body.push(
            container(
                column![
                    container(space())
                        .width(Fill)
                        .height(1)
                        .style(|_| panel(color!(0x34353a), 0.)),
                    container(text(hint).size(12).line_height(1.45)).height(55),
                    note(foot).size(11)
                ]
                .spacing(7),
            )
            .padding([6, 10]),
        );
        let body = container(body)
            .padding(10)
            .width(Fill)
            .style(|_| container::Style {
                background: Some(color!(0x191a20, 0.985).into()),
                border: iced::border::rounded(18)
                    .width(1)
                    .color(Color::WHITE.scale_alpha(0.13)),
                shadow: Shadow {
                    color: Color::BLACK.scale_alpha(0.5),
                    offset: Vector::new(0., 12.),
                    blur_radius: 32.,
                },
                ..Default::default()
            });
        trigger
            .with_popup(Popup {
                reveal: self.motion.menu.value(),
                closing: !self.motion.menu.open,
                body: body.into(),
                width: 318.,
                actions,
                current: menu.current,
            })
            .into()
    }
}

pub(super) fn quality_height(label: &str) -> Option<u32> {
    let height = label.rsplit(['x', '×', 'X']).next()?;
    height
        .split(|c: char| !c.is_ascii_digit())
        .find_map(|s| s.parse::<u32>().ok().filter(|n| (240..=4320).contains(n)))
}

fn estimate_size(source: Option<(u32, u32)>, label: Option<&str>) -> (f64, f64) {
    if let Some((w, h)) = source {
        return (w as f64, h as f64);
    }
    let h = label.and_then(quality_height).unwrap_or(1080) as f64;
    (h * 16. / 9., h)
}

// Relative convolution count from the original UpscalePicker. This is not GPU utilization.
fn workload(width: f64, height: f64, speed: f64, scale: f64) -> [f64; 5] {
    let mac = cfg!(target_os = "macos");
    let x2 = scale > 1.2;
    let second = if scale > 2.4 {
        (scale / 2.).powi(2).min(4.)
    } else {
        0.
    };
    let fast = 131. + if x2 { 131. } else { 0. } + second * 63.;
    let upscale = if !x2 {
        0.
    } else if mac {
        270.
    } else {
        534.
    };
    let detail = if mac {
        270.
    } else {
        550. + if x2 { 524. } else { 131. }
    } + upscale;
    let last = second * if mac { 63. } else { 131. };
    let denoise =
        upscale + if mac { 63. } else { 131. } * if x2 { scale.min(2.).powi(2) } else { 1. };
    [0., fast, fast, detail + last, denoise + last]
        .map(|n| n * width * height / (1920. * 1080.) * speed / 131.)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decoded_size_overrides_provider_quality() {
        let label = Some("1080p");
        assert_eq!(estimate_size(None, label), (1920., 1080.));
        assert_eq!(quality_height("854×480"), Some(480));
        let (w, h) = estimate_size(Some((854, 480)), label);
        assert_eq!((w, h), (854., 480.));
        let load = workload(w, h, 1., (2944. / w).min(1656. / h));
        assert_eq!(format!("{:.1}", load[1]), "0.7");
        assert_eq!(load[1], load[2]);
    }

    #[test]
    fn estimates_follow_scale_and_speed() {
        assert_eq!(video::PRESETS.len(), workload(1280., 720., 1., 1.5).len());
        assert_eq!(workload(1920., 1080., 1., 1.)[1], 1.);
        assert_eq!(workload(1920., 1080., 2., 2.)[1], 4.);
        assert!(workload(1280., 720., 1., 3.)[3] > workload(1280., 720., 1., 1.5)[3]);
    }
}
