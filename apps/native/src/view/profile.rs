use super::*;
use iced::widget::column;

fn profile_button<'a>(
    label: impl Into<String>,
    msg: impl Into<Option<Msg>>,
    primary: bool,
) -> Ui<'a> {
    crate::focus::button(text(label.into()).size(13))
        .on_press_maybe(msg.into())
        .padding([10, 22])
        .style(move |_, status| {
            let (bg, ink) = match (primary, status) {
                (_, button::Status::Disabled) => (PANEL, MUTED),
                (true, button::Status::Hovered) => (color!(0xdbeaff), BG),
                (true, _) => (FG, BG),
                (false, button::Status::Hovered) => (color!(0x343439), FG),
                (false, _) => (SIDE, FG),
            };
            let mut s = button::Style {
                background: Some(bg.into()),
                text_color: ink,
                ..Default::default()
            };
            s.border = iced::border::rounded(99);
            s
        })
        .into()
}

fn field_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let mut field = text_input::default(theme, status);
    field.background = color!(0x2b2b31).into();
    field.value = FG;
    field.border = iced::border::rounded(11);
    if matches!(status, text_input::Status::Focused { .. }) {
        field.border = field.border.width(1.5).color(color!(0x96969c));
    }
    field
}

fn small_icon<'a>(path: &str, msg: Msg) -> Ui<'a> {
    let reveal = matches!(msg, Msg::Reveal);
    crate::focus::button(glyph(path, MUTED, 17.))
        .on_press(msg)
        .padding(7)
        .style(move |_, status| {
            let bg = if status == button::Status::Hovered {
                color!(0x35353a)
            } else if reveal {
                color!(0x2b2b31)
            } else {
                color!(0x28282d)
            };
            button::Style {
                background: Some(bg.into()),
                border: iced::border::rounded(99),
                text_color: FG,
                ..Default::default()
            }
        })
        .into()
}

fn separator<'a>() -> Ui<'a> {
    container(space().height(1))
        .width(Fill)
        .style(|_| panel(color!(0x242428), 0.))
        .into()
}

fn section<'a>(title: &'a str, path: &'a str, body: impl Into<Ui<'a>>) -> Ui<'a> {
    row![
        row![icon(path, true), bold(title, 16)]
            .spacing(10)
            .align_y(Center)
            .width(220),
        container(body).width(Fill)
    ]
    .spacing(0)
    .width(Fill)
    .into()
}

impl App {
    pub(super) fn account_view(&self) -> Ui<'_> {
        let user = &self.profile["user"];
        let expired = self.profile["error"] == "unauthorized";
        let mut form = Column::new().spacing(14);
        if user.is_null() || expired {
            let submit = (!self.busy).then_some(Msg::Authenticate);
            form = form
                .push(
                    row![
                        bold(
                            if self.register {
                                self.tr("Регистрация", "Create account")
                            } else {
                                self.tr("Вход в профиль", "Sign in")
                            },
                            24,
                        )
                        .width(Fill),
                        small_icon("M18 6L6 18M6 6l12 12", Msg::Back)
                    ]
                    .align_y(Center),
                )
                .push(note(&self.server).size(13))
                .push(space().height(5))
                .push(
                    column![
                        text(self.tr("Логин", "Username")).size(13),
                        text_input("", &self.username)
                            .id("username")
                            .on_input(Msg::User)
                            .size(14)
                            .padding(12)
                            .style(field_style)
                    ]
                    .spacing(5),
                )
                .push(
                    column![
                        text(self.tr("Пароль", "Password")).size(13),
                        container(row![
                            text_input("", &self.password)
                                .on_input(Msg::Password)
                                .secure(!self.reveal)
                                .size(14)
                                .padding(12)
                                .on_submit_maybe(submit.clone())
                                .style(|theme, status| {
                                    let mut field = field_style(theme, status);
                                    field.background = Color::TRANSPARENT.into();
                                    field.border = iced::border::rounded(0);
                                    field
                                })
                                .width(Fill),
                            small_icon(if self.reveal { "M3 3l18 18M10.6 10.6a2 2 0 0 0 2.8 2.8M9.9 5.2A10.7 10.7 0 0 1 12 5c5.5 0 9 7 9 7a14 14 0 0 1-3.1 3.9M6.3 6.3C4.1 7.8 3 12 3 12s3.5 7 9 7c1.4 0 2.7-.5 3.8-1.1" } else { "M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12M12 9a3 3 0 1 0 0 6a3 3 0 0 0 0-6" }, Msg::Reveal)
                        ].align_y(Center)).padding([0, 5]).style(|_| panel(color!(0x2b2b31), 11.))
                    ]
                    .spacing(5),
                );
            if self.register {
                form = form.push(
                    note(self.tr(
                        "Логин от 3 символов, пароль от 6.",
                        "Use at least 3 characters for your username and 6 for your password.",
                    ))
                    .size(12),
                );
            }
            form = form.push(
                crate::focus::button(
                    container(
                        text(if self.busy {
                            self.tr("Подождите…", "Please wait…")
                        } else if self.register {
                            self.tr("Создать аккаунт", "Create account")
                        } else {
                            self.tr("Войти", "Sign in")
                        })
                        .size(14),
                    )
                    .center_x(Fill),
                )
                .on_press_maybe(submit)
                .width(Fill)
                .padding(12)
                .style(|_, s| button::Style {
                    background: Some(
                        if s == button::Status::Hovered {
                            color!(0xdbeaff)
                        } else {
                            FG
                        }
                        .into(),
                    ),
                    text_color: BG,
                    border: iced::border::rounded(11),
                    ..Default::default()
                }),
            );
            form = form.push(
                container(
                    crate::focus::button(
                        text(if self.register {
                            self.tr("Вернуться ко входу", "Back to sign in")
                        } else {
                            self.tr("Регистрация", "Register")
                        })
                        .size(13)
                        .color(color!(0x70b7ff)),
                    )
                    .on_press_maybe((!self.busy).then_some(Msg::Register))
                    .padding(4)
                    .style(|_, _| button::Style::default()),
                )
                .center_x(Fill),
            );
            if user.is_null() {
                form = form.push(separator()).push(note(self.tr("История гостя хранится на этом устройстве. После входа её можно добавить в профиль.", "Guest history stays on this device. After signing in, you can add it to your account.")).size(13));
            } else {
                form = form.push(profile_button(
                    self.tr("Выйти", "Sign out"),
                    (!self.busy).then_some(Msg::Logout),
                    false,
                ));
            }
        } else {
            form = form
                .push(
                    row![
                        bold(string(&user["username"]), 24).width(Fill),
                        small_icon("M18 6L6 18M6 6l12 12", Msg::Back)
                    ]
                    .align_y(Center),
                )
                .push(note(&self.server).size(13))
                .push(note(format!(
                    "{} {}",
                    self.tr("Изменений в очереди:", "Pending changes:"),
                    number(&self.profile["pending"])
                )))
                .push(
                    row![
                        profile_button(
                            self.tr("Обновить", "Sync"),
                            (!self.busy).then_some(Msg::SyncAccount),
                            false
                        ),
                        profile_button(
                            self.tr("Выйти", "Sign out"),
                            (!self.busy).then_some(Msg::Logout),
                            false
                        )
                    ]
                    .spacing(8),
                );
            if self.profile["merge_available"] == true {
                form = form
                    .push(note(self.tr(
                        "Добавить историю и избранное гостя в профиль?",
                        "Merge guest history and favorites?",
                    )))
                    .push(
                        row![
                            profile_button(
                                self.tr("Объединить", "Merge"),
                                (!self.busy).then_some(Msg::Merge(true)),
                                true
                            ),
                            profile_button(
                                self.tr("Оставить отдельно", "Keep separate"),
                                (!self.busy).then_some(Msg::Merge(false)),
                                false
                            )
                        ]
                        .spacing(8),
                    );
            }
            for (i, c) in list(&self.profile["conflicts"]).iter().enumerate() {
                let id = string(&c["title_id"]);
                form = form
                    .push(note(format!(
                        "{} · {}",
                        self.name(&self.record(id)["summary"]),
                        string(&c["field"])
                    )))
                    .push(profile_button(
                        format!(
                            "{} · {}",
                            self.tr("Устройство", "Device"),
                            short(&c["local"].to_string(), 68)
                        ),
                        (!self.busy).then_some(Msg::Resolve(i, true)),
                        false,
                    ))
                    .push(profile_button(
                        format!(
                            "{} · {}",
                            self.tr("Сервер", "Server"),
                            short(&c["remote"].to_string(), 68)
                        ),
                        (!self.busy).then_some(Msg::Resolve(i, false)),
                        false,
                    ));
            }
        }
        container(form)
            .padding(30)
            .width(392)
            .style(|_| panel(color!(0x1c1c20), 22.))
            .into()
    }

    pub(super) fn data_note(&self) -> Ui<'_> {
        column![bold(self.tr("Ваши данные", "Your data"), 16), note(self.tr("При входе логин и пароль отправляются выбранному серверу. История, статусы и закладки профиля синхронизируются с ним. Сеанс хранится в системной связке ключей. Изображения и видео загружаются с серверов контента. Очистка кэша сохраняет историю.", "Sign-in sends your username and password to the selected server. Watch history, statuses and bookmarks sync with it. Session credentials use the system keychain. Content servers supply artwork and video. Clearing cache keeps your history.")).size(13)].spacing(8).into()
    }

    pub(super) fn settings(&self) -> Ui<'_> {
        let cache = self.cache.stats();
        let torrents = self.torrent.cache_stats();
        let user = &self.profile["user"];
        let username = if user.is_null() {
            self.tr("Гость", "Guest")
        } else {
            string(&user["username"])
        };
        let profile = row![column![bold(username, 15), note(if user.is_null() { self.tr("История и избранное хранятся на этом устройстве. Войдите, чтобы продолжить просмотр на другом.", "History and favorites are stored on this device. Sign in to continue on another.") } else { &self.server }).size(13)].spacing(5).width(Fill), profile_button(if user.is_null() { self.tr("Войти", "Sign in") } else { self.tr("Профиль", "Profile") }, Msg::Page(Page::Account), user.is_null())].spacing(14).align_y(Center);
        let mut catalog = column![row![container(self.sync_note()).width(Fill), profile_button(self.tr("Обновить", "Update"), (!self.syncing).then_some(Msg::Sync("refresh")), false)].spacing(14).align_y(Center), note(self.tr("Локальная копия позволяет искать и открывать карточки без сети. Обновите каталог, чтобы увидеть новые тайтлы и серии.", "A local copy lets you search and browse titles offline. Update to get new titles and episodes.")).size(13), profile_button(format!("{} {} · {:.1} MB", if self.cache_details { "▾" } else { "▸" }, self.tr("Сведения и восстановление", "Details and recovery"), self.status.size_bytes as f64 / 1048576.), Msg::CacheDetails, false)].spacing(9);
        if self.cache_details {
            catalog = catalog
                .push(note(format!(
                    "{}: {} · {:.1} MB",
                    self.tr("Версия", "Revision"),
                    self.status
                        .revision
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "—".into()),
                    self.status.size_bytes as f64 / 1048576.
                )))
                .push(profile_button(
                    self.tr("Восстановить каталог", "Restore catalog"),
                    (!self.syncing).then_some(Msg::Sync("restore")),
                    false,
                ));
        }
        let cache_body = column![row![bold(self.tr("Изображения", "Images"), 15), note(format!("{:.1} MB · {} {}", cache.size_bytes as f64 / 1048576., self.tr("Файлов", "Files"), cache.file_count)).size(12).width(Fill), profile_button(self.tr("Очистить", "Clear"), (!self.clearing && cache.file_count > 0).then_some(Msg::Cache(false)), false)].spacing(12).align_y(Center), note(self.tr("Постеры и превью серий сохраняются на диске, чтобы быстрее открываться. После очистки они загрузятся заново при просмотре каталога.", "Posters and episode previews are cached for faster loading. They will be downloaded again after clearing.")).size(13), row![text(self.tr("Лимит кэша изображений", "Image cache limit")).size(14).width(Fill), profile_button("200 MB", Msg::CacheLimit(200 * 1024 * 1024), cache.limit_bytes == 200 * 1024 * 1024), profile_button("500 MB", Msg::CacheLimit(500 * 1024 * 1024), cache.limit_bytes == 500 * 1024 * 1024), profile_button("1 GB", Msg::CacheLimit(1024 * 1024 * 1024), cache.limit_bytes == 1024 * 1024 * 1024)].spacing(4).align_y(Center), space().height(8), row![bold(self.tr("Торренты", "Torrents"), 15), note(format!("{:.1} MB · {} {}", torrents.size_bytes as f64 / 1048576., self.tr("Файлов", "Files"), torrents.file_count)).size(12).width(Fill), profile_button(self.tr("Очистить", "Clear"), (!self.clearing && torrents.file_count > 0).then_some(Msg::Cache(true)), false)].spacing(12).align_y(Center), note(self.tr("Здесь хранятся части видео, загруженные при просмотре через торренты. Очистка остановит раздачу и удалит эти файлы. История сохранится.", "Video parts downloaded via torrents are stored here. Clearing stops sharing and removes these files. History is kept.")).size(13)].spacing(8);
        let content = column![bold(self.heading(Page::Settings),30),space().height(1),section(self.tr("Профиль", "Profile"), "M12 2a10 10 0 1 0 0 20a10 10 0 0 0 0-20M12 6a3 3 0 1 0 0 6a3 3 0 0 0 0-6M6 19a6 6 0 0 1 12 0", profile), separator(), section(self.tr("Плеер","Player"),"M3 4h18v16H3z M10 8l6 4-6 4z",column![self.player_settings(),note(self.tr("Пропуск доступен для серий с таймкодами. После окончания серии можно отменить переход в течение 5 секунд.","Skipping requires episode timestamps. You have 5 seconds to cancel the next episode.")).size(13)].spacing(8).width(Fill)), separator(), section(self.tr("Каталог", "Catalog"), "M4 3v18M8 3v18M12 4l4 16M17 3l3 17", catalog), separator(), section(self.tr("Кэш", "Cache"), "M5 5h14l3 7v7H2v-7zM2 12h20M6 16h2", cache_body), separator(), section(self.tr("Язык", "Language"), "M4 5h12M10 3v2c0 6-3 9-6 10M6 8c1 3 4 5 7 6M14 20l4-10 4 10M15 17h6", profile_button(self.tr("English", "Русский"), Msg::Language, false)), separator(), section(self.tr("Файл", "File"), "M3 4h12l5 5v11H3zM15 4v5h5", profile_button(self.tr("Открыть файл", "Open file"), Msg::File, false)), separator(), profile_button(if self.data_info { self.tr("▾ Ваши данные", "▾ Your data") } else { self.tr("▸ Ваши данные", "▸ Your data") }, Msg::DataInfo, false)].spacing(25).max_width(768);
        let content = if self.data_info {
            content.push(self.data_note())
        } else {
            content
        };
        container(content).center_x(Fill).padding([52, 0]).into()
    }
}
