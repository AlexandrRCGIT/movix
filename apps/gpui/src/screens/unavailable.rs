use super::*;

pub(super) fn alternative(tracks: &[Vec<Episode>], current: &Episode) -> Option<(usize, usize)> {
    if current.provider == "anilibria" || current.label.is_empty() || current.season.is_empty() {
        return None;
    }
    // AniLibria may number a standalone sequel from 1 while Kodik uses the series season.
    let mut seasons = tracks
        .iter()
        .filter_map(|t| t.first())
        .filter(|ep| ep.provider == "anilibria")
        .map(|ep| ep.season.as_str());
    let first = seasons.next()?;
    let single_season = first == "1"
        && seasons.all(|season| season == first)
        && tracks
            .iter()
            .filter_map(|t| t.first())
            .filter(|ep| ep.provider == current.provider)
            .all(|ep| ep.season == current.season);
    tracks.iter().enumerate().find_map(|(i, track)| {
        let head = track.first()?;
        if head.provider != "anilibria" || (head.season != current.season && !single_season) {
            return None;
        }
        track
            .iter()
            .position(|ep| ep.label == current.label)
            .map(|pos| (i, pos))
    })
}

impl Screens {
    fn dismiss_notice(&mut self, w: &mut Window, cx: &mut Context<AnimeView>) {
        self.title.unavailable = None;
        w.blur(cx);
        cx.notify();
    }
    pub fn unavailable_layer(
        &self,
        w: &mut Window,
        cx: &mut Context<AnimeView>,
    ) -> Option<impl IntoElement> {
        let focus = self.title.unavailable.as_ref()?;
        let ep = self.title.selected_episode.as_ref()?;
        if !focus.is_focused(w) {
            focus.focus(w, cx);
        }
        let other = alternative(&self.title.detail_tracks, ep);
        let source = if ep.provider == "kodik" {
            "Kodik"
        } else {
            "AniLibria"
        };
        let panel=div().occlude().w(px(466.)).flex().flex_col().gap_4().p_6().rounded(px(22.)).shadow_lg()
            .bg(rgb(0x1e1e23)).border_1().border_color(rgb(0x35353c))
            .child(div().flex().items_center().gap_3()
                .child(nav_icon("M12 8v5M12 16v.2M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0",26.,GOLD))
                .child(header(format!("Серия {} недоступна",ep.label))))
            .child(div().text_size(px(BODY)).child(if other.is_some(){
                format!("Не удалось загрузить видео с {source}. Эта серия есть и на AniLibria.")
            }else{format!("Не удалось загрузить видео с {source}. Попробуйте другую озвучку или повторите попытку позже.")}))
            .child(div().flex().items_center().justify_end().gap_2()
                .child(pill_button("episode-back","Назад",other.is_none(),true,cx,|a,w,cx|a.screens.dismiss_notice(w,cx)))
                .children(other.map(|(track,pos)|pill_button("episode-ani","Открыть на AniLibria",true,true,cx,move|a,w,cx|{
                    let cat=&mut a.screens;
                    cat.dismiss_notice(w,cx);
                    let episode=cat.title.detail_tracks[track][pos].clone();
                    cat.title.episode_query.clear();
                    cat.change_track(track,cx);
                    if pos>=SIZE{
                        cat.title.detail_offset=pos/SIZE*SIZE;
                        cat.fetch_art(cx);
                    }
                    cat.select_episode(episode,cx);
                }))))
            .child(note("С включённым VPN видео может не воспроизводиться. Отключите VPN и попробуйте снова.").border_t_1().border_color(rgb(0x37373e)).pt_3());
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .track_focus(focus)
                .child(
                    div()
                        .id("notice-shade")
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .occlude()
                        .bg(rgba(0x000000ad))
                        .on_click(cx.listener(|a, _, w, cx| a.screens.dismiss_notice(w, cx))),
                )
                .child(panel)
                .on_key_down(cx.listener(|a, e: &KeyDownEvent, w, cx| {
                    cx.stop_propagation();
                    if e.keystroke.key == "escape" {
                        a.screens.dismiss_notice(w, cx)
                    }
                })),
        )
    }
}
