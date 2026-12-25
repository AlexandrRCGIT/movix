# Документация по API Kodik

> Источник: `https://bd.kodikres.com/api/info` и связанные разделы (`/api/info/*`, `/api/player`, `/player-settings`).
> Личный API-токен заменён на `<YOUR_API_TOKEN>`. Ограничения по частоте запросов (rate limits) в документации не указаны.

---

## 1. Общая информация (`/api/info`)

### API-токен
Отображается в верхнем блоке «API-токен» на `/api/info` и на каждой странице `/api/info/*`:
- `Ваш API-токен: <YOUR_API_TOKEN>`

### Описание
- API предназначено для удобного получения любой информации из базы. Использовать API можно для обновления сайта, создания специализированного сервиса и т.д.
- Все запросы должны направляться к домену `v1.kod-api.com`.
- Все данные возвращаются в формате `json` (при отсутствии навыков работы с JSON рекомендуется «скрипт автодобавления» на `/add-players`).
- Поддерживаются протоколы `http` и `https`.
- Параметры можно передавать как через `GET`, так и через `POST`.
- Ограничения по частоте запросов (rate limits) на страницах документации не указаны.

### Ресурсы (навигация на `/api/info`)
1. `/qualities` — получение всех возможных качеств (`/api/info/qualities/v2`, а также v1 `/api/info/qualities`).
2. `/translations/v2`, `/countries`, `/genres`, `/years` — получение всех возможных озвучек / стран / жанров / годов материала с поддержкой фильтров и настроек (`/api/info/translations/v2`, v1 `/api/info/translations`, `/api/info/countries`, `/api/info/genres`, `/api/info/years`).
3. `/list` — парсинг большого количества материалов или всех материалов сразу (`/api/info/list`).
4. `/search` — поиск конкретного фильма/материала в базе по точным параметрам или нечеткому названию (`/api/info/search`).

Дополнительные разделы:
- **API плеера** (`/api/player`) — JavaScript API управления и событий плеера через `postMessage`.
- **Параметры iframe** (`/player-settings`) — GET-параметры ссылки на плеер (`iframe`).

---

## 2. Ресурс `/years` (`/api/info/years`)

Возвращает список всех возможных годов либо для всех материалов, либо для материалов, отфильтрованных вашими параметрами. Учитываются только материалы, для которых прописан ID КиноПоиска.

- **URL:** `https://v1.kod-api.com/years` (также поддерживается `http`, методы `GET` / `POST`)

### Обязательные параметры
| Название | Стандартное значение | Доступные значения | Описание |
|---|---|---|---|
| `token` | Отсутствует | — | API-токен. Необходимо указать для успешного выполнения запроса. |

### Необязательные параметры
| Название | Стандартное значение | Доступные значения | Описание |
|---|---|---|---|
| `types` | Все типы | Фильмы: `foreign-movie`, `soviet-cartoon`, `foreign-cartoon`, `russian-cartoon`, `anime`, `russian-movie`<br>Сериалы: `cartoon-serial`, `documentary-serial`, `russian-serial`, `foreign-serial`, `anime-serial`, `multi-part-film` | Фильтрация материалов по их типу. Необходимые типы указываются через запятую. |
| `translation_id` | Отсутствует | `714`, `714,720` | Фильтрация материалов по ID озвучки (`/translations`). |
| `block_translations` | Отсутствует | `714`, `714,720` | Удаление определенных озвучек из результатов поиска (через запятую). |
| `translation_type` | Отсутствует | `voice`, `subtitles` | Фильтрация материалов по типу перевода. Голосовой/Субтитры. |
| `has_field` | Отсутствует | `kinopoisk_id`, `imdb_id`, `mdl_id`, `worldart_link`, `shikimori_id` | Фильтрация по наличию хотя бы одного поля (`has_field_and` — всех перечисленных полей). |
| `lgbt` | Отсутствует | `true`, `false` | Фильтрация по параметру `lgbt`. `false` — только материалы без LGBT сцен. |
| `sort` | `year` | `year`, `count` | Сортировка результатов: по году либо по количеству материалов. |

### Фильтрация по информации с КиноПоиска, Shikimori, MyDramaList
| Название | Стандартное значение | Доступные значения | Описание |
|---|---|---|---|
| `countries` | Отсутствует | `США`, `США,Россия` | Страны (через запятую — хотя бы одна; регистрозависимый; `countries_and` — все указанные). |
| `genres`, `anime_genres`, `drama_genres`, `all_genres` | Отсутствует | `биография`, `биография,боевик` | Жанры (через запятую — хотя бы один; регистронезависимый; `*_and` — все указанные). |
| `duration` | Отсутствует | `30`, `40-80` | Продолжительность в минутах (единичное значение или интервал). |
| `kinopoisk_rating`, `imdb_rating`, `shikimori_rating`, `mydramalist_rating` | Отсутствует | `7.0`, `6`, `6.5-8.2` | Рейтинги (единичное значение или интервал). |
| `actors`, `directors`, `producers`, `writers`, `composers`, `editors`, `designers`, `operators` | Отсутствует | `Крис Хемсворт`, `Крис Хемсворт,Марк Руффало` | Персоны (через запятую — хотя бы одна; регистронезависимый; `*_and` — все указанные). |
| `rating_mpaa` | Отсутствует | `G`, `PG`, `PG-13`, `R`, `R+`, `Rx`, `R, PG-13` | Возрастной рейтинг (через запятую; регистронезависимый). |
| `minimal_age` | Отсутствует | `16`, `12-16` | Минимальный возраст просмотра (значение или диапазон). |
| `anime_kind` | Отсутствует | `tv`, `movie`, `ova`, `ona`, `special`, `music`, `tv_13`, `tv_24`, `tv_48`, `movie,ova` | Аниме-тип (через запятую). |
| `mydramalist_tags` | Отсутствует | `Friendship`, `Friendship,Violence` | Теги MyDramaList (`mydramalist_tags_and` — все указанные). |
| `anime_status`, `drama_status`, `all_status` | Отсутствует | `anons`, `ongoing`, `released`, `ongoing,released` | Статусы Shikimori, MyDramaList или все статусы. |
| `anime_studios` | Отсутствует | `J.C.Staff`, `Studio Hibari` | Аниме-студии (`anime_studios_and` — все указанные). |
| `anime_licensed_by` | Отсутствует | `Wakanim`, `Русский Репортаж` | Владельцы лицензии (`anime_licensed_by_and` — все указанные). |

### Структура ответа
- `year` — год
- `count` — количество материалов с данным годом

### Пример
`https://v1.kod-api.com/years?token=<YOUR_API_TOKEN>&types=anime-serial`
```json
{
  "time": "5ms",
  "total": 30590,
  "results": [
    { "year": 2020, "count": 620 },
    { "year": 2019, "count": 112 }
  ]
}
```

---

## 3. Ресурс `/genres` (`/api/info/genres`)

Возвращает список всех возможных жанров либо для всех материалов, либо для отфильтрованных. Учитываются только материалы, для которых прописан ID КиноПоиска.

- **URL:** `https://v1.kod-api.com/genres`
- **Обязательные параметры:** `token`
- **Необязательные параметры:** `genres_type` (`kinopoisk` [по умолч.], `shikimori`, `mydramalist`, `all`), `types`, `year`, `translation_id`, `block_translations`, `translation_type`, `has_field` / `has_field_and`, `lgbt`, `sort` (`title` [по умолч.], `count`), плюс полный блок фильтрации КиноПоиск / Shikimori / MyDramaList.
- **Структура ответа:** `title` (жанр), `count` (количество материалов).

```json
{
  "time": "5ms",
  "total": 30590,
  "results": [
    { "title": "мультфильм", "count": 620 },
    { "title": "боевик", "count": 112 }
  ]
}
```

---

## 4. Ресурс `/countries` (`/api/info/countries`)

Возвращает список всех возможных стран. Учитываются только материалы, для которых прописан ID КиноПоиска.

- **URL:** `https://v1.kod-api.com/countries`
- **Обязательные параметры:** `token`
- **Необязательные параметры:** `types`, `year`, `translation_id`, `block_translations`, `translation_type`, `has_field` / `has_field_and`, `lgbt`, `sort` (`title` [по умолч.], `count`), плюс блок фильтрации КиноПоиск / Shikimori / MyDramaList (без `countries`).
- **Структура ответа:** `title` (страна), `count` (количество материалов).

```json
{
  "time": "5ms",
  "total": 30590,
  "results": [
    { "title": "Австралия", "count": 620 },
    { "title": "Аргентина", "count": 112 }
  ]
}
```

---

## 5. Ресурсы `/qualities/v2` и `/qualities`

### 5.1. `/qualities/v2` (`https://v1.kod-api.com/qualities/v2`)
- **Обязательные:** `token`
- **Необязательные:** `types`, `year`, `translation_id`, `translation_type`, `has_field` / `has_field_and`, `lgbt`, `sort` (`title` [по умолч.], `count`), плюс блок фильтрации КиноПоиск / Shikimori / MyDramaList.
- **Структура ответа:** `title` (название качества), `count`.

```json
{
  "time": "5ms",
  "total": 1628,
  "results": [
    { "title": "WEB-DLRip 720p", "count": 545 },
    { "title": "WEB-DLRip", "count": 11 }
  ]
}
```

### 5.2. `/qualities` v1 (`https://v1.kod-api.com/qualities`)
- **Обязательные:** `token`
- **Ответ:** массив `{ "title": "BDRip" }`.

---

## 6. Ресурсы `/translations/v2` и `/translations`

### 6.1. `/translations/v2` (`https://v1.kod-api.com/translations/v2`)
- **Обязательные:** `token`
- **Необязательные:** `types`, `year`, `translation_type`, `has_field` / `has_field_and`, `lgbt`, `sort` (`title` [по умолч.], `count`), плюс блок фильтрации КиноПоиск / Shikimori / MyDramaList.
- **Структура ответа:** `id`, `title`, `count`.

```json
{
  "time": "5ms",
  "total": 30590,
  "results": [
    { "id": 735, "title": "2x2", "count": 26 },
    { "id": 824, "title": "3df voice", "count": 16 }
  ]
}
```

### 6.2. `/translations` v1 (`https://v1.kod-api.com/translations`)
- **Обязательные:** `token`
- **Ответ:** массив `{ "id": 606, "title": "1001cinema", "type": "voice" }` (`type`: `voice` | `subtitles`).

---

## 7. Ресурс `/list` (`/api/info/list`)

Возвращает список всех материалов, подходящих под критерии запроса (постранично через `next_page`).

- **URL:** `https://v1.kod-api.com/list`
- **Обязательные:** `token`
- **Необязательные:**
| Название | Стандартное значение | Доступные значения | Описание |
|---|---|---|---|
| `limit` | `50` | `1 - 100` | Количество материалов за один запрос. |
| `sort` | `updated_at` | `year`, `created_at`, `updated_at`, `kinopoisk_rating`, `imdb_rating`, `shikimori_rating` | Поле сортировки. |
| `order` | `desc` | `asc`, `desc` | Направление сортировки. |
| `types` | Все типы | Фильмы и сериалы (см. `/years`) | Типы материалов через запятую. |
| `year` | Отсутствует | `1982`, `1982,2020` | Фильтр по году. |
| `translation_id` | Отсутствует | `714`, `714,720` | Фильтр по ID озвучки. |
| `block_translations` | Отсутствует | `714`, `714,720` | Исключение озвучек по ID. |
| `translation_type` | Отсутствует | `voice`, `subtitles` | Тип перевода. |
| `has_field` / `has_field_and` | Отсутствует | `kinopoisk_id`, `imdb_id`, `mdl_id`, `worldart_link`, `shikimori_id` | Наличие хотя бы одного / всех полей. |
| `camrip` | Отсутствует | `true`, `false` | `false` — только качественная картинка. |
| `lgbt` | Отсутствует | `true`, `false` | `false` — без LGBT сцен. |
| `with_seasons` | `false` | `true`, `false` | Добавить поле `seasons` для сериалов. |
| `with_episodes`, `with_episodes_data` | `false` | `true`, `false` | Добавить `seasons` + `episodes` (ссылки или объекты `{ link, title, screenshots }`). |
| `with_page_links` | `false` | `true`, `false` | Заменять ссылки на плееры на ссылки на страницы с плеерами. |
| `not_blocked_in` | Отсутствует | `RU,UA`, `RU` | Исключить материалы, заблокированные в указанных странах. |
| `not_blocked_for_me` | Отсутствует | `true`, `false` | Исключить материалы, заблокированные в стране запроса. |
| `with_material_data` | `false` | `true`, `false` | Добавить объект `material_data` (КиноПоиск, Shikimori, MyDramaList). |

*(Плюс полный блок фильтрации КиноПоиск / Shikimori / MyDramaList из раздела `/years`.)*

### Структура ответа (`/list` и `/search`)
| Название | Описание |
|---|---|
| `id` | Уникальный ID материала |
| `title` | Название |
| `title_orig` | Оригинальное название |
| `other_title` | Другое название (часто в аниме) |
| `link` | Ссылка на плеер |
| `year` | Год |
| `kinopoisk_id` | ID КиноПоиска |
| `imdb_id` | ID IMDb |
| `mdl_id` | ID MyDramaList |
| `worldart_link` | Ссылка на материал на World Art |
| `shikimori_id` | ID Shikimori (только цифры) |
| `type` | Тип материала |
| `quality` | Качество видео |
| `camrip` | Является ли материал камрипом |
| `lgbt` | Содержит ли LGBT сцены |
| `translation` | `{ id, title, type }` (`voice` \| `subtitles`) |
| `created_at` | Дата создания (ISO 8601) |
| `updated_at` | Дата обновления (ISO 8601) |
| `blocked_countries` | Массив кодов стран блокировки или `[]` |
| `seasons` | Сезоны и серии (при `with_seasons` / `with_episodes` / `with_episodes_data`) |
| `last_season` | Номер последнего сезона (только сериалы) |
| `last_episode` | Номер последнего эпизода (только сериалы) |
| `episodes_count` | Общее количество эпизодов (только сериалы) |
| `blocked_seasons` | `"all"` \| `{ "<сезон>": "all" \| ["1", "2"] }` \| `{}` |
| `screenshots` | Ссылки на кадры из видео |

*(На `/list` в корне ответа: `time`, `total`, `prev_page`, `next_page`, `results`.)*

### Пример
`https://v1.kod-api.com/list?token=<YOUR_API_TOKEN>`
```json
{
  "time": "5ms",
  "total": 30590,
  "prev_page": null,
  "next_page": "https://v1.kod-api.com/list?token=<YOUR_API_TOKEN>&next=WyIyMDIzLTEwLTExVDA4OjE2OjUwWiIsIjUxMzk1Il0=",
  "results": [
    {
      "id": "movie-452654",
      "type": "foreign-movie",
      "link": "http://kodikplayer.com/video/19850/6476310cc6d90aa9304d5d8af3a91279/720p",
      "title": "Спортлото-82",
      "title_orig": "Спортлото-82",
      "translation": { "id": 703, "title": "Не требуется", "type": "voice" },
      "year": 1982,
      "kinopoisk_id": "43949",
      "imdb_id": "tt0084716",
      "quality": "HDTVRip 720p",
      "blocked_countries": [],
      "created_at": "2017-12-03T09:12:49Z",
      "updated_at": "2018-04-10T08:25:23Z",
      "screenshots": [
        "https://i.kodikres.com/screenshots/video/50811/1.jpg",
        "https://i.kodikres.com/screenshots/video/50811/2.jpg",
        "https://i.kodikres.com/screenshots/video/50811/3.jpg",
        "https://i.kodikres.com/screenshots/video/50811/4.jpg",
        "https://i.kodikres.com/screenshots/video/50811/5.jpg"
      ]
    }
  ]
}
```

---

## 8. Ресурс `/search` (`/api/info/search`)

Возвращает наиболее подходящие запросу материалы (сортировка по последней серии и сезону; по умолчанию приоритет у «Дублированный» и «Проф. Многоголосый»).

- **URL:** `https://v1.kod-api.com/search`
- **Обязательные:** `token` + хотя бы один из поисковых параметров:
  - `title` — нечёткий поиск по всем названиям (`title`, `title_orig`, `other_title`, `anime_title`, `title_en`, `anime_license_name`, `other_titles`, `other_titles_en`, `other_titles_jp`)
  - `title_orig` — только по `title_orig`
  - `strict` (`false`) — с `title`/`title_orig`: тот же порядок слов
  - `full_match` (`false`) — с `title`/`title_orig`: полное совпадение
  - `id` — Kodik ID (`movie-123123` / `serial-123123`)
  - `player_link` — ссылка на плеер
  - `kinopoisk_id`, `imdb_id`, `mdl_id`, `worldart_animation_id`, `worldart_cinema_id`, `worldart_link`, `shikimori_id` (при нескольких ID сортируется по числу совпадений)
- **Необязательные:** `limit` (`1 - 100`), `types`, `year`, `translation_id`, `translation_type`, `has_field` / `has_field_and`, `prioritize_translations` (по умолч. `704,734`; `0` чтобы отключить), `unprioritize_translations` (по умолч. `800,882,subtitles`; `0` чтобы отключить), `prioritize_translation_type` (`voice` | `subtitles`), `block_translations`, `camrip`, `lgbt`, `with_seasons`, `season`, `with_episodes`, `with_episodes_data`, `episode` (нужен `season`), `with_page_links`, `not_blocked_in`, `not_blocked_for_me`, `with_material_data` и весь блок фильтров КиноПоиск / Shikimori / MyDramaList.

### Примеры
1. `https://v1.kod-api.com/search?token=<YOUR_API_TOKEN>&title=Аватар%20смотреть%20онлайн%20бесплатно`
2. `https://v1.kod-api.com/search?token=<YOUR_API_TOKEN>&kinopoisk_id=1161904&with_episodes=true&with_material_data=true`

---

## 9. Структура `material_data` (КиноПоиск, Shikimori, MyDramaList)

При отсутствии информации поле `material_data` отсутствует; отсутствующие вложенные поля также опускаются.

| Название | Описание | Источник | Пример |
|---|---|---|---|
| `title` | Название | KinoPoisk, Shikimori | `"Аватар"` |
| `anime_title` | Название аниме | Shikimori | `"Аватар"` |
| `title_en` | Оригинальное название | KinoPoisk, Shikimori, MyDramaList | `"Avatar"` |
| `other_titles` | Другие названия (массив) | Shikimori, MyDramaList | `["Аватар", "Аватар 2"]` |
| `other_titles_en` | Другие названия на английском | Shikimori | `["Avatar", "Avatar 2"]` |
| `other_titles_jp` | Другие названия на японском | Shikimori | `["アバター"]` |
| `anime_license_name` | Название лицензии в России | Shikimori | `"Аватар"` |
| `anime_licensed_by` | Владельцы лицензий | Shikimori | `["Wakanim", "Русский Репортаж"]` |
| `anime_kind` | Тип аниме | Shikimori | `"ova"` |
| `mydramalist_tags` | Теги MyDramaList | MyDramaList | `["Friendship", "Violence"]` |
| `all_status` | Статус материала | Shikimori, MyDramaList | `"released"` |
| `anime_status` | Статус аниме | Shikimori | `"released"` |
| `drama_status` | Статус дорамы | MyDramaList | `"released"` |
| `year` | Год | KinoPoisk | `2016` |
| `tagline` | Слоган | KinoPoisk | `«An entire universe. Once and for all»` |
| `description` | Описание | KinoPoisk, Shikimori | `"..."` |
| `anime_description` | Описание аниме | Shikimori | `"..."` |
| `poster_url` | Ссылка на постер | KinoPoisk, Shikimori, MyDramaList | `"https://st.kp.yandex.net/..."` |
| `anime_poster_url` | Ссылка на постер аниме | Shikimori | `"https://shikimori.io/..."` |
| `drama_poster_url` | Ссылка на постер дорамы | MyDramaList | `"https://i.mydramalist.com/..."` |
| `screenshots` | Ссылки на кадры (массив) | Shikimori | `["https://site.com/image1.png"]` |
| `duration` | Продолжительность (в минутах) | KinoPoisk, Shikimori, MyDramaList | `160` |
| `countries` | Страны (массив) | KinoPoisk, MyDramaList | `["США", "Великобритания"]` |
| `all_genres` | Все жанры (массив) | KinoPoisk, Shikimori, MyDramaList | `["комедия", "боевик"]` |
| `genres` | Жанры (массив) | KinoPoisk | `["комедия", "боевик"]` |
| `anime_genres` | Аниме жанры (массив) | Shikimori | `["приключения", "комедия"]` |
| `drama_genres` | Дорама жанры (массив) | MyDramaList | `["приключения", "комедия"]` |
| `anime_studios` | Аниме студии (массив) | Shikimori | `["Studio Deen"]` |
| `kinopoisk_rating` | Рейтинг на КиноПоиске | KinoPoisk | `7.2` |
| `kinopoisk_votes` | Количество голосов на КиноПоиске | KinoPoisk | `723856` |
| `imdb_rating` | Рейтинг на IMDb | KinoPoisk | `7.2` |
| `imdb_votes` | Количество голосов на IMDb | KinoPoisk | `723856` |
| `shikimori_rating` | Рейтинг на Shikimori | Shikimori | `7.2` |
| `shikimori_votes` | Количество голосов на Shikimori | Shikimori | `723856` |
| `mydramalist_rating` | Рейтинг на MyDramaList | MyDramaList | `7.2` |
| `mydramalist_votes` | Количество голосов на MyDramaList | MyDramaList | `723856` |
| `premiere_ru` | Дата премьеры в России | KinoPoisk | `"2018-04-16"` |
| `premiere_world` | Дата премьеры в мире | KinoPoisk | `"2018-04-16"` |
| `aired_at` | Дата начала показа | Shikimori, MyDramaList | `"2018-04-16"` |
| `released_at` | Дата конца показа | Shikimori, MyDramaList | `"2018-04-16"` |
| `next_episode_at` | Время выхода следующей серии | Shikimori, MyDramaList | `"2021-04-06T14:19:27Z"` |
| `rating_mpaa` | Рейтинг MPAA | KinoPoisk, Shikimori | `"PG-13"` |
| `minimal_age` | Минимальный возраст для просмотра | KinoPoisk, MyDramaList, Shikimori (из MPAA) | `16` |
| `episodes_total` | Количество эпизодов | Shikimori, MyDramaList | `14` |
| `episodes_aired` | Количество уже вышедших эпизодов | Shikimori, MyDramaList | `14` |
| `actors` | Актеры (массив) | KinoPoisk, MyDramaList | `["Роберт Дауни мл.", "Крис Хемсворт"]` |
| `directors` | Режиссеры (массив) | KinoPoisk, MyDramaList | `["..."]` |
| `producers` | Продюсеры (массив) | KinoPoisk, MyDramaList | `["..."]` |
| `writers` | Сценаристы (массив) | KinoPoisk, MyDramaList | `["..."]` |
| `composers` | Композиторы (массив) | KinoPoisk, MyDramaList | `["..."]` |
| `editors` | Монтажеры (массив) | KinoPoisk, MyDramaList | `["..."]` |
| `designers` | Художники (массив) | KinoPoisk, MyDramaList | `["..."]` |
| `operators` | Операторы (массив) | KinoPoisk, MyDramaList | `["..."]` |

---

## 10. Документация по API плеера (`/api/player`)

Общение с плеером происходит через `postMessage`.

### 10.1. Получение информации
Входящие события содержат `message.data.key` и `message.data.value`.

```html
<script type="text/javascript">
  function kodikMessageListener(message) {
    if (message.data.key == 'kodik_player_time_update') {
      console.log(message.data.value);
    }
  }

  if (window.addEventListener) {
    window.addEventListener('message', kodikMessageListener);
  } else {
    window.attachEvent('onmessage', kodikMessageListener);
  }
</script>
```

| `key` | `value` (пример) | Описание |
|---|---|---|
| `kodik_player_play` | — | Начало или продолжение проигрывания |
| `kodik_player_pause` | — | Пауза |
| `kodik_player_seek` | `{ time: 342.543213 }` | Перемотка (время в секундах) |
| `kodik_player_time_update` | `14` | Текущее время в секундах (раз в секунду, округленное) |
| `kodik_player_duration_update` | `6531.48` | Продолжительность в секундах |
| `kodik_player_video_started` | — | Начало воспроизведения видео |
| `kodik_player_video_ended` | — | Окончание воспроизведения видео |
| `kodik_player_volume_change` | `{ muted: false, volume: 0.47 }` | Изменение громкости |
| `kodik_player_current_episode` | `{ episode: 13, season: 3, translation: { id: 718, title: "LostFilm" } }` | Текущий сезон, эпизод и озвучка (для фильма/одной серии `episode` и `season` равны `null`) |
| `kodik_player_speed_change` | `{ speed: 1.5 }` | Изменение скорости воспроизведения |
| `kodik_player_skip_button` | `{ title: "Пропустить опенинг" }` | Нажатие кнопки пропуска (`"Пропустить опенинг"`, `"Пропустить эндинг"`, `"Пропустить"`, `"Пропустить вступление"`, `"Пропустить титры"`) |
| `kodik_player_enter_pip` | — | Вход в режим «Картинка в картинке» |
| `kodik_player_exit_pip` | — | Выход из режима «Картинка в картинке» |

### 10.2. Управление плеером
Отправка команд в `iframe.contentWindow.postMessage({ key: "kodik_player_api", value: ... }, '*')`:

```html
<iframe id="kodik-player" src="//kodikplayer.com/serial/37172/55dacb8c87e072e0966bc39ddce66224/720p" width="610" height="370" frameborder="0" allowfullscreen allow="autoplay *; fullscreen *"></iframe>

<script type="text/javascript">
  var kodikIframe = document.getElementById("kodik-player").contentWindow;
  kodikIframe.postMessage({ key: "kodik_player_api", value: { method: "seek", seconds: 67 } }, '*');
</script>
```

| `value` (пример) | Описание |
|---|---|
| `{ method: "play" }` | Запуск плеера (первый запуск только по действию пользователя) |
| `{ method: "pause" }` | Пауза |
| `{ method: "seek", seconds: 64 }` | Перемотка (в секундах) |
| `{ method: "volume", volume: 0.7 }` | Громкость от `0` до `1` |
| `{ method: "mute" }` | Выключение звука |
| `{ method: "unmute" }` | Включение звука |
| `{ method: "change_episode", season: 5, episode: 3, without_reload: true }` | Переключение серии (`without_reload: true` переключает без перезагрузки iframe, сохраняя полноэкранный режим) |
| `{ method: "speed", speed: 2 }` | Скорость от `0.25` до `2` |
| `{ method: "enter_pip" }` | Вход в PiP (только по действию пользователя) |
| `{ method: "exit_pip" }` | Выход из PiP |
| `{ method: "get_time" }` | Запрос текущего времени (ответ приходит событием `kodik_player_time`, может быть дробным) |

---

## 11. Параметры iframe (`/player-settings`)

GET-параметры, добавляемые к ссылке на плеер (напр. `https://kodikplayer.com/video/93/.../720p?geoblock=RU&translations=false`).

- **`geoblock`**: ISO 3166-1 alpha-2 коды стран через запятую (напр. `?geoblock=RU,UA`; при блокировке `RU`/`UA` блокируется и Крым). *Примечание: `uBlock Origin` с `RU Adlist` стирает параметр из ссылки; блокировка через `/users/sites` или `/blocks` лишена этой проблемы.*
- **`translations=false`**: отключает выбор озвучек в сериале или сезоне.
- **`hide_translations`**: ID озвучек через запятую (допустимы также `voice` и `subtitles`).
- **`only_translations`**: показывать только указанные ID озвучек.
- **`auto_translation=true`**: автоматически выбирать верхнюю озвучку согласно глобальной сортировке.
- **`season` / `episode`**: стартовые сезон и серия (пока пользователь не выберет сам).
- **`only_season=true` / `only_episode=true`**: показывать только плеер конкретного сезона или эпизода (без лишних селекторов).
- **`hide_selectors=true`**: скрыть UI-селекторы (сезон, серия, озвучка), сохранив автопереключение, «продолжить просмотр» и JS API.
- **`hide_resume_button=true`**: скрыть кнопку «продолжить просмотр».
- **`start_from`**: стартовая позиция в секундах (напр. `?start_from=300`).
- **`skip_button`**: интервалы пропуска через запятую, формат `[opening|ending|intro|credits]start-end` (напр. `?skip_button=[opening]12-60,[ending]24:12-26:15`).
- **`poster`**: прямая ссылка на постер до запуска плеера.
- **`min_age` / `min_age_confirmation`**: минимальный возраст и подтверждение (`true`/`false`, подтверждение работает только при `min_age=18`).
- **`lgbt_preview_icon` / `lgbt_confirmation`**: показ иконки и предупреждения о LGBT-контенте (`true`/`false`).

---

Контакт поддержки из документации: `support@kodikres.com`.

---

## 12. Неофициальный способ: извлечение прямой `.m3u8` (HLS) ссылки

> Проверено на живом плеере `kodikplayer.com`. Это недокументированный внутренний эндпоинт плеера, он может измениться.

1. Загрузить HTML страницы `embed_url` (например `https://kodikplayer.com/video/19850/.../720p`).
2. Извлечь из HTML:
   - `urlParams = '{...}'` (JSON: `d`, `d_sign`, `pd`, `pd_sign`, `ref`, `ref_sign`).
   - `vInfo.type`, `vInfo.hash`, `vInfo.id`.
3. Определить сдвиг Цезаря из `/assets/js/app.player_single.*.js` по шаблону `charCodeAt(0) + N` (актуальное значение: **`18`**).
4. Отправить `POST https://<host>/ftor` (`application/x-www-form-urlencoded`) с заголовками `Referer`, `Origin`, `X-Requested-With: XMLHttpRequest` и полями: `d`, `d_sign`, `pd`, `pd_sign`, `ref`, `ref_sign`, `bad_user=true`, `cdn_is_working=true`, `type`, `hash`, `id`, `info={}`.
5. В ответе JSON поле `links` содержит качества (`"240"`, `"360"`, `"480"`, `"720"`). Каждую строку `src` (если не начинается с `//` или `http`):
   - сдвинуть латинские буквы `a-z`/`A-Z` на `+18` (mod 26),
   - декодировать Base64.
6. Полученная ссылка вида `https://sky.solodcdn.com/.../480.mp4:hls:manifest.m3u8` отдаёт `200 OK` и `#EXTM3U` (даже без `Referer`).
