# Команды локального каталога

Все команды Tauri получают `serverUrl` через IPC. Rust нормализует адрес, выделяет каталог данных для этого сервера и выполняет блокирующие операции SQLite вне потока интерфейса. Время в статусе передаётся в секундах Unix UTC.

| Команда | Дополнительные аргументы | Ответ |
|---|---|---|
| `catalog_status` | — | Статус последней проверки |
| `catalog_sync` | `mode` равен `auto`, `refresh` или `restore` | Статус после проверки. Автоматический режим учитывает таймер, восстановление запрашивает полный снимок |
| `catalog_page` | `request` по схеме ниже | Страница кратких карточек, счётчики и подборка |
| `catalog_title` | `id` текущего или старого тайтла | Полная локальная карточка с источниками либо null |
| `catalog_resolve` | `ids` из закладок и истории | Словарь старых ID и соответствующих кратких карточек |
| `catalog_origin` | `refresh` типа boolean | HTTPS-адрес плеера или null. Принудительная проверка применяется один раз при ошибке запуска |

```ts
type CatalogStatus = {
  dataset_id: string | null;
  revision: number | null;
  checked_at: number | null;
  applied_at: number | null;
  size_bytes: number;
  phase: "idle" | "checking" | "downloading" | "importing" | "error";
  progress: number | null; // 0..100
  error: "network" | "not_ready" | "storage" | "invalid" | "upgrade" | null;
};
type PageRequest = {
  query: string;
  filters: { genres: string[]; source: number; status: number; era: number; length: number; sort: number };
  weights: Record<string, number>; // рейтинг жанров для персональной сортировки
  offset: number;
  limit: number; // 1..100
};
type Page = {
  titles: TitleSummary[];
  total: number; // с учётом фильтров
  featured: TitleSummary[];
  genres: [string, number][];
  counts: { source: number[]; status: number[]; era: number[]; length: number[] };
};
```

Значения фильтров совпадают с порядком кнопок в `CatalogDiscoveryView.tsx`. Ноль снимает фильтр. Счётчик каждой кнопки учитывает остальные выбранные фильтры. Поле `id` краткой карточки содержит постоянный `title_id`. В полной карточке ID поставщика берётся из `sources[].material_id`. Ссылки на фотографии собираются из адреса сервера и ID ресурса при чтении.

Клиент вызывает `catalog_sync` в режиме `auto` при запуске, возвращении из сна и по таймеру. Параллельные вызовы объединяются в Rust. Интерфейс читает `catalog_status` во время загрузки. Данные страницы перечитываются при изменении набора или ревизии без сброса выбранных фильтров и позиции.
