use super::*;
impl Screens {
    pub fn profile(&mut self, action: Action, cx: &mut Context<AnimeView>) {
        let owner = self.profile.profile_data["user"]["id"]
            .as_str()
            .unwrap_or("guest")
            .to_owned();
        self.profile.account_queue.push_back((owner, action));
        self.drain_profile(cx);
    }
    pub(super) fn drain_profile(&mut self, cx: &mut Context<AnimeView>) {
        if self.profile.account_busy {
            return;
        }
        let Some((owner, action)) = self.profile.account_queue.pop_front() else {
            return;
        };
        self.profile.account_busy = true;
        let root = self.root.clone();
        let server = self.server.clone();
        let task = runtime().spawn(async move {
            let result = accounts::profile(root.clone(), server.clone(), owner, action).await?;
            let index: HashMap<_, _> = list(&result["records"])
                .iter()
                .enumerate()
                .filter_map(|(i, r)| Some((r["title_id"].as_str()?.to_owned(), i)))
                .collect();
            let ids = index.keys().cloned().collect();
            let saved = service::catalog_resolve(root, server, ids)
                .await
                .unwrap_or(Value::Null);
            Ok::<_, String>((result, saved, index))
        });
        cx.spawn(async move |entity, cx| {
            let result = task
                .await
                .map_err(|_| "Профиль недоступен".to_owned())
                .and_then(|r| r);
            let _ = entity.update(cx, |a, cx| {
                let cat = &mut a.screens;
                cat.profile.account_busy = false;
                match result {
                    Ok((data, saved, index)) => {
                        cat.error = match s(&data["error"]) {
                            "credentials" => Some("Неверный логин или пароль".into()),
                            "taken" => Some("Логин занят".into()),
                            "network" => Some("Сервер недоступен".into()),
                            "" => None,
                            _ => Some("Не удалось выполнить действие профиля".into()),
                        };
                        cat.profile.profile_data = data;
                        cat.profile.record_index = index;
                        cat.library.saved = saved;
                        cat.fetch_art(cx);
                    }
                    Err(_) => cat.error = Some("Не удалось обновить профиль".into()),
                }
                cat.drain_profile(cx);
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn record(&self, id: &str) -> &Value {
        self.profile
            .record_index
            .get(id)
            .and_then(|i| self.profile.profile_data["records"].get(*i))
            .unwrap_or(&Value::Null)
    }
    pub(super) fn bookmark(&mut self, title: &Value, cx: &mut Context<AnimeView>) {
        let id = s(&title["id"]).to_owned();
        if id.is_empty() {
            return;
        }
        let favorite = self.record(&id)["favorite"] != true;
        self.profile(
            Action::Change {
                id,
                patch: json!({"favorite":favorite,"summary":compact(title)}),
            },
            cx,
        );
    }
}
