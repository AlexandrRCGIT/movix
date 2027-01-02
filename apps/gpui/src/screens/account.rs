use super::*;
impl Screens {
    pub(super) fn auth(&mut self, cx: &mut Context<AnimeView>) {
        if self.profile.account_busy
            || self.profile.username.trim().is_empty()
            || self.profile.password.is_empty()
        {
            return;
        }
        let username = self.profile.username.trim().to_owned();
        let password = std::mem::take(&mut self.profile.password);
        self.profile.password_revealed = false;
        self.error = None;
        self.profile(
            Action::Auth {
                mode: if self.profile.register {
                    "register".into()
                } else {
                    "login".into()
                },
                username,
                password,
            },
            cx,
        );
    }
    pub fn focus_account(&self, window: &mut Window, cx: &mut Context<AnimeView>) {
        if self.profile.profile_data["user"].is_null() {
            self.profile.username_focus.focus(window, cx);
        }
    }
    pub(super) fn account_input(&self, password: bool, cx: &Context<AnimeView>) -> AnyElement {
        let current = if password {
            &self.profile.password
        } else {
            &self.profile.username
        };
        let focus = if password {
            &self.profile.password_focus
        } else {
            &self.profile.username_focus
        };
        let text = if password && !self.profile.password_revealed {
            "•".repeat(current.chars().count())
        } else {
            current.clone()
        };
        let mut field = div()
            .id(if password {
                "account-password"
            } else {
                "account-username"
            })
            .track_focus(focus)
            .w_full()
            .h(px(42.))
            .rounded(px(11.))
            .bg(rgb(0x2b2b31))
            .border_1()
            .border_color(rgb(0x2b2b31))
            .focus(|style| style.border_color(rgb(0x96969c)))
            .flex()
            .items_center()
            .justify_between()
            .px(px(12.))
            .text_size(px(BODY))
            .child(div().flex_1().min_w_0().overflow_hidden().child(text))
            .on_click(cx.listener(move |a, _: &ClickEvent, w, cx| {
                if password {
                    a.screens.profile.password_focus.focus(w, cx)
                } else {
                    a.screens.profile.username_focus.focus(w, cx)
                }
            }))
            .on_key_down(cx.listener(move |a, event: &KeyDownEvent, w, cx| {
                let cat = &mut a.screens;
                let k = &event.keystroke;
                if k.key == "tab" {
                    if password {
                        cat.profile.username_focus.focus(w, cx)
                    } else {
                        cat.profile.password_focus.focus(w, cx)
                    };
                    cx.stop_propagation();
                    return;
                }
                if k.key == "enter" {
                    if !password {
                        cat.profile.password_focus.focus(w, cx)
                    } else {
                        cat.auth(cx)
                    };
                    return;
                }
                let value = if password {
                    &mut cat.profile.password
                } else {
                    &mut cat.profile.username
                };
                if k.key == "backspace" {
                    value.pop();
                } else if let Some(text) = k.key_char.as_ref() {
                    if !text.chars().any(char::is_control) && value.len() + text.len() <= 256 {
                        value.push_str(text);
                    }
                }
                cx.notify();
            }));
        if password {
            field=field.child(div().id("reveal-password").size(px(26.)).rounded_full().flex().items_center().justify_center()
                .hover(|style|style.bg(rgb(0x35353a))).cursor_pointer()
                .child(crate::nav_icon(if self.profile.password_revealed {"M3 3l18 18M10.6 10.6a2 2 0 0 0 2.8 2.8M9.9 5.2A10.7 10.7 0 0 1 12 5c5.5 0 9 7 9 7a14 14 0 0 1-3.1 3.9M6.3 6.3C4.1 7.8 3 12 3 12s3.5 7 9 7c1.4 0 2.7-.5 3.8-1.1"}else{"M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12M12 9a3 3 0 1 0 0 6a3 3 0 0 0 0-6"},17.,MUTED))
                .on_click(cx.listener(|a,_:&ClickEvent,_,cx|{a.screens.profile.password_revealed=!a.screens.profile.password_revealed;cx.stop_propagation();cx.notify();})));
        }
        field.into_any_element()
    }
    pub(super) fn account(&self, cx: &Context<AnimeView>) -> Div {
        let user = self.profile.profile_data["user"]["username"]
            .as_str()
            .filter(|s| !s.is_empty());
        let guest = user.is_none() || self.profile.profile_data["error"] == "unauthorized";
        let title = if guest {
            if self.profile.register {
                "Регистрация"
            } else {
                "Вход в профиль"
            }
        } else {
            user.unwrap_or("Профиль")
        };
        let mut card = div()
            .w(px(392.))
            .max_w(gpui::relative(0.95))
            .p(px(30.))
            .rounded(px(22.))
            .bg(rgb(0x1c1c20))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(header(title.to_string()).flex_1())
                    .child(
                        div()
                            .id("close-account")
                            .size(px(31.))
                            .rounded_full()
                            .bg(rgb(PANEL))
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|style| style.bg(rgb(0x35353a)))
                            .cursor_pointer()
                            .child(crate::nav_icon("M18 6L6 18M6 6l12 12", 17., MUTED))
                            .on_click(
                                cx.listener(|a, _: &ClickEvent, w, cx| a.close_account(w, cx)),
                            ),
                    ),
            )
            .child(note(self.server.clone()));
        if guest {
            card=card.child(div().h(px(5.)))
                .child(div().flex().flex_col().gap(px(5.)).text_size(px(LABEL)).child("Логин").child(self.account_input(false,cx)))
                .child(div().flex().flex_col().gap(px(5.)).text_size(px(LABEL)).child("Пароль").child(self.account_input(true,cx)))
                .children(self.profile.register.then(||note("Логин от 3 символов, пароль от 6.")))
                .child(div().id("profile-auth").h(px(42.)).rounded(px(11.)).w_full().flex().items_center().justify_center()
                    .bg(rgb(if self.profile.account_busy{PANEL}else{FG})).text_color(rgb(if self.profile.account_busy{MUTED}else{BG})).text_size(px(BODY))
                    .hover(|style|style.bg(rgb(PRIMARY_HOVER))).cursor_pointer().child(if self.profile.account_busy{"Подождите…"}else if self.profile.register{"Создать аккаунт"}else{"Войти"})
                    .on_click(cx.listener(|a,_:&ClickEvent,_,cx|a.screens.auth(cx))))
                .child(div().id("auth-mode").h(px(33.)).w_full().flex().items_center().justify_center().text_color(rgb(BLUE)).text_size(px(LABEL))
                    .cursor_pointer().child(if self.profile.register{"Вернуться ко входу"}else{"Регистрация"})
                    .on_click(cx.listener(|a,_:&ClickEvent,_,cx|if !a.screens.profile.account_busy{a.screens.profile.register=!a.screens.profile.register;a.screens.profile.password.clear();a.screens.profile.password_revealed=false;cx.notify();})))
                .child(Self::section_separator())
                .child(note("История гостя хранится на этом устройстве. После входа её можно добавить в профиль."));
            if user.is_some() {
                card = card.child(pill_button(
                    "profile-logout-expired",
                    "Выйти",
                    false,
                    !self.profile.account_busy,
                    cx,
                    |a, _, cx| a.screens.profile(Action::Logout, cx),
                ));
            }
        } else {
            card = card
                .child(note(format!(
                    "Изменений в очереди: {}",
                    self.profile.profile_data["pending"].as_u64().unwrap_or(0)
                )))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(pill_button(
                            "profile-sync",
                            "Обновить",
                            false,
                            !self.profile.account_busy,
                            cx,
                            |a, _, cx| a.screens.profile(Action::Sync, cx),
                        ))
                        .child(pill_button(
                            "profile-logout",
                            "Выйти",
                            false,
                            !self.profile.account_busy,
                            cx,
                            |a, _, cx| {
                                a.screens.profile.password.clear();
                                a.screens.profile(Action::Logout, cx);
                            },
                        )),
                );
            if self.profile.profile_data["merge_available"] == true {
                card = card
                    .child(Self::section_separator())
                    .child(note("Объединить гостевую библиотеку с аккаунтом?"))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(pill_button(
                                "merge-yes",
                                "Объединить",
                                true,
                                !self.profile.account_busy,
                                cx,
                                |a, _, cx| a.screens.profile(Action::Merge { accept: true }, cx),
                            ))
                            .child(pill_button(
                                "merge-no",
                                "Не объединять",
                                false,
                                !self.profile.account_busy,
                                cx,
                                |a, _, cx| a.screens.profile(Action::Merge { accept: false }, cx),
                            )),
                    );
            }
            for (i, c) in list(&self.profile.profile_data["conflicts"])
                .iter()
                .enumerate()
            {
                let id = s(&c["title_id"]).to_owned();
                let field = s(&c["field"]).to_owned();
                let id2 = id.clone();
                let field2 = field.clone();
                card = card
                    .child(note(format!(
                        "Конфликт {}: на устройстве {}, на сервере {}",
                        field, c["local"], c["remote"]
                    )))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(pill_button(
                                format!("conflict-{i}-local"),
                                "Сохранить локальное",
                                true,
                                !self.profile.account_busy,
                                cx,
                                move |a, _, cx| {
                                    a.screens.profile(
                                        Action::Resolve {
                                            id: id.clone(),
                                            field: field.clone(),
                                            use_local: true,
                                        },
                                        cx,
                                    )
                                },
                            ))
                            .child(pill_button(
                                format!("conflict-{i}-remote"),
                                "Версия сервера",
                                false,
                                !self.profile.account_busy,
                                cx,
                                move |a, _, cx| {
                                    a.screens.profile(
                                        Action::Resolve {
                                            id: id2.clone(),
                                            field: field2.clone(),
                                            use_local: false,
                                        },
                                        cx,
                                    )
                                },
                            )),
                    );
            }
        }
        if let Some(error) = self.error.as_ref() {
            card = card.child(note(error.clone()).text_color(rgb(0xff9a9a)));
        }
        div()
            .size_full()
            .bg(rgb(0x09090d))
            .flex()
            .items_center()
            .justify_center()
            .p(px(20.))
            .child(
                div()
                    .id("account-scroll")
                    .max_h(gpui::relative(0.97))
                    .overflow_y_scroll()
                    .child(card),
            )
    }
}
